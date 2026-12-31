//! Whitespace-only formatting. Preserve line boundaries (including CRLF),
//! literal spellings and comments. No code generation or test execution.
use crate::{
    diagnostic::Diagnostic,
    lexer::{Kind, Lexer},
    parser,
};

/// Syntax is checked first, so a line never starts inside a string or comment.
pub fn format_source(source: &str) -> Result<String, Diagnostic> {
    parser::parse(source)?;
    let mut output = String::with_capacity(source.len());
    let mut depth = 0usize;
    for line in source.split_inclusive(['\r', '\n']) {
        let body = line.trim_end_matches(['\r', '\n']);
        let mut lexer = Lexer::new(body);
        let mut end = 0;
        let mut previous = "";
        let mut previous_is_name = false;
        let mut after_value = false;
        let mut unary = false;
        loop {
            let token = lexer.next()?;
            if token.kind == Kind::Eof {
                let tail = body[end..].trim_start_matches([' ', '\t']);
                if !tail.is_empty() {
                    if previous.is_empty() {
                        output.push_str(&"    ".repeat(depth));
                    } else {
                        output.push(' ');
                    }
                    output.push_str(tail);
                }
                break;
            }
            let text = token.text;
            if matches!(text, "}" | ")") {
                depth -= 1;
            }
            if previous.is_empty() {
                output.push_str(&"    ".repeat(depth));
            } else {
                let tight = unary
                    || matches!(previous, "(" | "." | ".." | "..=")
                    || matches!(text, "," | ";" | ":" | ")" | "." | ".." | "..=")
                    || (text == "(" && previous_is_name)
                    || (text == "}" && previous == "{");
                if !tight {
                    output.push(' ');
                }
            }
            output.push_str(text);
            if matches!(text, "{" | "(") {
                depth += 1;
            }
            unary = text == "!" || (text == "-" && !after_value);
            previous_is_name = token.kind == Kind::Name;
            after_value = previous_is_name
                || matches!(token.kind, Kind::Number | Kind::Float | Kind::String(_))
                || matches!(text, ")" | "}" | "true" | "false");
            previous = text;
            end = token.span.end;
        }
        output.push_str(&line[body.len()..]);
    }
    Ok(output)
}

/// Formatting must leave every token and every significant line break intact.
pub fn same_tokens(before: &str, after: &str) -> bool {
    let (mut a, mut b) = (Lexer::new(before), Lexer::new(after));
    loop {
        let (Ok(left), Ok(right)) = (a.next(), b.next()) else {
            return false;
        };
        if left.text != right.text || left.newline != right.newline {
            return false;
        }
        if left.kind == Kind::Eof {
            return right.kind == Kind::Eof;
        }
    }
}
