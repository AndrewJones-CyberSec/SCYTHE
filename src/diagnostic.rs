//! One representation for errors, command-line output, JSON and Reaper.
//! Spans are half-open UTF-8 byte ranges. Human locations count Unicode scalars.
use crate::ast::Span;
use serde_json::{json, Value};
use std::fmt::Write;

#[derive(Debug, Clone)]
pub struct Edit {
    pub span: Span,
    pub replacement: String,
}

#[derive(Default, Debug)]
struct Details {
    help: Option<String>,
    expected: Option<String>,
    actual: Option<String>,
    related: Vec<(Span, String)>,
}

#[derive(Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub span: Span,
    pub message: String,
    pub edit: Option<Edit>,
    details: Box<Details>,
}

pub struct Lines {
    starts: Vec<usize>,
    ascii: bool,
}

impl Lines {
    pub fn new(source: &str) -> Self {
        let mut starts = vec![0];
        for (at, byte) in source.bytes().enumerate() {
            if byte == b'\n' || (byte == b'\r' && source.as_bytes().get(at + 1) != Some(&b'\n')) {
                starts.push(at + 1);
            }
        }
        Self {
            starts,
            ascii: source.is_ascii(),
        }
    }

    pub fn line(&self, byte: usize) -> usize {
        self.starts.partition_point(|&start| start <= byte)
    }

    pub fn location(&self, source: &str, byte: usize) -> (usize, usize) {
        let line = self.line(byte);
        let start = self.starts[line - 1];
        let offset = if self.ascii {
            byte - start
        } else {
            source[start..byte].chars().count()
        };
        (line, offset + 1)
    }

    pub fn range(&self, source: &str, span: Span) -> Value {
        let (line, column) = self.location(source, span.start);
        let (end_line, end_column) = self.location(source, span.end);
        json!({"start":span.start, "end":span.end, "line":line,"column":column,
               "end_line":end_line,"end_column":end_column})
    }
}

/// Keep control characters from changing terminal state or forging other lines.
pub fn visible(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Diagnostic {
    pub fn new(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            span,
            message: message.into(),
            edit: None,
            details: Box::default(),
        }
    }
    pub fn help(mut self, text: impl Into<String>) -> Self {
        self.details.help = Some(text.into());
        self
    }
    pub fn expected(mut self, expected: impl Into<String>, actual: impl Into<String>) -> Self {
        self.details.expected = Some(expected.into());
        self.details.actual = Some(actual.into());
        self
    }
    pub fn edit(mut self, span: Span, replacement: impl Into<String>) -> Self {
        self.edit = Some(Edit {
            span,
            replacement: replacement.into(),
        });
        self
    }
    pub fn related(mut self, span: Span, message: impl Into<String>) -> Self {
        self.details.related.push((span, message.into()));
        self
    }
    fn category(&self) -> &'static str {
        match self.code.get(..3) {
            Some("E01") => "lexical",
            Some("E02") => "syntax",
            Some("E03") => "name",
            Some("E04") => "type",
            Some("E05") => "control_flow",
            Some("E06") => "entry_point",
            Some("E07") => "mutation",
            _ => "compiler",
        }
    }
    pub fn json(&self, file: &str, source: &str) -> Value {
        let lines = Lines::new(source);
        let (line, column) = lines.location(source, self.span.start);
        let edits = self
            .edit
            .iter()
            .map(|e| {
                json!({
                    "span": lines.range(source,e.span),
                    "before":source[e.span.start..e.span.end],
                    "replacement":e.replacement
                })
            })
            .collect::<Vec<_>>();
        let related = self
            .details
            .related
            .iter()
            .map(|(span, message)| {
                json!({
                    "span": lines.range(source,*span), "message":message
                })
            })
            .collect::<Vec<_>>();
        json!({
            "code":self.code, "severity":"error","category":self.category(),
            "file":file, "line":line,"column":column,"span":lines.range(source,self.span),
            "message":self.message, "expected":self.details.expected,"actual":self.details.actual,
            "help":self.details.help,"edits":edits,"related":related,
            "verify":[["scythe","check",file],["scythe","test",file]]
        })
    }
    pub fn render(&self, file: &str, source: &str) -> String {
        let lines = Lines::new(source);
        let (line, column) = lines.location(source, self.span.start);
        let text = source[lines.starts[line - 1]..]
            .split(['\r', '\n'])
            .next()
            .unwrap_or("")
            .trim_end_matches('\r');
        let highlighted = &source[self.span.start..self.span.end];
        let width = highlighted
            .split(['\r', '\n'])
            .next()
            .unwrap_or("")
            .chars()
            .count()
            .max(1);
        let mut result = format!(
            "error[{}] {}\n  --> {}:{line}:{column}\n",
            self.code,
            visible(&self.message),
            visible(file)
        );
        // Limit excerpts even on generated code with very long lines.
        let skip = (column - 1).saturating_sub(60);
        let shown: String = text.chars().skip(skip).take(120).collect();
        let prefix = if skip > 0 { "…" } else { "" };
        let indent = line.to_string().len();
        let offset = column - 1 - skip;
        let _ = writeln!(
            result,
            " {line} | {prefix}{}\n {:indent$} | {}{}",
            visible(&shown),
            "",
            " ".repeat(offset + usize::from(skip > 0)),
            "^".repeat(width.min(120 - offset))
        );
        for (span, msg) in &self.details.related {
            let (l, c) = lines.location(source, span.start);
            let _ = writeln!(result, "  note: {} at {l}:{c}", visible(msg));
        }
        if let Some(help) = &self.details.help {
            let _ = writeln!(result, "  help: {}", visible(help));
        }
        let _ = writeln!(result, "  Learn more with scythe explain {}", self.code);
        if self.edit.is_some() {
            let _ = writeln!(
                result,
                "  Reaper can preview a correction with scythe repair {:?}",
                file
            );
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_distinct_from_unicode_columns() {
        let source = "☀☀\nαe\n";
        let diag = Diagnostic::new("E0101", Span::new(9, 10), "unexpected token")
            .edit(Span::new(9, 10), "x")
            .related(Span::new(0, 3), "first");
        let v = diag.json("foo.scy", source);
        assert_eq!(v["column"], 2);
        assert_eq!(v["span"]["start"], 9);
        assert_eq!(v["edits"][0]["before"], "e");
        assert_eq!(v["related"][0]["span"]["end_column"], 2);
        assert!(diag.render("foo.scy", source).contains("foo.scy:2:2"));
        assert_eq!(Lines::new(source).location(source, source.len()), (3, 1));
    }
    #[test]
    fn line_endings_agree_with_the_lexer() {
        let s = "a\rb\r\nc\nd";
        assert_eq!(Lines::new(s).location(s, 7), (4, 1));
        assert_eq!(Lines::new(s).location(s, 2), (2, 1));
    }
    #[test]
    fn diagnostics_bound_and_sanitize_excerpts() {
        let text = "x".repeat(5000);
        let d = Diagnostic::new("E0200", Span::new(4998, 5000), "bad \x1b");
        let msg = d.render("a\nfile.scy", &text);
        assert!(!msg.contains('\x1b'));
        assert!(msg.len() < 400);
    }
}
