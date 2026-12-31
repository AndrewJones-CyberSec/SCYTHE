use scythe::{
    analyze, check,
    diagnostic::{visible, Diagnostic},
    native::{self, Binary},
    reaper,
};
use serde_json::{json, Value};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = "Scythe — native compiler and test runner

  scythe check FILE.scy                  Check names and types without linking
  scythe build FILE.scy [-o PATH]        Write a native program (default build/NAME)
  scythe run FILE.scy                    Compile and run the program
  scythe test FILE.scy                   Run named tests in separate processes
  scythe fmt FILE.scy                   Preview formatting without changing the file
  scythe lint FILE.scy                  Find functions unreachable from main or tests
  scythe explain CODE                    Explain an error such as E0302 offline
  scythe repair FILE.scy [--apply]       Preview or write a verified correction
  scythe map FILE.scy                    List structs, functions and tests
  scythe inspect FILE.scy NAME           Show one definition and its tests
  scythe callers FILE.scy NAME           Locate direct calls
  scythe dependencies FILE.scy NAME      Trace the functions a definition uses
  scythe version                         Show the compiler version

Options
  --check       Fail if fmt would change the file
  --write       Save formatted source with fmt
  --clean       Execute all tests and refresh the test cache
  --dry-run     Preview a repair without writing (the default)
  --release     Optimize build, run or test with LLVM -O3
  --json        Return machine-readable results, including errors
  --help        Show this guide";

#[derive(Default)]
struct Cli {
    command: String,
    file: String,
    symbol: Option<String>,
    output: Option<PathBuf>,
    release: bool,
    clean: bool,
    fmt_check: bool,
    write: bool,
    apply: bool,
    dry_run: bool,
    json: bool,
}

fn main() -> ExitCode {
    let mut args = Vec::new();
    for arg in env::args_os().skip(1) {
        let Ok(value) = arg.into_string() else {
            eprintln!("error: command arguments must be valid UTF-8");
            return ExitCode::from(2);
        };
        args.push(value);
    }
    let json_mode = args.iter().any(|s| s == "--json");
    let mut cli = Cli {
        json: json_mode,
        ..Default::default()
    };
    let code = match cli.parse(args) {
        Err(message) => cli.error(&message, 2),
        Ok(()) => match cli.execute() {
            Ok(code) => code,
            Err(e) => cli.error(&e.to_string(), 1),
        },
    };
    ExitCode::from(code as u8)
}

// Embed the same three-column reference that readers see in the repository.
// Only the explain command reads it. The reference tests check every ID.
fn explanation(code: &str) -> Option<(&'static str, String)> {
    if code.len() != 5
        || !code.starts_with(['E', 'W'])
        || !code[1..].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    include_str!("../docs/errors.md").lines().find_map(|line| {
        let row = line.strip_prefix("| ")?.strip_suffix(" |")?;
        let (id, rest) = row.split_once(" | ")?;
        if id != code {
            return None;
        }
        let (meaning, advice) = rest.split_once(" | ")?;
        Some((
            meaning,
            advice.replace("**Repair**", "Reaper can suggest a correction"),
        ))
    })
}

