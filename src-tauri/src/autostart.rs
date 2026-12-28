//! Démarrage avec Windows, pour l'utilisateur courant et sans droits administrateur.

use crate::win32::registry;
use std::path::Path;
use windows::core::Result;

/// Passé par Windows à l'ouverture de session.
pub const ARG: &str = "--hidden";

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Où le Gestionnaire des tâches note qu'un programme est désactivé.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Nom attendu par le désinstallateur de Tauri.
const NAME: &str = "razzia";

/// Posé par l'installateur, donc absent d'un build de développement.
pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists())
}

pub fn set(enabled: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // Un build de développement ne doit jamais s'inscrire au démarrage.
    if !is_installed() {
        tracing::info!(enabled, "démarrage avec Windows ignoré : non installé");
        return;
    }
    match apply(RUN, APPROVED, &exe, enabled) {
        Ok(()) => tracing::info!(enabled, "démarrage avec Windows"),
        Err(error) => tracing::error!(%error, "démarrage avec Windows"),
    }
}

fn apply(run: &str, approved: &str, exe: &Path, enabled: bool) -> Result<()> {
    if !enabled {
        registry::delete(run, NAME)?;
        return registry::delete(approved, NAME);
    }
    let command = format!("\"{}\" {ARG}", exe.display());
    match registry::string(run, NAME) {
        Some(current) if current == command => Ok(()),
        // Chemin changé. Une désactivation faite dans le Gestionnaire des tâches est respectée.
        Some(_) => registry::set_string(run, NAME, &command),
        None => {
            registry::delete(approved, NAME)?;
            registry::set_string(run, NAME, &command)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clés d'essai : les vraies clés de démarrage ne sont jamais touchées.
    #[test]
    fn enabling_is_reversible_and_respects_task_manager() {
        let root = format!(r"Software\razzia-test-{}", std::process::id());
        let (run, approved) = (format!(r"{root}\Run"), format!(r"{root}\Approved"));
        let exe = Path::new(r"C:\Chez Zoé\razzia\razzia.exe");
        let command = r#""C:\Chez Zoé\razzia\razzia.exe" --hidden"#;

        apply(&run, &approved, exe, true).unwrap();
        assert_eq!(registry::string(&run, NAME).as_deref(), Some(command));

        // Désactivé dans le Gestionnaire des tâches, puis un réglage quelconque est enregistré.
        registry::set_string(&approved, NAME, "désactivé").unwrap();
        apply(&run, &approved, Path::new(r"D:\ailleurs\razzia.exe"), true).unwrap();
        assert!(
            registry::string(&run, NAME)
                .unwrap()
                .starts_with(r#""D:\ailleurs"#)
        );
        assert!(registry::string(&approved, NAME).is_some());

        // Coupé puis remis depuis l'application : la désactivation est levée.
        apply(&run, &approved, exe, false).unwrap();
        apply(&run, &approved, exe, false).unwrap();
        assert_eq!(registry::string(&run, NAME), None);
        apply(&run, &approved, exe, true).unwrap();
        assert_eq!(registry::string(&approved, NAME), None);

        apply(&run, &approved, exe, false).unwrap();
        registry::delete_tree(&root).unwrap();
    }
}
