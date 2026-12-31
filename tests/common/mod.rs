use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, io::Write};

pub struct Fixture {
    pub dir: PathBuf,
    pub file: PathBuf,
}

impl Fixture {
    pub fn new(src: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("scythe test {}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("demo.scy");
        fs::write(&file, src).unwrap();
        Self { dir, file }
    }
    pub fn cli(&self, command: &str, args: &[&str]) -> Output {
        self.with_input(command, args, "")
    }
    pub fn with_input(&self, command: &str, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_scythe"))
            .current_dir(&self.dir)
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
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
pub fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}
