//! Reaper plans edits in memory. No edit reaches the source file until a
//! checked candidate builds, passes the file's tests and matches the snapshot.
use crate::{
    analyze,
    ast::{Program, Span},
    diagnostic::{visible, Edit, Lines},
    native::{self, Binary, TestReport},
    parser,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

const MAX_EDITS: usize = 16;

#[derive(Debug)]
struct Patch {
    code: &'static str,
    // Each proposal refers to the current candidate, but external tools and
    // users need coordinates in the original file.
    proposed: Span,
    original: Span,
    replacement: String,
    exercised_by: Vec<String>,
}

#[derive(Default, Debug)]
pub struct Report {
    patches: Vec<Patch>,
    reason: Option<String>,
    tests: Option<TestReport>,
    built: bool,
    applied: bool,
}

impl Report {
    fn refuse(&mut self, reason: impl Into<String>) {
        self.reason = Some(reason.into());
    }
    pub fn ok(&self) -> bool {
        self.reason.is_none()
    }
    fn verified(&self) -> bool {
        self.built
            && self.tests.as_ref().is_some_and(TestReport::ok)
            && self.patches.iter().all(|p| !p.exercised_by.is_empty())
    }
    pub fn json(&self, source: &str) -> Value {
        let lines = Lines::new(source);
        let edits = self
            .patches
            .iter()
            .map(|p| {
                json!({
                    "code":p.code, "span":lines.range(source,p.original),
                    "before": &source[p.original.start..p.original.end],
                    "replacement":p.replacement, "exercised_by":p.exercised_by
                })
            })
            .collect::<Vec<_>>();
        json!({"edits":edits,"reason":self.reason,"applied":self.applied,
            "built":self.built,"verified":self.verified(),
            "verification":self.tests.as_ref().map(TestReport::json)})
    }
    pub fn render(&self, file: &str, source: &str) -> String {
        use std::fmt::Write;
        let mut text = format!("Reaper  {}\n", visible(file));
        let lines = Lines::new(source);
        for patch in &self.patches {
            let (line, col) = lines.location(source, patch.original.start);
            let old = &source[patch.original.start..patch.original.end];
            let _ = writeln!(text, "  {} at {line}:{col}", patch.code);
            let line_start = source[..patch.original.start]
                .rsplit(['\n', '\r'])
                .next()
                .unwrap_or("");
            let line_end = source[patch.original.end..]
                .split(['\n', '\r'])
                .next()
                .unwrap_or("");
            if line_start.len() + line_end.len() + old.len() < 160 {
                let prefix = visible(line_start);
                let suffix = visible(line_end);
                let _ = writeln!(
                    text,
                    "  - {prefix}{old}{suffix}\n  + {prefix}{}{suffix}",
                    patch.replacement
                );
            } else {
                let _ = writeln!(text, "  {old:?} -> {:?}", patch.replacement);
            }
        }
        if let Some(tests) = &self.tests {
            text.push_str(&tests.render());
            let covered = self
                .patches
                .iter()
                .filter(|p| !p.exercised_by.is_empty())
                .count();
            let _ = writeln!(
                text,
                "Tests exercised {covered}/{} edited expressions.",
                self.patches.len()
            );
        }
        if let Some(reason) = &self.reason {
            let _ = writeln!(text, "No changes written. {}", visible(reason));
        } else if self.patches.is_empty() {
            text.push_str("No compiler errors to repair.\n");
        } else if self.applied {
            let _ = writeln!(text, "Applied {} verified edit(s).", self.patches.len());
        } else if self.verified() {
            text.push_str("Preview only. Build and tests passed. Run repair again with --apply to write these changes.\n");
        } else {
            text.push_str("Preview only. Add tests that exercise each edit before applying.\n");
        }
        text
    }
}

fn original_span(mut at: Span, patches: &[Patch]) -> Option<Span> {
    for patch in patches.iter().rev() {
        let start = patch.proposed.start;
        let new_end = start + patch.replacement.len();
        if at.end <= start && at.start < start {
            continue;
        }
        if at.start >= new_end && at.end > new_end {
            at = Span::new(
                at.start - new_end + patch.proposed.end,
                at.end - new_end + patch.proposed.end,
            );
        } else {
            // Reject overlapping edits, including an insertion into the result
            // of another edit. A second pass must never erase a previous fix.
            return None;
        }
    }
    Some(at)
}

fn patch(
    candidate: &mut String,
    history: &mut Vec<Patch>,
    code: &'static str,
    edit: Edit,
) -> Result<(), &'static str> {
    if history.len() >= MAX_EDITS {
        return Err("Too many edits for a single repair.");
    }
    let span = edit.span;
    let before = candidate
        .get(span.start..span.end)
        .ok_or("Invalid edit boundary.")?;
    if before == edit.replacement || edit.replacement.is_empty() {
        return Err("Refusing an empty change.");
    }
    if parser::in_test(candidate, span.start) || parser::in_test(candidate, span.end) {
        return Err("Reaper cannot change a test or an uncertain test boundary.");
    }
    let original = original_span(span, history).ok_or("Proposed edits overlap.")?;
    candidate.replace_range(span.start..span.end, &edit.replacement);
    history.push(Patch {
        code,
        proposed: span,
        original,
        replacement: edit.replacement,
        exercised_by: Vec::new(),
    });
    Ok(())
}

