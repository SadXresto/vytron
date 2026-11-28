# Contributing to VYTRON

Thanks for helping. VYTRON targets old machines, so the bar for new code is: **does this make the
application more useful without making it heavier, riskier or less honest?**

## Ground rules

1. **No fake data.** Never add a default/placeholder hardware value, a synthetic benchmark score or
   a simulated "optimization result". If a platform cannot provide data, add a `None`, a
   `HealthStatus::Unavailable(reason)` or a capability flag.
2. **No unrequested privileges.** New features must work unprivileged or be reported as
   unavailable. Elevation prompts on startup are rejected in review.
3. **Reversible or explained.** Any change to the user's system needs a journal entry with a
   rollback payload, or it does not ship.
4. **Platform code stays in platform crates.** `vytron-common`, `vytron-core` and the analysis
   crates must stay OS-agnostic so they remain testable everywhere.
5. **No new dependency without justification.** Prefer the standard library. A dependency must
   earn its place in binary size, supply-chain risk and build time.

## Development setup

```bash
rustup toolchain install stable
cargo build --workspace
cargo test --workspace
```

Linux runtime needs an OpenGL 3.3 capable driver (Mesa works). To build and test only, no display
is required.

Cross-compiling Windows from Linux:

```bash
sudo apt install gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64 mingw-w64-x86-64-dev nsis nsis-common
rustup target add x86_64-pc-windows-gnu
cargo check --target x86_64-pc-windows-gnu -p vytron-desktop
```

## Before opening a pull request

```bash
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

Also please:

* add unit tests for analysis logic (they run without hardware and without a display);
* keep the headless UI test green (`cargo test -p vytron-desktop`);
* update `CHANGELOG.md` under `Unreleased` when behaviour changes;
* note any limitation you could not verify in the PR description — "untested on Windows" is an
  acceptable and useful statement, an unproven claim is not.

## Adding a platform backend

1. Implement the `PlatformMonitor` trait from `vytron-common` in a new crate.
2. Provide `hardware::detect()`, `startup::entries()` (plus `set_enabled`/`restore` when
   manageable), `gaming::detect()` and `hardware::storage_health()`.
3. Register the crate behind `cfg(target_os = …)` in `vytron-hardware` and `vytron-monitor`.
4. Set capability flags truthfully; the UI derives "unavailable" states from them.
5. Add the target to `rust-toolchain` documentation and to the CI matrix.

## Reporting issues

Include VYTRON's diagnostic report (`Reports → Export TXT`) if you are comfortable sharing it. It
contains hardware and software information about your machine but no personal files or identifiers.
Review the preview before attaching it.

## Code of conduct

Be technical, be kind. Disagreement about a measurement or a safety rule is welcome; dismissing
someone's hardware as "too old to matter" is not — that hardware is the product.
