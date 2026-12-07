//! Safe optimization.
//!
//! Design rules, enforced in code rather than in the UI:
//!
//! 1. **Nothing is disabled silently.** Callers get an explanation string for
//!    every entry and must confirm before a change is applied.
//! 2. **Security software, drivers, input methods and OS services cannot be
//!    disabled** — [`StartupEntry::protection`] blocks it and the platform layer
//!    independently refuses non-manageable sources.
//! 3. **Every change is journaled with a rollback payload** before it is written.
//! 4. **VYTRON never terminates processes.** Background hints are advisory.
//!
//! Impact estimates are explicitly labelled as heuristics: they are derived from
//! the entry category, not from measurement.

#![forbid(unsafe_code)]

use vytron_common::model::*;
use vytron_common::{Result, VytronError};
use vytron_database::{Database, NewChange};

/// Heuristic startup impact. Always shown to the user as an estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Impact {
    High,
    Medium,
    Low,
    Unknown,
}

impl Impact {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Medium => "Medium",
            Self::Low => "Low",
            Self::Unknown => "Unknown",
        }
    }

    /// Sort rank: 0 = highest impact. `Unknown` is ranked last so entries
    /// VYTRON cannot assess never outrank ones it can.
    pub fn rank(self) -> u8 {
        match self {
            Self::High => 0,
            Self::Medium => 1,
            Self::Low => 2,
            Self::Unknown => 3,
        }
    }

    pub fn explanation(self) -> &'static str {
        match self {
            Self::High => {
                "Typically keeps a background process, network connection or disk index running."
            }
            Self::Medium => "Usually idle, but loads libraries and uses memory at login.",
            Self::Low => "Normally a small helper or launcher tray icon.",
            Self::Unknown => "VYTRON has no reliable information about this entry.",
        }
    }
}

/// Classification used for the explanation text and impact estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryCategory {
    Security,
    Driver,
    InputMethod,
    CloudSync,
    Messaging,
    UpdateHelper,
    GameLauncher,
    SystemService,
    Unknown,
}

impl EntryCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Security => "Security",
            Self::Driver => "Driver / hardware",
            Self::InputMethod => "Input method",
            Self::CloudSync => "Cloud sync",
            Self::Messaging => "Messaging",
            Self::UpdateHelper => "Update helper",
            Self::GameLauncher => "Game launcher",
            Self::SystemService => "System service",
            Self::Unknown => "Other",
        }
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// Classify an entry from its name and command line.
pub fn classify(name: &str, command: &str) -> EntryCategory {
    let text = format!("{} {}", name.to_lowercase(), command.to_lowercase());
    if contains_any(
        &text,
        &[
            "antivirus",
            "defender",
            "kaspersky",
            "bitdefender",
            "avast",
            "avg",
            "norton",
            "eset",
            "clamav",
            "firewall",
            "security",
        ],
    ) {
        return EntryCategory::Security;
    }
    if contains_any(
        &text,
        &[
            "driver",
            "nvidia",
            "radeon",
            "amd",
            "realtek",
            "audio",
            "touchpad",
            "synaptics",
            "trackpad",
            "bluetooth",
            "print",
            "printer",
        ],
    ) {
        return EntryCategory::Driver;
    }
    if contains_any(
        &text,
        &["ibus", "fcitx", "input-method", "imwheel", "keyboard"],
    ) {
        return EntryCategory::InputMethod;
    }
    if contains_any(
        &text,
        &[
            "dropbox",
            "onedrive",
            "nextcloud",
            "googledrive",
            "google-drive",
            "syncthing",
            "insync",
            "megasync",
            "icloud",
        ],
    ) {
        return EntryCategory::CloudSync;
    }
    if contains_any(
        &text,
        &[
            "discord", "slack", "telegram", "whatsapp", "skype", "teams", "zoom", "signal",
            "element",
        ],
    ) {
        return EntryCategory::Messaging;
    }
    if contains_any(&text, &["update", "upgrade", "updater", "autoupdate"]) {
        return EntryCategory::UpdateHelper;
    }
    if contains_any(
        &text,
        &[
            "steam",
            "epic",
            "gog",
            "battle.net",
            "origin",
            "ea app",
            "ubisoft",
            "lutris",
        ],
    ) {
        return EntryCategory::GameLauncher;
    }
    if contains_any(
        &text,
        &["systemd", "daemon", "service", "polkit", "network"],
    ) {
        return EntryCategory::SystemService;
    }
    EntryCategory::Unknown
}

