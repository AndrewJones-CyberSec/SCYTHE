//! Native linking and isolated execution. Never link into a user file directly.
use crate::{
    ast::{Program, Span},
    llvm,
};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

pub fn clang() -> OsString {
    if let Some(path) = std::env::var_os("SCYTHE_CLANG") {
        return path;
    }
    // A portable Windows installation can keep LLVM-MinGW beside Scythe.
    // Resolve it from this executable, independent of the source directory.
    #[cfg(windows)]
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
    {
        let bundled = dir.join("toolchain/bin/clang.exe");
        if bundled.is_file() {
            return bundled.into_os_string();
        }
    }
    if cfg!(windows) { "clang.exe" } else { "clang" }.into()
}

const TEST_DRIVER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/test_main.o"));
const COVERAGE_DRIVER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/coverage.o"));

pub struct Binary {
    _work: TempDir,
    pub path: PathBuf,
}

impl Binary {
    pub fn compile(
        program: &Program,
        source: &str,
        tests: bool,
        release: bool,
    ) -> io::Result<Self> {
        Self::link(
            &llvm::emit(program, source, tests),
            tests.then_some(TEST_DRIVER),
            release,
        )
    }

    fn link(ir: &str, test_driver: Option<&[u8]>, release: bool) -> io::Result<Self> {
        let work = tempfile::Builder::new().prefix("scythe-").tempdir()?;
        let executable = if cfg!(windows) { "app.exe" } else { "app" };
        let path = work.path().join(executable);
        fs::write(work.path().join("program.ll"), ir)?;
        fs::write(
            work.path().join("runtime.o"),
            include_bytes!(concat!(env!("OUT_DIR"), "/runtime.o")),
        )?;
        let mut args = Command::new(clang());
        args.arg(if release { "-O3" } else { "-O0" }).args([
            "-Wno-override-module",
            "program.ll",
            "runtime.o",
            "-o",
            executable,
        ]);
        if cfg!(target_os = "linux") {
            // LLVM may lower a floating remainder to fmod/fmodf.
            args.args(["-Wl,--gc-sections", "-lm"]);
        }
        if let Some(driver) = test_driver {
            fs::write(work.path().join("test_main.o"), driver)?;
            args.arg("test_main.o");
        }
        let output = args.current_dir(work.path()).output().map_err(|e| {
            let driver = clang();
            io::Error::new(e.kind(),format!("could not run {driver:?} ({e}). Install Clang 16+ or set SCYTHE_CLANG to its absolute path."))
        })?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "native build failed ({})\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        if !path.is_file() {
            return Err(io::Error::other("the linker produced no executable"));
        }
        Ok(Self { _work: work, path })
    }

    pub fn install(&self, target: &Path, source_path: &Path) -> io::Result<()> {
        // Never overwrite the source, a directory, or an output symlink.
        if let Ok(info) = target.symlink_metadata() {
            if !info.is_file() || target.canonicalize()? == source_path.canonicalize()? {
                return Err(io::Error::other(format!(
                    "refusing to overwrite {}",
                    target.display()
                )));
            }
            #[cfg(windows)]
            if !target
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                return Err(io::Error::other(format!(
                    "refusing to replace a non-executable file {}",
                    target.display()
                )));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if info.permissions().mode() & 0o111 == 0 {
                    return Err(io::Error::other(format!(
                        "refusing to replace non-executable file {}",
                        target.display()
                    )));
                }
            }
        }
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let staged = tempfile::NamedTempFile::new_in(parent)?;
        fs::copy(&self.path, staged.path())?;
        staged.persist(target).map_err(|e| e.error)?;
        Ok(())
    }
}

pub fn status_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

#[derive(Debug)]
pub struct Case {
    pub name: String,
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
    pub coverage: u64,
    pub cached: bool,
}
impl Case {
    pub fn json(&self) -> Value {
        json!({"name":self.name,"cached":self.cached,"ok":self.status==0,"status":self.status,
            "stdout":self.stdout,"stderr":self.stderr})
    }
}

#[derive(Debug)]
pub struct TestReport {
    pub cases: Vec<Case>,
}

