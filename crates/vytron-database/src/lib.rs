//! Local persistence for VYTRON.
//!
//! One SQLite database holds four things, all local to the user's machine:
//!
//! | table | contents |
//! |-------|----------|
//! | `settings` | UI preferences and application settings (key/value JSON) |
//! | `change_journal` | every change VYTRON made, with rollback payloads |
//! | `benchmarks` | benchmark runs, grouped by machine fingerprint |
//! | `game_profiles` | user-saved game profiles |
//!
//! No personal files, document paths or network identifiers are stored.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use vytron_common::{Result, VytronError};

const SCHEMA_VERSION: i64 = 1;

fn db_err(error: rusqlite::Error) -> VytronError {
    VytronError::Database(error.to_string())
}

/// A recorded change VYTRON made to the system.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeRecord {
    pub id: i64,
    pub created_at: i64,
    /// `startup`, `optimization`, `profile`, …
    pub category: String,
    /// `disable`, `enable`, `rollback`, …
    pub action: String,
    /// Human readable target, e.g. the entry name.
    pub target: String,
    pub detail: String,
    /// JSON that lets VYTRON undo the change, when possible.
    pub backup_json: Option<String>,
    pub rolled_back: bool,
    pub rolled_back_at: Option<i64>,
}

/// A change that is about to be written to the journal.
#[derive(Debug, Clone, PartialEq)]
pub struct NewChange {
    pub category: String,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub backup_json: Option<String>,
}

/// Stored benchmark run (payload is the serialised [`crate`]-agnostic JSON).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredBenchmark {
    pub id: i64,
    pub created_at: i64,
    pub fingerprint: String,
    pub payload: String,
}

/// Stored game profile.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredProfile {
    pub id: i64,
    pub created_at: i64,
    pub game_id: String,
    pub game_name: String,
    pub payload: String,
}

