# Security policy

## Supported versions

| Version | Supported |
|---|---|
| 0.1.x | Yes |

## Reporting a vulnerability

Do **not** open a public issue for a vulnerability. Use GitHub's private "Report a vulnerability"
advisory on the repository, or email `security@vytron.invalid` with:

* the VYTRON version and platform,
* a description of the impact,
* reproduction steps,
* whether elevation, network access or physical access is required.

You will get an acknowledgement within seven days. Please allow a coordinated disclosure window
before publishing details.

## Threat model

VYTRON is a local, unprivileged, offline desktop application. Its attack surface is deliberately
small:

| Surface | Current design |
|---|---|
| Network | None. No HTTP client, no DNS, no update check. |
| Privileges | Never elevates. No service, driver, kernel component or privileged helper. |
| Untrusted input | Startup `.desktop` files, `libraryfolders.vdf`/`*.acf`, filesystem metadata. All are parsed with bounded, panic-free parsers. |
| Command execution | None. VYTRON never runs shell strings, never `exec`s a startup command, never installs packages. |
| File writes | Only (a) the user's own `~/.config/autostart/*.desktop` when the user toggles an entry — restricted to that directory by canonicalised path check — (b) the `StartupApproved` value for a `HKCU` Run entry, and (c) VYTRON's own data directory (database, logs, exports). |
| Personal data | None collected. Reports contain hardware and software facts only. |
| Persistence | No autostart entry, scheduled task or daemon is created by the application or installer. |

### Deliberate limitations that are security features

* Startup entries marked as security software, drivers, input methods or system services are
  refused, both in the analyzer and again in the platform layer.
* Startup changes require an exact, re-read match of the registry value / canonical autostart path;
  stale UI state cannot be used to modify something else.
* Reports require an explicit export action; nothing is transmitted.

## Cryptography

VYTRON performs no cryptography and stores no secrets. The local SQLite database contains hardware
facts, preferences and change journal entries only.

## Dependencies

Dependencies are pinned in `Cargo.lock`. Security-relevant ones are intentionally few:
`eframe`/`egui` (UI), `rusqlite` (SQLite, bundled), `serde`/`serde_json`, `libc` on Linux,
`windows`/`winreg` on Windows. `cargo audit` is run before releases.

## What is out of scope

* Vulnerabilities that require running VYTRON with administrator/root rights.
* Incorrect values produced by the operating system's own APIs.
* Social engineering of the user to disable their own security software (VYTRON refuses to do so,
  but a user with admin rights can always act outside the application).
