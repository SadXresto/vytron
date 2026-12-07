//! XDG autostart and systemd startup entries.
//!
//! Only user-owned `.desktop` entries are modifiable, and every change is
//! reversible: the original file content is stored in VYTRON's change journal
//! before anything is written.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use vytron_common::model::{RawStartupEntry, StartupSource};
use vytron_common::{Result, VytronError};

/// A parsed desktop entry — only the keys VYTRON needs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesktopEntry {
    pub name: String,
    pub exec: String,
    pub hidden: bool,
    pub no_display: bool,
    pub autostart_enabled: bool,
    pub only_show_in: Option<String>,
    pub categories: Option<String>,
}

impl DesktopEntry {
    pub fn is_candidate(&self) -> bool {
        !self.name.is_empty() && !self.no_display
    }

    pub fn enabled(&self) -> bool {
        !self.hidden && self.autostart_enabled
    }
}

/// Parse the `[Desktop Entry]` group of a `.desktop` file.
///
/// Localised keys (`Name[de]`) are ignored so the canonical `Name` wins.
pub fn parse_desktop_entry(text: &str) -> DesktopEntry {
    let mut entry = DesktopEntry {
        autostart_enabled: true,
        ..Default::default()
    };
    let mut in_group = false;
    let mut seen_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_group = line == "[Desktop Entry]";
            seen_group |= in_group;
            continue;
        }
        // Before the first group header, keys are not part of any group.
        if !in_group && seen_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.contains('[') {
            continue; // localised variant
        }
        let value = value.trim();
        match key {
            "Name" => entry.name = value.to_string(),
            "Exec" => entry.exec = value.to_string(),
            "Hidden" => entry.hidden = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => entry.no_display = value.eq_ignore_ascii_case("true"),
            "Categories" => entry.categories = Some(value.to_string()),
            "OnlyShowIn" => entry.only_show_in = Some(value.to_string()),
            "X-GNOME-Autostart-enabled" => {
                entry.autostart_enabled = !value.eq_ignore_ascii_case("false")
            }
            _ => {}
        }
    }
    entry
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".config")))
}

/// Directory holding the current user's autostart entries.
pub fn user_autostart_dir() -> Option<PathBuf> {
    config_home().map(|c| c.join("autostart"))
}

fn read_dir_desktop(dir: &Path, source: StartupSource, out: &mut Vec<RawStartupEntry>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "desktop"))
        .collect();
    paths.sort();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let entry = parse_desktop_entry(&text);
        if !entry.is_candidate() {
            continue;
        }
        let enabled = entry.enabled();
        out.push(RawStartupEntry {
            id: format!("{}:{}", source_prefix(source), path.display()),
            name: entry.name,
            command: entry.exec,
            source,
            enabled,
            path: Some(path),
            detail: entry.only_show_in.map(|v| format!("Only in: {v}")),
        });
    }
}

fn source_prefix(source: StartupSource) -> &'static str {
    match source {
        StartupSource::UserAutostart => "autostart-user",
        StartupSource::SystemAutostart => "autostart-system",
        StartupSource::SystemdUser => "systemd-user",
        StartupSource::SystemdSystem => "systemd-system",
        StartupSource::WindowsUserRun => "win-run-user",
        StartupSource::WindowsMachineRun => "win-run-machine",
        StartupSource::WindowsStartupFolder => "win-startup-folder",
    }
}

/// Collect enabled systemd units by looking at `.wants` directories.
fn read_systemd_wants(
    unit_dir: &Path,
    wants_dir: &Path,
    source: StartupSource,
    out: &mut Vec<RawStartupEntry>,
) {
    let Ok(entries) = std::fs::read_dir(wants_dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".service"))
        .collect();
    names.sort();
    let target = wants_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    for name in names {
        let unit_path = unit_dir.join(&name);
        let description = std::fs::read_to_string(&unit_path)
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|l| l.strip_prefix("Description=").map(|v| v.trim().to_string()))
            })
            .unwrap_or_else(|| name.clone());
        let exec = std::fs::read_to_string(&unit_path)
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|l| l.strip_prefix("ExecStart=").map(|v| v.trim().to_string()))
            })
            .unwrap_or_default();
        out.push(RawStartupEntry {
            id: format!("{}:{}", source_prefix(source), name),
            name: description,
            command: exec,
            source,
            enabled: true,
            path: Some(wants_dir.join(&name)),
            detail: Some(format!("Enabled via {target}")),
        });
    }
}

