//! Logs: one megabyte at most, our crates only, without full URLs or tokens.
//! Masking is a safety net: the first duty is still not to log.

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
/// Beyond this, a run that contains a digit or a capital letter counts as a token. A UUID or a game
/// reference may be masked too: a less precise log is better.
const MAX_TOKEN: usize = 16;
const DELIMITERS: [char; 3] = ['=', ':', '&'];

/// Name of the log folder up to 1.0.1.
const OLD_DIR: &str = "journaux";

/// Renames the old folder, so that its logs are kept and still removed with the others. If the new one
/// already exists, the old one is only a leftover.
fn take_over_old(new: &Path) {
    let old = new.with_file_name(OLD_DIR);
    if !old.is_dir() {
        return;
    }
    // A failure costs nothing: the next start tries again.
    let _ = if new.exists() {
        fs::remove_dir_all(old)
    } else {
        fs::rename(old, new)
    };
}

pub fn init() {
    take_over_old(&paths::logs_dir());
    let Ok(file) = RotatingFile::open(paths::logs_dir(), MAX_BYTES) else {
        return;
    };
    let layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        // Libraries log URLs and headers: only our crates are kept.
        .with_filter(filter_fn(|m| {
            *m.level() <= tracing::Level::INFO && m.target().starts_with("razzia")
        }));
    let _ = tracing_subscriber::registry().with(layer).try_init();

    std::panic::set_hook(Box::new(|panic| {
        let place = panic.location().map_or_else(String::new, |l| {
            // The full path would contain the Windows user name of the build machine.
            let file = Path::new(l.file()).file_name().unwrap_or_default();
            format!("{}:{}", file.display(), l.line())
        });
        let message = panic.payload_as_str().unwrap_or("no message");
        tracing::error!(place, message, "panic");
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

/// `tracing-subscriber` writes each event in a single call.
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

/// URLs cut down to the domain, email addresses and long opaque runs masked.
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
        out.push_str("[masked]");
        return;
    }
    for piece in word.split_inclusive(DELIMITERS) {
        let opaque = piece.contains(|c: char| c.is_ascii_digit() || c.is_uppercase());
        if opaque && piece.trim_end_matches(DELIMITERS).len() > MAX_TOKEN {
            out.push_str("[masked]");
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
                "page url=https://me:secret@store.epicgames.com/id/login?code=abc#t next",
                "page url=https://store.epicgames.com/… next",
            ),
            (
                "Url(\"https://www.gog.com?token=abc\"), ok",
                "Url(\"https://www.gog.com/…\"), ok",
            ),
            ("account jane@example.com seen", "account [masked] seen"),
            (
                "cookie=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0 end",
                "cookie=[masked] end",
            ),
            (
                "INFO razzia::window: window ready ms=278 store=Epic",
                "INFO razzia::window: window ready ms=278 store=Epic",
            ),
            (
                "offer epic:the-misty-gardens confirmed",
                "offer epic:the-misty-gardens confirmed",
            ),
            (
                "sid=0123456789abcdef0123456789abcdef id=b34ac5a8-4d5a-5e8e-0000-123456789abc",
                "sid=[masked] id=[masked]",
            ),
            (
                "2026-12-27T19:40:26.388628Z ERROR razzia: panic place=\"engine.rs:120\"",
                "2026-12-27T19:40:26.388628Z ERROR razzia: panic place=\"engine.rs:120\"",
            ),
        ] {
            assert_eq!(redact(line), expected);
        }
    }

    #[test]
    fn the_old_folder_is_taken_over() {
        let data = std::env::temp_dir().join(format!("razzia-old-logs-{}", std::process::id()));
        let (old, new) = (data.join(OLD_DIR), data.join("logs"));
        take_over_old(&new);
        assert!(!new.exists());
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("razzia.log"), "kept").unwrap();
        take_over_old(&new);
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(new.join("razzia.log")).unwrap(), "kept");
        // Both: the current logs win.
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("razzia.log"), "leftover").unwrap();
        take_over_old(&new);
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(new.join("razzia.log")).unwrap(), "kept");
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn size_is_bounded() {
        let dir = std::env::temp_dir().join(format!("razzia-logs-{}", std::process::id()));
        let mut log = RotatingFile::open(dir.clone(), 1000).unwrap();
        for i in 0..200 {
            log.write_all(format!("line {i} with nothing special\n").as_bytes())
                .unwrap();
        }
        let files: Vec<_> = fs::read_dir(&dir).unwrap().map(|f| f.unwrap()).collect();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.metadata().unwrap().len() <= 1000));
        let last = fs::read_to_string(dir.join("razzia.log")).unwrap();
        assert!(last.contains("line 199"));
        drop(log);
        fs::remove_dir_all(dir).unwrap();
    }
}
