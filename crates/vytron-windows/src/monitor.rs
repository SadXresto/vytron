//! Live system monitoring for Windows.

use std::collections::HashMap;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::ProcessStatus::{
    K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use vytron_common::model::*;

const CRITICAL_NAMES: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "explorer.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "audiodg.exe",
    "msmpeng.exe",
];

fn filetime_to_u64(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

pub struct WindowsMonitor {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_total_delta: u64,
    prev_proc_ticks: HashMap<u32, u64>,
    label: &'static str,
}

impl Default for WindowsMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsMonitor {
    pub fn new() -> Self {
        Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            prev_total_delta: 0,
            prev_proc_ticks: HashMap::new(),
            label: "Windows / Win32",
        }
    }
}

impl PlatformMonitor for WindowsMonitor {
    fn platform_label(&self) -> &'static str {
        self.label
    }

    fn cpu_usage_percent(&mut self) -> Option<f32> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: all three pointers refer to local FILETIME values.
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let idle = filetime_to_u64(idle);
        let kernel = filetime_to_u64(kernel);
        let user = filetime_to_u64(user);
        let first = self.prev_idle == 0;
        let idle_delta = idle.saturating_sub(self.prev_idle);
        // Kernel time includes idle time, so total = kernel + user.
        let total_delta =
            kernel.saturating_sub(self.prev_kernel) + user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;
        self.prev_total_delta = total_delta;
        if first || total_delta == 0 {
            return None;
        }
        let busy = total_delta.saturating_sub(idle_delta) as f64 / total_delta as f64;
        Some(((busy * 100.0) as f32).clamp(0.0, 100.0))
    }

    fn memory_usage(&mut self) -> Option<MemoryUsage> {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: dwLength is set as the API requires.
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        let total = status.ullTotalPhys;
        let available = status.ullAvailPhys;
        let swap_total = status.ullTotalPageFile.saturating_sub(total);
        let swap_free = status.ullAvailPageFile.saturating_sub(available);
        Some(MemoryUsage {
            total_bytes: total,
            used_bytes: total.saturating_sub(available),
            available_bytes: available,
            swap_total_bytes: swap_total,
            swap_used_bytes: swap_total.saturating_sub(swap_free.min(swap_total)),
        })
    }

    fn processes(&mut self) -> Vec<ProcessInfo> {
        let mut pids = vec![0u32; 4096];
        let mut needed = 0u32;
        // SAFETY: the buffer is valid for its full length.
        let ok = unsafe {
            K32EnumProcesses(
                pids.as_mut_ptr(),
                (pids.len() * std::mem::size_of::<u32>()) as u32,
                &mut needed,
            )
        };
        if !ok.as_bool() {
            return Vec::new();
        }
        let count = (needed as usize / std::mem::size_of::<u32>()).min(pids.len());
        pids.truncate(count);

        let mut out = Vec::new();
        let mut next_proc_ticks = HashMap::new();
        for pid in pids {
            if pid == 0 {
                continue;
            }
            // SAFETY: OpenProcess with a limited-information access right is safe
            // for any PID; failure simply returns an error.
            let Ok(handle) =
                (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
            else {
                continue;
            };
            if handle.is_invalid() {
                continue;
            }
            let (name, ticks) = process_details(handle);
            if let Some(name) = name {
                next_proc_ticks.insert(pid, ticks);
                let cpu_percent = if self.prev_total_delta > 0 {
                    let previous = self.prev_proc_ticks.get(&pid).copied().unwrap_or(ticks);
                    let delta = ticks.saturating_sub(previous);
                    Some((delta as f64 / self.prev_total_delta as f64 * 100.0) as f32)
                } else {
                    None
                };
                let memory_bytes = process_memory(handle);
                let lower = name.to_lowercase();
                let is_critical = pid <= 4 || CRITICAL_NAMES.iter().any(|n| n == &lower);
                out.push(ProcessInfo {
                    pid,
                    name,
                    cpu_percent,
                    memory_bytes,
                    user: None,
                    exe: None,
                    is_kernel: false,
                    is_critical,
                });
            }
            // SAFETY: the handle came from OpenProcess and is owned here.
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
        self.prev_proc_ticks = next_proc_ticks;
        out.sort_by(|a, b| {
            b.cpu_percent
                .unwrap_or(0.0)
                .total_cmp(&a.cpu_percent.unwrap_or(0.0))
        });
        out
    }

    fn uptime_secs(&self) -> Option<u64> {
        // SAFETY: GetTickCount64 has no preconditions.
        Some(unsafe { GetTickCount64() } / 1000)
    }
}

fn process_details(handle: HANDLE) -> (Option<String>, u64) {
    let mut buffer = vec![0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: buffer is valid for `size` UTF-16 code units.
    let name = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    }
    .ok()
    .map(|_| {
        let full = String::from_utf16_lossy(&buffer[..size as usize]);
        full.rsplit('\\').next().unwrap_or(&full).to_string()
    });

    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: all pointers refer to local FILETIME values.
    let ticks =
        unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) }
            .ok()
            .map(|_| filetime_to_u64(kernel) + filetime_to_u64(user))
            .unwrap_or(0);
    (name, ticks)
}

fn process_memory(handle: HANDLE) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: counters.cb is set to the struct size as required.
    let ok = unsafe { K32GetProcessMemoryInfo(handle, &mut counters, counters.cb) };
    ok.as_bool().then_some(counters.WorkingSetSize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_reads_real_memory() {
        let mut monitor = WindowsMonitor::new();
        let memory = monitor.memory_usage().expect("memory");
        assert!(memory.total_bytes > 0);
    }

    #[test]
    fn monitor_sees_processes() {
        let mut monitor = WindowsMonitor::new();
        assert!(!monitor.processes().is_empty());
    }
}