fn impact_for(category: EntryCategory) -> Impact {
    match category {
        EntryCategory::Security => Impact::High,
        EntryCategory::Driver => Impact::Low,
        EntryCategory::InputMethod => Impact::Low,
        EntryCategory::CloudSync => Impact::High,
        EntryCategory::Messaging => Impact::Medium,
        EntryCategory::UpdateHelper => Impact::Low,
        EntryCategory::GameLauncher => Impact::Low,
        EntryCategory::SystemService => Impact::High,
        EntryCategory::Unknown => Impact::Unknown,
    }
}

fn explanation_for(category: EntryCategory, source: StartupSource) -> String {
    let base = match category {
        EntryCategory::Security => {
            "Security software. Disabling protection is never offered, even when it uses resources."
        }
        EntryCategory::Driver => {
            "Hardware support component. Disabling it can leave a device (audio, touchpad, \
             Bluetooth, printing) not working after login."
        }
        EntryCategory::InputMethod => {
            "Input method engine. Without it, typing in some languages stops working."
        }
        EntryCategory::CloudSync => {
            "File synchronisation client. It starts and keeps a network connection plus a local \
             index, which is noticeable on old hardware. Your files stay on disk; only syncing \
             pauses while it is disabled."
        }
        EntryCategory::Messaging => {
            "Chat client. It keeps a background connection and several helper processes; start it \
             manually when you need it."
        }
        EntryCategory::UpdateHelper => {
            "Update checker. Safe to disable if you update software manually, but you will need to \
             remember to do so."
        }
        EntryCategory::GameLauncher => "Game launcher. It is only needed when you actually play.",
        EntryCategory::SystemService => {
            "System service. VYTRON does not modify these; check your distribution's \
             documentation if you need to change it."
        }
        EntryCategory::Unknown => {
            "VYTRON could not identify this application. Read the command line before changing \
             anything."
        }
    };
    format!("{base} (source: {})", source.label())
}

fn protection_for(category: EntryCategory, source: StartupSource) -> Option<String> {
    if !source.is_manageable() {
        return Some(match source {
            StartupSource::SystemAutostart => {
                "System-wide autostart entry — changing it requires administrator rights, so \
                 VYTRON only reports it."
                    .to_string()
            }
            StartupSource::WindowsMachineRun => {
                "Machine-wide registry entry — changing it requires administrator rights, so \
                 VYTRON only reports it."
                    .to_string()
            }
            StartupSource::WindowsStartupFolder => {
                "Startup folder shortcut. VYTRON reports these read-only in this release."
                    .to_string()
            }
            _ => {
                "Managed by the operating system session; VYTRON reports it read-only.".to_string()
            }
        });
    }
    match category {
        EntryCategory::Security => Some(
            "Security software is protected: VYTRON will not disable antivirus, firewall or \
             endpoint protection."
                .to_string(),
        ),
        EntryCategory::Driver => Some(
            "Drivers and hardware support components are protected because disabling them can \
             break devices."
                .to_string(),
        ),
        EntryCategory::InputMethod => Some(
            "Input methods are protected because disabling them can make typing impossible."
                .to_string(),
        ),
        EntryCategory::SystemService => Some(
            "System services are protected; use your operating system's service manager instead."
                .to_string(),
        ),
        _ => None,
    }
}

/// A startup entry enriched with VYTRON's analysis.
#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub raw: RawStartupEntry,
    pub category: EntryCategory,
    pub impact: Impact,
    pub explanation: String,
    /// Non-empty when VYTRON refuses to change this entry.
    pub protection: Option<String>,
}

impl StartupEntry {
    pub fn name(&self) -> &str {
        &self.raw.name
    }

    pub fn manageable(&self) -> bool {
        self.protection.is_none()
    }
}

