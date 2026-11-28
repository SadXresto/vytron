//! Development probe: measures VYTRON's own start-up cost.
//!
//! Run with `cargo run --release -p vytron-core --example startup_probe`.
//!
//! It reports, in milliseconds:
//! * `bootstrap_ms` — what the window now waits for (database, settings,
//!   hardware detection, one monitoring sample);
//! * `extended_scan_ms` — startup-entry analysis + game discovery, which the UI
//!   now runs on a worker thread after the window is visible;
//! * `startup_before_ms` — the sum, i.e. what start-up used to block on;
//! * `sample_full_ms` / `sample_shallow_ms` — cost of a monitoring tick with and
//!   without the process table, which is why other pages use shallow samples.
//!
//! `peak_rss_kb` is the process high-water mark from `/proc/self/status` on
//! Linux and is reported as absent elsewhere.

use std::time::Instant;

fn peak_rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmHWM:")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

fn main() {
    let dir = std::env::temp_dir().join(format!("vytron-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let started = Instant::now();
    let mut state = vytron_core::Vytron::bootstrap(Some(dir.clone())).expect("bootstrap");
    let bootstrap_ms = started.elapsed().as_millis();

    let scan_started = Instant::now();
    let scan = vytron_core::scan_extended();
    let extended_scan_ms = scan_started.elapsed().as_millis();
    let startups = scan.startups.len();
    let games = scan.games.len();
    state.apply_extended(scan);

    // Ten samples each, averaged: one full (with process table) and one shallow.
    let started = Instant::now();
    for _ in 0..10 {
        state.monitor.refresh_processes(true);
    }
    let sample_full_ms = started.elapsed().as_secs_f64() * 1000.0 / 10.0;

    let started = Instant::now();
    for _ in 0..10 {
        state.monitor.refresh_processes(false);
    }
    let sample_shallow_ms = started.elapsed().as_secs_f64() * 1000.0 / 10.0;

    println!(
        "bootstrap_ms={bootstrap_ms} extended_scan_ms={extended_scan_ms} \
         startup_before_ms={} peak_rss_kb={} sample_full_ms={sample_full_ms:.2} \
         sample_shallow_ms={sample_shallow_ms:.2} startups={startups} games={games}",
        bootstrap_ms + extended_scan_ms,
        peak_rss_kb()
            .map(|value| value.to_string())
            .unwrap_or_else(|| "n/a".to_string())
    );

    let _ = std::fs::remove_dir_all(&dir);
}
