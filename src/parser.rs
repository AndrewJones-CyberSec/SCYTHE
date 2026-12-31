//! Recursive descent for declarations and statements. Expression parsing uses
//! Pratt binding powers and tracks both parser depth and resulting tree height.
use crate::ast::*;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Kind, Lexer, Token};

type ParseResult<T> = Result<T, Diagnostic>;

// Right-nested expressions use stack during parsing. A long left-associative
// chain uses little parser stack, but still needs a bound for later visitors.
const MAX_NESTING: usize = 64;
const MAX_EXPR_HEIGHT: usize = 128;

pub fn parse(source: &str) -> ParseResult<Program> {
    let mut lexer = Lexer::new(source);
    let current = lexer.next()?;
    Parser {
        lexer,
        current,
        previous_end: 0,
        parens: 0,
    }
    .program()
}

/// Reaper must protect even tests whose bodies do not parse yet. Use the
/// lexer to distinguish actual keywords and braces from comments and strings.
/// Treat broken tokenization or ambiguous boundaries as protected.
pub(crate) fn in_test(source: &str, offset: usize) -> bool {
    if !source.is_char_boundary(offset) {
        return true;
    }
    let mut lexer = Lexer::new(source);
    let mut depth = 0usize;
    let mut test_start = None;
    while let Ok(token) = lexer.next() {
        match token.text {
            "" => return depth != 0 || test_start.is_some(),
            "test" if depth == 0 && test_start.is_none() => test_start = Some(token.span.start),
            "test" => return true,
            "{" => depth += 1,
            "}" if depth == 0 => return true,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    if let Some(start) = test_start.take() {
                        if (start..token.span.end).contains(&offset) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    true
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    current: Token<'a>,
    previous_end: usize,
    parens: usize,
}

impl<'a> Parser<'a> {
    fn advance(&mut self) -> ParseResult<Token<'a>> {
        self.previous_end = self.current.span.end;
        Ok(std::mem::replace(&mut self.current, self.lexer.next()?))
    }

    fn eat(&mut self, text: &str) -> ParseResult<bool> {
        if self.current.text == text {
            self.advance()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect(&mut self, text: &str) -> ParseResult<Span> {
        if self.current.text != text {
            return Err(self.expected(text));
        }
        Ok(self.advance()?.span)
    }

    fn found(&self) -> String {
        match self.current.kind {
            Kind::Eof => "end of file".into(),
            Kind::String(_) => "a string".into(),
            _ => {
                let mut text: String = self.current.text.chars().take(40).collect();
                if text.len() < self.current.text.len() {
                    text.push('…');
                }
                format!("'{text}'")
            }
        }
    }

    fn expected(&self, expected: &str) -> Diagnostic {
        let found = self.found();
        Diagnostic::new(
            "E0201",
            self.current.span,
            format!("Expected {expected}, found {found}."),
        )
        .expected(expected, found)
    }

    fn name(&mut self, description: &str) -> ParseResult<Name> {
        if self.current.kind != Kind::Name {
            return Err(self.expected(description));
        }
        let tok = self.advance()?;
        Ok(Name::new(tok.text.to_owned(), tok.span))
    }

    fn type_name(&mut self, result: bool) -> ParseResult<Type> {
        let ty = match self.current.text {
            "int" => Type::Int,
            "bool" => Type::Bool,
            "str" => Type::Str,
            "void" if result => Type::Void,
            _ => {
                let valid = if result {
                    "int, bool, str or void"
                } else {
                    "int, bool or str"
                };
                let found = self.found();
                return Err(Diagnostic::new(
                    "E0202",
                    self.current.span,
                    format!("Expected a type ({valid}), found {found}."),
                )
                .expected(valid, found));
            }
        };
        self.advance()?;
        Ok(ty)
    }

    fn program(mut self) -> ParseResult<Program> {
        let mut functions = Vec::new();
        let mut tests = Vec::new();
        while self.current.kind != Kind::Eof {
            let start = self.current.span.start;
            if self.eat("fn")? {
                functions.push(self.function(start)?);
            } else if self.eat("test")? {
                tests.push(self.test(start)?);
            } else {
                return Err(self
                    .expected("a function or test declaration")
                    .help("Put executable statements inside fn main() { ... }."));
            }
            self.eat(";")?;
        }
        if functions.is_empty() && tests.is_empty() {
            return Err(self
                .expected("a function or test declaration")
                .help("Start with fn main() { ... }."));
        }
        Ok(Program { functions, tests })
    }

    fn function(&mut self, start: usize) -> ParseResult<Function> {
        let name = self.name("a function name")?;
        self.expect("(")?;
        let mut params = Vec::new();
        while self.current.text != ")" {
            let param = self.name("a parameter name")?;
            self.expect(":")?;
            params.push((param, self.type_name(false)?));
            if !self.eat(",")? {
                break;
            }
        }
        self.expect(")")?;
        let ret = if self.eat("->")? {
            self.type_name(true)?
        } else {
            Type::Void
        };
        let body = self.block(0)?;
        Ok(Function {
            span: Span::new(start, self.previous_end),
            name,
            params,
            ret,
            body,
        })
    }

    fn test(&mut self, start: usize) -> ParseResult<Test> {
        if !matches!(self.current.kind, Kind::String(_)) {
            return Err(self.expected("a quoted test name"));
        }
        let token = self.advance()?;
        let Kind::String(text) = token.kind else {
            unreachable!()
        };
        if text.trim().is_empty() || text.chars().any(char::is_control) {
            return Err(Diagnostic::new(
                "E0209",
                token.span,
                "A test needs a nonempty name without control characters.",
            ));
        }
        let name = Name::new(text, token.span);
        let body = self.block(0)?;
        Ok(Test {
            name,
            body,
            span: Span::new(start, self.previous_end),
        })
    }

    fn block(&mut self, depth: usize) -> ParseResult<Block> {
        self.guard_depth(depth)?;
        let opening = self.expect("{")?;
        let mut body = Block::new();
        while !self.eat("}")? {
            if self.current.kind == Kind::Eof {
                return Err(Diagnostic::new(
                    "E0210",
                    self.current.span,
                    "Missing } at the end of this block.",
                )
                .expected("}", "end of file")
                .related(opening, "Block starts here."));
            }
            body.push(self.statement(depth + 1)?);
        }
        Ok(body)
    }

    fn statement(&mut self, depth: usize) -> ParseResult<Stmt> {
        let start = self.current.span.start;
        let kind = match self.current.text {
            "let" => {
                self.advance()?;
                let name = self.name("a variable name")?;
                let ty = if self.eat(":")? {
                    Some(self.type_name(false)?)
                } else {
                    None
                };
                self.expect("=")?;
                StmtKind::Let(name, ty, self.expression(depth)?)
            }
            "assert" => {
                self.advance()?;
                StmtKind::Assert(self.expression(depth)?)
            }
            "return" => {
                self.advance()?;
                let bare = self.current.newline || matches!(self.current.text, ";" | "}" | "");
                StmtKind::Return(if bare {
                    None
                } else {
                    Some(self.expression(depth)?)
                })
            }
            "break" => {
                self.advance()?;
                StmtKind::Break
            }
            "continue" => {
                self.advance()?;
                StmtKind::Continue
            }
            "if" => self.if_statement(depth)?,
            "while" => {
                self.advance()?;
                StmtKind::While(self.expression(depth)?, self.block(depth)?)
            }
            "for" => {
                self.advance()?;
                let var = self.name("a loop variable")?;
                self.expect("in")?;
                let start = self.expression(depth)?;
                let inclusive = if self.eat("..=")? {
                    true
                } else {
                    self.expect("..")?;
                    false
                };
                let end = self.expression(depth)?;
                let body = self.block(depth)?;
                StmtKind::For {
                    var,
                    start,
                    end,
                    inclusive,
                    body,
                }
            }
            _ => self.assignment_or_call(depth)?,
        };
        let span = Span::new(start, self.previous_end);
        let ends_block = matches!(
            kind,
            StmtKind::If(..) | StmtKind::While(..) | StmtKind::For { .. }
        );
        if !self.eat(";")?
            && !ends_block
            && !self.current.newline
            && !matches!(self.current.text, "}" | "")
        {
            return Err(Diagnostic::new(
                "E0204",
                self.current.span,
                "Expected the end of the statement.",
            )
            .expected("a newline, ; or }", self.found())
            .help("Put the next statement on a new line or separate statements with ;."));
        }
        Ok(Stmt { kind, span })
    }

    fn if_statement(&mut self, depth: usize) -> ParseResult<StmtKind> {
        self.guard_depth(depth)?;
        self.expect("if")?;
        let condition = self.expression(depth)?;
        let yes = self.block(depth)?;
        let no = if !self.eat("else")? {
            Vec::new()
        } else if self.current.text == "if" {
            // An else-if is an ordinary nested if in the else block.
            let start = self.current.span.start;
            let kind = self.if_statement(depth + 1)?;
            vec![Stmt {
                kind,
                span: Span::new(start, self.previous_end),
            }]
        } else {
            self.block(depth)?
        };
        Ok(StmtKind::If(condition, yes, no))
    }

    fn assignment_or_call(&mut self, depth: usize) -> ParseResult<StmtKind> {
        let left = self.expression(depth)?;
        if self.current.newline {
            return Ok(StmtKind::Expr(left));
        }
        let op = match self.current.text {
            "=" => None,
            "+=" => Some(Binary::Add),
            "-=" => Some(Binary::Sub),
            "*=" => Some(Binary::Mul),
            "/=" => Some(Binary::Div),
            "%=" => Some(Binary::Rem),
            _ => return Ok(StmtKind::Expr(left)),
        };
        let name = match &left.kind {
            ExprKind::Var(n) if n.span == left.span => n.clone(),
            _ => {
                return Err(Diagnostic::new(
                    "E0205",
                    left.span,
                    "Only a variable name can appear before an assignment operator.",
                )
                .help("To test for equality, use ==."))
            }
        };
        self.advance()?;
        let rhs = self.expression(depth)?;
        // The left side is a simple binding, so this expansion cannot repeat
        // an effect. Revisit when field and indexed assignment are added.
        let value = if let Some(op) = op {
            binary(left, op, rhs)
        } else {
            rhs
        };
        Ok(StmtKind::Assign(name, value))
    }

    fn expression(&mut self, depth: usize) -> ParseResult<Expr> {
        Ok(self.pratt(depth, 0)?.0)
    }

    fn pratt(&mut self, depth: usize, min_power: u8) -> ParseResult<(Expr, usize)> {
        self.guard_depth(depth)?;
        let (mut left, mut height) = self.prefix(depth)?;
        while !self.current.newline || self.parens != 0 {
            let Some((power, op)) = infix(self.current.text) else {
                break;
            };
            if power < min_power {
                break;
            }
            let operator = self.advance()?;
            // Every supported binary operator associates to the left.
            let rhs = self.pratt(depth + 1, power + 1);
            if operator.text == "=>" {
                // A transposition is a candidate only between complete
                // operands. Never reinterpret an arrow in a declaration.
                let mut diagnostic = Diagnostic::new(
                    "E0208",
                    operator.span,
                    "The greater-than-or-equal operator is written >=.",
                )
                .expected(">=", "=>");
                let boundary = matches!(
                    self.current.text,
                    "{" | "}" | ";" | "&&" | "||" | "==" | "!="
                ) || (self.parens > 0 && matches!(self.current.text, ")" | ","))
                    || (self.parens == 0 && self.current.newline);
                if boundary
                    && plausible_int(&left)
                    && rhs.is_ok_and(|(right, _)| plausible_int(&right))
                {
                    diagnostic = diagnostic.edit(operator.span, ">=");
                }
                return Err(diagnostic);
            }
            let (right, rhs_height) = rhs?;
            height = height.max(rhs_height) + 1;
            if height > MAX_EXPR_HEIGHT {
                return Err(too_deep(operator.span));
            }
            left = binary(left, op, right);
        }
        Ok((left, height))
    }

    fn prefix(&mut self, depth: usize) -> ParseResult<(Expr, usize)> {
        let start = self.current.span.start;
        let mut height = 1;
        let kind = match self.current.text {
            "(" => {
                let opening = self.advance()?.span;
                self.parens += 1;
                let (mut inner, h) = self.pratt(depth + 1, 0)?;
                self.close_paren(opening, Some(&inner))?;
                inner.span = Span::new(start, self.previous_end);
                return Ok((inner, h));
            }
            "true" | "false" => ExprKind::Bool(self.advance()?.text == "true"),
            "-" | "!" => {
                let token = self.advance()?;
                // The magnitude of i64::MIN is one larger than i64::MAX.
                if token.text == "-"
                    && self.current.kind == Kind::Number
                    && self.current.text.trim_start_matches('0') == "9223372036854775808"
                {
                    self.advance()?;
                    ExprKind::Int(i64::MIN)
                } else {
                    let op = if token.text == "-" {
                        Unary::Neg
                    } else {
                        Unary::Not
                    };
                    let (inner, h) = self.pratt(depth + 1, 7)?;
                    height = h + 1;
                    ExprKind::Unary(op, Box::new(inner))
                }
            }
            _ => match self.current.kind {
                Kind::Number => {
                    let number = self.advance()?;
                    let value = number.text.parse::<i64>().map_err(|_| {
                        Diagnostic::new("E0203", number.span, "This integer is too large.")
                            .help("An int ranges from -9223372036854775808 to 9223372036854775807.")
                    })?;
                    ExprKind::Int(value)
                }
                Kind::String(_) => {
                    let Kind::String(value) = self.advance()?.kind else {
                        unreachable!()
                    };
                    ExprKind::Str(value)
                }
                Kind::Name => {
                    let name = self.name("a name")?;
                    if self.current.text != "(" || (self.current.newline && self.parens == 0) {
                        ExprKind::Var(name)
                    } else {
                        let opening = self.advance()?.span;
                        self.parens += 1;
                        let mut args = Vec::new();
                        while self.current.text != ")" {
                            let (arg, h) = self.pratt(depth + 1, 0)?;
                            height = height.max(h + 1);
                            args.push(arg);
                            if !self.eat(",")? {
                                break;
                            }
                        }
                        self.close_paren(opening, args.last())?;
                        ExprKind::Call(name, args)
                    }
                }
                _ => return Err(self.expected("an expression")),
            },
        };
        let span = Span::new(start, self.previous_end);
        if height > MAX_EXPR_HEIGHT {
            return Err(too_deep(span));
        }
        Ok((Expr::new(kind, span), height))
    }

    fn close_paren(&mut self, opening: Span, last: Option<&Expr>) -> ParseResult<()> {
        self.parens -= 1;
        if self.eat(")")? {
            return Ok(());
        }

        // Insert before trailing whitespace or comments. Do not guess a
        // boundary between arguments, or which nested call should end.
        let insertion = Span::new(self.previous_end, self.previous_end);
        let mut diagnostic =
            Diagnostic::new("E0207", insertion, "Missing ) after this expression.")
                .expected(")", self.found())
                .related(opening, "Opening parenthesis is here.");
        let boundary = matches!(self.current.text, ";" | "}" | "{")
            || (self.current.newline
                && matches!(
                    self.current.text,
                    "let" | "return" | "if" | "while" | "for" | "break" | "continue" | "assert"
                ));
        if self.parens == 0 && boundary && last.is_some_and(unique_closer) {
            diagnostic = diagnostic.edit(insertion, ")");
        }
        Err(diagnostic)
    }

    fn guard_depth(&self, depth: usize) -> ParseResult<()> {
        if depth > MAX_NESTING {
            return Err(too_deep(self.current.span));
        }
        Ok(())
    }
}

// "twice(1 + 2" could mean twice(1) + 2 or twice(1 + 2). Even the
// apparent inner close in "f(twice(1 + 2)" may belong to the outer call.
// Only suggest inserting after an operand with no earlier split point.
fn unique_closer(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Binary(..) => false,
        ExprKind::Unary(_, operand) => unique_closer(operand),
        ExprKind::Call(_, args) => args.len() <= 1 && args.iter().all(unique_closer),
        _ => true,
    }
}

// Exclude obvious non-integer syntax before proposing >=. The type checker
// verifies names and calls when Reaper checks the candidate.
fn plausible_int(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Int(_)
            | ExprKind::Call(..)
            | ExprKind::Var(_)
            | ExprKind::Unary(Unary::Neg, _)
            | ExprKind::Binary(
                _,
                Binary::Add | Binary::Sub | Binary::Mul | Binary::Div | Binary::Rem,
                _
            )
    )
}

fn too_deep(span: Span) -> Diagnostic {
    Diagnostic::new("E0206", span, "This code is nested too deeply.")
        .help("Split the expression into local variables or extract a helper function.")
}

fn binary(left: Expr, op: Binary, right: Expr) -> Expr {
    let span = Span::new(left.span.start, right.span.end);
    Expr::new(ExprKind::Binary(Box::new(left), op, Box::new(right)), span)
}

fn infix(text: &str) -> Option<(u8, Binary)> {
    use Binary::*;
    Some(match text {
        "||" => (1, Or),
        "&&" => (2, And),
        "==" => (3, Eq),
        "!=" => (3, Ne),
        "<" => (4, Lt),
        "<=" => (4, Le),
        ">" => (4, Gt),
        ">=" | "=>" => (4, Ge), // => is always diagnosed by pratt.
        "+" => (5, Add),
        "-" => (5, Sub),
        "*" => (6, Mul),
        "/" => (6, Div),
        "%" => (6, Rem),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initializer(text: &str) -> Expr {
        let mut program = parse(&format!("fn main() {{ let x = {text} }}")).unwrap();
        let StmtKind::Let(_, _, expr) = program.functions[0].body.pop().unwrap().kind else {
            panic!("expected a let statement");
        };
        expr
    }

    #[test]
    fn multiplication_binds_tighter_than_left_associative_subtraction() {
        let expr = initializer("12 - 2 * 3 - -4");
        let ExprKind::Binary(left, Binary::Sub, right) = expr.kind else {
            panic!()
        };
        assert!(matches!(right.kind, ExprKind::Unary(Unary::Neg, _)));
        let ExprKind::Binary(_, Binary::Sub, inner) = left.kind else {
            panic!()
        };
        assert!(matches!(inner.kind, ExprKind::Binary(_, Binary::Mul, _)));
    }

    #[test]
    fn comparisons_bind_tighter_than_logic() {
        let expr = initializer("!false || 1 < 2 && 3 != 4");
        let ExprKind::Binary(left, Binary::Or, right) = expr.kind else {
            panic!()
        };
        assert!(matches!(left.kind, ExprKind::Unary(Unary::Not, _)));
        let ExprKind::Binary(a, Binary::And, b) = right.kind else {
            panic!()
        };
        assert!(matches!(a.kind, ExprKind::Binary(_, Binary::Lt, _)));
        assert!(matches!(b.kind, ExprKind::Binary(_, Binary::Ne, _)));
    }

    #[test]
    fn declarations_loops_and_else_if() {
        let source = r#"
            fn total(n: int, enabled: bool,) -> int {
                let value: int = 0
                if enabled {
                    for i in 0..n { value += i }
                } else if !enabled { return 1 }
                for j in 1..=5 { if j == 2 { continue } value *= j }
                while value > 10 { value -= 1; break }
                return value
            }
            test "a simple sum" { assert total(1, true,) == 0 }
        "#;
        let program = parse(source).unwrap();
        let f = &program.functions[0];
        assert_eq!(f.name.text, "total");
        assert_eq!(f.params[1].1, Type::Bool);
        assert_eq!(f.ret, Type::Int);
        let StmtKind::If(_, yes, no) = &f.body[1].kind else {
            panic!()
        };
        assert!(matches!(no[0].kind, StmtKind::If(..)));
        let StmtKind::For {
            body,
            inclusive: false,
            ..
        } = &yes[0].kind
        else {
            panic!()
        };
        let StmtKind::Assign(name, increment) = &body[0].kind else {
            panic!()
        };
        assert_eq!(name.text, "value");
        assert!(matches!(
            increment.kind,
            ExprKind::Binary(_, Binary::Add, _)
        ));
        assert!(matches!(
            f.body[2].kind,
            StmtKind::For {
                inclusive: true,
                ..
            }
        ));
        assert_eq!(program.tests[0].name.text, "a simple sum");
    }

    #[test]
    fn line_breaks_are_separators_unless_the_expression_continues() {
        let source = "fn main() -> void {\r\n let a = 1 + // hello\r\n 2\n print(a\n + 3); return\n print(0) }";
        let program = parse(source).unwrap();
        let body = &program.functions[0].body;
        assert_eq!(body.len(), 4);
        assert!(matches!(body[2].kind, StmtKind::Return(None)));
        assert_eq!(
            &source[body[1].span.start..body[1].span.end],
            "print(a\n + 3)"
        );
        let err = parse("fn main() { a() b() }").unwrap_err();
        assert_eq!(err.code, "E0204");
        assert!(parse("fn f() { variable\n = 1 }").is_err());
    }

    #[test]
    fn integers_cover_the_entire_signed_range() {
        assert!(matches!(
            initializer("-9223372036854775808").kind,
            ExprKind::Int(i64::MIN)
        ));
        assert!(matches!(
            initializer("9223372036854775807").kind,
            ExprKind::Int(i64::MAX)
        ));
        for text in [
            "9223372036854775808",
            "-9223372036854775809",
            "18446744073709551616",
        ] {
            let error = parse(&format!("fn f() {{ print({text}) }}")).unwrap_err();
            assert_eq!(error.code, "E0203");
        }
    }

    #[test]
    fn invalid_declarations_produce_diagnostics() {
        for (bad, code) in [
            ("// empty", "E0201"),
            ("fn if() {}", "E0201"),
            ("fn f() { let true = 2 }", "E0201"),
            ("fn f(x: void) {}", "E0202"),
            ("fn f() -> unknown {}", "E0202"),
            ("fn f() { get() = 1 }", "E0205"),
            ("fn f() {", "E0210"),
            ("test \" \" { }", "E0209"),
            ("test \"no\\nlines\" { }", "E0209"),
        ] {
            let error = parse(bad).unwrap_err();
            assert_eq!(error.code, code, "{bad}");
            assert!(error.edit.is_none());
        }
    }

    #[test]
    fn fix_spans_target_syntax_only() {
        for (bad, code, expected) in [
            (
                "fn f() { print(\"λ => 🪶\" // )\r\n}",
                "E0207",
                "fn f() { print(\"λ => 🪶\") // )\r\n}",
            ),
            (
                "fn f() { if n => 0 { return } }",
                "E0208",
                "fn f() { if n >= 0 { return } }",
            ),
            (
                "fn f() { print(twice(42) }",
                "E0207",
                "fn f() { print(twice(42)) }",
            ),
            ("fn f() { print(42\n}", "E0207", "fn f() { print(42)\n}"),
            (
                "fn f() { if n + 1 => -2 && b {} }",
                "E0208",
                "fn f() { if n + 1 >= -2 && b {} }",
            ),
        ] {
            let mut fixed = bad.to_string();
            let error = parse(bad).unwrap_err();
            assert_eq!(error.code, code);
            let edit = error.edit.unwrap();
            fixed.replace_range(edit.span.start..edit.span.end, &edit.replacement);
            assert_eq!(fixed, expected);
            parse(&fixed).unwrap();
        }
    }

    #[test]
    fn no_fix_for_ambiguous_syntax() {
        for bad in [
            "fn f() { g(a b) }",
            "fn f() { g(h(a }",
            "fn f() { let x = twice(1 + 2 }",
            "fn f() { let x = sum(twice(1 + 2) }",
            "fn f() { let x = f(g(1, 2) }",
            "fn f() { let y = (1\n+ 2 * 3 }",
            "fn f() { let z = sum(1, 2 * 3 }",
            "fn f() { if n => - { return } }",
            "fn f() { if n => 1 2 { return } }",
            "fn f() { if n => 1 + { return } }",
            "fn f() { if n => true { return } }",
            "fn f() { if n => 4 => 5 { return } }",
            "fn f() { g(1,\n2, }",
            "fn f() => int {}",
            "fn f() { if x => {} }",
        ] {
            assert!(parse(bad).unwrap_err().edit.is_none(), "{bad}");
        }
    }

    #[test]
    fn test_protection_works_before_parsing_and_fails_closed() {
        let source = r#"
            // test "ignore" {
            fn foo() { print("test }") }
            test "real" { if true { print(41 } }
            fn after() { print(2) }
        "#;
        assert!(!in_test(source, source.find("foo").unwrap()));
        assert!(in_test(source, source.find("41").unwrap() + 2));
        assert!(!in_test(source, source.find("after").unwrap()));
        assert!(in_test("fn f() {} #", 4));
        assert!(in_test("fn f() {} test \"x\" {", 4));
        assert!(in_test(source, source.len() + 1));
    }

    #[test]
    fn recursion_and_expression_tree_height_are_bounded() {
        for body in [
            format!("let a = {}1", "(".repeat(10_000)),
            format!("let a = {}1", "1+".repeat(10_000)),
            format!("let a = {}1", "f(".repeat(10_000)),
            "if true {".repeat(10_000),
            "if false {} else ".repeat(10_000),
        ] {
            let error = parse(&format!("fn main() {{ {body} }}")).unwrap_err();
            assert_eq!(error.code, "E0206");
        }
    }
}
