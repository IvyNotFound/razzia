//! Start with Windows, for the current user and without administrator rights.

use crate::win32::registry;
use std::path::Path;
use windows::core::Result;

/// Passed by Windows when the session opens.
pub const ARG: &str = "--hidden";

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager records that a program is disabled.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Name expected by Tauri's uninstaller.
const NAME: &str = "razzia";

/// Left by the installer, so absent from a development build.
pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists())
}

pub fn set(enabled: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // A development build must never register itself at startup.
    if !is_installed() {
        tracing::info!(enabled, "start with Windows skipped: not installed");
        return;
    }
    match apply(RUN, APPROVED, &exe, enabled) {
        Ok(()) => tracing::info!(enabled, "start with Windows"),
        Err(error) => tracing::error!(%error, "start with Windows"),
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
        // The path changed. A choice made in Task Manager is respected.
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

    /// Test keys: the real startup keys are never touched.
    #[test]
    fn enabling_is_reversible_and_respects_task_manager() {
        let root = format!(r"Software\razzia-test-{}", std::process::id());
        let (run, approved) = (format!(r"{root}\Run"), format!(r"{root}\Approved"));
        let exe = Path::new(r"C:\Zoé's PC\razzia\razzia.exe");
        let command = r#""C:\Zoé's PC\razzia\razzia.exe" --hidden"#;

        apply(&run, &approved, exe, true).unwrap();
        assert_eq!(registry::string(&run, NAME).as_deref(), Some(command));

        // Disabled in Task Manager, then some setting is saved.
        registry::set_string(&approved, NAME, "disabled").unwrap();
        apply(&run, &approved, Path::new(r"D:\ailleurs\razzia.exe"), true).unwrap();
        assert!(
            registry::string(&run, NAME)
                .unwrap()
                .starts_with(r#""D:\ailleurs"#)
        );
        assert!(registry::string(&approved, NAME).is_some());

        // Turned off then on again from the application: the block is lifted.
        apply(&run, &approved, exe, false).unwrap();
        apply(&run, &approved, exe, false).unwrap();
        assert_eq!(registry::string(&run, NAME), None);
        apply(&run, &approved, exe, true).unwrap();
        assert_eq!(registry::string(&approved, NAME), None);

        apply(&run, &approved, exe, false).unwrap();
        registry::delete_tree(&root).unwrap();
    }
}
