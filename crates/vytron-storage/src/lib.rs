//! Storage intelligence.
//!
//! The scanner is strictly read-only: it walks directories, sums file sizes and
//! reports the result. **It never deletes, moves or modifies a user file.**
//!
//! Pseudo-filesystems (`/proc`, `/sys`, `/dev`) and symbolic links are skipped so
//! a scan cannot loop or stray outside the requested root.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use vytron_common::model::*;
use vytron_common::{fmt, Result, VytronError};

/// Directories that must never be walked.
const FORBIDDEN_ROOTS: &[&str] = &["/proc", "/sys", "/dev", "/run", "/snap"];

/// Scan tuning. Defaults are chosen to finish quickly on a slow disk.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// How many directory levels below the root to visit.
    pub max_depth: usize,
    /// Upper bound on visited entries, protecting against huge trees.
    pub max_entries: usize,
    /// Only report folders at or above this size.
    pub min_bytes: u64,
    /// Number of largest files to keep.
    pub largest_files: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            max_depth: 2,
            max_entries: 40_000,
            min_bytes: 50 * 1024 * 1024,
            largest_files: 10,
        }
    }
}

/// One folder (or the root) with its recursive size.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderUsage {
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
}

/// One large file.
#[derive(Debug, Clone, PartialEq)]
pub struct FileUsage {
    pub path: PathBuf,
    pub bytes: u64,
}

/// Outcome of a scan.
#[derive(Debug, Clone)]
pub struct ScanReport {
    pub root: PathBuf,
    pub total_bytes: u64,
    pub total_files: u64,
    pub folders: Vec<FolderUsage>,
    pub largest_files: Vec<FileUsage>,
    pub elapsed_ms: u64,
    /// True when the entry or depth limit stopped the scan early.
    pub truncated: bool,
    /// Paths that could not be read (permissions, I/O), capped for display.
    pub skipped: Vec<String>,
    pub skipped_count: u64,
}

impl ScanReport {
    pub fn is_partial(&self) -> bool {
        self.truncated || self.skipped_count > 0
    }
}

fn is_forbidden(path: &Path) -> bool {
    FORBIDDEN_ROOTS.iter().any(|root| {
        let root = Path::new(root);
        path == root || path.starts_with(root)
    })
}

/// Keep the largest files seen so far, bounded by the requested count.
fn record_largest_file(report: &mut ScanReport, path: &Path, size: u64, options: &ScanOptions) {
    if options.largest_files == 0 {
        return;
    }
    report.largest_files.push(FileUsage {
        path: path.to_path_buf(),
        bytes: size,
    });
    report
        .largest_files
        .sort_by_key(|file| std::cmp::Reverse(file.bytes));
    report.largest_files.truncate(options.largest_files);
}

/// Recursively sum one directory, respecting the entry budget.
fn walk(
    dir: &Path,
    depth: usize,
    options: &ScanOptions,
    visited: &mut usize,
    report: &mut ScanReport,
) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            report.skipped_count += 1;
            if report.skipped.len() < 12 {
                report.skipped.push(format!("{}: {error}", dir.display()));
            }
            return (0, 0);
        }
    };
    for entry in entries.flatten() {
        if *visited >= options.max_entries {
            report.truncated = true;
            break;
        }
        *visited += 1;
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            report.skipped_count += 1;
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            // Pseudo-filesystems are skipped wherever they appear, not only when
            // one is the requested root: a scan of `/`, or of a home directory
            // that has something bind-mounted inside it, must not walk into
            // /proc, /sys or /dev.
            if depth < options.max_depth && !is_forbidden(&path) {
                let (child_bytes, child_files) = walk(&path, depth + 1, options, visited, report);
                bytes += child_bytes;
                files += child_files;
            }
        } else if metadata.is_file() {
            let size = metadata.len();
            bytes += size;
            files += 1;
            record_largest_file(report, &path, size, options);
        }
    }
    (bytes, files)
}

