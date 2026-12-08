// Embeds pebbly.manifest: Windows 10/11 support (needed for layered child windows) and
// Per-Monitor v2 DPI awareness. Embeds the icon (assets/pebbly.ico). The settings window's Slint
// UI compiles in its own crate (ui/).
//
// Both are copied into OUT_DIR and linked from there: checkouts that share a target dir (the
// main one and its worktrees) share this script's output too, and a path into a checkout that
// is gone breaks every link after it. They share the compiled script as well (its hash doesn't
// hold the checkout's path), so the checkout is read from the environment when the script runs:
// `env!` would keep the one it was compiled in, and a worktree would get the main checkout's
// manifest and icon, and watch the main checkout's files for changes.
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    println!("cargo:rerun-if-changed=pebbly.manifest");
    let manifest = out.join("pebbly.manifest");
    std::fs::copy(root.join("pebbly.manifest"), &manifest).expect("pebbly.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    embed_icon(&root.join("assets").join("pebbly.ico"), &out);
}

/// Compiles a one-line resource script with the Windows SDK's rc.exe and links it into every
/// exe; without the SDK the exes keep Windows' default icon (a warning, not an error).
fn embed_icon(source: &Path, out: &Path) {
    println!("cargo:rerun-if-changed={}", source.display());
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe (Windows SDK) not found: the exes keep the default icon");
        return;
    };
    let ico = out.join("pebbly.ico");
    std::fs::copy(source, &ico).expect("pebbly.ico");
    let script = out.join("pebbly.rc");
    let path = ico.display().to_string().replace('\\', "\\\\");
    std::fs::write(&script, format!("1 ICON \"{path}\"\n")).expect("pebbly.rc");
    let res = out.join("pebbly.res");
    let built = Command::new(rc).arg("/nologo").arg("/fo").arg(&res).arg(&script).status().is_ok_and(|s| s.success());
    if built {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=rc.exe failed: the exes keep the default icon");
    }
}

/// The newest Windows 10/11 SDK's x64 rc.exe.
fn find_rc() -> Option<PathBuf> {
    let bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(bin)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.exists())
        .collect();
    found.sort();
    found.pop()
}