impl Cli {
    fn parse(&mut self, args: Vec<String>) -> Result<(), String> {
        let mut args = args.into_iter();
        let mut flags = true;
        while let Some(arg) = args.next() {
            if flags && arg.starts_with('-') {
                match arg.as_str() {
                    "--" => flags = false,
                    "-h" | "--help" => {
                        self.command = "help".into();
                        return Ok(());
                    }
                    "-V" | "--version" if self.command.is_empty() => {
                        self.command = "version".into()
                    }
                    "--json" => {}
                    "--clean" => self.clean = true,
                    "--check" => self.fmt_check = true,
                    "--write" => self.write = true,
                    "--apply" => self.apply = true,
                    "--dry-run" => self.dry_run = true,
                    "--release" => self.release = true,
                    "-o" if self.output.is_none() => {
                        let path = args.next().ok_or("provide an output path after -o")?;
                        if path.starts_with('-') {
                            return Err("provide an output path after -o".into());
                        }
                        self.output = Some(path.into())
                    }
                    _ => return Err(format!("unknown option '{arg}'. Try scythe --help.")),
                }
            } else if self.command.is_empty() {
                self.command = arg;
            } else if self.file.is_empty() {
                self.file = arg;
            } else if matches!(
                self.command.as_str(),
                "inspect" | "callers" | "dependencies"
            ) && self.symbol.is_none()
            {
                self.symbol = Some(arg);
            } else {
                return Err(format!("unexpected argument '{arg}'"));
            }
        }
        if self.command.is_empty() {
            self.command = "help".into();
        }
        if (self.apply || self.dry_run) && self.command != "repair" {
            return Err("--apply and --dry-run require scythe repair".into());
        }
        if self.apply && self.dry_run {
            return Err("choose either --apply or --dry-run".into());
        }
        if (self.fmt_check || self.write) && self.command != "fmt" {
            return Err("--check and --write require scythe fmt".into());
        }
        if self.fmt_check && self.write {
            return Err("choose either --check or --write".into());
        }
        if self.clean && self.command != "test" {
            return Err("--clean requires scythe test".into());
        }
        if self.output.is_some() && self.command != "build" {
            return Err("-o is only available for scythe build".into());
        }
        if self.release && !matches!(self.command.as_str(), "build" | "run" | "test") {
            return Err("--release requires build, run or test".into());
        }
        match self.command.as_str() {
            "help" | "version" if !self.file.is_empty() => Err("unexpected file argument".into()),
            "help" | "version" => Ok(()),
            "explain" if self.file.is_empty() => Err("usage: scythe explain CODE".into()),
            "explain" => Ok(()),
            "inspect" | "callers" | "dependencies" if self.symbol.is_none() => {
                Err(format!("usage: scythe {} FILE.scy NAME", self.command))
            }
            "run" | "build" | "check" | "test" | "repair" | "fmt" | "lint" | "map" | "inspect"
            | "callers" | "dependencies" => {
                if !self.file.ends_with(".scy") {
                    return Err(format!("usage: scythe {} FILE.scy", self.command));
                }
                Ok(())
            }
            _ => Err(format!(
                "unknown command '{}'. Try scythe --help.",
                self.command
            )),
        }
    }

    fn report(&self, mut fields: Value, status: i32) {
        fields["command"] = json!(self.command);
        fields["ok"] = json!(status == 0);
        println!("{fields}");
    }

    fn error(&self, message: &str, status: i32) -> i32 {
        if self.json {
            self.report(json!({"error":message}), status);
        } else {
            eprintln!("error: {}", visible(message));
        }
        status
    }

    fn diagnose(&self, diag: Diagnostic, source: &str) -> i32 {
        if self.json {
            self.report(json!({"diagnostics":[diag.json(&self.file,source)]}), 1);
        } else {
            eprint!("{}", diag.render(&self.file, source));
        }
        1
    }

    fn format_file(&self, file: &Path, source: &str) -> io::Result<i32> {
        let formatted = match scythe::format::format_source(source) {
            Ok(text) => text,
            Err(diag) => return Ok(self.diagnose(diag, source)),
        };
        let changed = formatted != source;
        if changed && !scythe::format::same_tokens(source, &formatted) {
            return Err(io::Error::other(
                "Formatting would change tokens. No changes written.",
            ));
        }
        let written = self.write && changed;
        if written {
            scythe::source::replace_if_unchanged(file, source, &formatted)?;
        }
        let status = i32::from(self.fmt_check && changed);
        if self.json {
            let mut result = json!({"file":self.file, "changed":changed, "written":written});
            if !self.write && !self.fmt_check {
                result["formatted"] = json!(formatted);
            }
            self.report(result, status);
        } else if self.fmt_check || self.write {
            let message = if written {
                "Formatted"
            } else if changed {
                "Would reformat"
            } else {
                "Already formatted"
            };
            println!("{message} {}", visible(&self.file));
        } else {
            print!("{formatted}");
        }
        Ok(status)
    }

