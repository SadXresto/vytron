//! Minimal, dependency-free structured logging.
//!
//! VYTRON writes human readable, line-oriented logs to a single file in its own
//! data directory. There is no network logging and no telemetry: the log never
//! leaves the machine unless the user exports it themselves.
//!
//! Format:
//! ```text
//! 2026-11-22 15:04:05 UTC  INFO   vytron_hardware: detected 2 physical cores
//! ```

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use crate::time;

/// Log severity. Ordered so `Warn >= Info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    /// Parse a level name, case-insensitively; unknown values fall back to `Info`.
    pub fn parse(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "debug" => Self::Debug,
            "warn" | "warning" => Self::Warn,
            "error" => Self::Error,
            _ => Self::Info,
        }
    }
}

struct Logger {
    file: Option<File>,
    min_level: Level,
    path: Option<std::path::PathBuf>,
}

static LOGGER: OnceLock<Mutex<Logger>> = OnceLock::new();

fn logger() -> &'static Mutex<Logger> {
    LOGGER.get_or_init(|| {
        Mutex::new(Logger {
            file: None,
            min_level: Level::Info,
            path: None,
        })
    })
}

/// Start writing logs to `path`. Parent directories are created if needed.
///
/// Calling this twice keeps the first file handle; the minimum level is updated.
pub fn init(path: &Path, min_level: Level) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let mut guard = logger().lock().unwrap_or_else(|poison| poison.into_inner());
    if guard.file.is_none() {
        guard.file = Some(file);
        guard.path = Some(path.to_path_buf());
    }
    guard.min_level = min_level;
    Ok(())
}

/// Path of the active log file, when logging has been initialised.
pub fn log_path() -> Option<std::path::PathBuf> {
    let guard = logger().lock().unwrap_or_else(|poison| poison.into_inner());
    guard.path.clone()
}

/// Write one structured line. Silently ignores I/O errors: logging must never
/// take the application down.
pub fn log(level: Level, target: &str, message: &str) {
    let mut guard = logger().lock().unwrap_or_else(|poison| poison.into_inner());
    if level < guard.min_level {
        return;
    }
    let stamp = time::format_unix(time::unix_now());
    // Keep one log entry per line so the file stays greppable.
    let message = message.replace(['\n', '\r'], " ");
    let line = format!("{stamp}  {:<5} {target}: {message}\n", level.label());
    if let Some(file) = guard.file.as_mut() {
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
}

/// Log at [`Level::Debug`].
#[macro_export]
macro_rules! log_debug {
    ($($arg:tt)*) => {
        $crate::logging::log(
            $crate::logging::Level::Debug,
            module_path!(),
            &format!($($arg)*),
        )
    };
}

/// Log at [`Level::Info`].
#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => {
        $crate::logging::log(
            $crate::logging::Level::Info,
            module_path!(),
            &format!($($arg)*),
        )
    };
}

/// Log at [`Level::Warn`].
#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => {
        $crate::logging::log(
            $crate::logging::Level::Warn,
            module_path!(),
            &format!($($arg)*),
        )
    };
}

/// Log at [`Level::Error`].
#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => {
        $crate::logging::log(
            $crate::logging::Level::Error,
            module_path!(),
            &format!($($arg)*),
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_parsing_is_forgiving() {
        assert_eq!(Level::parse("DEBUG"), Level::Debug);
        assert_eq!(Level::parse(" warn "), Level::Warn);
        assert_eq!(Level::parse("Warning"), Level::Warn);
        assert_eq!(Level::parse("nonsense"), Level::Info);
    }

    #[test]
    fn levels_are_ordered() {
        assert!(Level::Error > Level::Warn);
        assert!(Level::Warn > Level::Info);
        assert!(Level::Info > Level::Debug);
    }

    #[test]
    fn writes_to_file() {
        let dir = std::env::temp_dir().join(format!("vytron-log-test-{}", std::process::id()));
        let path = dir.join("vytron.log");
        init(&path, Level::Debug).expect("log init");
        log(Level::Info, "test", "hello\nworld");
        let contents = std::fs::read_to_string(&path).expect("read log");
        assert!(contents.contains("test: hello world"));
        assert!(contents.contains("INFO"));
        // Newlines inside a message must not split the log entry.
        assert_eq!(contents.lines().count(), 1);
        assert!(log_path().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
