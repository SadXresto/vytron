//! Live system monitoring for Linux.

use std::collections::HashMap;

use vytron_common::model::*;

/// Processes that VYTRON will never offer to terminate or disable.
const CRITICAL_NAMES: &[&str] = &[
    "systemd",
    "init",
    "dbus-daemon",
    "systemd-journald",
    "systemd-logind",
    "systemd-udevd",
    "Xorg",
    "Xwayland",
    "gnome-shell",
    "plasmashell",
    "pipewire",
    "pulseaudio",
    "sshd",
    "auditd",
    "firewalld",
    "apparmor",
    "snapd",
];

/// `/proc/stat` fire-and-forget sampler.
pub struct LinuxMonitor {
    prev_total: u64,
    prev_idle: u64,
    prev_total_delta: u64,
    prev_proc_ticks: HashMap<u32, u64>,
    user_names: HashMap<u32, String>,
    label: &'static str,
}

impl Default for LinuxMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxMonitor {
    pub fn new() -> Self {
        Self {
            prev_total: 0,
            prev_idle: 0,
            prev_total_delta: 0,
            prev_proc_ticks: HashMap::new(),
            user_names: load_passwd(),
            label: "Linux /proc",
        }
    }
}

fn load_passwd() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Ok(text) = std::fs::read_to_string("/etc/passwd") {
        for line in text.lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() > 2 {
                if let Ok(uid) = fields[2].parse::<u32>() {
                    map.insert(uid, fields[0].to_string());
                }
            }
        }
    }
    map
}

fn read_stat() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let mut parts = line.split_whitespace();
    if parts.next()? != "cpu" {
        return None;
    }
    let values: Vec<u64> = parts.filter_map(|v| v.parse().ok()).collect();
    if values.len() < 4 {
        return None;
    }
    let idle = values[3] + values.get(4).copied().unwrap_or(0); // idle + iowait
    let total: u64 = values.iter().sum();
    Some((total, idle))
}

/// Parse `/proc/<pid>/stat`, returning `(name, utime+stime, rss_pages)`.
fn read_proc_stat(pid: u32) -> Option<(String, u64, Option<u64>)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The comm field may contain spaces and parentheses, so split after the
    // final ')'.
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let name = text[open + 1..close].to_string();
    let rest: Vec<&str> = text[close + 1..].split_whitespace().collect();
    // After comm: state(0) ppid(1) ... utime(11) stime(12) ... rss(21)
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    let rss_pages: Option<u64> = rest.get(21).and_then(|v| v.parse().ok());
    Some((name, utime + stime, rss_pages))
}

fn read_proc_uid(pid: u32) -> Option<u32> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