/// All startup entries VYTRON can see on Linux.
pub fn entries() -> Vec<RawStartupEntry> {
    let mut out = Vec::new();
    if let Some(dir) = user_autostart_dir() {
        read_dir_desktop(&dir, StartupSource::UserAutostart, &mut out);
    }
    read_dir_desktop(
        Path::new("/etc/xdg/autostart"),
        StartupSource::SystemAutostart,
        &mut out,
    );

    if let Some(config) = config_home() {
        let user_units = config.join("systemd/user");
        // Older distros place enabled units in `default.target.wants`.
        read_systemd_wants(
            &user_units,
            &user_units.join("default.target.wants"),
            StartupSource::SystemdUser,
            &mut out,
        );
    }
    read_systemd_wants(
        Path::new("/etc/systemd/system"),
        Path::new("/etc/systemd/system/multi-user.target.wants"),
        StartupSource::SystemdSystem,
        &mut out,
    );
    out
}

/// Rewrite a `.desktop` file's content to enable or disable it.
///
/// Disabling sets `Hidden=true` (the XDG mechanism); enabling removes `Hidden`
/// and re-enables `X-GNOME-Autostart-enabled`. The rest of the file is preserved
/// byte for byte.
pub fn rewrite_desktop_content(original: &str, enable: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut found_hidden = false;
    let mut found_gnome = false;
    for line in original.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("Hidden=") {
            found_hidden = true;
            if !enable {
                lines.push("Hidden=true".to_string());
            }
            continue;
        }
        if trimmed.starts_with("X-GNOME-Autostart-enabled=") {
            found_gnome = true;
            lines.push(format!(
                "X-GNOME-Autostart-enabled={}",
                if enable { "true" } else { "false" }
            ));
            continue;
        }
        lines.push(line.to_string());
    }

    let mut insert_at: Option<usize> = None;
    for (index, line) in lines.iter().enumerate() {
        if line.trim() == "[Desktop Entry]" {
            insert_at = Some(index + 1);
            break;
        }
    }

    if !enable && !found_hidden {
        let mut extra = vec!["Hidden=true".to_string()];
        if !found_gnome {
            extra.push("X-GNOME-Autostart-enabled=false".to_string());
        }
        match insert_at {
            Some(index) => {
                for (offset, line) in extra.into_iter().enumerate() {
                    lines.insert(index + offset, line);
                }
            }
            None => lines.extend(extra),
        }
    } else if enable && !found_gnome {
        if let Some(index) = insert_at {
            lines.insert(index, "X-GNOME-Autostart-enabled=true".to_string());
        }
    }

    let mut out = lines.join("\n");
    if original.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn canonical_parent_is(path: &Path, dir: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    match (parent.canonicalize(), dir.canonicalize()) {
        (Ok(parent), Ok(dir)) => parent == dir,
        _ => false,
    }
}

/// A startup change that has been captured but not written yet.
///
/// [`capture_user_autostart`] performs every check and every read, so the only
/// work left for [`apply`] is the write itself. That is what lets a caller
/// commit the rollback payload to the change journal *before* the system is
/// touched: the target directory and the current file content are known up
/// front and cannot be discovered too late.
#[derive(Debug, Clone)]
pub struct PendingStartupChange {
    path: PathBuf,
    original: String,
    updated: String,
    backup_json: String,
}

impl PendingStartupChange {
    /// Path that [`apply`] writes to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// JSON rollback payload, suitable for the change journal.
    pub fn backup_json(&self) -> &str {
        &self.backup_json
    }

    /// Whether applying this change would modify the file at all.
    pub fn changes_file(&self) -> bool {
        self.updated != self.original
    }
}

/// Plan a `.desktop` rewrite without touching the filesystem.
pub fn plan_user_autostart(path: &Path, original: &str, enable: bool) -> PendingStartupChange {
    let backup = serde_json::json!({
        "kind": "desktop-autostart",
        "path": path.to_string_lossy(),
        "original": original,
    });
    PendingStartupChange {
        path: path.to_path_buf(),
        original: original.to_string(),
        updated: rewrite_desktop_content(original, enable),
        backup_json: backup.to_string(),
    }
}

