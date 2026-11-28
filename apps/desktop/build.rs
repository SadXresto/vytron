//! Embed the Windows icon and VERSIONINFO block.
//!
//! The checked-in `assets/windows/vytron.rc` is a template: the version numbers
//! come from `CARGO_PKG_VERSION` and the icon path is made absolute, so the
//! executable can never report a version different from `Cargo.toml`.
//!
//! Works with three toolchains:
//!
//! * `windres` from MinGW (native Windows GNU builds and cross builds)
//! * `rc.exe` from the Windows SDK (MSVC builds)
//! * no toolchain at all — the build continues with a warning, so `cargo check`
//!   and non-packaging workflows still work.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `1.2.3` → (`1,2,3,0`, `1.2.3.0`), the two forms VERSIONINFO needs.
fn version_forms(version: &str) -> (String, String) {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut parts: Vec<u64> = core
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    while parts.len() < 4 {
        parts.push(0);
    }
    parts.truncate(4);
    let csv = parts
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let dotted = parts
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(".");
    (csv, dotted)
}

fn generated_rc(out_dir: &Path, template: &Path, icon: &Path, version: &str) -> PathBuf {
    let text = std::fs::read_to_string(template).expect("read rc template");
    let (csv, dotted) = version_forms(version);
    // rc.exe and windres both accept absolute paths; use the native separator
    // so MSVC's preprocessor does not eat backslashes.
    let icon_path = icon.display().to_string().replace('\\', "/");
    let text = text
        .replace("@VERSION_CSV@", &csv)
        .replace("@VERSION_DOTTED@", &dotted)
        .replace("@ICON_PATH@", &icon_path);
    // Guard against a future template edit leaving a placeholder behind.
    for placeholder in ["@VERSION_CSV@", "@VERSION_DOTTED@", "@ICON_PATH@"] {
        assert!(
            !text.contains(placeholder),
            "unsubstituted placeholder {placeholder} left in the generated resource script"
        );
    }
    let path = out_dir.join("vytron-generated.rc");
    std::fs::write(&path, text).expect("write generated rc");
    path
}

fn main() {
    println!("cargo:rerun-if-changed=../../assets/windows/vytron.rc");
    println!("cargo:rerun-if-changed=../../assets/windows/vytron.ico");
    // The version is baked into the binary, so re-run when it changes.
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let target = std::env::var("TARGET").unwrap_or_default();
    let gnu = target.contains("windows-gnu");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("MANIFEST_DIR"));
    let assets = manifest_dir.join("../../assets/windows");
    let template = assets.join("vytron.rc");
    let icon = assets.join("vytron.ico");
    // A missing icon must not silently produce a version-less binary.
    if !template.exists() || !icon.exists() {
        println!("cargo:warning=Windows resources not found; building without icon/version info");
        return;
    }
    let rc_file = generated_rc(&out_dir, &template, &icon, &version);

    if gnu {
        let obj = out_dir.join("vytron-resource.o");
        // Try the usual names for the resource compiler, in order. The GNU
        // target uses the mingw triplet; llvm-mingw ships `llvm-windres`.
        let candidates = [
            std::env::var("WINDRES").ok(),
            Some("x86_64-w64-mingw32-windres".to_string()),
            Some("aarch64-w64-mingw32-windres".to_string()),
            Some("llvm-windres".to_string()),
            Some("windres".to_string()),
        ];
        let windres = candidates.into_iter().flatten().find(|candidate| {
            Command::new(candidate)
                .arg("--version")
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false)
        });
        if let Some(windres) = windres {
            let status = Command::new(&windres)
                .arg("-i")
                .arg(&rc_file)
                .arg("-o")
                .arg(&obj)
                .arg("--output-format=coff")
                .status();
            if matches!(status, Ok(status) if status.success()) {
                println!("cargo:rustc-link-arg={}", obj.display());
                return;
            }
        }
        println!("cargo:warning=windres not found; building without the Windows icon resource");
    } else {
        // MSVC path: rc.exe produces a .res file that the linker accepts.
        let res = out_dir.join("vytron-resource.res");
        let status = Command::new("rc.exe")
            .arg(format!("/fo{}", res.display()))
            .arg(&rc_file)
            .status();
        if matches!(status, Ok(status) if status.success()) {
            println!("cargo:rustc-link-arg={}", res.display());
            return;
        }
        println!("cargo:warning=rc.exe not found; building without the Windows icon resource");
    }
}
