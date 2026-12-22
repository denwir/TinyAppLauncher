use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/AppLauncher.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-env-changed=PATH");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Cargo supplies an absolute crate path, so no filesystem canonicalization is needed.
    let ico =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("assets/AppLauncher.ico");
    let icon_path = ico
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");
    let rc = out.join("AppLauncher.rc");
    fs::write(&rc, format!("1 ICON \"{icon_path}\"\n")).unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    if msvc {
        let res = out.join("AppLauncher.res");
        let done = Command::new("rc.exe")
            .arg("/nologo")
            .arg(format!("/fo{}", res.display()))
            .arg(&rc)
            .status();
        if done.is_ok_and(|s| s.success()) {
            println!("cargo:rustc-link-arg-bin=AppLauncher={}", res.display());
        } else {
            println!("cargo:warning=rc.exe not found; in-window icon remains embedded, Explorer icon unavailable");
        }
    } else {
        println!("cargo:rerun-if-env-changed=WINDRES");
        let obj = out.join("AppLauncher.o");
        let compiler =
            env::var_os("WINDRES").unwrap_or_else(|| "x86_64-w64-mingw32-windres".into());
        if Command::new(compiler)
            .arg("-i")
            .arg(&rc)
            .arg("-o")
            .arg(&obj)
            .status()
            .is_ok_and(|s| s.success())
        {
            println!("cargo:rustc-link-arg-bin=AppLauncher={}", obj.display());
        } else {
            println!("cargo:warning=windres not found; in-window icon remains embedded, Explorer icon unavailable");
        }
    }
}
