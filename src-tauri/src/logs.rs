//! Journaux : un mégaoctet au plus, seulement nos crates, sans URL complète ni jeton.
//! Le masquage est un filet de sécurité : le premier devoir reste de ne pas journaliser.

use crate::paths;
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tracing_subscriber::{Layer, filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt};

const MAX_BYTES: u64 = 512 * 1024;
/// Au-delà, une suite qui contient un chiffre ou une majuscule est tenue pour un jeton. Un UUID ou
/// une référence de jeu peut y passer : mieux vaut un journal moins précis.
const MAX_TOKEN: usize = 16;
const DELIMITERS: [char; 3] = ['=', ':', '&'];

pub fn init() {
    let Ok(file) = RotatingFile::open(paths::logs_dir(), MAX_BYTES) else {
        return;
    };
    let layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        // Les bibliothèques journalisent des URL et des en-têtes : on ne garde que nos crates.
        .with_filter(filter_fn(|m| {
            *m.level() <= tracing::Level::INFO && m.target().starts_with("razzia")
        }));
    let _ = tracing_subscriber::registry().with(layer).try_init();

    std::panic::set_hook(Box::new(|panic| {
        let place = panic.location().map_or_else(String::new, |l| {
            // Le chemin complet contiendrait le nom de session Windows du poste de build.
            let file = Path::new(l.file()).file_name().unwrap_or_default();
            format!("{}:{}", file.display(), l.line())
        });
        let message = panic.payload_as_str().unwrap_or("sans message");
        tracing::error!(place, message, "panique");
    }));
}

struct RotatingFile {
    dir: PathBuf,
    file: File,
    size: u64,
    max: u64,
}

impl RotatingFile {
    fn open(dir: PathBuf, max: u64) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let file = Self::append(&dir)?;
        let size = file.metadata()?.len();
        Ok(Self {
            dir,
            file,
            size,
            max,
        })
    }

    fn append(dir: &Path) -> io::Result<File> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("razzia.log"))
    }
}

/// `tracing-subscriber` écrit chaque événement en un seul appel.
impl Write for RotatingFile {
    fn write(&mut self, event: &[u8]) -> io::Result<usize> {
        let line = redact(&String::from_utf8_lossy(event));
        if self.size > 0 && self.size + line.len() as u64 > self.max {
            fs::rename(self.dir.join("razzia.log"), self.dir.join("razzia.1.log"))?;
            self.file = Self::append(&self.dir)?;
            self.size = 0;
        }
        self.file.write_all(line.as_bytes())?;
        self.size += line.len() as u64;
        Ok(event.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// URL réduites au domaine, adresses électroniques et longues suites opaques masquées.
fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for part in line.split_inclusive(|c: char| c.is_whitespace() || "\"'<>()[]{},;".contains(c)) {
        let end = part
            .char_indices()
            .next_back()
            .filter(|(_, c)| c.is_whitespace() || "\"'<>()[]{},;".contains(*c))
            .map_or(part.len(), |(i, _)| i);
        let (word, separator) = part.split_at(end);
        redact_word(word, &mut out);
        out.push_str(separator);
    }
    out
}

fn redact_word(word: &str, out: &mut String) {
    if let Some((before, after)) = word.split_once("://") {
        let host = after.split(['/', '?', '#', '\\']).next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or("");
        let _ = write!(out, "{before}://{host}/…");
        return;
    }
    if word.contains('@') {
        out.push_str("[masqué]");
        return;
    }
    for piece in word.split_inclusive(DELIMITERS) {
        let opaque = piece.contains(|c: char| c.is_ascii_digit() || c.is_uppercase());
        if opaque && piece.trim_end_matches(DELIMITERS).len() > MAX_TOKEN {
            out.push_str("[masqué]");
        } else {
            out.push_str(piece);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_sensitive_survives() {
        for (line, expected) in [
            (
                "page url=https://moi:secret@store.epicgames.com/id/login?code=abc#t suite",
                "page url=https://store.epicgames.com/… suite",
            ),
            (
                "Url(\"https://www.gog.com?token=abc\"), ok",
                "Url(\"https://www.gog.com/…\"), ok",
            ),
            ("compte jean@exemple.fr vu", "compte [masqué] vu"),
            (
                "cookie=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0 fin",
                "cookie=[masqué] fin",
            ),
            (
                "INFO razzia::window: fenêtre prête ms=278 store=Epic",
                "INFO razzia::window: fenêtre prête ms=278 store=Epic",
            ),
            (
                "offre epic:les-jardins-de-brume confirmée",
                "offre epic:les-jardins-de-brume confirmée",
            ),
            (
                "sid=0123456789abcdef0123456789abcdef id=b34ac5a8-4d5a-5e8e-0000-123456789abc",
                "sid=[masqué] id=[masqué]",
            ),
            (
                "2026-12-27T19:40:26.388628Z ERROR razzia: panique place=\"engine.rs:120\"",
                "2026-12-27T19:40:26.388628Z ERROR razzia: panique place=\"engine.rs:120\"",
            ),
        ] {
            assert_eq!(redact(line), expected);
        }
    }

    #[test]
    fn size_is_bounded() {
        let dir = std::env::temp_dir().join(format!("razzia-journaux-{}", std::process::id()));
        let mut log = RotatingFile::open(dir.clone(), 1000).unwrap();
        for i in 0..200 {
            log.write_all(format!("ligne {i} sans rien de particulier\n").as_bytes())
                .unwrap();
        }
        let files: Vec<_> = fs::read_dir(&dir).unwrap().map(|f| f.unwrap()).collect();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.metadata().unwrap().len() <= 1000));
        let last = fs::read_to_string(dir.join("razzia.log")).unwrap();
        assert!(last.contains("ligne 199"));
        drop(log);
        fs::remove_dir_all(dir).unwrap();
    }
}
