//! Compila a captura do som do Mac (captura.m, ScreenCaptureKit) e junta ao programa.
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app/captura.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let obj = out.join("captura.o");
    let ok = Command::new("clang")
        .args(["-c", "-O2", "-Wall", "-fobjc-arc", "-mmacosx-version-min=13.0", "app/captura.m", "-o"])
        .arg(&obj)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "nao consegui compilar app/captura.m");
    let lib = out.join("libaoipcaptura.a");
    let _ = std::fs::remove_file(&lib);
    let ok = Command::new("ar").arg("rcs").arg(&lib).arg(&obj).status().map(|s| s.success()).unwrap_or(false);
    assert!(ok, "nao consegui montar libaoipcaptura.a");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=aoipcaptura");
    for f in ["Foundation", "CoreMedia", "CoreAudio", "CoreGraphics"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
    println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    println!("cargo:rustc-link-lib=objc");
}
