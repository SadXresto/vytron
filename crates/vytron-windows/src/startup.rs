//! Windows startup entries.
//!
//! * `HKCU\…\Run` — readable and manageable. Disabling writes the same
//!   `StartupApproved\Run` binary value that Task Manager uses, which is fully
//!   reversible and needs no elevation.
//! * `HKLM\…\Run` — read-only (needs administrator rights).
//! * Start Menu `Startup` folder — listed read-only in this release.

use std::collections::HashMap;
use std::path::PathBuf;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_BINARY};
use winreg::RegKey;

use vytron_common::model::{RawStartupEntry, StartupSource};
use vytron_common::{Result, VytronError};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const MACHINE_RUN_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Map of `value name -> enabled` from the StartupApproved key.
fn approved_map() -> HashMap<String, bool> {
    let mut map = HashMap::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(APPROVED_KEY, KEY_READ) else {
        return map;
    };
    for (name, value) in key.enum_values().flatten() {
        let bytes = value.bytes;
        // Documented layout: first byte 2 or 6 = enabled, 3 or 7 = disabled.
        let enabled = !matches!(bytes.first(), Some(3) | Some(7));
        map.insert(name, enabled);
    }
    map
}

fn run_entries(
    root_key: winreg::HKEY,
    path: &str,
    source: StartupSource,
    approved: &HashMap<String, bool>,
    out: &mut Vec<RawStartupEntry>,
) -> Result<()> {
    let root = RegKey::predef(root_key);
    let key = match root.open_subkey_with_flags(path, KEY_READ) {
        Ok(key) => key,
        // A missing key simply means there are no entries.
        Err(_) => return Ok(()),
    };
    let mut names: Vec<String> = key.enum_values().flatten().map(|(n, _)| n).collect();
    names.sort();
    for name in names {
        let Ok(command) = key.get_value::<String, _>(&name) else {
            continue;
        };
        let enabled = match source {
            StartupSource::WindowsUserRun => approved.get(&name).copied().unwrap_or(true),
            _ => true,
        };
        out.push(RawStartupEntry {
            id: format!(
                "{}:{}",
                if source == StartupSource::WindowsUserRun {
                    "hkcu"
                } else {
                    "hklm"
                },
                name
            ),
            name: name.clone(),
            command,
            source,
            enabled,
            path: Some(PathBuf::from(format!("registry:{path}\\{name}"))),
            detail: None,
        });
    }
    Ok(())
}

fn startup_folder() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|base| PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}

fn startup_folder_entries(out: &mut Vec<RawStartupEntry>) {
    let Some(dir) = startup_folder() else { return };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.extension().is_none_or(|e| e != "lnk" && e != "url") {
            continue;
        }
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        out.push(RawStartupEntry {
            id: format!("startup-folder:{}", path.display()),
            name,
            command: path.to_string_lossy().to_string(),
            source: StartupSource::WindowsStartupFolder,
            enabled: true,
            path: Some(path),
            detail: Some("Shortcut in the current user's Startup folder".to_string()),
        });
    }
}

/// All startup entries visible without elevation.
pub fn entries() -> Result<Vec<RawStartupEntry>> {
    let approved = approved_map();
    let mut out = Vec::new();
    run_entries(
        HKEY_CURRENT_USER,
        RUN_KEY,
        StartupSource::WindowsUserRun,
        &approved,
        &mut out,
    )?;
    // HKLM read failures (rare) must not hide the current user's entries.
    let _ = run_entries(
        HKEY_LOCAL_MACHINE,
        MACHINE_RUN_KEY,
        StartupSource::WindowsMachineRun,
        &approved,
        &mut out,
    );
    startup_folder_entries(&mut out);
    Ok(out)
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 255 || name.chars().any(|c| c.is_control()) {
        return Err(VytronError::InvalidInput(
            "Invalid startup entry name.".to_string(),
        ));
    }
    Ok(())
}

/// A startup change that has been captured but not written yet.
///
/// [`capture_enabled`] performs every check and registry read, including the
/// previous `StartupApproved` value that the rollback payload needs, so
/// [`apply`] only has to write one value. A caller can therefore journal the
/// change before the system is modified.
#[derive(Debug, Clone)]
pub struct PendingStartupChange {
    name: String,
    blob: Vec<u8>,
    backup_json: String,
}

impl PendingStartupChange {
    /// Registry value name the change applies to.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The raw `StartupApproved` value that [`apply`] writes.
    pub fn blob(&self) -> &[u8] {
        &self.blob
    }

    /// JSON rollback payload, suitable for the change journal.
    pub fn backup_json(&self) -> &str {
        &self.backup_json
    }
}

/// Validate an entry and capture the change that would apply it.
///
/// Nothing is written here; pass the result to [`apply`] once its rollback
/// payload is safely in the journal.
pub fn capture_enabled(entry: &RawStartupEntry, enable: bool) -> Result<PendingStartupChange> {
    if entry.source != StartupSource::WindowsUserRun {
        return Err(VytronError::Refused(
            "Only current-user registry Run entries can be changed without administrator rights."
                .to_string(),
        ));
    }
    validate_name(&entry.name)?;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let run_key = hkcu
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .map_err(|e| VytronError::Permission(format!("Cannot open the Run key: {e}")))?;
    // Re-read the value so we never act on stale UI state.
    let _command: String = run_key.get_value(&entry.name).map_err(|_| {
        VytronError::InvalidInput(format!(
            "“{}” no longer exists in the registry Run key.",
            entry.name
        ))
    })?;

    let approved = hkcu
        .open_subkey_with_flags(APPROVED_KEY, KEY_READ | KEY_WRITE)
        .or_else(|_| hkcu.create_subkey(APPROVED_KEY).map(|(key, _)| key))
        .map_err(|e| VytronError::Permission(format!("Cannot write StartupApproved: {e}")))?;

    let previous: Option<Vec<u8>> = approved
        .get_raw_value(&entry.name)
        .ok()
        .map(|value| value.bytes.into_owned());

    // 12-byte value: [state, 0,0,0, timestamp…]. 2 = enabled, 3 = disabled.
    let mut blob = [0u8; 12];
    if enable {
        blob[0] = 2;
    } else {
        blob[0] = 3;
        // Timestamp of the change, as Task Manager stores it.
        let now = vytron_common::time::unix_now() as u64 + 11_644_473_600;
        let windows_ticks = now * 10_000_000;
        blob[4..12].copy_from_slice(&windows_ticks.to_le_bytes());
    }

    let backup = serde_json::json!({
        "kind": "windows-startup-approved",
        "name": entry.name,
        "previous": previous,
    });
    Ok(PendingStartupChange {
        name: entry.name.clone(),
        blob: blob.to_vec(),
        backup_json: backup.to_string(),
    })
}

