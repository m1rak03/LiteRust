use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=RUSTC");
    println!("cargo:rerun-if-changed=packaging/windows-compatibility.manifest");
    // Both the normal MSVC release binary and the hosted browser conformance
    // gate use this exact linker input. Do not override the linker's ordinary
    // UAC or other generated application metadata. Check target, not host.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
        && env::var_os("CARGO_FEATURE_DESKTOP").is_some()
    {
        let path = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"))
            .join("packaging/windows-compatibility.manifest");
        assert!(
            path.is_absolute() && path.is_file(),
            "missing Windows compatibility manifest"
        );
        println!("cargo:rustc-link-arg-bin=literust-browser=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=literust-browser=/MANIFESTINPUT:{}",
            path.to_str().expect("manifest path not UTF-8")
        );
    }
    let version = env::var_os("RUSTC")
        .and_then(|rustc| Command::new(rustc).arg("--version").output().ok())
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok());
    println!(
        "cargo:rustc-env=LITERUST_BUILD_RUST={}",
        version
            .as_deref()
            .and_then(|value| value.lines().next())
            .unwrap_or("unknown")
    );
}
