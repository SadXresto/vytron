//! VYTRON Windows backend.
//!
//! Uses only documented user-mode Win32 APIs available to a normal (non-elevated)
//! process:
//!
//! * `GlobalMemoryStatusEx`, `GetSystemTimes`, `GetTickCount64`
//! * `EnumProcesses`, `GetProcessTimes`, `GetProcessMemoryInfo`, `QueryFullProcessImageNameW`
//! * `GetLogicalDrives`, `GetDriveTypeW`, `GetDiskFreeSpaceExW`
//! * `EnumDisplayDevicesW`
//! * `HKCU`/`HKLM` registry reads for CPU identity and startup entries
//!
//! Machine-wide (`HKLM`) startup entries and SMART data are reported read-only:
//! changing them requires administrator rights, which VYTRON does not request
//! for read-only pages.

#![cfg(target_os = "windows")]

pub mod gaming;
pub mod gpu;
pub mod hardware;
pub mod monitor;
pub mod startup;
pub mod storage;

pub use monitor::WindowsMonitor;

/// Platform label used in diagnostics.
pub const PLATFORM: &str = "Windows (Win32)";

/// Convert a Rust string to a NUL-terminated UTF-16 buffer.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