/// Enrich raw platform entries with classification and safety rules.
pub fn analyze(raw: Vec<RawStartupEntry>) -> Vec<StartupEntry> {
    let mut out: Vec<StartupEntry> = raw
        .into_iter()
        .map(|entry| {
            let category = classify(&entry.name, &entry.command);
            let protection = protection_for(category, entry.source);
            StartupEntry {
                explanation: explanation_for(category, entry.source),
                impact: impact_for(category),
                category,
                protection,
                raw: entry,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.raw
            .enabled
            .cmp(&a.raw.enabled)
            .then(a.impact.rank().cmp(&b.impact.rank()))
            .then(a.raw.name.to_lowercase().cmp(&b.raw.name.to_lowercase()))
    });
    out
}

/// Result of an applied change.
#[derive(Debug, Clone)]
pub struct ChangeOutcome {
    pub change_id: i64,
    pub description: String,
}

/// Enable or disable a startup entry, journaling the change first.
pub fn set_enabled(db: &Database, entry: &StartupEntry, enable: bool) -> Result<ChangeOutcome> {
    if let Some(reason) = &entry.protection {
        return Err(VytronError::Refused(reason.clone()));
    }
    if !entry.raw.source.is_manageable() {
        return Err(VytronError::Refused(
            "This startup source is read-only in VYTRON.".to_string(),
        ));
    }
    if entry.raw.enabled == enable {
        return Err(VytronError::InvalidInput(format!(
            "“{}” is already {}.",
            entry.raw.name,
            if enable { "enabled" } else { "disabled" }
        )));
    }

    // Two-phase change: capture everything the platform needs (including the
    // rollback payload) first, commit the journal row, and only then touch the
    // system. A crash after the journal commit leaves an entry whose rollback is
    // a no-op; a crash before it leaves nothing behind. Either way no
    // modification can exist that the journal does not know about.
    let change = vytron_hardware::capture_startup_enabled(&entry.raw, enable)?;
    let action = if enable { "enable" } else { "disable" };
    let detail = format!(
        "{} at login ({}, {} impact estimate)",
        if enable { "Enabled" } else { "Disabled" },
        entry.category.label(),
        entry.impact.label()
    );
    let change_id = db.insert_change(&NewChange {
        category: "startup".to_string(),
        action: action.to_string(),
        target: entry.raw.name.clone(),
        detail: detail.clone(),
        backup_json: Some(change.backup_json().to_string()),
    })?;
    if let Err(error) = vytron_hardware::apply_startup(&change) {
        // The journal row exists but the change did not land. Undo any partial
        // write and mark the entry rolled back so the journal stays truthful.
        let _ = vytron_hardware::restore_startup(change.backup_json());
        let _ = db.mark_rolled_back(change_id);
        return Err(error);
    }
    Ok(ChangeOutcome {
        change_id,
        description: detail,
    })
}

/// Undo a journaled startup change.
pub fn rollback(db: &Database, change_id: i64) -> Result<()> {
    let change = db
        .change_by_id(change_id)?
        .ok_or_else(|| VytronError::InvalidInput(format!("Change #{change_id} does not exist.")))?;
    if change.rolled_back {
        return Err(VytronError::InvalidInput(
            "This change has already been rolled back.".to_string(),
        ));
    }
    let Some(backup) = change.backup_json.as_deref() else {
        return Err(VytronError::Refused(
            "This journal entry has no rollback data.".to_string(),
        ));
    };
    vytron_hardware::restore_startup(backup)?;
    db.mark_rolled_back(change_id)?;
    db.insert_change(&NewChange {
        category: change.category,
        action: "rollback".to_string(),
        target: change.target,
        detail: format!("Restored the state recorded by change #{change_id}"),
        backup_json: None,
    })?;
    Ok(())
}

/// An advisory observation about a running background process.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundHint {
    pub pid: u32,
    pub name: String,
    pub reason: String,
    pub recommendation: String,
}