fn plan(candidate: &mut String, report: &mut Report) -> Option<Program> {
    loop {
        match analyze(candidate) {
            Ok(program) => return Some(program),
            Err(diag) => {
                let Some(edit) = diag.edit else {
                    report.refuse(format!(
                        "{} {} No unique correction.",
                        diag.code, diag.message
                    ));
                    return None;
                };
                if let Err(reason) = patch(candidate, &mut report.patches, diag.code, edit) {
                    report.refuse(reason);
                    return None;
                }
            }
        }
    }
}

/// Translate each inserted range through subsequent non-overlapping edits.
fn probe_ranges(patches: &[Patch]) -> Vec<Span> {
    let mut ranges: Vec<Span> = Vec::new();
    for p in patches {
        let start = p.proposed.start;
        let end = start + p.replacement.len();
        for prev in &mut ranges {
            if prev.start >= p.proposed.end {
                prev.start = prev.start - p.proposed.end + end;
                prev.end = prev.end - p.proposed.end + end;
            }
        }
        ranges.push(Span::new(start, end));
    }
    ranges
}

pub fn repair(file: &Path, source: &str, apply: bool) -> io::Result<Report> {
    let mut candidate = source.to_owned();
    let mut report = Report::default();
    let Some(program) = plan(&mut candidate, &mut report) else {
        return Ok(report);
    };
    if report.patches.is_empty() {
        return Ok(report);
    }
    // Compile the real entry as well as the test entry. Never execute main
    // here, as it might be interactive. Every test runs in a fresh process.
    let has_main = program.functions.iter().any(|f| f.name.text == "main");
    if has_main {
        Binary::compile(&program, &candidate, false, false)?;
        report.built = true;
    }
    let probes = probe_ranges(&report.patches);
    let tests = native::run_tests(&program, &candidate, false, &probes)?;
    for (index, patch) in report.patches.iter_mut().enumerate() {
        for case in &tests.cases {
            if case.coverage & (1 << index) != 0 {
                patch.exercised_by.push(case.name.clone());
            }
        }
    }
    if tests.cases.is_empty() {
        if apply {
            report.refuse("No tests found. Add tests before applying this correction.");
        }
        return Ok(report);
    }
    report.built = true;
    if !tests.ok() {
        report.refuse("The candidate failed verification.");
    } else if apply && report.patches.iter().any(|p| p.exercised_by.is_empty()) {
        report.refuse(
            "Some edits were not exercised by the tests. Add a test for each edited expression.",
        );
    } else if apply {
        replace_if_unchanged(file, source, &candidate)?;
        report.applied = true;
    }
    report.tests = Some(tests);
    Ok(report)
}

fn replace_if_unchanged(path: &Path, source: &str, candidate: &str) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err(io::Error::other(
            "Reaper requires a writable regular file, not a symlink.",
        ));
    }
    #[cfg(unix)]
    let single_link = std::os::unix::fs::MetadataExt::nlink(&meta) == 1;
    #[cfg(windows)]
    let single_link = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let file = fs::File::open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the live handle for the duration of the call.
        // info is a valid writable structure and its pointer is not retained.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        info.nNumberOfLinks == 1
    };
    #[cfg(any(unix, windows))]
    if !single_link {
        return Err(io::Error::other(
            "Reaper will not replace a file with multiple hard links.",
        ));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(candidate.as_bytes())?;
    staged.as_file().set_permissions(meta.permissions())?;
    staged.as_file().sync_all()?;
    if !path.symlink_metadata()?.is_file() || fs::read(path)? != source.as_bytes() {
        return Err(io::Error::other(
            "The source changed during verification. Review it and retry.",
        ));
    }
    staged.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_stale_source() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("user.scy");
        fs::write(&file, "independent edit").unwrap();
        assert!(replace_if_unchanged(&file, "original", "new").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "independent edit");
    }

    #[test]
    fn rejects_invalid_or_overlapping_ranges() {
        let mut text = "fn main() { prnt(\"☀\") }".to_owned();
        let mut edits = vec![];
        let bad = text.find('☀').unwrap() + 1;
        for span in [Span::new(bad, bad), Span::new(999, 999), Span::new(7, 3)] {
            assert!(patch(
                &mut text,
                &mut edits,
                "E0303",
                Edit {
                    span,
                    replacement: "x".into()
                }
            )
            .is_err());
        }
        let name = text.find("prnt").unwrap();
        let change = Edit {
            span: Span::new(name, name + 4),
            replacement: "print".into(),
        };
        patch(&mut text, &mut edits, "E0303", change).unwrap();
        assert!(patch(
            &mut text,
            &mut edits,
            "E0303",
            Edit {
                span: Span::new(name + 1, name + 3),
                replacement: "a".into()
            }
        )
        .is_err());
        assert_eq!(edits.len(), 1);
    }
}
