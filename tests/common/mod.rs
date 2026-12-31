use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::{fs, io::Write};
use tempfile::TempDir;

pub struct Fixture {
    pub dir: PathBuf,
    pub cache: TempDir,
    _root: TempDir,
    pub file: PathBuf,
}

impl Fixture {
    pub fn new(src: &str) -> Self {
        let root = tempfile::Builder::new()
            .prefix("scythe test ")
            .tempdir()
            .unwrap();
        let dir = root.path().to_owned();
        let cache = tempfile::tempdir().unwrap();
        let file = dir.join("demo.scy");
        fs::write(&file, src).unwrap();
        Self {
            dir,
            file,
            cache,
            _root: root,
        }
    }
    pub fn cli(&self, command: &str, args: &[&str]) -> Output {
        self.with_input(command, args, "")
    }
    pub fn with_input(&self, command: &str, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_scythe"))
            .current_dir(&self.dir)
            .env("XDG_CACHE_HOME", self.cache.path())
            .arg(command)
            .arg(&self.file)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
}
pub fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}
