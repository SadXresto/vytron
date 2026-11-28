# Third-party notices

VYTRON itself is licensed under the Apache License 2.0 (see [LICENSE](LICENSE)).
It bundles the following third-party works.

## Fonts (SIL Open Font License 1.1)

The following font files are embedded in the application binary (`assets/fonts/`) and are
distributed under the SIL Open Font License, Version 1.1.

| Font | Copyright |
|---|---|
| Space Grotesk | Copyright 2018 The Space Grotesk Project Authors (https://github.com/floriankarsten/space-grotesk) |
| Inter | Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter) |
| JetBrains Mono | Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono) |

The variable font sources were obtained from the Google Fonts repository and instantiated to the
static weights VYTRON uses (see `assets/fonts/`, generated with fontTools). The licence text is
available at <https://openfontlicense.org/>.

The OFL permits bundling and redistribution of the fonts with software. The fonts are not sold
separately, and Reserved Font Names are not modified into new names by this project.

## Rust crates

The dependency tree is pinned in `Cargo.lock`. Direct dependencies at this release:

| Crate | Licence | Purpose |
|---|---|---|
| `eframe` / `egui` / `epaint` | MIT OR Apache-2.0 | Native window, layout and rendering |
| `rusqlite` | MIT | SQLite bindings |
| `libsqlite3-sys` (bundled SQLite) | MIT | Embedded SQLite engine (public domain SQLite) |
| `serde`, `serde_json` | MIT OR Apache-2.0 | Report/profile/journal serialisation |
| `libc` | MIT OR Apache-2.0 | `statvfs`, `sysconf`, `getuid` on Linux |
| `windows` | MIT OR Apache-2.0 | Win32 API bindings |
| `winreg` | MIT | Registry access on Windows |

Transitive dependencies (winit, glutin, glow, ab_glyph, hashlink, etc.) carry MIT, Apache-2.0,
BSD-2-Clause, BSD-3-Clause, ISC or Zlib licences. Run `cargo deny check licenses` or
`cargo license` for a generated, up-to-date inventory.

## Names and trademarks

Hardware vendor names (Intel, AMD, NVIDIA, …), operating system names (Windows, Linux and
distribution names) and game titles are the trademarks of their respective owners. VYTRON displays
them only as detected on the user's own machine and is not affiliated with, endorsed by or
sponsored by any of them.
