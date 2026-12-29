use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Give cargo run, the installer and the portable build the same Explorer icon.
    let resources = "../../packaging/windows";
    println!("cargo::rerun-if-changed={resources}/GNSScope.rc");
    println!("cargo::rerun-if-changed={resources}/GNSScope.ico");
    println!("cargo::rerun-if-env-changed=RC");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let compiler = env::var_os("RC").map(Command::new);
    let (mut rc, resource) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Restoring the tracking view in Rune's headless host exceeds MSVC's
        // default 1 MiB main stack. Reserve 8 MiB and keep demand commitment.
        println!("cargo::rustc-link-arg-bin=gnsscope=/STACK:8388608");
        // rc.exe belongs to the Windows SDK, outside the MSVC compiler directory.
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        let mut rc = compiler
            .or_else(|| {
                find_msvc_tools::find_windows_sdk(&arch)?
                    .path()
                    .map(|dir| dir.join("rc.exe"))
                    .find(|path| path.is_file())
                    .map(Command::new)
            })
            .unwrap_or_else(|| Command::new("rc.exe"));
        let res = out.join("GNSScope.res");
        rc.args(["/nologo", "/fo"]).arg(&res).arg("GNSScope.rc");
        (rc, res)
    } else {
        let mut rc = compiler.unwrap_or_else(|| Command::new("windres"));
        let obj = out.join("GNSScope.o");
        rc.args(["-i", "GNSScope.rc", "-O", "coff", "-o"]).arg(&obj);
        (rc, obj)
    };
    let status = rc
        .current_dir(resources)
        .status()
        .expect("Windows resource compiler not found. Install the Windows SDK or set RC");
    assert!(status.success(), "failed to compile GNSScope.rc: {status}");
    println!("cargo::rustc-link-arg-bin=gnsscope={}", resource.display());
}