/// Measure `root` and its immediate children.
///
/// Folders are reported at depth 1 (each direct child) plus the root total, which
/// is what "identify large folders" needs without walking an entire disk.
pub fn scan(root: &Path, options: &ScanOptions) -> Result<ScanReport> {
    let root = root
        .canonicalize()
        .map_err(|e| VytronError::io(format!("opening {}", root.display()), e))?;
    if !root.is_dir() {
        return Err(VytronError::InvalidInput(format!(
            "{} is not a folder.",
            root.display()
        )));
    }
    if is_forbidden(&root) {
        return Err(VytronError::Refused(format!(
            "{} is a virtual filesystem and cannot be analysed.",
            root.display()
        )));
    }

    let start = Instant::now();
    let mut report = ScanReport {
        root: root.clone(),
        total_bytes: 0,
        total_files: 0,
        folders: Vec::new(),
        largest_files: Vec::new(),
        elapsed_ms: 0,
        truncated: false,
        skipped: Vec::new(),
        skipped_count: 0,
    };

    let mut visited = 0usize;
    let mut total_bytes = 0u64;
    let mut total_files = 0u64;

    // The root's own files are measured here and its subfolders are collected, so
    // each directory is walked exactly once. Summing the total first and then
    // walking every child again for its own subtotal doubled the I/O on exactly
    // the slow disks VYTRON targets, and double-charged the entry budget.
    let mut children: Vec<PathBuf> = Vec::new();
    match std::fs::read_dir(&root) {
        Ok(entries) => {
            for entry in entries.flatten() {
                if visited >= options.max_entries {
                    report.truncated = true;
                    break;
                }
                visited += 1;
                let path = entry.path();
                let Ok(metadata) = entry.metadata() else {
                    report.skipped_count += 1;
                    continue;
                };
                if metadata.file_type().is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    if !is_forbidden(&path) {
                        children.push(path);
                    }
                } else if metadata.is_file() {
                    let size = metadata.len();
                    total_bytes += size;
                    total_files += 1;
                    record_largest_file(&mut report, &path, size, options);
                }
            }
        }
        Err(error) => {
            report.skipped_count += 1;
            report.skipped.push(format!("{}: {error}", root.display()));
        }
    }

    // Per-child totals for "which folder is big".
    if options.max_depth >= 1 {
        children.sort();
        for dir in children {
            if visited >= options.max_entries {
                report.truncated = true;
                break;
            }
            let (bytes, files) = walk(&dir, 1, options, &mut visited, &mut report);
            total_bytes += bytes;
            total_files += files;
            if bytes >= options.min_bytes {
                report.folders.push(FolderUsage {
                    path: dir,
                    bytes,
                    files,
                });
            }
        }
    }

    report.total_bytes = total_bytes;
    report.total_files = total_files;
    report
        .folders
        .sort_by_key(|folder| std::cmp::Reverse(folder.bytes));
    report.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(report)
}

