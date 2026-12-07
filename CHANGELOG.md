# Changelog

All notable changes to VYTRON are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

* `AUDIT.md` — a code and safety audit of the 0.2.0 tree: the findings, the checks actually run and
  the risks left open.

### Changed

* The storage scanner walks each directory once instead of twice, so a scan costs roughly half the
  I/O on the mechanical disks this application targets, and the entry budget is charged once.
* Startup changes now follow capture → journal → apply: both backends prepare the change (including
  its rollback payload) before anything is touched, and the rewrite of a `.desktop` file is written
  atomically. A file that changed between capture and apply is left alone instead of overwritten.
* `pin-project-lite` moved from the yanked 0.2.18 to 0.2.19 (`cargo update -p pin-project-lite`). No
  advisory was attached to the yank and the version is a patch bump.
* `serde_json` moved from 1.0.154 to 1.0.157 for RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (patched in
  1.0.157), both published after the audit and picked up by `cargo audit`.

### Fixed

* Linux memory usage counted cached pages twice: `MemAvailable` already includes reclaimable page
  cache and buffers, so adding them again clamped available memory to the installed total and the
  Monitor, Overview and reports showed 0% memory used on any machine with a warm page cache.
  `MemAvailable` is now used as reported, with `MemFree + Buffers + Cached` reserved as the fallback
  for kernels older than 3.14.
* Per-process CPU share could exceed 100% after the process table had not been refreshed for a
  while, because a long per-process window was divided by a short machine-wide one. It is capped at
  the documented 0–100% range.
* The storage scanner skipped `/proc`, `/sys`, `/dev`, `/run` and `/snap` only when one of them was
  the requested root; a scan of `/`, or of a directory with such a filesystem mounted inside it,
  walked into it. They are now skipped at any depth.
* A startup change could reach the system before its journal row was committed, so a crash in that
  window left a modification VYTRON could no longer undo. The change is now captured, journaled and
  only then applied; an apply that fails is reverted and marked rolled back in the journal.

## [0.2.0] — 2026-11-26

Real-world validation release. No behaviour was removed; every change below is additive or a
correctness/performance fix.

### Added

* **Windows GPU detection through DXGI** — adapter name, PCI vendor/device ids, dedicated VRAM and
  filtering of software adapters; falls back to `EnumDisplayDevices` with VRAM honestly unset.
* **Windows storage media detection** — `StorageDeviceProperty` (bus type: NVMe/SATA/USB/MMC) and
  `StorageDeviceSeekPenaltyProperty` (SSD vs HDD), plus the real filesystem name via
  `GetVolumeInformationW`.
* **Epic Games discovery** — Windows: the launcher's own `LauncherInstalled.dat`; Linux: Legendary's
  `~/.config/legendary/installed.json` (used by Heroic and other launchers).
* **GOG discovery** — Windows: GOG Galaxy's per-game registry keys; Linux: `~/GOG Games` installs
  identified by their `goggame-*.info` manifest.
* **Named bottlenecks in compatibility reports** — the headline now states which measured component
  limits the machine (Memory, Processor, VRAM, Mechanical storage, Free disk space), and mechanical
  storage suggests installing on an SSD. Still no FPS predictions.
* **RPM packaging** — `packaging/linux/vytron.spec` + `scripts/package-rpm.sh`.
* **Dependency and licence auditing in CI** — `cargo audit` (RUSTSEC advisories) and
  `cargo deny check bans licenses sources`, plus package-building verification.
* **Start-up probe** — `crates/vytron-core/examples/startup_probe.rs` reports bootstrap, deferred
  scan, sample cost and peak RSS.

### Changed

* Startup-entry analysis and game discovery now run on a worker thread after the window opens.
* Process enumeration happens only while the System Monitor page is visible; other pages take a
  shallow sample (≈0.16 ms vs ≈4.9 ms).
* A minimised window polls once every five seconds instead of at the full interval.
* Device health on the Storage page is cached instead of re-read on each repaint.
* Compatibility reports use physical core count when the platform reports it.
* Version bumped to 0.2.0 across the workspace, installer and RPM spec.

### Fixed

* Windows volumes reported a filesystem from an unrelated registry key; now read from the volume.
* One storage scan could be started twice by a single click.
* A second startup scan could run while the first was still going.
* `Cargo.toml` still declared 0.1.0 after the 0.1.0 release artefacts were published.

### Security

* `cargo audit` reports no advisories for the dependency graph at release time.

## [0.1.0] — 2026-11-22

First public milestone. Native desktop application, no network code, no elevation.

### Added

* **Application shell** — egui/eframe desktop window with a ten-page sidebar (Overview, System
  Monitor, Hardware, Optimization, Gaming, Benchmarks, Storage, Reports, Settings, About), custom
  brand theme (Space Grotesk / Inter / JetBrains Mono) and a live status indicator.
* **System intelligence** — CPU model, vendor, topology, clocks and caches; RAM and swap; OS,
  kernel/build, hostname, desktop, architecture; mounted volumes with real capacity and
  SSD/HDD/NVMe classification (Linux); GPUs from DRM sysfs (Linux) or `EnumDisplayDevices`
  (Windows); rule-based limitation analysis with severity.
* **Monitoring** — CPU utilisation from kernel counters, memory/swap, uptime, load average
  (Linux), process table with per-process CPU and resident memory, configurable 0.5–5 s sampling,
  bounded history for the sparklines.
* **Safe optimization** — startup discovery for XDG autostart, systemd `.wants` (read-only), `HKCU`
  and `HKLM` Run keys and the Startup folder; classification with explanations and heuristic
  impact; protection rules for security software, drivers, input methods and system services;
  reversible enable/disable with a JSON rollback snapshot; change journal with rollback; background
  application hints (advisory only).
* **Gaming** — Steam library and appmanifest detection, Linux `Categories=Game` desktop entries,
  hardware tier assessment with per-area findings, generic settings suggestions, locally stored
  profiles, and an explicit no-FPS-claims disclaimer.
* **Benchmarks** — integer, floating point, memory bandwidth and multi-core throughput workloads
  with real timing, local history, run-to-run comparison and honest "unsupported" reporting on
  single-core machines.
* **Storage** — volume table with usage meters, free-space and media-type findings, device
  model/serial/firmware where readable, and a read-only folder scan (depth/entry limited) reporting
  largest folders and files. Nothing is ever deleted.
* **Reports** — TXT and JSON diagnostic export into VYTRON's own folder, with clipboard copy and
  preview; reports are never transmitted.
* **Settings** — refresh interval, process visibility, change confirmation, data locations;
  persisted in SQLite and restored on start.
* **Packaging** — `Vytron-Setup-x64.exe` (NSIS, icon, version info, install directory, Start Menu,
  optional desktop shortcut, uninstaller), `vytron-0.1.0-amd64.deb`, `VYTRON-0.1.0-x86_64.AppImage`.
* **Project** — Apache-2.0 licence, documentation, third-party notices, GitHub Actions CI and
  release workflows.

### Notes

* Windows artefacts are cross-compiled from Linux and have not been executed on Windows in this
  release; see README → Known limitations.
* The Windows installer is per-user (`%LOCALAPPDATA%\Programs\VYTRON`) and does not request
  administrator rights; the application itself never requires elevation.
* No RPM package and no SMART health data in this release.

[Unreleased]: https://github.com/vytron-labs/vytron/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/vytron-labs/vytron/releases/tag/v0.2.0
[0.1.0]: https://github.com/vytron-labs/vytron/releases/tag/v0.1.0