/// Handle to the local database.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open (and migrate) the database at `path`, creating parent folders.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| VytronError::io("creating data directory", e))?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        // WAL keeps reads cheap while the UI samples; it also survives crashes.
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    /// In-memory database, used by tests.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(db_err)?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS settings (
                    key        TEXT PRIMARY KEY,
                    value      TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS change_journal (
                    id             INTEGER PRIMARY KEY AUTOINCREMENT,
                    created_at     INTEGER NOT NULL,
                    category       TEXT NOT NULL,
                    action         TEXT NOT NULL,
                    target         TEXT NOT NULL,
                    detail         TEXT NOT NULL,
                    backup_json    TEXT,
                    rolled_back    INTEGER NOT NULL DEFAULT 0,
                    rolled_back_at INTEGER
                 );
                 CREATE INDEX IF NOT EXISTS idx_change_created
                    ON change_journal(created_at DESC);
                 CREATE TABLE IF NOT EXISTS benchmarks (
                    id          INTEGER PRIMARY KEY AUTOINCREMENT,
                    created_at  INTEGER NOT NULL,
                    fingerprint TEXT NOT NULL,
                    payload     TEXT NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS idx_bench_fingerprint
                    ON benchmarks(fingerprint, created_at DESC);
                 CREATE TABLE IF NOT EXISTS game_profiles (
                    id         INTEGER PRIMARY KEY AUTOINCREMENT,
                    created_at INTEGER NOT NULL,
                    game_id    TEXT NOT NULL,
                    game_name  TEXT NOT NULL,
                    payload    TEXT NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS idx_profile_game
                    ON game_profiles(game_id, created_at DESC);",
            )
            .map_err(db_err)?;
        let current: Option<i64> = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db_err)?;
        if current.unwrap_or(0) < SCHEMA_VERSION {
            self.conn
                .pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Schema version stored in the file.
    pub fn schema_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db_err)
    }

    // ---- settings ---------------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_err)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO settings(key, value, updated_at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, value, vytron_common::time::unix_now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    // ---- change journal ---------------------------------------------------

    pub fn insert_change(&self, change: &NewChange) -> Result<i64> {
        self.conn
            .execute(
                "INSERT INTO change_journal(created_at, category, action, target, detail, backup_json)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    vytron_common::time::unix_now(),
                    change.category,
                    change.action,
                    change.target,
                    change.detail,
                    change.backup_json
                ],
            )
            .map_err(db_err)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_changes(&self, limit: usize) -> Result<Vec<ChangeRecord>> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, created_at, category, action, target, detail, backup_json,
                        rolled_back, rolled_back_at
                 FROM change_journal ORDER BY created_at DESC, id DESC LIMIT ?1",
            )
            .map_err(db_err)?;
        let rows = statement
            .query_map([limit as i64], |row| {
                Ok(ChangeRecord {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    category: row.get(2)?,
                    action: row.get(3)?,
                    target: row.get(4)?,
                    detail: row.get(5)?,
                    backup_json: row.get(6)?,
                    rolled_back: row.get::<_, i64>(7)? != 0,
                    rolled_back_at: row.get(8)?,
                })
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn change_by_id(&self, id: i64) -> Result<Option<ChangeRecord>> {
        self.conn
            .query_row(
                "SELECT id, created_at, category, action, target, detail, backup_json,
                        rolled_back, rolled_back_at
                 FROM change_journal WHERE id = ?1",
                [id],
                |row| {
                    Ok(ChangeRecord {
                        id: row.get(0)?,
                        created_at: row.get(1)?,
                        category: row.get(2)?,
                        action: row.get(3)?,
                        target: row.get(4)?,
                        detail: row.get(5)?,
                        backup_json: row.get(6)?,
                        rolled_back: row.get::<_, i64>(7)? != 0,
                        rolled_back_at: row.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub fn mark_rolled_back(&self, id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE change_journal SET rolled_back = 1, rolled_back_at = ?2 WHERE id = ?1",
                params![id, vytron_common::time::unix_now()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Number of changes that can still be undone.
    pub fn rollback_candidates(&self) -> Result<usize> {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM change_journal
                 WHERE rolled_back = 0 AND backup_json IS NOT NULL",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| n as usize)
            .map_err(db_err)
    }

    // ---- benchmarks -------------------------------------------------------

    pub fn insert_benchmark(&self, fingerprint: &str, payload: &str) -> Result<i64> {
        self.conn
            .execute(
                "INSERT INTO benchmarks(created_at, fingerprint, payload) VALUES(?1, ?2, ?3)",
                params![vytron_common::time::unix_now(), fingerprint, payload],
            )
            .map_err(db_err)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_benchmarks(&self, limit: usize) -> Result<Vec<StoredBenchmark>> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, created_at, fingerprint, payload FROM benchmarks
                 ORDER BY created_at DESC, id DESC LIMIT ?1",
            )
            .map_err(db_err)?;
        let rows = statement
            .query_map([limit as i64], |row| {
                Ok(StoredBenchmark {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    fingerprint: row.get(2)?,
                    payload: row.get(3)?,
                })
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    /// Most recent benchmark for a given machine fingerprint.
    pub fn latest_benchmark(&self, fingerprint: &str) -> Result<Option<StoredBenchmark>> {
        self.conn
            .query_row(
                "SELECT id, created_at, fingerprint, payload FROM benchmarks
                 WHERE fingerprint = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
                [fingerprint],
                |row| {
                    Ok(StoredBenchmark {
                        id: row.get(0)?,
                        created_at: row.get(1)?,
                        fingerprint: row.get(2)?,
                        payload: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    // ---- game profiles ----------------------------------------------------

    pub fn save_profile(&self, game_id: &str, game_name: &str, payload: &str) -> Result<i64> {
        self.conn
            .execute(
                "INSERT INTO game_profiles(created_at, game_id, game_name, payload)
                 VALUES(?1, ?2, ?3, ?4)",
                params![vytron_common::time::unix_now(), game_id, game_name, payload],
            )
            .map_err(db_err)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_profiles(&self, limit: usize) -> Result<Vec<StoredProfile>> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, created_at, game_id, game_name, payload FROM game_profiles
                 ORDER BY created_at DESC, id DESC LIMIT ?1",
            )
            .map_err(db_err)?;
        let rows = statement
            .query_map([limit as i64], |row| {
                Ok(StoredProfile {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    game_id: row.get(2)?,
                    game_name: row.get(3)?,
                    payload: row.get(4)?,
                })
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn delete_profile(&self, id: i64) -> Result<bool> {
        let affected = self
            .conn
            .execute("DELETE FROM game_profiles WHERE id = ?1", [id])
            .map_err(db_err)?;
        Ok(affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open_in_memory().expect("in-memory database")
    }

    #[test]
    fn settings_roundtrip_and_overwrite() {
        let db = db();
        assert_eq!(db.get_setting("theme").unwrap(), None);
        db.set_setting("theme", "\"dark\"").unwrap();
        assert_eq!(
            db.get_setting("theme").unwrap().as_deref(),
            Some("\"dark\"")
        );
        db.set_setting("theme", "\"darker\"").unwrap();
        assert_eq!(
            db.get_setting("theme").unwrap().as_deref(),
            Some("\"darker\"")
        );
    }

    #[test]
    fn change_journal_records_and_marks_rollback() {
        let db = db();
        let id = db
            .insert_change(&NewChange {
                category: "startup".into(),
                action: "disable".into(),
                target: "Spotify".into(),
                detail: "Disabled at login".into(),
                backup_json: Some("{\"original\":\"x\"}".into()),
            })
            .unwrap();
        let changes = db.list_changes(10).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].target, "Spotify");
        assert!(!changes[0].rolled_back);
        assert_eq!(db.rollback_candidates().unwrap(), 1);

        db.mark_rolled_back(id).unwrap();
        let stored = db.change_by_id(id).unwrap().unwrap();
        assert!(stored.rolled_back);
        assert!(stored.rolled_back_at.is_some());
        assert_eq!(db.rollback_candidates().unwrap(), 0);
    }

    #[test]
    fn changes_without_backup_are_not_rollback_candidates() {
        let db = db();
        db.insert_change(&NewChange {
            category: "info".into(),
            action: "note".into(),
            target: "x".into(),
            detail: "y".into(),
            backup_json: None,
        })
        .unwrap();
        assert_eq!(db.rollback_candidates().unwrap(), 0);
    }

    #[test]
    fn benchmarks_are_indexed_by_fingerprint() {
        let db = db();
        db.insert_benchmark("aaa", "{\"score\":1}").unwrap();
        db.insert_benchmark("bbb", "{\"score\":2}").unwrap();
        let latest = db.latest_benchmark("aaa").unwrap().unwrap();
        assert_eq!(latest.payload, "{\"score\":1}");
        assert_eq!(db.list_benchmarks(10).unwrap().len(), 2);
    }

    #[test]
    fn profiles_are_saved_and_deleted() {
        let db = db();
        let id = db
            .save_profile("steam:440", "Team Fortress 2", "{}")
            .unwrap();
        let profiles = db.list_profiles(10).unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].game_name, "Team Fortress 2");
        assert!(db.delete_profile(id).unwrap());
        assert!(db.list_profiles(10).unwrap().is_empty());
        assert!(!db.delete_profile(id).unwrap());
    }

    #[test]
    fn schema_version_is_recorded() {
        assert_eq!(db().schema_version().unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn reopening_a_file_database_keeps_data() {
        let dir = std::env::temp_dir().join(format!("vytron-db-test-{}", std::process::id()));
        let path = dir.join("vytron.sqlite");
        {
            let db = Database::open(&path).unwrap();
            db.set_setting("refresh_ms", "1000").unwrap();
        }
        {
            let db = Database::open(&path).unwrap();
            assert_eq!(
                db.get_setting("refresh_ms").unwrap().as_deref(),
                Some("1000")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
