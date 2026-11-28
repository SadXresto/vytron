//! Game discovery for Windows.
//!
//! * **Steam** — `libraryfolders.vdf` + `appmanifest_*.acf`.
//! * **Epic Games** — the launcher's own `LauncherInstalled.dat` install list.
//! * **GOG** — the per-game keys GOG Galaxy writes under `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games`.
//!
//! Everything is read-only and unprivileged. Launchers that keep their library
//! only in an online account (or in a proprietary database VYTRON cannot parse
//! safely) are not guessed at.

use std::path::{Path, PathBuf};

use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

use vytron_common::model::{GameSource, RawGame};
use vytron_common::vdf;

use crate::hardware::steam_install_path;

fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for candidate in [
        root.join("steamapps/libraryfolders.vdf"),
        root.join("config/libraryfolders.vdf"),
    ] {
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        for path in vdf::values_for_key(&text, "path") {
            let path = PathBuf::from(path.replace("\\\\", "\\"));
            if path.is_dir() {
                libraries.push(path);
            }
        }
        if !libraries.is_empty() {
            break;
        }
    }
    if !libraries.iter().any(|l| l == root) {
        libraries.push(root.to_path_buf());
    }
    libraries.sort();
    libraries.dedup();
    libraries
}

fn steam_games(library: &Path, out: &mut Vec<RawGame>) {
    let steamapps = library.join("steamapps");
    let Ok(entries) = std::fs::read_dir(&steamapps) else {
        return;
    };
    let mut manifests: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .map(|n| {
                    let n = n.to_string_lossy();
                    n.starts_with("appmanifest_") && n.ends_with(".acf")
                })
                .unwrap_or(false)
        })
        .collect();
    manifests.sort();
    for manifest in manifests {
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let fields = vdf::pairs(&text);
        let Some(app_id) = fields.get("appid").cloned() else {
            continue;
        };
        let name = fields
            .get("name")
            .cloned()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Steam app {app_id}"));
        let install_dir = fields
            .get("installdir")
            .map(|dir| steamapps.join("common").join(dir))
            .filter(|p| p.is_dir());
        let size_bytes = fields
            .get("sizeondisk")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v > 0);
        out.push(RawGame {
            id: format!("steam:{app_id}"),
            name,
            source: GameSource::Steam,
            install_dir,
            executable: None,
            size_bytes,
        });
    }
}

/// Epic Games install list, as written by the launcher itself.
fn parse_epic(text: &str) -> Vec<RawGame> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(installs) = value.get("InstallationList").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in installs {
        let Some(location) = item.get("InstallLocation").and_then(|v| v.as_str()) else {
            continue;
        };
        let app = item
            .get("AppName")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if app.is_empty() || location.trim().is_empty() {
            continue;
        }
        let dir = PathBuf::from(location);
        // The folder name is the human title for most Epic apps; AppName is a
        // codename (e.g. "Fortnite" vs "Fortnite" — but "bd89f5…" for others).
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| app.to_string());
        out.push(RawGame {
            id: format!("epic:{app}"),
            name,
            source: GameSource::Epic,
            install_dir: dir.is_dir().then_some(dir),
            executable: None,
            size_bytes: None,
        });
    }
    out
}

fn epic_games() -> Vec<RawGame> {
    let Some(program_data) = std::env::var_os("PROGRAMDATA") else {
        return Vec::new();
    };
    let path = PathBuf::from(program_data)
        .join("Epic")
        .join("UnrealEngineLauncher")
        .join("LauncherInstalled.dat");
    std::fs::read_to_string(path)
        .map(|text| parse_epic(&text))
        .unwrap_or_default()
}

/// GOG Galaxy's registry catalogue: one subkey per installed game.
fn gog_games() -> Vec<RawGame> {
    let mut out = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for path in [
        r"SOFTWARE\WOW6432Node\GOG.com\Games",
        r"SOFTWARE\GOG.com\Games",
    ] {
        let Ok(key) = hklm.open_subkey_with_flags(path, KEY_READ) else {
            continue;
        };
        for id in key.enum_keys().flatten() {
            let Ok(game) = key.open_subkey_with_flags(&id, KEY_READ) else {
                continue;
            };
            let name = game
                .get_value::<String, _>("gameName")
                .ok()
                .filter(|n| !n.trim().is_empty());
            let Some(name) = name else { continue };
            let dir = game.get_value::<String, _>("path").ok().map(PathBuf::from);
            let executable = game
                .get_value::<String, _>("exe")
                .ok()
                .filter(|exe| !exe.trim().is_empty())
                .and_then(|exe| dir.as_ref().map(|dir| dir.join(exe)));
            out.push(RawGame {
                id: format!("gog:{id}"),
                name,
                source: GameSource::Gog,
                install_dir: dir.filter(|p| p.is_dir()),
                executable,
                size_bytes: None,
            });
        }
    }
    out
}

/// Detected games from every supported store.
pub fn detect() -> Vec<RawGame> {
    let mut games = Vec::new();
    if let Some(root) = steam_install_path() {
        for library in steam_libraries(&root) {
            steam_games(&library, &mut games);
        }
    }
    games.extend(epic_games());
    games.extend(gog_games());
    // Store ids are unique per install; duplicates happen when a library is
    // reachable through two paths (e.g. a symlinked Steam library folder).
    let mut seen = std::collections::BTreeSet::new();
    games.retain(|game| seen.insert(game.id.clone()));
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_epic_install_list() {
        let text = r#"{
            "InstallationList": [
                {"InstallLocation": "D:/Games/Fortnite", "AppName": "Fortnite", "AppVersion": "1.0"},
                {"InstallLocation": "", "AppName": "Broken"},
                {"AppName": "NoLocation"}
            ]
        }"#;
        let games = parse_epic(text);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].name, "Fortnite");
        assert_eq!(games[0].id, "epic:Fortnite");
        assert_eq!(games[0].source, GameSource::Epic);
    }

    #[test]
    fn malformed_epic_files_are_ignored() {
        assert!(parse_epic("{not json").is_empty());
        assert!(parse_epic("{}").is_empty());
        assert!(parse_epic(r#"{"InstallationList": 3}"#).is_empty());
    }
}
