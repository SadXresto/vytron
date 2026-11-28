//! Live monitoring engine.
//!
//! Sampling is deliberately cheap and rate limited: one `/proc` (Linux) or Win32
//! pass per tick, at the user's chosen interval (1–10 s, default 2 s), and the
//! UI only repaints when a sample actually changes. This matters because VYTRON
//! is meant to run on the machines it is trying to help.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use vytron_common::model::*;
use vytron_common::time;

/// Number of history points kept for the sparkline graphs (2 s × 120 ≈ 4 min).
pub const HISTORY_LEN: usize = 120;

/// One monitoring sample.
#[derive(Debug, Clone, Default)]
pub struct LiveSnapshot {
    pub cpu_percent: Option<f32>,
    pub memory: Option<MemoryUsage>,
    pub processes: Vec<ProcessInfo>,
    pub uptime_secs: Option<u64>,
    pub load: Option<[f32; 3]>,
    pub samples: u64,
    pub sampled_at: i64,
}

impl LiveSnapshot {
    pub fn memory_fraction(&self) -> f32 {
        self.memory
            .as_ref()
            .map(MemoryUsage::used_fraction)
            .unwrap_or(0.0)
    }

    /// Processes sorted by CPU share, with kernel threads removed.
    pub fn user_processes(&self) -> impl Iterator<Item = &ProcessInfo> {
        self.processes.iter().filter(|p| !p.is_kernel)
    }
}

/// Drives a platform monitor and keeps a short history for the UI.
pub struct Monitor {
    inner: Box<dyn PlatformMonitor>,
    interval: Duration,
    last_poll: Option<Instant>,
    live: LiveSnapshot,
    cpu_history: VecDeque<f32>,
    memory_history: VecDeque<f32>,
    last_error: Option<String>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            inner: create_platform_monitor(),
            interval: Duration::from_secs(2),
            last_poll: None,
            live: LiveSnapshot::default(),
            cpu_history: VecDeque::with_capacity(HISTORY_LEN),
            memory_history: VecDeque::with_capacity(HISTORY_LEN),
            last_error: None,
        }
    }

    pub fn platform_label(&self) -> &'static str {
        self.inner.platform_label()
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// Set the sampling interval, clamped to a sane range.
    pub fn set_interval_ms(&mut self, millis: u64) {
        self.interval = Duration::from_millis(millis.clamp(500, 10_000));
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn live(&self) -> &LiveSnapshot {
        &self.live
    }

    pub fn cpu_history(&self) -> &VecDeque<f32> {
        &self.cpu_history
    }

    pub fn memory_history(&self) -> &VecDeque<f32> {
        &self.memory_history
    }

    pub fn is_due(&self) -> bool {
        match self.last_poll {
            None => true,
            Some(last) => last.elapsed() >= self.interval,
        }
    }

    /// Take a sample if the interval has elapsed. Returns `true` when the
    /// snapshot was refreshed.
    pub fn poll(&mut self) -> bool {
        self.poll_processes(true)
    }

    /// Poll, optionally keeping the process table up to date.
    ///
    /// Enumerating processes is by far the most expensive part of a sample
    /// (a `readdir` over `/proc` on Linux, an `OpenProcess` per process on
    /// Windows), and only the monitor page displays it. Callers on other pages
    /// pass `false` so an idle VYTRON does not walk the process list forever.
    pub fn poll_processes(&mut self, include_processes: bool) -> bool {
        if !self.is_due() {
            return false;
        }
        self.refresh_processes(include_processes);
        true
    }

    /// Take a sample unconditionally (used by the Refresh button).
    pub fn refresh(&mut self) {
        self.refresh_processes(true);
    }

    /// Take a sample unconditionally, optionally skipping process enumeration.
    pub fn refresh_processes(&mut self, include_processes: bool) {
        self.last_poll = Some(Instant::now());
        let cpu = self.inner.cpu_usage_percent();
        let memory = self.inner.memory_usage();
        let mut previous = std::mem::take(&mut self.live);
        let processes = if include_processes {
            self.inner.processes()
        } else {
            std::mem::take(&mut previous.processes)
        };
        let uptime_secs = self.inner.uptime_secs();
        let load = self.inner.load_average();

        if let Some(cpu) = cpu {
            push_bounded(&mut self.cpu_history, cpu);
        }
        if let Some(memory) = &memory {
            push_bounded(&mut self.memory_history, memory.used_fraction() * 100.0);
        }
        if cpu.is_none() && memory.is_none() {
            self.last_error =
                Some("The operating system did not return monitoring data.".to_string());
        } else {
            self.last_error = None;
        }

        self.live = LiveSnapshot {
            cpu_percent: cpu.or(previous.cpu_percent),
            memory: memory.or(previous.memory),
            processes,
            uptime_secs,
            load,
            samples: previous.samples + 1,
            sampled_at: time::unix_now(),
        };
    }
}

