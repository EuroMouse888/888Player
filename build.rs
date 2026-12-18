use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/app.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("assets/icons/app.ico");
    let script = out.join("player888.rc");
    let resource = out.join("player888.res");
    fs::copy(icon, out.join("player.ico")).expect("copy application icon");
    fs::write(&script, "1 ICON \"player.ico\"\n").unwrap();
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let compiler = fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(compiler)
        .current_dir(&out)
        .args(["/nologo", "/fo", "player888.res", "player888.rc"])
        .status()
        .expect("Windows SDK resource compiler");
    assert!(status.success(), "Could not embed application icon");
    println!("cargo:rustc-link-arg-bins={}", resource.display());
}