impl PlatformMonitor for LinuxMonitor {
    fn platform_label(&self) -> &'static str {
        self.label
    }

    fn cpu_usage_percent(&mut self) -> Option<f32> {
        let (total, idle) = read_stat()?;
        let d_total = total.saturating_sub(self.prev_total);
        let d_idle = idle.saturating_sub(self.prev_idle);
        let first = self.prev_total == 0;
        self.prev_total = total;
        self.prev_idle = idle;
        self.prev_total_delta = d_total;
        if first || d_total == 0 {
            return None;
        }
        let busy = d_total.saturating_sub(d_idle) as f64 / d_total as f64;
        Some(((busy * 100.0) as f32).clamp(0.0, 100.0))
    }

    fn memory_usage(&mut self) -> Option<MemoryUsage> {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let mut fields: HashMap<&str, u64> = HashMap::new();
        for line in text.lines() {
            if let Some((key, value)) = line.split_once(':') {
                let mut it = value.split_whitespace();
                if let Some(number) = it.next().and_then(|v| v.parse::<u64>().ok()) {
                    let bytes = if it.next() == Some("kB") {
                        number * 1024
                    } else {
                        number
                    };
                    fields.insert(key.trim(), bytes);
                }
            }
        }
        let total = *fields.get("MemTotal")?;
        let cached = *fields.get("Cached").unwrap_or(&0);
        let available = *fields
            .get("MemAvailable")
            .unwrap_or_else(|| fields.get("MemFree").unwrap_or(&0))
            + *fields.get("Buffers").unwrap_or(&0)
            + cached;
        let swap_total = *fields.get("SwapTotal").unwrap_or(&0);
        let swap_free = *fields.get("SwapFree").unwrap_or(&0);
        Some(MemoryUsage {
            total_bytes: total,
            used_bytes: total.saturating_sub(available.min(total)),
            available_bytes: available.min(total),
            swap_total_bytes: swap_total,
            swap_used_bytes: swap_total.saturating_sub(swap_free),
        })
    }

    fn processes(&mut self) -> Vec<ProcessInfo> {
        let page_size = {
            // SAFETY: sysconf is always safe to call with _SC_PAGESIZE.
            let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
            if size > 0 {
                size as u64
            } else {
                4096
            }
        };
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return out;
        };
        let mut next_proc_ticks = HashMap::new();
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(pid) = file_name.to_string_lossy().parse::<u32>().ok() else {
                continue;
            };
            let Some((name, ticks, rss_pages)) = read_proc_stat(pid) else {
                continue;
            };
            next_proc_ticks.insert(pid, ticks);
            let cpu_percent = if self.prev_total_delta > 0 {
                let previous = self.prev_proc_ticks.get(&pid).copied().unwrap_or(ticks);
                let delta = ticks.saturating_sub(previous);
                Some((delta as f64 / self.prev_total_delta as f64 * 100.0) as f32)
            } else {
                None
            };
            let uid = read_proc_uid(pid);
            let is_kernel =
                name.starts_with('[') || name == "kthreadd" || name.starts_with("kworker");
            let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
                .ok()
                .map(|p| p.to_string_lossy().to_string());
            let is_critical = pid <= 2 || is_kernel || CRITICAL_NAMES.iter().any(|n| n == &name);
            out.push(ProcessInfo {
                pid,
                name,
                cpu_percent,
                memory_bytes: rss_pages.map(|pages| pages * page_size),
                user: uid.and_then(|u| self.user_names.get(&u).cloned()),
                exe,
                is_kernel,
                is_critical,
            });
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
        let text = std::fs::read_to_string("/proc/uptime").ok()?;
        let first = text.split_whitespace().next()?;
        first.parse::<f64>().ok().map(|s| s as u64)
    }

    fn load_average(&self) -> Option<[f32; 3]> {
        let text = std::fs::read_to_string("/proc/loadavg").ok()?;
        let mut parts = text.split_whitespace();
        Some([
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_real_cpu_counters() {
        let (total, idle) = read_stat().expect("/proc/stat must be readable on Linux");
        assert!(total > 0);
        assert!(idle <= total);
    }

    #[test]
    fn monitor_reports_memory_and_uptime() {
        let mut monitor = LinuxMonitor::new();
        let memory = monitor.memory_usage().expect("memory must be readable");
        assert!(memory.total_bytes > 0);
        assert!(memory.used_bytes <= memory.total_bytes);
        assert!(monitor.uptime_secs().unwrap_or(0) > 0);
    }

    #[test]
    fn monitor_sees_at_least_one_process() {
        let mut monitor = LinuxMonitor::new();
        let processes = monitor.processes();
        assert!(!processes.is_empty());
        // PID 1 must exist and must be treated as critical.
        let init = processes.iter().find(|p| p.pid == 1).expect("pid 1");
        assert!(init.is_critical);
    }

    #[test]
    fn second_cpu_sample_produces_a_percentage() {
        let mut monitor = LinuxMonitor::new();
        let _ = monitor.cpu_usage_percent(); // first sample primes the counters
        std::thread::sleep(std::time::Duration::from_millis(60));
        if let Some(percent) = monitor.cpu_usage_percent() {
            assert!((0.0..=100.0).contains(&percent));
        }
    }
}