fn push_bounded(history: &mut VecDeque<f32>, value: f32) {
    if history.len() == HISTORY_LEN {
        history.pop_front();
    }
    history.push_back(value);
}

/// Construct the platform sampler for the current OS.
pub fn create_platform_monitor() -> Box<dyn PlatformMonitor> {
    #[cfg(target_os = "linux")]
    {
        Box::new(vytron_linux::LinuxMonitor::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(vytron_windows::WindowsMonitor::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Box::new(UnsupportedMonitor)
    }
}

/// Fallback for unsupported targets: reports nothing rather than fake numbers.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
struct UnsupportedMonitor;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
impl PlatformMonitor for UnsupportedMonitor {
    fn platform_label(&self) -> &'static str {
        "unsupported platform"
    }
    fn cpu_usage_percent(&mut self) -> Option<f32> {
        None
    }
    fn memory_usage(&mut self) -> Option<MemoryUsage> {
        None
    }
    fn processes(&mut self) -> Vec<ProcessInfo> {
        Vec::new()
    }
    fn uptime_secs(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_primes_and_then_reports() {
        let mut monitor = Monitor::new();
        monitor.set_interval_ms(1);
        assert!(monitor.is_due());
        monitor.refresh();
        assert_eq!(monitor.live().samples, 1);
        // The platform may need two samples for a CPU percentage.
        std::thread::sleep(Duration::from_millis(80));
        monitor.refresh();
        assert_eq!(monitor.live().samples, 2);
        assert!(monitor.live().uptime_secs.is_some());
    }

    #[test]
    fn interval_is_clamped() {
        let mut monitor = Monitor::new();
        monitor.set_interval_ms(0);
        assert!(monitor.interval() >= Duration::from_millis(500));
        monitor.set_interval_ms(999_999);
        assert!(monitor.interval() <= Duration::from_secs(10));
    }

    #[test]
    fn shallow_polls_keep_the_previous_process_table() {
        let mut monitor = Monitor::new();
        monitor.set_interval_ms(500);
        monitor.refresh();
        let before = monitor.live().processes.len();
        monitor.refresh_processes(false);
        assert_eq!(
            monitor.live().processes.len(),
            before,
            "skipping enumeration must not discard the table already shown"
        );
    }

    #[test]
    fn poll_respects_the_interval() {
        let mut monitor = Monitor::new();
        monitor.set_interval_ms(10_000);
        assert!(monitor.poll(), "first poll is always due");
        assert!(!monitor.poll(), "second poll must wait for the interval");
    }

    #[test]
    fn history_is_bounded() {
        let mut monitor = Monitor::new();
        monitor.set_interval_ms(500);
        for _ in 0..(HISTORY_LEN + 20) {
            monitor.refresh();
        }
        assert!(monitor.cpu_history().len() <= HISTORY_LEN);
        assert!(monitor.memory_history().len() <= HISTORY_LEN);
    }
}
