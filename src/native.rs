//! Native linking and isolated execution. Never link into a user file directly.
use crate::{ast::Program, llvm};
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
    std::env::var_os("SCYTHE_CLANG").unwrap_or_else(|| "clang".into())
}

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
        let work = tempfile::Builder::new().prefix("scythe-").tempdir()?;
        let path = work.path().join("app");
        fs::write(
            work.path().join("program.ll"),
            llvm::emit(program, source, tests),
        )?;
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
            "app",
        ]);
        if cfg!(target_os = "linux") {
            args.arg("-Wl,--gc-sections");
        }
        if tests {
            fs::write(
                work.path().join("test_main.o"),
                include_bytes!(concat!(env!("OUT_DIR"), "/test_main.o")),
            )?;
            args.arg("test_main.o");
        }
        let output=args.current_dir(work.path()).output().map_err(|e| io::Error::new(e.kind(),
            format!("could not run {:?} ({e}). Install Clang 16+ or set SCYTHE_CLANG to its absolute path.",clang())))?;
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
}
impl Case {
    pub fn json(&self) -> Value {
        json!({"name":self.name,"ok":self.status==0,"status":self.status,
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
    pub fn json(&self) -> Value {
        json!({"passed":self.passed(),"failed":self.cases.len()-self.passed(),
            "tests":self.cases.iter().map(Case::json).collect::<Vec<_>>()})
    }
    pub fn render(&self) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        for case in &self.cases {
            if case.status == 0 {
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
    let mut report = TestReport { cases: vec![] };
    if program.tests.is_empty() {
        return Ok(report);
    }
    let binary = Binary::compile(program, source, true, release)?;
    for (i, test) in program.tests.iter().enumerate() {
        let command = Command::new(&binary.path);
        report.cases.push(run_case(
            command,
            i,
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

fn run_case(mut command: Command, index: usize, name: &str, timeout: Duration) -> io::Result<Case> {
    // One process per case isolates traps and mutable runtime state. Drain
    // both pipes concurrently so an output-heavy test can't block on a pipe.
    let mut child = command
        .arg(index.to_string())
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
    Ok(Case {
        name: name.into(),
        status,
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr,
    })
}