impl TestReport {
    pub fn passed(&self) -> usize {
        self.cases.iter().filter(|c| c.status == 0).count()
    }
    pub fn ok(&self) -> bool {
        !self.cases.is_empty() && self.passed() == self.cases.len()
    }
    pub fn cached(&self) -> usize {
        self.cases.iter().filter(|c| c.cached).count()
    }
    pub fn json(&self) -> Value {
        json!({"cached":self.cached(),"executed":self.cases.len()-self.cached(),"passed":self.passed(),"failed":self.cases.len()-self.passed(),
            "tests":self.cases.iter().map(Case::json).collect::<Vec<_>>()})
    }
    pub fn render(&self) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        for case in &self.cases {
            if case.cached {
                let _ = writeln!(text, "PASS  {} (cached)", case.name);
            } else if case.status == 0 {
                let _ = writeln!(text, "PASS  {}", case.name);
            } else {
                let _ = writeln!(text, "FAIL  {} (exit {})", case.name, case.status);
                text.push_str(&case.stdout);
                text.push_str(&case.stderr);
            }
        }
        let _ = writeln!(
            text,
            "{} passed, {} failed",
            self.passed(),
            self.cases.len() - self.passed()
        );
        text
    }
}

pub fn tests(program: &Program, source: &str, release: bool) -> io::Result<TestReport> {
    run_tests(program, source, release, &[])
}

pub(crate) fn run_tests(
    program: &Program,
    source: &str,
    release: bool,
    probes: &[Span],
) -> io::Result<TestReport> {
    let mut report = TestReport { cases: vec![] };
    if program.tests.is_empty() {
        return Ok(report);
    }
    let binary = if probes.is_empty() {
        Binary::compile(program, source, true, release)?
    } else {
        Binary::link(
            &llvm::emit_probed(program, source, probes),
            Some(COVERAGE_DRIVER),
            release,
        )?
    };
    for (i, test) in program.tests.iter().enumerate() {
        let command = Command::new(&binary.path);
        report.cases.push(run_case(
            command,
            i,
            !probes.is_empty(),
            &test.name.text,
            Duration::from_secs(5),
        )?);
    }
    Ok(report)
}

const OUTPUT_LIMIT: u64 = 1024 * 1024;
fn capture(stream: impl Read) -> io::Result<Vec<u8>> {
    let mut data = vec![];
    stream.take(OUTPUT_LIMIT + 1).read_to_end(&mut data)?;
    Ok(data)
}

fn run_case(
    mut command: Command,
    index: usize,
    probed: bool,
    name: &str,
    timeout: Duration,
) -> io::Result<Case> {
    // One process per case isolates traps and mutable runtime state. Drain
    // both pipes concurrently so an output-heavy test can't block on a pipe.
    command.arg(index.to_string());
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let stdout = thread::spawn(move || capture(out));
    let stderr = thread::spawn(move || capture(err));
    let start = Instant::now();
    let mut status = loop {
        if let Some(exit) = child.try_wait()? {
            break status_code(exit);
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            child.wait()?;
            break 124;
        }
        thread::sleep(Duration::from_millis(1));
    };
    let out = stdout.join().unwrap()?;
    let err = stderr.join().unwrap()?;
    let mut stderr = String::from_utf8_lossy(&err).into_owned();
    if status == 124 {
        stderr.push_str("test timed out\n");
    }
    if out.len() as u64 > OUTPUT_LIMIT || err.len() as u64 > OUTPUT_LIMIT {
        status = 1;
        stderr.push_str("test exceeded the 1 MiB output limit\n");
    }
    let mut coverage = 0;
    if probed && status == 0 {
        coverage = stderr
            .strip_prefix("SCYTHE-COVERAGE:")
            .and_then(|s| s.trim_end().parse::<u64>().ok())
            .ok_or_else(|| {
                io::Error::other("missing or invalid coverage record from test runner")
            })?;
        stderr.clear();
    }
    Ok(Case {
        cached: false,
        coverage,
        name: name.into(),
        status,
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr,
    })
}