/// Write a captured change to the registry.
pub fn apply(change: &PendingStartupChange) -> Result<()> {
    validate_name(&change.name)?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let approved = hkcu
        .open_subkey_with_flags(APPROVED_KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| VytronError::Permission(format!("Cannot open StartupApproved: {e}")))?;
    let raw = winreg::RegValue {
        bytes: change.blob.clone().into(),
        vtype: REG_BINARY,
    };
    approved
        .set_raw_value(&change.name, &raw)
        .map_err(|e| VytronError::Permission(format!("Cannot update StartupApproved: {e}")))?;
    Ok(())
}

/// Capture and immediately apply a current-user startup change.
pub fn set_enabled(entry: &RawStartupEntry, enable: bool) -> Result<String> {
    let change = capture_enabled(entry, enable)?;
    apply(&change)?;
    Ok(change.backup_json().to_string())
}

/// Restore a backup produced by [`set_enabled`].
pub fn restore(backup_json: &str) -> Result<()> {
    let value: serde_json::Value = serde_json::from_str(backup_json)
        .map_err(|e| VytronError::Parse(format!("invalid startup backup: {e}")))?;
    if value.get("kind").and_then(|v| v.as_str()) != Some("windows-startup-approved") {
        return Err(VytronError::InvalidInput(
            "This backup was not produced by VYTRON.".to_string(),
        ));
    }
    let name = value
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| VytronError::Parse("backup is missing a value name".to_string()))?;
    validate_name(name)?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let approved = hkcu
        .open_subkey_with_flags(APPROVED_KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| VytronError::Permission(format!("Cannot open StartupApproved: {e}")))?;
    let previous = value.get("previous").and_then(|v| v.as_array());
    match previous {
        Some(bytes) => {
            let bytes: Vec<u8> = bytes
                .iter()
                .filter_map(|b| b.as_u64().map(|v| v as u8))
                .collect();
            if bytes.is_empty() {
                approved.delete_value(name).map_err(|e| {
                    VytronError::Permission(format!("Cannot clear startup state: {e}"))
                })?;
            } else {
                let raw = winreg::RegValue {
                    bytes: bytes.into(),
                    vtype: REG_BINARY,
                };
                approved.set_raw_value(name, &raw).map_err(|e| {
                    VytronError::Permission(format!("Cannot restore startup state: {e}"))
                })?;
            }
        }
        None => {
            // No previous override existed: deleting the value re-enables the entry.
            let _ = approved.delete_value(name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn unique_name() -> String {
        format!(
            "VYTRON_TEST_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        )
    }

    fn install_run_value(name: &str) {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(RUN_KEY).expect("create Run key");
        key.set_value(name, &"cmd.exe /c echo vytron-test".to_string())
            .expect("set Run value");
    }

    fn read_approved(name: &str) -> Option<Vec<u8>> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu.open_subkey_with_flags(APPROVED_KEY, KEY_READ).ok()?;
        key.get_raw_value(name).ok().map(|v| v.bytes.into_owned())
    }

    fn cleanup(name: &str) {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_WRITE) {
            let _ = key.delete_value(name);
        }
        if let Ok(key) = hkcu.open_subkey_with_flags(APPROVED_KEY, KEY_WRITE) {
            let _ = key.delete_value(name);
        }
    }

    #[test]
    fn capture_refuses_non_user_run_source() {
        let entry = RawStartupEntry {
            id: "x".into(),
            name: "anything".into(),
            command: "x".into(),
            source: StartupSource::WindowsMachineRun,
            enabled: true,
            path: None,
            detail: None,
        };
        let err = capture_enabled(&entry, false).unwrap_err();
        assert!(matches!(err, VytronError::Refused(_)));
    }

    #[test]
    fn capture_apply_roundtrip() {
        let name = unique_name();
        install_run_value(&name);
        let entry = RawStartupEntry {
            id: format!("hkcu:{}", name),
            name: name.clone(),
            command: "cmd.exe /c echo vytron-test".into(),
            source: StartupSource::WindowsUserRun,
            enabled: true,
            path: None,
            detail: None,
        };
        let change = capture_enabled(&entry, false).expect("capture");
        assert_eq!(change.blob()[0], 3u8);
        apply(&change).expect("apply");
        let bytes = read_approved(&name).expect("present");
        assert_eq!(bytes[0], 3u8);
        restore(change.backup_json()).expect("restore");
        assert!(read_approved(&name).is_none());
        cleanup(&name);
    }

    #[test]
    fn restore_rejects_wrong_kind() {
        let backup =
            serde_json::json!({"kind":"not-vytron","name":"x","previous":null}).to_string();
        let err = restore(&backup).unwrap_err();
        assert!(matches!(err, VytronError::InvalidInput(_)));
    }
}
