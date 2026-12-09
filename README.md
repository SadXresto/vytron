# VYTRON

**Revive your hardware. Redefine your performance.**

VYTRON is a native desktop application for Windows and Linux that tells you what an older or
low-end computer actually is, shows you where its limits are, and offers a small number of
**safe, reversible** changes. It is written in Rust with `egui`/`eframe`, stores everything in a
local SQLite file, and touches the network only to read the public tweak library when you open
the Tweak Library page.

It is not a "PC cleaner", not a registry tweaker, and not a placebo dashboard. It does not promise
FPS gains, does not delete files, and does not disable your antivirus.

---

## What it does

| Module | State | What it actually does |
|---|---|---|
| **System intelligence** | Working | Reads CPU model, topology, clocks and caches, RAM and swap, OS/kernel, mounted volumes with real capacity and bus type, and GPUs with dedicated VRAM where the OS exposes it (DXGI on Windows, DRM sysfs on Linux). |
| **System monitoring** | Working | CPU utilisation from kernel counters, memory, swap, uptime, load average (Linux) and a process table with per-process CPU and RSS. Configurable 0.5–5 s sampling. |
| **Safe optimization** | Working | Analyses XDG autostart entries (Linux) and `HKCU` Run entries (Windows), classifies them, explains each one, and can disable/enable your own entries. Every change is journaled with a rollback snapshot. |
| **Gaming intelligence** | Working | Detects Steam libraries (`libraryfolders.vdf` + `appmanifest_*.acf`), Epic installs (Epic's own `LauncherInstalled.dat` on Windows, Legendary's `installed.json` on Linux), GOG installs (Galaxy registry keys on Windows, `~/GOG Games` manifests on Linux) and Linux `.desktop` entries in `Categories=Game`. Produces a hardware-tier assessment that names the measured bottleneck. |
| **Benchmarking** | Working | Four real workloads (integer, floating point, memory bandwidth, multi-core throughput) with timing, stored locally and compared with previous runs on the same machine. |
| **Storage intelligence** | Working | Volume usage, filesystem, NVMe/SATA/USB bus type and SSD-vs-HDD via the Windows seek-penalty IOCTL, device model/serial/firmware where readable, and a **read-only** folder-size scan with largest folders and files. |
| **Tweak Library** | Working | Browses the approved community tweaks from the VYTRON LABS library inside the app: search, read what a tweak changes, read its undo step, copy both, and open the tweak page to fork it, send a fix or request a purchase. The list is a public read-only JSON feed; publishing, forking and selling need an account on the library site. |
| **Reports** | Working | Generates a complete diagnostic report and exports it as TXT or JSON into VYTRON's own folder. Never uploaded. |
| **Settings** | Working | Refresh interval, process visibility, confirmation behaviour, data locations. Persisted in SQLite and restored on launch. |

### Explicit non-goals (and why)

* **No FPS measurement.** VYTRON cannot hook a game's swap chain, and reporting "FPS improved"
  without measurement would be dishonest. Compatibility output is labelled as heuristic.
* **No automatic file deletion.** Storage analysis reads metadata only.
* **No privileged helper or service.** SMART attributes and machine-wide startup entries are
  reported as unavailable/read-only instead of prompting for elevation on launch.
* **No registry "cleaning", driver installation, or service disabling.** These are the features
  that break machines.

---

## Install

### Windows (x64)

```
Vytron-Setup-x64.exe
```

The installer is **per-user**: it installs to `%LOCALAPPDATA%\Programs\VYTRON` and requests no
administrator rights, so there is no UAC prompt. It offers an install-directory choice, a Start Menu
shortcut (default) and an optional desktop shortcut, registers an uninstaller in Apps & Features,
and carries the VYTRON icon and version information. It refuses to run on non-x64 systems rather
than installing something untested.

User data lives in `%APPDATA%\VYTRON` and is intentionally **kept** on uninstall, so your change
journal and benchmark history survive reinstalls. Delete that folder to remove it.