/// Background processes worth mentioning. VYTRON never terminates anything.
pub fn background_hints(processes: &[ProcessInfo]) -> Vec<BackgroundHint> {
    let mut hints = Vec::new();
    for process in processes {
        if process.is_critical || process.is_kernel {
            continue;
        }
        let category = classify(&process.name, process.exe.as_deref().unwrap_or(""));
        let cpu = process.cpu_percent.unwrap_or(0.0);
        let memory_mb = process.memory_bytes.unwrap_or(0) / (1024 * 1024);
        let (reason, recommendation) = match category {
            EntryCategory::CloudSync => (
                format!("Sync client running ({memory_mb} MiB resident, {cpu:.1}% CPU)."),
                "Pause syncing while working on battery or playing a game.".to_string(),
            ),
            EntryCategory::Messaging => (
                format!("Chat client resident ({memory_mb} MiB, {cpu:.1}% CPU)."),
                "Close it when you do not need notifications.".to_string(),
            ),
            EntryCategory::UpdateHelper => (
                format!("Background update helper ({memory_mb} MiB, {cpu:.1}% CPU)."),
                "Check for updates manually instead of at login.".to_string(),
            ),
            EntryCategory::GameLauncher => (
                format!("Game launcher running in the background ({memory_mb} MiB)."),
                "Quit it from its own menu when you finish playing.".to_string(),
            ),
            _ => continue,
        };
        if memory_mb < 40 && cpu < 1.0 {
            continue; // Not worth mentioning.
        }
        hints.push(BackgroundHint {
            pid: process.pid,
            name: process.name.clone(),
            reason,
            recommendation,
        });
    }
    hints.sort_by(|a, b| a.name.cmp(&b.name));
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &str, command: &str, source: StartupSource) -> RawStartupEntry {
        RawStartupEntry {
            id: format!("test:{name}"),
            name: name.into(),
            command: command.into(),
            source,
            enabled: true,
            path: Some(std::path::PathBuf::from(format!("/tmp/{name}.desktop"))),
            detail: None,
        }
    }

    #[test]
    fn classifies_common_entries() {
        assert_eq!(classify("Dropbox", "dropbox"), EntryCategory::CloudSync);
        assert_eq!(
            classify("Discord", "discord --start-minimized"),
            EntryCategory::Messaging
        );
        assert_eq!(
            classify("Steam", "/usr/bin/steam"),
            EntryCategory::GameLauncher
        );
        assert_eq!(
            classify("Windows Defender", "msmpeng"),
            EntryCategory::Security
        );
        assert_eq!(
            classify("Something Else", "/opt/thing"),
            EntryCategory::Unknown
        );
    }

    #[test]
    fn security_and_driver_entries_are_protected() {
        let entries = analyze(vec![
            raw("Bitdefender", "bdagent", StartupSource::UserAutostart),
            raw("Realtek Audio", "rtkaud", StartupSource::UserAutostart),
            raw("Dropbox", "dropbox", StartupSource::UserAutostart),
        ]);
        let dropbox = entries.iter().find(|e| e.name() == "Dropbox").unwrap();
        assert!(dropbox.manageable());
        for name in ["Bitdefender", "Realtek Audio"] {
            let entry = entries.iter().find(|e| e.name() == name).unwrap();
            assert!(!entry.manageable(), "{name} must be protected");
            assert!(entry.protection.is_some());
        }
    }

    #[test]
    fn system_entries_are_read_only() {
        let entries = analyze(vec![raw("foo", "foo", StartupSource::SystemAutostart)]);
        assert!(!entries[0].manageable());
    }

    #[test]
    fn disabling_a_protected_entry_is_refused_before_touching_anything() {
        let db = Database::open_in_memory().unwrap();
        let entries = analyze(vec![raw(
            "Bitdefender",
            "bdagent",
            StartupSource::UserAutostart,
        )]);
        let err = set_enabled(&db, &entries[0], false).unwrap_err();
        assert!(matches!(err, VytronError::Refused(_)));
        // The journal must stay empty: no partial change was recorded.
        assert!(db.list_changes(10).unwrap().is_empty());
    }

    #[test]
    fn no_op_changes_are_rejected_as_invalid_input() {
        let db = Database::open_in_memory().unwrap();
        let entries = analyze(vec![raw(
            "Dropbox",
            "dropbox",
            StartupSource::UserAutostart,
        )]);
        let err = set_enabled(&db, &entries[0], true).unwrap_err();
        assert!(matches!(err, VytronError::InvalidInput(_)));
    }

    #[test]
    fn background_hints_skip_critical_processes() {
        let processes = vec![
            ProcessInfo {
                pid: 1,
                name: "systemd".into(),
                cpu_percent: Some(50.0),
                memory_bytes: Some(900 * 1024 * 1024),
                user: Some("root".into()),
                exe: None,
                is_kernel: false,
                is_critical: true,
            },
            ProcessInfo {
                pid: 4242,
                name: "dropbox".into(),
                cpu_percent: Some(0.4),
                memory_bytes: Some(200 * 1024 * 1024),
                user: Some("user".into()),
                exe: Some("/usr/bin/dropbox".into()),
                is_kernel: false,
                is_critical: false,
            },
        ];
        let hints = background_hints(&processes);
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].name, "dropbox");
    }

    #[test]
    fn insignificant_processes_are_not_reported() {
        let processes = vec![ProcessInfo {
            pid: 10,
            name: "telegram".into(),
            cpu_percent: Some(0.0),
            memory_bytes: Some(5 * 1024 * 1024),
            user: None,
            exe: None,
            is_kernel: false,
            is_critical: false,
        }];
        assert!(background_hints(&processes).is_empty());
    }

    #[test]
    fn entries_are_sorted_by_impact() {
        let entries = analyze(vec![
            raw("thing", "thing", StartupSource::UserAutostart),
            raw("Dropbox", "dropbox", StartupSource::UserAutostart),
            raw("Discord", "discord", StartupSource::UserAutostart),
        ]);
        // Enabled entries first, then High (Dropbox) before Medium (Discord).
        assert_eq!(entries[0].name(), "Dropbox");
        assert!(entries[1].impact.rank() <= Impact::Medium.rank());
    }
}
