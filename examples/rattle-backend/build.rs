use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "linux" {
        return;
    }

    let stub_c = PathBuf::from("stub/backend_stub.c");
    let obj = out_dir.join("backend_stub.o");
    let lib = out_dir.join("libbackend_stub.a");

    println!("cargo:rerun-if-changed={}", stub_c.display());
    println!("cargo:rerun-if-changed=../../abi/rattlekit.h");

    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let status = Command::new(&cc)
        .args(["-O2", "-Wall", "-Wextra", "-c"])
        .arg(&stub_c)
        .arg("-o")
        .arg(&obj)
        .status()
        .expect("failed to run C compiler");
    assert!(status.success(), "C compiler failed");

    let status = Command::new("ar")
        .args(["rcs"])
        .arg(&lib)
        .arg(&obj)
        .status()
        .expect("failed to run ar");
    assert!(status.success(), "ar failed");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=backend_stub");
}
