//! Build the tiny host runtime once, then embed its object files in scythe.
//! A normal scythe invocation needs LLVM's driver and linker but no C sources.
use std::{env, path::PathBuf, process::Command};

fn main() {
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let compiler = env::var_os("CC");
    assert!(
        env::var("HOST") == env::var("TARGET") || (windows && compiler.is_some()),
        "Cross builds require a Windows target and CC set to its C compiler"
    );
    let compiler = compiler.unwrap_or_else(|| if windows { "clang" } else { "cc" }.into());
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
        let mut cc = Command::new(&compiler);
        if !windows {
            cc.arg("-fPIC");
        }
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
                "-ffunction-sections",
                "-fdata-sections",
                "-c",
                &path,
                "-o",
            ])
            .arg(out.join(format!("{name}.o")))
            .status()
            .unwrap_or_else(|error| panic!("could not run {compiler:?} for {path}: {error}"));
        assert!(status.success(), "failed to build {path}");
    }
}