/// Validate a user autostart entry and capture the change that would apply it.
///
/// Nothing is written here; pass the result to [`apply`] once its rollback
/// payload is safely in the journal.
pub fn capture_user_autostart(path: &Path, enable: bool) -> Result<PendingStartupChange> {
    let Some(dir) = user_autostart_dir() else {
        return Err(VytronError::Unsupported(
            "HOME is not set, so the autostart directory cannot be located.".to_string(),
        ));
    };
    if path.extension().is_none_or(|ext| ext != "desktop") {
        return Err(VytronError::InvalidInput(
            "Only .desktop autostart entries can be changed.".to_string(),
        ));
    }
    if !canonical_parent_is(path, &dir) {
        return Err(VytronError::Refused(format!(
            "Refusing to modify {} — it is outside your personal autostart folder.",
            path.display()
        )));
    }
    let original = std::fs::read_to_string(path)
        .map_err(|e| VytronError::io(format!("reading {}", path.display()), e))?;
    Ok(plan_user_autostart(path, &original, enable))
}

/// Write a captured change to disk.
///
/// The new content goes to a temporary file in the same directory and is then
/// renamed into place, so an interrupted or failing write can never leave a
/// half-rewritten autostart entry behind. A file that changed after it was
/// captured is left alone rather than silently overwritten.
pub fn apply(change: &PendingStartupChange) -> Result<()> {
    if !change.changes_file() {
        return Ok(());
    }
    let current = std::fs::read_to_string(&change.path)
        .map_err(|e| VytronError::io(format!("reading {}", change.path.display()), e))?;
    if current != change.original {
        return Err(VytronError::Refused(format!(
            "{} changed after the change was prepared, so nothing was written.",
            change.path.display()
        )));
    }
    write_atomically(&change.path, &change.updated)
}

fn write_atomically(path: &Path, contents: &str) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(dir) = path.parent() else {
        return Err(VytronError::InvalidInput(format!(
            "{} has no parent directory.",
            path.display()
        )));
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let temp = dir.join(format!(
        ".{name}.vytron-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    if let Err(error) = std::fs::write(&temp, contents) {
        let _ = std::fs::remove_file(&temp);
        return Err(VytronError::io(
            format!("writing {}", temp.display()),
            error,
        ));
    }
    // A rename replaces the inode, so carry the original mode bits over instead
    // of letting the umask decide.
    if let Ok(metadata) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&temp, metadata.permissions());
    }
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(VytronError::io(
            format!("replacing {}", path.display()),
            error,
        ));
    }
    Ok(())
}

/// Capture and immediately apply a change.
///
/// Returns a JSON backup that can be passed to [`restore`] to undo the change.
/// Callers that journal the change first use [`capture_user_autostart`] and
/// [`apply`] separately.
pub fn set_user_autostart_enabled(path: &Path, enable: bool) -> Result<String> {
    let change = capture_user_autostart(path, enable)?;
    apply(&change)?;
    Ok(change.backup_json().to_string())
}