> **Verified:** the Windows binary and installer are cross-compiled and their resources inspected.
> They have not been executed on a Windows machine in this build environment — see
> [Known limitations](#known-limitations).

### Linux (x86_64)

```
# Debian / Ubuntu
sudo apt install ./vytron-0.3.0-amd64.deb

# Any distribution, no installation needed
chmod +x VYTRON-0.3.0-x86_64.AppImage
./VYTRON-0.3.0-x86_64.AppImage
```

```
# Fedora / RHEL / openSUSE
sudo rpm -i vytron-0.3.0-1.x86_64.rpm
```

The RPM is a plain single-binary package: no service, no scriptlets and nothing created outside
your home directory.

User data lives in `$XDG_DATA_HOME/vytron` (usually `~/.local/share/vytron`).

### Requirements at runtime

A GPU/driver capable of OpenGL 3.3 (or a working software rasteriser such as Mesa's `llvmpipe`)
and X11 or Wayland. VYTRON is a single process: no daemon, no service, no tray agent.

---

## Build from source

Requires Rust 1.85 or newer. On Linux, a working GPU stack is only needed to *run*, not to build.

```bash
git clone https://github.com/vytron-labs/vytron
cd vytron

# Linux
cargo build --release -p vytron-desktop
./target/release/vytron

# Tests (no display needed)
cargo test --workspace
```

### Windows build

Native (MSVC):

```powershell
cargo build --release -p vytron-desktop
# then compile packaging/windows/vytron.nsi with NSIS 3.x
```

Cross-compile from Linux (what this repository's release script does):

```bash
sudo apt install gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64 \
                 mingw-w64-x86-64-dev nsis nsis-common
rustup target add x86_64-pc-windows-gnu
scripts/build-windows-installer.sh
```

### Linux packages

```bash
scripts/package-linux.sh            # DEB always, AppImage when appimagetool is installed
scripts/package-rpm.sh              # RPM (needs rpmbuild)
```

Artifacts land in `dist/`.

---

## Testing

```bash
cargo test --workspace      # 100+ unit/integration tests
cargo clippy --workspace --all-targets
cargo fmt --check
```

What the suite covers:

* formatting, time and file-size helpers, VDF/ACF parsing, domain-type invariants
* limitation analysis and hardware verdict rules (pure functions over synthetic snapshots)
* SQLite schema, settings round-trip, change journal, benchmark and profile storage
* optimizer safety rules, protection of security/driver/input entries, journaling
* `.desktop` rewriting and byte-exact restoration, path-escape refusal
* storage scanning (real temporary trees), refusal of `/proc`-style pseudo filesystems
* benchmark workloads produce positive, repeatable scores
* library parsing, URLs, price labels and the 1.5% commission (`crates/vytron-community`)
* **headless UI render of all eleven pages** (`apps/desktop/tests/ui_headless.rs`): egui performs
  its real layout pass and tessellation for every page, so layout panics, id collisions and missing
  labels fail the test on machines without a display server.

What is *not* verified here: pixels on screen, Windows runtime behaviour, GPU rendering, and
interaction flows driven by a real mouse and keyboard.

---

## Architecture

```
apps/desktop          egui/eframe interface — renders state, performs no system I/O itself
crates/vytron-core    application state, settings, report generation, orchestration
crates/vytron-hardware  detection facade + rule-based limitation analysis
crates/vytron-linux   Linux backend: /proc, /sys, statvfs, XDG autostart, systemd, Steam
crates/vytron-windows Windows backend: Win32 APIs, registry, StartupApproved, Steam
crates/vytron-monitor live sampling engine with bounded history
crates/vytron-optimizer startup analysis, protection rules, journaled changes, rollback
crates/vytron-gaming  game detection, compatibility heuristics, local profiles
crates/vytron-benchmark  real workloads, local history, run comparison
crates/vytron-storage read-only folder scanning and storage findings
crates/vytron-database   SQLite persistence (settings, journal, benchmarks, profiles)
crates/vytron-common  shared domain types, errors, formatting, logging, VDF parser
crates/vytron-community  read-only client for the public tweak library (the only network code)
```

Design rules that are enforced in code, not just documented:

1. **Platform separation.** Only `vytron-linux`/`vytron-windows` call the operating system.
   `vytron-hardware` decides *what* to measure; the backends decide *how*.
2. **Missing data stays missing.** Every optional field means "the platform did not report it".
   There is no fallback placeholder hardware data anywhere in the codebase.
3. **Changes are journaled before they are written**, with a JSON snapshot that the rollback path
   consumes. Startup toggles refuse paths outside the user's own autostart directory.
4. **No placeholders in the UI.** Buttons either perform a real action or are absent; unavailable
   capability is shown as unavailable.

### Data locations

| Platform | Path |
|---|---|
| Linux | `$XDG_DATA_HOME/vytron` (default `~/.local/share/vytron`) |
| Windows | `%APPDATA%\VYTRON` |

Contents: `vytron.sqlite` (settings, journal, benchmarks, profiles), `logs/vytron.log`,
`exports/` (reports you asked for).

---

## Privacy and safety

* **Read-only network.** One HTTPS client, one host (`vytron-tr7g7j.freebuff.site`), one purpose:
  the public list of approved tweaks. No update check, no analytics, no uploads. Set
  `VYTRON_LIBRARY_OFFLINE=1` to keep the app fully offline.
* **No account, no telemetry.** `telemetry_enabled` exists in settings and is forced to `false`.
* **No personal files.** Storage analysis sums `metadata().len()`; it never opens file contents.
* **Least privilege.** VYTRON runs unprivileged. It never asks for elevation; operations that need
  it are either excluded or reported as unavailable.
* **Nothing runs by itself.** No scheduled tasks, no daemon, no autostart entry is created by the
  installer or the application.
* **No arbitrary commands.** VYTRON does not execute shell strings from startup entries, game
  manifests or any external source.

Full policy: [SECURITY.md](SECURITY.md).

---

## Known limitations

These are real, deliberate boundaries of the 0.3.0 release:

* **Windows runtime remains untested by the maintainers.** The x64 binary and installer are
  cross-compiled with mingw-w64 and their PE resources, subsystem and installer payload are
  verified by inspection, but no Windows machine or VM was available to execute them. Every
  Windows-specific code path (DXGI, storage IOCTLs, registry, StartupApproved) is therefore
  compiled and reviewed, not run.
* **The interface has not been seen on screen.** There is no display server in the build
  environment. Layout is verified by egui's real layout and tessellation pass over all eleven pages
  (`apps/desktop/tests/ui_headless.rs`); pixel-level appearance and pointer interaction are not
  verified.
* **The library is read-only in the app.** Publishing, forking, sending a fix and buying need an
  account, so they open the library site in your browser. The app does not hold a session.
* **Payment is not connected.** A paid tweak records a purchase request; no money moves until a
  payment provider is added.
* **Driver versions and some VRAM figures are unavailable.** DXGI reports dedicated video memory
  for real adapters; software adapters are filtered out and integrated GPUs report no dedicated
  VRAM. Driver version strings are not read on either platform yet.
* **No SMART health data.** It requires root/administrator; VYTRON reports device model, serial and
  firmware on Linux and marks health "unavailable" instead of guessing.
* **Storage media on Windows depends on the driver answering the IOCTL.** NVMe/SATA/USB comes from
  `StorageDeviceProperty`; SSD-vs-HDD comes from `StorageDeviceSeekPenaltyProperty`. If a driver
  refuses, the volume shows "Unknown" rather than a guess.
* **Startup management scope.** Linux: only `~/.config/autostart` `.desktop` files. Windows: only
  `HKCU\…\Run` (via `StartupApproved`). System-wide and service entries are read-only by design.
* **systemd units are listed, not toggled** — doing it correctly needs the user session manager.
* **Game detection does not cover Battle.net, Ubisoft Connect or Amazon Games**, and Epic/GOG
  discovery only finds installs that those launchers recorded locally. Games that exist only in an
  online account are not guessed at.
* **Game profiles are advisory.** VYTRON stores settings suggestions; it does not rewrite game
  configuration files.
* **Benchmarks are only comparable with themselves.** There is no cross-machine score database.
* **Packages are unsigned.** No code-signing certificate is available, so Windows SmartScreen and
  RPM signature verification will warn until the project is signed.

## 0.2.0 validation results

Measured in this build environment (Ubuntu 24.04 container, x86_64, 2 vCPU), reproducible with
`cargo run --release -p vytron-core --example startup_probe`:

| Metric | Before 0.2.0 | 0.2.0 |
|---|---|---|
| Start-up work blocking the window | hardware + startup analysis + game scan | hardware only (`bootstrap_ms` 8–13 ms) |
| Startup/game scan | on the UI thread | worker thread (`extended_scan_ms`, filled in after the window appears) |
| Monitoring sample, non-monitor pages | full scan incl. process table (1.7–4.9 ms) | shallow sample (0.16–0.21 ms, ~10–30× cheaper) |
| Monitoring sample, Monitor page | full scan | full scan (unchanged, the table is the point of the page) |
| Minimised window | sampled at the normal interval | one tick every 5 s |
| Device health (Storage page) | re-read on every repaint | read once and cached |
| Duplicate samples at start-up | two | one |

Correctness fixes in this release: a bogus registry-based filesystem lookup on Windows (now
`GetVolumeInformationW`), a storage scan that could start twice from one click, a startup scan that
could run concurrently with itself, and a `Cargo.toml` version still reporting 0.1.0.

## License

Apache-2.0 — see [LICENSE](LICENSE).

Typography: **Space Grotesk**, **Inter** and **JetBrains Mono**, all under the SIL Open Font
License 1.1 (see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)).

VYTRON LABS is not affiliated with any hardware vendor. Hardware and game names are shown only as
detected on your own machine.
