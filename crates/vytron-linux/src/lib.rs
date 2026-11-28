//! VYTRON Linux backend.
//!
//! All data comes from documented kernel interfaces:
//!
//! * `/proc/stat`, `/proc/meminfo`, `/proc/uptime`, `/proc/loadavg`
//! * `/proc/<pid>/{stat,status,comm,exe}`
//! * `/sys/devices/system/cpu/*`, `/sys/class/drm/*`, `/sys/class/block/*`
//! * `/etc/os-release`, `/proc/mounts`, `statvfs(3)`
//! * XDG autostart `.desktop` files and systemd unit symlinks
//!
//! Nothing is read from the network and no privileged helper is used. Data that
//! requires root (SMART attributes) is reported as unavailable instead of being
//! guessed.

pub mod gaming;
pub mod hardware;
pub mod monitor;
pub mod startup;

pub use monitor::LinuxMonitor;

/// Platform label used in diagnostics.
pub const PLATFORM: &str = "Linux (procfs/sysfs)";