/// Restore a backup produced by [`set_user_autostart_enabled`].
pub fn restore(backup_json: &str) -> Result<()> {
    let value: serde_json::Value = serde_json::from_str(backup_json)
        .map_err(|e| VytronError::Parse(format!("invalid startup backup: {e}")))?;
    if value.get("kind").and_then(|v| v.as_str()) != Some("desktop-autostart") {
        return Err(VytronError::InvalidInput(
            "This backup was not produced by VYTRON.".to_string(),
        ));
    }
    let path = value
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| VytronError::Parse("backup is missing a path".to_string()))?;
    let original = value
        .get("original")
        .and_then(|v| v.as_str())
        .ok_or_else(|| VytronError::Parse("backup is missing original content".to_string()))?;
    let path = PathBuf::from(path);
    let Some(dir) = user_autostart_dir() else {
        return Err(VytronError::Unsupported("HOME is not set.".to_string()));
    };
    if !canonical_parent_is(&path, &dir) {
        return Err(VytronError::Refused(
            "Refusing to restore a file outside your autostart folder.".to_string(),
        ));
    }
    std::fs::write(&path, original)
        .map_err(|e| VytronError::io(format!("restoring {}", path.display()), e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[Desktop Entry]\nType=Application\nName=Spotify\nExec=spotify --minimized\nIcon=spotify-client\nX-GNOME-Autostart-enabled=true\n";

    #[test]
    fn parses_desktop_entry_keys() {
        let entry = parse_desktop_entry(SAMPLE);
        assert_eq!(entry.name, "Spotify");
        assert_eq!(entry.exec, "spotify --minimized");
        assert!(entry.enabled());
        assert!(entry.is_candidate());
    }

    #[test]
    fn ignores_localised_names() {
        let text = "[Desktop Entry]\nName[de]=Musik\nName=Music\nExec=music\n";
        assert_eq!(parse_desktop_entry(text).name, "Music");
    }

    #[test]
    fn ignores_keys_outside_desktop_entry_group() {
        let text = "[Desktop Entry]\nName=App\nExec=app\n\n[Desktop Action New]\nName=New Window\n";
        assert_eq!(parse_desktop_entry(text).name, "App");
    }

    #[test]
    fn disabling_sets_hidden_and_is_reversible() {
        let disabled = rewrite_desktop_content(SAMPLE, false);
        assert!(disabled.contains("Hidden=true"));
        assert!(disabled.contains("X-GNOME-Autostart-enabled=false"));
        let entry = parse_desktop_entry(&disabled);
        assert!(!entry.enabled());
        // Re-enabling restores the original content exactly.
        let enabled = rewrite_desktop_content(&disabled, true);
        assert_eq!(enabled, SAMPLE);
    }

    #[test]
    fn enabling_adds_hidden_removal_for_entries_that_lack_the_key() {
        let text = "[Desktop Entry]\nName=App\nExec=app\n";
        let disabled = rewrite_desktop_content(text, false);
        assert!(disabled.contains("Hidden=true"));
        let enabled = rewrite_desktop_content(&disabled, true);
        assert!(!enabled.contains("Hidden="));
        assert_eq!(
            enabled,
            "[Desktop Entry]\nX-GNOME-Autostart-enabled=true\nName=App\nExec=app\n"
        );
    }

    #[test]
    fn disabling_twice_is_idempotent() {
        let once = rewrite_desktop_content(SAMPLE, false);
        let twice = rewrite_desktop_content(&once, false);
        assert_eq!(once, twice);
    }

    #[test]
    fn trailing_newline_is_preserved() {
        assert!(rewrite_desktop_content(SAMPLE, false).ends_with('\n'));
        let no_newline = SAMPLE.trim_end();
        assert!(!rewrite_desktop_content(no_newline, false).ends_with('\n'));
    }

    #[test]
    fn planning_carries_the_original_content_as_the_rollback_payload() {
        let change = plan_user_autostart(
            Path::new("/home/user/.config/autostart/a.desktop"),
            SAMPLE,
            false,
        );
        assert_eq!(
            change.path(),
            Path::new("/home/user/.config/autostart/a.desktop")
        );
        assert!(change.changes_file());
        let backup: serde_json::Value = serde_json::from_str(change.backup_json()).unwrap();
        assert_eq!(backup["kind"], "desktop-autostart");
        assert_eq!(backup["original"], SAMPLE);
    }

    #[test]
    fn applying_a_captured_change_writes_exactly_the_planned_content() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!(
            "vytron-startup-{}-apply.desktop",
            std::process::id()
        ));
        std::fs::write(&path, SAMPLE).unwrap();
        let change = plan_user_autostart(&path, SAMPLE, false);
        apply(&change).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written, rewrite_desktop_content(SAMPLE, false));
        assert!(written.contains("Hidden=true"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn applying_refuses_to_overwrite_a_file_that_changed_after_capture() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!(
            "vytron-startup-{}-race.desktop",
            std::process::id()
        ));
        std::fs::write(&path, SAMPLE).unwrap();
        let change = plan_user_autostart(&path, SAMPLE, false);
        // Someone else rewrites the entry between capture and apply.
        std::fs::write(&path, "[Desktop Entry]\nName=Edited\n").unwrap();
        let err = apply(&change).unwrap_err();
        assert!(matches!(err, VytronError::Refused(_)));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[Desktop Entry]\nName=Edited\n"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn refuses_files_outside_autostart_dir() {
        let err = set_user_autostart_enabled(Path::new("/etc/xdg/autostart/oauth.desktop"), false)
            .expect_err("system entries must be refused");
        assert!(matches!(
            err,
            VytronError::Refused(_) | VytronError::InvalidInput(_)
        ));
    }

    #[test]
    fn refuses_non_desktop_files() {
        let err = set_user_autostart_enabled(Path::new("/tmp/foo.sh"), false)
            .expect_err("non-desktop files must be refused");
        assert!(matches!(err, VytronError::InvalidInput(_)));
    }
}