    fn execute(&self) -> io::Result<i32> {
        match self.command.as_str() {
            "help" => {
                if self.json {
                    self.report(json!({"help":HELP}), 0)
                } else {
                    println!("{HELP}")
                }
                return Ok(0);
            }
            "explain" => {
                let code = self.file.to_ascii_uppercase();
                let Some((meaning, advice)) = explanation(&code) else {
                    return Ok(self.error(
                        &format!(
                            "unknown diagnostic '{}'. Try scythe explain E0302.",
                            self.file
                        ),
                        2,
                    ));
                };
                if self.json {
                    self.report(json!({"code":code, "meaning":meaning, "advice":advice}), 0);
                } else {
                    println!("{code} — {meaning}\n{advice}");
                }
                return Ok(0);
            }
            "version" => {
                if self.json {
                    self.report(json!({"version":VERSION}), 0)
                } else {
                    println!("ScytheC {VERSION}")
                }
                return Ok(0);
            }
            _ => {}
        }
        let file = Path::new(&self.file);
        let source = fs::read_to_string(file)
            .map_err(|e| io::Error::new(e.kind(), format!("cannot read {} ({e})", self.file)))?;
        if self.command == "fmt" {
            return self.format_file(file, &source);
        }
        if self.command == "repair" {
            let report = reaper::repair(file, &source, self.apply)?;
            let code = i32::from(!report.ok());
            if self.json {
                self.report(report.json(&source), code);
            } else {
                print!("{}", report.render(&self.file, &source));
            }
            return Ok(code);
        }
        let program = match analyze(&source) {
            Ok(p) => p,
            Err(diag) => return Ok(self.diagnose(diag, &source)),
        };
        if matches!(self.command.as_str(), "run" | "build") {
            if let Err(diag) = check::require_main(&program) {
                return Ok(self.diagnose(diag, &source));
            }
        }
        match self.command.as_str() {
            "map" | "inspect" | "callers" | "dependencies" => {
                match scythe::query::query(
                    &self.command,
                    &program,
                    &self.file,
                    &source,
                    self.symbol.as_deref(),
                ) {
                    Ok((text, doc)) => {
                        if self.json {
                            self.report(doc, 0);
                        } else {
                            print!("{text}");
                        }
                        Ok(0)
                    }
                    Err(error) => Ok(self.error(&error, 1)),
                }
            }
            "lint" => {
                let (text, findings) = scythe::query::lint(&program, &self.file, &source);
                let status = i32::from(!findings.is_empty());
                if self.json {
                    self.report(json!({"findings": findings}), status);
                } else if findings.is_empty() {
                    println!("No lint warnings in {}", visible(&self.file));
                } else {
                    print!("{text}");
                }
                Ok(status)
            }
            "check" => {
                if self.json {
                    self.report(json!({"diagnostics":[]}), 0)
                } else {
                    println!("Checked {}", visible(&self.file));
                }
                Ok(0)
            }
            "build" => {
                let target = if let Some(output) = &self.output {
                    output.clone()
                } else {
                    fs::create_dir_all("build")?;
                    Path::new("build").join(file.file_stem().unwrap())
                };
                #[cfg(windows)]
                let target = if self.output.is_none() || target.extension().is_none() {
                    let mut name = target.into_os_string();
                    name.push(".exe");
                    PathBuf::from(name)
                } else {
                    target
                };
                Binary::compile(&program, &source, false, self.release)?.install(&target, file)?;
                if self.json {
                    self.report(json!({"output":target}), 0)
                } else {
                    println!("Built {}", visible(&target.to_string_lossy()));
                }
                Ok(0)
            }
            "run" => {
                let app = Binary::compile(&program, &source, false, self.release)?;
                let mut command = Command::new(&app.path);
                if self.json {
                    let output = command.stdin(Stdio::inherit()).output()?;
                    let code = native::status_code(output.status);
                    self.report(
                        json!({"status":code,"stdout":String::from_utf8_lossy(&output.stdout),
                        "stderr":String::from_utf8_lossy(&output.stderr)}),
                        code,
                    );
                    Ok(code)
                } else {
                    Ok(native::status_code(command.status()?))
                }
            }
            "test" => {
                let report = scythe::cache::test(file, program, &source, self.release, self.clean)?;
                let code = if report.cases.is_empty() {
                    2
                } else if report.ok() {
                    0
                } else {
                    1
                };
                if self.json {
                    self.report(report.json(), code);
                } else if code == 2 {
                    eprintln!("No tests found. Add a test block to this file.");
                } else {
                    print!("{}", report.render());
                }
                Ok(code)
            }
            _ => unreachable!(),
        }
    }
}