/// Storage-related findings derived from real disk data.
pub fn insights(disks: &[DiskInfo]) -> Vec<Limitation> {
    let mut notes = Vec::new();
    if disks.is_empty() {
        notes.push(Limitation::new(
            Severity::Warning,
            "No volumes detected",
            "VYTRON could not read any mounted volume, so storage analysis is unavailable.",
        ));
        return notes;
    }
    for disk in disks {
        let label = disk
            .mount_point
            .clone()
            .unwrap_or_else(|| disk.name.clone());
        let free = disk.free_fraction();
        if free < 0.05 {
            notes.push(Limitation::new(
                Severity::Critical,
                format!("{label} is nearly full"),
                format!(
                    "{} free of {}. Below ~5% free space, updates, hibernation and temporary \
                     files can fail.",
                    fmt::bytes(disk.free_bytes),
                    fmt::bytes(disk.total_bytes)
                ),
            ));
        } else if free < 0.10 {
            notes.push(Limitation::new(
                Severity::Warning,
                format!("{label} is 90% full"),
                format!(
                    "{} free. Aim for at least 10% free space.",
                    fmt::bytes(disk.free_bytes)
                ),
            ));
        }
        if disk.media.is_mechanical() && disk.is_system {
            notes.push(Limitation::new(
                Severity::Notice,
                "System volume is a hard disk",
                "Folder scans and application start-up are limited by random-access latency. This \
                 is a hardware property, not something VYTRON can tune away.",
            ));
        }
        if disk.removable {
            notes.push(Limitation::new(
                Severity::Info,
                format!("Removable volume: {label}"),
                "Removable media is excluded from automatic analysis to avoid slowing it down.",
            ));
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_tree(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vytron-scan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("big")).unwrap();
        fs::create_dir_all(dir.join("small")).unwrap();
        // 3 MiB across two files in `big`.
        fs::write(dir.join("big/a.bin"), vec![0u8; 2 * 1024 * 1024]).unwrap();
        fs::write(dir.join("big/b.bin"), vec![0u8; 1024 * 1024]).unwrap();
        fs::write(dir.join("small/c.txt"), b"hello").unwrap();
        dir
    }

    #[test]
    fn scans_and_reports_folder_sizes() {
        let dir = temp_tree("basic");
        let options = ScanOptions {
            min_bytes: 0,
            max_depth: 2,
            ..Default::default()
        };
        let report = scan(&dir, &options).unwrap();
        assert_eq!(report.total_files, 3);
        assert_eq!(report.total_bytes, 3 * 1024 * 1024 + 5);
        assert_eq!(report.folders.len(), 2);
        // Largest folder first.
        assert!(report.folders[0].path.ends_with("big"));
        assert_eq!(report.folders[0].bytes, 3 * 1024 * 1024);
        assert!(report.largest_files[0].bytes == 2 * 1024 * 1024);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn min_bytes_filters_small_folders() {
        let dir = temp_tree("filter");
        let options = ScanOptions {
            min_bytes: 2 * 1024 * 1024,
            ..Default::default()
        };
        let report = scan(&dir, &options).unwrap();
        assert_eq!(report.folders.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    // `/proc` only exists on Unix; on Windows the path resolves to the drive root
    // and the scan fails with an I/O error instead of the refusal this asserts.
    #[cfg(unix)]
    #[test]
    fn refuses_virtual_filesystems() {
        let err = scan(Path::new("/proc"), &ScanOptions::default()).unwrap_err();
        assert!(matches!(err, VytronError::Refused(_)));
    }

    #[test]
    fn refuses_missing_paths() {
        let err = scan(Path::new("/definitely/not/here"), &ScanOptions::default()).unwrap_err();
        assert!(matches!(err, VytronError::Io { .. }));
    }

    #[test]
    fn each_entry_is_visited_once() {
        let dir = temp_tree("single-pass");
        // The tree holds exactly five entries: two in the root, two in `big` and
        // one in `small`. A scan that walked the subtrees twice would exhaust the
        // budget second time round and call itself truncated.
        let options = ScanOptions {
            min_bytes: 0,
            max_entries: 5,
            ..Default::default()
        };
        let report = scan(&dir, &options).unwrap();
        assert!(!report.truncated, "the entry budget must be charged once");
        assert_eq!(report.total_files, 3);
        assert_eq!(report.folders.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn depth_limit_is_respected() {
        let dir = temp_tree("depth");
        let shallow = ScanOptions {
            max_depth: 0,
            min_bytes: 0,
            ..Default::default()
        };
        let report = scan(&dir, &shallow).unwrap();
        // Depth 0 visits only the root's own files (none) and no folder subtotals.
        assert_eq!(report.total_files, 0);
        assert!(report.folders.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn insights_flag_low_free_space() {
        let disk = DiskInfo {
            name: "sda1".into(),
            device: "/dev/sda1".into(),
            mount_point: Some("/".into()),
            fs_type: Some("ext4".into()),
            total_bytes: 100 * 1024 * 1024 * 1024,
            free_bytes: 2 * 1024 * 1024 * 1024,
            media: MediaKind::Hdd,
            removable: false,
            is_system: true,
        };
        let notes = insights(&[disk]);
        assert!(notes.iter().any(|n| n.severity == Severity::Critical));
        assert!(notes.iter().any(|n| n.title.contains("hard disk")));
    }

    #[test]
    fn no_volumes_is_reported() {
        let notes = insights(&[]);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "No volumes detected");
    }
}
