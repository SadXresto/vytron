//! Hardware detection facade.
//!
//! This crate owns the *policy* (what to detect, how to analyse it) while the
//! `vytron-linux` and `vytron-windows` crates own the *mechanism* (how to ask the
//! operating system). Keeping them separate means the analysis rules are fully
//! testable without touching real hardware.

#![forbid(unsafe_code)]

pub mod notes;

pub use notes::{verdict, Verdict};
pub use vytron_common::model::*;

use vytron_common::{log_warn, Result, VytronError};

#[cfg(target_os = "linux")]
use vytron_linux as platform;

#[cfg(target_os = "windows")]
use vytron_windows as platform;

/// Detect the machine and attach the limitation analysis.
pub fn detect() -> Result<HardwareSnapshot> {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        let mut snapshot = platform::hardware::detect()?;
        snapshot.limitations = notes::analyze(&snapshot);
        for warning in &snapshot.warnings {
            log_warn!("hardware: {warning}");
        }
        Ok(snapshot)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err(VytronError::Unsupported(
            "VYTRON currently ships backends for Windows and Linux only.".to_string(),
        ))
    }
}

/// Human readable name of the active platform backend.
pub fn platform_label() -> &'static str {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        platform::PLATFORM
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        "Unsupported platform"
    }
}

/// Storage device health (never guessed).
pub fn storage_health() -> Vec<DiskHealth> {
    #[cfg(target_os = "linux")]
    {
        platform::hardware::storage_health()
    }
    #[cfg(target_os = "windows")]
    {
        platform::hardware::storage_health()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Vec::new()
    }
}

/// Raw startup entries reported by the platform.
pub fn startup_entries() -> Result<Vec<RawStartupEntry>> {
    #[cfg(target_os = "linux")]
    {
        Ok(platform::startup::entries())
    }
    #[cfg(target_os = "windows")]
    {
        platform::startup::entries()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err(VytronError::Unsupported("Unsupported platform".to_string()))
    }
}

/// A startup change that has been captured but not applied to the system yet.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub use platform::startup::PendingStartupChange;

/// Placeholder for platforms without a startup-management backend.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct PendingStartupChange {
    backup_json: String,
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
#[allow(dead_code)]
impl PendingStartupChange {
    /// JSON rollback payload, suitable for the change journal.
    pub fn backup_json(&self) -> &str {
        &self.backup_json
    }
}

/// Validate a startup entry and capture the change, without touching anything.
///
/// The returned change carries the rollback payload, so a caller can journal it
/// *before* calling [`apply_startup`]: a change that is applied is therefore
/// always recorded, and a crash in between leaves a journal entry whose rollback
/// is a no-op rather than an unrecorded modification.
pub fn capture_startup_enabled(
    entry: &RawStartupEntry,
    enable: bool,
) -> Result<PendingStartupChange> {
    if !entry.source.is_manageable() {
        return Err(VytronError::Refused(format!(
            "{} entries are read-only in VYTRON. {}",
            entry.source.label(),
            match entry.source {
                StartupSource::SystemAutostart => {
                    "Changing system-wide autostart requires administrator rights."
                }
                StartupSource::WindowsMachineRun => {
                    "Changing machine-wide startup entries requires administrator rights."
                }
                _ => "This source is managed by the operating system session.",
            }
        )));
    }
    #[cfg(target_os = "linux")]
    {
        let Some(path) = entry.path.clone() else {
            return Err(VytronError::InvalidInput(
                "This entry has no managed file to edit.".to_string(),
            ));
        };
        match entry.source {
            StartupSource::UserAutostart => {
                platform::startup::capture_user_autostart(&path, enable)
            }
            _ => Err(VytronError::Refused(
                "Unsupported startup source.".to_string(),
            )),
        }
    }
    #[cfg(target_os = "windows")]
    {
        platform::startup::capture_enabled(entry, enable)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = enable;
        Err(VytronError::Unsupported("Unsupported platform".to_string()))
    }
}

/// Apply a change previously returned by [`capture_startup_enabled`].
pub fn apply_startup(change: &PendingStartupChange) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        platform::startup::apply(change)
    }
    #[cfg(target_os = "windows")]
    {
        platform::startup::apply(change)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = change;
        Err(VytronError::Unsupported("Unsupported platform".to_string()))
    }
}

/// Capture and immediately apply a startup change, returning a JSON rollback
/// backup. Callers that journal first use [`capture_startup_enabled`] and
/// [`apply_startup`] separately.
pub fn set_startup_enabled(entry: &RawStartupEntry, enable: bool) -> Result<String> {
    let change = capture_startup_enabled(entry, enable)?;
    apply_startup(&change)?;
    Ok(change.backup_json().to_string())
}

/// Undo a startup change using the backup stored in the journal.
pub fn restore_startup(backup_json: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        platform::startup::restore(backup_json)
    }
    #[cfg(target_os = "windows")]
    {
        platform::startup::restore(backup_json)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = backup_json;
        Err(VytronError::Unsupported("Unsupported platform".to_string()))
    }
}

/// Games installed on this machine.
pub fn detect_games() -> Vec<RawGame> {
    #[cfg(target_os = "linux")]
    {
        platform::gaming::detect()
    }
    #[cfg(target_os = "windows")]
    {
        platform::gaming::detect()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Vec::new()
    }
}
