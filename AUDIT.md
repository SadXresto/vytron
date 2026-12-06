# Application audit — VYTRON 0.2.0

Scope: the whole workspace at `53273c1` — `apps/desktop` and all twelve crates under `crates/`.
Audited on 2026-12-06 on Linux x86_64 with Rust 1.86, and **without** a display server or a Windows
host. This audits the code, not the shipped binaries: nothing here re-verifies the Windows
executables or pixel-level behaviour, which the README already lists as unverified.

## Method

1. Every source file in the workspace was read, including the Windows backend that cannot run in
   this environment.
2. The gates the project itself defines were run on the unmodified tree and then again after each
   change: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo test --workspace`.
3. The safety claims in `README.md` and `SECURITY.md` were checked against the code that is supposed
   to enforce them, not against the documentation.

## Baseline

The tree compiled cleanly and passed every gate before any change — the full test suite, clippy
with warnings denied, and formatting. The findings below are therefore behavioural, not build
failures, which is the useful outcome for a project that already gates on its own CI.

`cargo audit` (RustSec) against the committed `Cargo.lock`: **no vulnerable dependency** among the
325 crates. One warning: `pin-project-lite 0.2.18` has been yanked upstream. It is a transitive
dependency, not a vulnerability, and `cargo update -p pin-project-lite` moves to a current release;
the lockfile is left untouched here because a dependency bump deserves its own reviewed commit.

## Findings fixed

### 1. Linux memory usage counted cached pages twice (high impact)

`crates/vytron-linux/src/monitor.rs` computed available memory as
`MemAvailable + Buffers + Cached`. `MemAvailable` (kernel 3.14+) is *already* an estimate that
includes reclaimable page cache and buffers, so this counts the same memory twice. On any machine
that has been running long enough to accumulate page cache the sum exceeds `MemTotal`, the value is
clamped, and the Machine Monitor, Overview and every exported report showed **0% memory used** and
"all memory available" while the machine was actually under load.

The hardware-detection path (`crates/vytron-linux/src/hardware.rs`) already did this correctly, so
the two numbers the application displays could disagree with each other.

Fixed by using `MemAvailable` as the kernel reports it, with the `MemFree + Buffers + Cached`
reconstruction only as a fallback for kernels that do not export `MemAvailable`. The parser was
extracted from the `/proc` read so it can be tested without the host's own meminfo; three tests
cover the modern field, the old-kernel fallback and the missing-total case.

### 2. Per-process CPU share could exceed 100% (medium impact)

A process's CPU ticks were divided by the machine-wide tick delta without any bound. Those two
figures only cover the same window while the process table is being refreshed every tick, which
happens only on the System Monitor page. Returning to the page after a few minutes elsewhere
compared a multi-minute per-process window against a two-second machine window and reported values
in the thousands of percent.

The type's documented meaning is "share of total CPU capacity (all cores = 100%)", so the share is
now clamped to that range. Extracted as a pure function with tests.

### 3. Storage scanner walked pseudo-filesystems it promises to skip (medium impact)

The crate documentation and `README.md` state that `/proc`, `/sys` and `/dev` are skipped so a scan
cannot loop or stray outside the requested root, but `is_forbidden` was only consulted for the
*requested root*. A scan started at `/`, or at a home directory with something bind-mounted
underneath it, walked straight into `/proc`, read pseudo-files as if they were data, and burned the
entry budget there — producing an inflated total and a misleading "largest folders" list.

The check now applies to every directory the walker considers, at any depth.

### 4. A startup change could be applied without a journal entry (medium impact)

`vytron-optimizer` applies the platform change first and writes the journal row — the backup that
makes the change reversible — afterwards. If the database insert failed (disk full, locked file),
the autostart file had already been rewritten while the change journal stayed empty, leaving a
modification the application could no longer undo. That contradicts the project's own rule that
every change is journaled with a rollback payload.

The platform change is now reverted immediately when its journal row cannot be written, so a failure
leaves the system as it was. The remaining ordering window (a crash between the write and the
insert) is documented under "Accepted risks" below; closing it properly needs a two-phase
capture/journal/apply API in both platform backends.

## Finding 5 — storage scan walked every subtree twice (performance)

Totals were produced by one full traversal and the per-folder breakdown by a second traversal of the
same children, so every directory was read twice and the entry budget was charged twice. On the
mechanical disks this application is aimed at, that is close to a doubling of scan time for no extra
information. The scan now collects the root's own files and its child directories in one pass and
walks each child exactly once. A regression test pins the entry budget to a single charge.

## Accepted risks and recommendations

These are deliberate limitations or changes too large to make safely in an audit pass. None is a
regression; all are worth knowing.

* **The Windows backend has still never been executed.** DXGI, the storage IOCTLs, `StartupApproved`
  and the registry paths compile and cross-check in CI but have not run. This remains the largest
  risk in the project and only a Windows machine can retire it.
* **The interface has still not been seen.** Layout is proven by the headless tessellation test;
  contrast, spacing and pointer interaction are not.
* **Journal ordering window.** Between the platform write and the journal commit a crash can still
  leave an unrecorded change (see finding 4). A capture → journal → apply split in
  `vytron-linux`/`vytron-windows` would close it; it is a cross-crate change and was not attempted
  here.
* **Hard links are counted once per path**, so a folder total can exceed the space the data actually
  occupies. Reporting apparent size is a defensible choice, but it is a choice, and it deserves a
  line in the UI's scan result.
* **`MemAvailable`-style accounting has no equivalent on Windows**; the Windows sampler relies on
  `GlobalMemoryStatusEx`. That asymmetry is correct but means memory percentages are not strictly
  comparable between the two platforms.
* **Duplicate "no volumes" findings.** `vytron-hardware::notes` and `vytron-storage::insights` both
  emit a finding when no disk could be read, so a report can list it twice. Cosmetic.
* **No property/fuzz testing of the parsers.** The VDF reader, the `.desktop` rewriter and
  `/proc` parsers are the code most exposed to hostile or merely unusual input; they are covered by
  examples, not by generated input.
* **Yanked transitive crate.** `pin-project-lite 0.2.18` is yanked (no advisory attached). Run
  `cargo update -p pin-project-lite` and let CI prove the result.

## Result

Four behavioural defects fixed (one of them displaying the wrong number for the application's core
monitoring feature), one performance defect fixed, five new tests, no change to the public API or the
on-disk schema. Formatting, clippy with warnings denied and all 112 tests pass on the result.
