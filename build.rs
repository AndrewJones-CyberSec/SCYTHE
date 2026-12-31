//! Build the tiny host runtime once, then embed its object files in scythe.
//! A normal scythe invocation needs LLVM's driver and linker but no C sources.
use std::{env, path::PathBuf, process::Command};

fn main() {
    assert_eq!(
        env::var("HOST"),
        env::var("TARGET"),
        "Only native host builds are supported"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=CC");
    for name in ["runtime", "test_main", "coverage"] {
        let source = if name == "coverage" {
            "test_main"
        } else {
            name
        };
        let path = format!("runtime/{source}.c");
        println!("cargo:rerun-if-changed={path}");
        let mut cc = Command::new(env::var_os("CC").unwrap_or_else(|| "cc".into()));
        if name == "coverage" {
            cc.arg("-DSCYTHE_COVERAGE");
        }
        let status = cc
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-O2",
                "-fPIC",
                "-ffunction-sections",
                "-fdata-sections",
                "-c",
                &path,
                "-o",
            ])
            .arg(out.join(format!("{name}.o")))
            .status()
            .expect("a host C compiler (cc) is required");
        assert!(status.success(), "failed to build {path}");
    }
}
