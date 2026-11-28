//! Game discovery for Linux.
//!
//! * **Steam** — native, Flatpak or Snap libraries.
//! * **Epic Games** — the local install list written by Legendary, the CLI that
//!   Heroic and other launchers use (`~/.config/legendary/installed.json`).
//! * **GOG** — offline installers unpacked into `~/GOG Games`, identified by
//!   their `goggame-*.info` manifest.
//! * **Desktop entries** — XDG applications whose `Categories` include `Game`.
//!
//! Everything here is read-only. VYTRON never modifies game installations, and
//! games that exist only in an online account are not guessed at.

use std::path::{Path, PathBuf};

use vytron_common::model::{GameSource, RawGame};

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Common Steam installation roots for Linux, in probe order.
pub fn steam_roots() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let mut roots = vec![
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join(".steam/root"),
        home.join("snap/steam/common/.local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    roots.retain(|p| p.is_dir());
    roots.dedup();
    roots
}

/// Steam library folders from `libraryfolders.vdf` (falling back to the root).
pub fn steam_libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for candidate in [
        root.join("steamapps/libraryfolders.vdf"),
        root.join("config/libraryfolders.vdf"),
    ] {
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        for path in vytron_common::vdf::values_for_key(&text, "path") {
            let path = PathBuf::from(path);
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

/// Parse the key/value pairs of an `appmanifest_*.acf` file.
fn parse_acf(text: &str) -> std::collections::BTreeMap<String, String> {
    vytron_common::vdf::pairs(text)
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
        let fields = parse_acf(&text);
        let Some(app_id) = fields.get("appid").cloned() else {
            continue;
        };
        let name = fields
            .get("name")
            .cloned()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Steam app {app_id}"));
        let installdir = fields.get("installdir").cloned();
        let install_dir = installdir
            .as_ref()
            .map(|dir| steamapps.join("common").join(dir))
            .filter(|p| p.is_dir());
        let size = fields
            .get("sizeondisk")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v > 0);
        out.push(RawGame {
            id: format!("steam:{app_id}"),
            name,
            source: GameSource::Steam,
            install_dir,
            executable: None,
            size_bytes: size,
        });
    }
}

/// Game entries from XDG `.desktop` files (`Categories` contains `Game`).
pub fn desktop_games() -> Vec<RawGame> {
    let mut roots = vec![PathBuf::from("/usr/share/applications")];
    if let Some(home) = home_dir() {
        roots.push(home.join(".local/share/applications"));
        roots.push(home.join(".local/share/flatpak/exports/share/applications"));
    }
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        files.sort();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let entry = super::startup::parse_desktop_entry(&text);
            let is_game = entry
                .categories
                .as_deref()
                .is_some_and(|c| c.split(';').any(|part| part == "Game"));
            if !is_game || !entry.is_candidate() {
                continue;
            }
            let id = format!(
                "desktop:{}",
                file.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            );
            if !seen.insert(id.clone()) {
                continue;
            }
            out.push(RawGame {
                id,
                name: entry.name,
                source: GameSource::DesktopEntry,
                install_dir: file.parent().map(|p| p.to_path_buf()),
                executable: Some(file),
                size_bytes: None,
            });
        }
    }
    out
}

/// Legendary's `installed.json`: `{ "<app_name>": { "title", "install_path" } }`.
fn parse_legendary(text: &str) -> Vec<RawGame> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (app, entry) in map {
        let title = entry
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(app);
        let dir = entry
            .get("install_path")
            .and_then(|v| v.as_str())
            .map(PathBuf::from);
        out.push(RawGame {
            id: format!("epic:{app}"),
            name: title.to_string(),
            source: GameSource::Epic,
            install_dir: dir.clone().filter(|p| p.is_dir()),
            executable: None,
            size_bytes: None,
        });
    }
    out
}

fn legendary_games() -> Vec<RawGame> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let path = home.join(".config/legendary/installed.json");
    std::fs::read_to_string(path)
        .map(|text| parse_legendary(&text))
        .unwrap_or_default()
}

/// `goggame-<id>.info` is JSON with a `name` field.
fn parse_gog_info(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value
        .get("name")
        .and_then(|v| v.as_str())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

fn gog_folder_games() -> Vec<RawGame> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let root = home.join("GOG Games");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut manifest: Option<PathBuf> = None;
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().to_string();
            if name.starts_with("goggame-") && name.ends_with(".info") {
                manifest = Some(file.path());
                break;
            }
        }
        let Some(manifest) = manifest else {
            continue;
        };
        let title = std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|text| parse_gog_info(&text));
        let id = manifest
            .file_stem()
            .map(|s| s.to_string_lossy().replace("goggame-", ""))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                dir.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        if id.is_empty() {
            continue;
        }
        let name = title.unwrap_or_else(|| {
            dir.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("GOG game {id}"))
        });
        out.push(RawGame {
            id: format!("gog:{id}"),
            name,
            source: GameSource::Gog,
            install_dir: Some(dir),
            executable: None,
            size_bytes: None,
        });
    }
    out
}

/// All detected games, store installs first, then desktop entries.
pub fn detect() -> Vec<RawGame> {
    let mut games = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for root in steam_roots() {
        for library in steam_libraries(&root) {
            steam_games(&library, &mut games);
        }
    }
    games.extend(legendary_games());
    games.extend(gog_folder_games());
    games.retain(|g| seen.insert(g.id.clone()));
    for game in desktop_games() {
        if seen.insert(game.id.clone()) {
            games.push(game);
        }
    }
    games.sort_by_key(|a| a.name.to_lowercase());
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_app_manifest() {
        let text = r#"
"AppState"
{
    "appid"     "440"
    "name"      "Team Fortress 2"
    "installdir"        "Team Fortress 2"
    "SizeOnDisk"        "26344837124"
}
"#;
        let fields = parse_acf(text);
        assert_eq!(fields.get("appid").map(String::as_str), Some("440"));
        assert_eq!(
            fields.get("name").map(String::as_str),
            Some("Team Fortress 2")
        );
        assert_eq!(
            fields.get("sizeondisk").map(String::as_str),
            Some("26344837124")
        );
    }

    #[test]
    fn parses_legendary_installed_list() {
        let text = r#"{
            "Fortnite": {"title": "Fortnite", "install_path": "/home/player/Games/Fortnite"},
            "Broken": {"install_path": "/tmp/missing"}
        }"#;
        let mut games = parse_legendary(text);
        games.sort_by_key(|g| g.name.to_lowercase());
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].name, "Broken");
        // A missing title falls back to the application name, never to a guess.
        assert!(
            games[0].install_dir.is_none(),
            "a missing directory is not reported"
        );
        assert_eq!(games[1].name, "Fortnite");
        assert_eq!(games[1].source, GameSource::Epic);
    }

    #[test]
    fn gog_manifests_are_read_but_not_invented() {
        assert_eq!(
            parse_gog_info(r#"{"name": "Disco Elysium"}"#).as_deref(),
            Some("Disco Elysium")
        );
        assert_eq!(parse_gog_info(r#"{"name": "  "}"#), None);
        assert_eq!(parse_gog_info("not json"), None);
        assert_eq!(parse_gog_info(r#"{"gameId": 1}"#), None);
    }

    #[test]
    fn detection_never_panics_on_this_machine() {
        let games = detect();
        // The machine may have no games; the harness must still be safe.
        for game in &games {
            assert!(!game.name.is_empty());
            assert!(!game.id.is_empty());
        }
    }
}
