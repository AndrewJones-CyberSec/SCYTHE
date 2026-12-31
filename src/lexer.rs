//! Streaming lexer. Tokens borrow the spelling in the source file. Only
//! strings need decoding. All spans are half-open UTF-8 byte offsets.
use crate::ast::Span;
use crate::diagnostic::Diagnostic;

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Name,
    Keyword,
    Number,
    Float,
    String(String),
    Punctuation,
    Eof,
}

#[derive(Debug)]
pub struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub span: Span,
    /// At least one newline preceded this token, possibly after a comment.
    pub newline: bool,
}

pub struct Lexer<'a> {
    source: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self { source, pos: 0 }
    }

    pub fn next(&mut self) -> Result<Token<'a>, Diagnostic> {
        let bytes = self.source.as_bytes();
        let mut newline = false;
        loop {
            match bytes.get(self.pos) {
                Some(b' ' | b'\t') => self.pos += 1,
                Some(b'\r' | b'\n') => {
                    newline = true;
                    self.pos += 1;
                }
                Some(b'/') if bytes.get(self.pos + 1) == Some(&b'/') => {
                    self.pos += 2;
                    while !matches!(bytes.get(self.pos), Some(b'\n' | b'\r') | None) {
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }

        let start = self.pos;
        let kind = match bytes.get(start) {
            None => Kind::Eof,
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_') => {
                self.pos += 1;
                while matches!(
                    bytes.get(self.pos),
                    Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
                ) {
                    self.pos += 1;
                }
                match &self.source[start..self.pos] {
                    "fn" | "struct" | "mut" | "let" | "if" | "else" | "while" | "for" | "in"
                    | "return" | "break" | "continue" | "test" | "assert" | "true" | "false" => {
                        Kind::Keyword
                    }
                    _ => Kind::Name,
                }
            }
            Some(b'0'..=b'9') => self.number()?,
            Some(b'.') if matches!(bytes.get(start + 1), Some(b'0'..=b'9')) => {
                self.pos += 1;
                self.digits();
                return Err(incomplete_decimal(start, self.pos));
            }
            Some(b'"') => Kind::String(self.string()?),
            _ => {
                let width = match &bytes[start..] {
                    [b'.', b'.', b'=', ..] => 3,
                    [b'.', b'.', ..]
                    | [b'-' | b'=', b'>', ..]
                    | [b'+' | b'-' | b'*' | b'/' | b'%' | b'!' | b'<' | b'>' | b'=', b'=', ..]
                    | [b'&', b'&', ..]
                    | [b'|', b'|', ..] => 2,
                    [b'.' | b'(' | b')' | b'{' | b'}' | b',' | b':' | b';' | b'=' | b'!' | b'+'
                    | b'-' | b'*' | b'/' | b'%' | b'<' | b'>', ..] => 1,
                    _ => {
                        let ch = self.source[start..].chars().next().unwrap();
                        let help = match ch {
                            '&' => "Use && to combine two conditions.",
                            '|' => "Use || to accept either condition.",
                            '\'' => "Write strings between double quotes.",
                            _ => "Use letters A-Z or a-z, digits and underscores in names.",
                        };
                        return Err(Diagnostic::new(
                            "E0101",
                            Span::new(start, start + ch.len_utf8()),
                            format!("Unexpected character {ch:?}."),
                        )
                        .help(help));
                    }
                };
                self.pos += width;
                Kind::Punctuation
            }
        };
        Ok(Token {
            kind,
            text: &self.source[start..self.pos],
            span: Span::new(start, self.pos),
            newline,
        })
    }

    fn digits(&mut self) {
        while matches!(self.source.as_bytes().get(self.pos), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
    }

    fn number(&mut self) -> Result<Kind, Diagnostic> {
        let bytes = self.source.as_bytes();
        let start = self.pos;
        let mut kind = Kind::Number;
        self.digits();

        // An adjacent range (0..n or 0..=n) starts a separate token.
        if bytes.get(self.pos) == Some(&b'.') && bytes.get(self.pos + 1) != Some(&b'.') {
            self.pos += 1;
            let fraction = self.pos;
            self.digits();
            if self.pos == fraction {
                return Err(incomplete_decimal(start, self.pos));
            }
            kind = Kind::Float;
        }

        if matches!(bytes.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exponent = self.pos;
            self.digits();
            if self.pos == exponent {
                return Err(Diagnostic::new(
                    "E0106",
                    Span::new(start, self.pos),
                    "Missing digits in the exponent.",
                )
                .help("Write an exponent like 1e3, 1.5E+2 or 4e-5."));
            }
            kind = Kind::Float;
        }

        // Consume the entire suffix so a typo like 1f322 cannot silently
        // split into an f32 literal and a second number.
        let suffix = self.pos;
        while matches!(
            bytes.get(self.pos),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
        ) {
            self.pos += 1;
        }
        match &self.source[suffix..self.pos] {
            "" => Ok(kind),
            "f32" | "f64" => Ok(Kind::Float),
            _ => Err(Diagnostic::new(
                "E0107",
                Span::new(suffix, self.pos),
                "Unknown suffix on a number.",
            )
            .help("Use f32 or f64, or leave the suffix off.")),
        }
    }

    fn string(&mut self) -> Result<String, Diagnostic> {
        let opening = self.pos;
        self.pos += 1;
        let mut value = String::new();
        let mut segment = self.pos;
        let bytes = self.source.as_bytes();
        // Copy plain UTF-8 in runs. The ASCII delimiters always fall at
        // character boundaries, even if a run contains multi-byte text.
        loop {
            match bytes.get(self.pos) {
                Some(b'"') => {
                    value.push_str(&self.source[segment..self.pos]);
                    self.pos += 1;
                    return Ok(value);
                }
                Some(b'\n' | b'\r') | None => break,
                Some(b'\0') => {
                    return Err(Diagnostic::new(
                        "E0102",
                        Span::new(self.pos, self.pos + 1),
                        "A string cannot contain a zero byte.",
                    ));
                }
                Some(b'\\') => {
                    value.push_str(&self.source[segment..self.pos]);
                    self.pos += 1;
                    let escape = match bytes.get(self.pos) {
                        Some(b'n') => '\n',
                        Some(b't') => '\t',
                        Some(b'r') => '\r',
                        Some(b'"') => '"',
                        Some(b'\\') => '\\',
                        Some(b'\n' | b'\r') | None => break,
                        _ => {
                            let ch = self.source[self.pos..].chars().next().unwrap();
                            return Err(Diagnostic::new(
                                "E0103",
                                Span::new(self.pos - 1, self.pos + ch.len_utf8()),
                                "Unrecognized escape in string.",
                            )
                            .help(r#"Use \n, \t, \r, \" or \\."#));
                        }
                    };
                    value.push(escape);
                    self.pos += 1;
                    segment = self.pos;
                }
                _ => self.pos += 1,
            }
        }
        Err(Diagnostic::new(
            "E0104",
            Span::new(opening, self.pos),
            "This string has no closing quote.",
        )
        .help(r#"End the string with " on the same line. Use \n to include a newline."#))
    }
}

fn incomplete_decimal(start: usize, end: usize) -> Diagnostic {
    Diagnostic::new(
        "E0105",
        Span::new(start, end),
        "A decimal point needs a digit on each side.",
    )
    .help("Write 0.5 or 5.0. For a range, use .. or ..=.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_byte_offsets_and_newlines() {
        let source = "a_2 // 🌳\r\n\t\"café\\n\\t\\\\\\\"\"";
        let mut lexer = Lexer::new(source);
        let name = lexer.next().unwrap();
        assert_eq!(name.kind, Kind::Name);
        assert_eq!(name.span, Span::new(0, 3));
        let string = lexer.next().unwrap();
        assert!(string.newline);
        assert_eq!(
            string.span,
            Span::new(source.find('"').unwrap(), source.len())
        );
        assert_eq!(string.kind, Kind::String("café\n\t\\\"".into()));
        assert_eq!(lexer.next().unwrap().kind, Kind::Eof);
    }

    #[test]
    fn longest_operator_wins() {
        let mut lexer = Lexer::new("p.x 0..=5 1..2 !== => -> >= && || /= // end");
        for expected in [
            "p", ".", "x", "0", "..=", "5", "1", "..", "2", "!=", "=", "=>", "->", ">=", "&&",
            "||", "/=", "",
        ] {
            assert_eq!(lexer.next().unwrap().text, expected);
        }
    }

    #[test]
    fn floating_tokens_preserve_adjacent_ranges_and_field_access() {
        let mut lexer = Lexer::new("1.5..2e-3 0..=p.x 1f32+2.0E+4f64-1e2f32");
        for (text, kind) in [
            ("1.5", Kind::Float),
            ("..", Kind::Punctuation),
            ("2e-3", Kind::Float),
            ("0", Kind::Number),
            ("..=", Kind::Punctuation),
            ("p", Kind::Name),
            (".", Kind::Punctuation),
            ("x", Kind::Name),
            ("1f32", Kind::Float),
            ("+", Kind::Punctuation),
            ("2.0E+4f64", Kind::Float),
            ("-", Kind::Punctuation),
            ("1e2f32", Kind::Float),
            ("", Kind::Eof),
        ] {
            let token = lexer.next().unwrap();
            assert_eq!((token.text, token.kind), (text, kind));
        }
    }

    #[test]
    fn malformed_numbers_pinpoint_the_invalid_part() {
        for (source, code, highlighted) in [
            (".5", "E0105", ".5"),
            ("1.", "E0105", "1."),
            ("1.e2", "E0105", "1."),
            ("1e", "E0106", "1e"),
            ("1.25E+", "E0106", "1.25E+"),
            ("1e-f32", "E0106", "1e-"),
            ("2f322", "E0107", "f322"),
            ("1.0f16", "E0107", "f16"),
            ("1.0e2f64x", "E0107", "f64x"),
        ] {
            let error = Lexer::new(source).next().unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(&source[error.span.start..error.span.end], highlighted);
            assert!(error.edit.is_none());
        }
    }

    #[test]
    fn rejects_invalid_strings_and_non_ascii_identifiers() {
        for bad in [
            "\"a\nd\"",
            "\"unfinished",
            "\"\\",
            "\"\\λ\"",
            "\"a\0b\"",
            "🛑",
        ] {
            assert!(Lexer::new(bad).next().is_err(), "{bad:?}");
        }
    }
}
