//! Recursive descent for declarations and statements. Expression parsing uses
//! Pratt binding powers and tracks both parser depth and resulting tree height.
use crate::ast::*;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Kind, Lexer, Token};
use std::collections::HashMap;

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
        structs: struct_names(source)?,
    }
    .program()
}

// Collect type names before parsing signatures and literals. The fast path
// keeps files without structs single-pass. Only real declarations count,
// so names in strings or comments never change how an if condition parses.
fn struct_names(source: &str) -> ParseResult<HashMap<&str, usize>> {
    let mut names = HashMap::new();
    if !source.contains("struct") {
        return Ok(names);
    }
    let mut lexer = Lexer::new(source);
    let mut depth = 0usize;
    let mut index = 0;
    loop {
        match lexer.next()?.text {
            "" => return Ok(names),
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            "struct" if depth == 0 => {
                let name = lexer.next()?;
                if name.kind == Kind::Name && name.text.as_bytes()[0].is_ascii_uppercase() {
                    names.entry(name.text).or_insert(index);
                }
                index += 1;
            }
            _ => {}
        }
    }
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
    structs: HashMap<&'a str, usize>,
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
            "f32" => Type::F32,
            "float" | "f64" => Type::F64,
            "bool" => Type::Bool,
            "str" => Type::Str,
            "void" if result => Type::Void,
            text if self.structs.contains_key(text) => Type::Struct(self.structs[text]),
            _ => {
                let valid = if result {
                    "int, float, f32, f64, bool, str, void or a declared struct"
                } else {
                    "int, float, f32, f64, bool, str or a declared struct"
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
        let mut structs = Vec::new();
        let mut functions = Vec::new();
        let mut tests = Vec::new();
        while self.current.kind != Kind::Eof {
            let start = self.current.span.start;
            if self.eat("struct")? {
                structs.push(self.struct_def(start)?);
            } else if self.eat("fn")? {
                functions.push(self.function(start)?);
            } else if self.eat("test")? {
                tests.push(self.test(start)?);
            } else {
                return Err(self
                    .expected("a function, struct or test declaration")
                    .help("Put executable statements inside fn main() { ... }."));
            }
            self.eat(";")?;
        }
        if structs.is_empty() && functions.is_empty() && tests.is_empty() {
            return Err(self
                .expected("a function, struct or test declaration")
                .help("Start with fn main() { ... }."));
        }
        Ok(Program {
            structs,
            functions,
            tests,
        })
    }

    fn struct_def(&mut self, start: usize) -> ParseResult<StructDef> {
        let name = self.name("a struct name")?;
        if !name.text.as_bytes()[0].is_ascii_uppercase() {
            return Err(Diagnostic::new(
                "E0211",
                name.span,
                "A struct name must start with an uppercase letter.",
            )
            .help("Use a name like Player or GameState."));
        }
        self.expect("{")?;
        let mut fields = Vec::new();
        while !self.eat("}")? {
            let field = self.name("a field name")?;
            self.expect(":")?;
            let type_span = self.current.span;
            let ty = self.type_name(false)?;
            if matches!(ty, Type::Struct(_)) {
                return Err(Diagnostic::new(
                    "E0212",
                    type_span,
                    "Nested struct fields are not supported yet.",
                )
                .help("Declare fields with int, float, f32, f64, bool or str."));
            }
            fields.push((field, ty));
            self.field_separator()?;
        }
        Ok(StructDef {
            name,
            fields,
            span: Span::new(start, self.previous_end),
        })
    }

    fn field_separator(&mut self) -> ParseResult<()> {
        if !self.eat(",")? && !self.current.newline && self.current.text != "}" {
            return Err(self.expected("a comma, newline or } after the field"));
        }
        Ok(())
    }

    fn function(&mut self, start: usize) -> ParseResult<Function> {
        let name = self.name("a function name")?;
        self.expect("(")?;
        let mut params = Vec::new();
        while self.current.text != ")" {
            let mutable = self.eat("mut")?;
            let mut param = self.name("a parameter name")?;
            param.mutable = mutable;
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
        let target = match &left.kind {
            ExprKind::Var(n) if n.span == left.span => Some((n.clone(), None)),
            ExprKind::Field(base, field) => match &base.kind {
                ExprKind::Var(n)
                    if n.span == base.span
                        && n.span.start == left.span.start
                        && field.span.end == left.span.end =>
                {
                    Some((n.clone(), Some(field.clone())))
                }
                _ => None,
            },
            _ => None,
        };
        let Some((name, field)) = target else {
            return Err(Diagnostic::new(
                "E0205",
                left.span,
                "Assign to a variable or a field of a variable.",
            )
            .help("Use a target like health or player.health. To test for equality, use ==."));
        };
        self.advance()?;
        let rhs = self.expression(depth)?;
        // Only simple names and their fields can appear here. Re-reading
        // the target for a compound assignment cannot repeat an effect.
        let value = if let Some(op) = op {
            binary(left, op, rhs)
        } else {
            rhs
        };
        Ok(match field {
            Some(field) => StmtKind::SetField(name, field, value, Type::Void),
            None => StmtKind::Assign(name, value),
        })
    }

    fn expression(&mut self, depth: usize) -> ParseResult<Expr> {
        Ok(self.pratt(depth, 0)?.0)
    }

    fn pratt(&mut self, depth: usize, min_power: u8) -> ParseResult<(Expr, usize)> {
        self.guard_depth(depth)?;
        let (mut left, mut height) = self.prefix(depth)?;
        while !self.current.newline || self.parens != 0 {
            // Postfix field access binds even more tightly than unary - and !.
            if self.eat(".")? {
                let field = self.name("a field name after .")?;
                height += 1;
                if height > MAX_EXPR_HEIGHT {
                    return Err(too_deep(field.span));
                }
                let span = Span::new(left.span.start, field.span.end);
                left = Expr::new(ExprKind::Field(Box::new(left), field), span);
                continue;
            }
            let Some((power, op)) = infix(self.current.text) else {
                break;
            };
            if power < min_power {
                break;
            }
            let operator = self.advance()?;
            // Every supported binary operator associates to the left.
            let (right, rhs_height) = self.pratt(depth + 1, power + 1)?;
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
                if boundary && plausible_number(&left) && plausible_number(&right) {
                    diagnostic = diagnostic.edit(operator.span, ">=");
                }
                return Err(diagnostic);
            }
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
                Kind::Float => float_literal(self.advance()?)?,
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
                    if self.current.text == "{" && self.structs.contains_key(name.text.as_str()) {
                        self.advance()?;
                        let mut fields = Vec::new();
                        while !self.eat("}")? {
                            let field = self.name("a field name")?;
                            self.expect(":")?;
                            let (value, h) = self.pratt(depth + 1, 0)?;
                            height = height.max(h + 1);
                            fields.push((field, value));
                            self.field_separator()?;
                        }
                        ExprKind::Construct(name, fields)
                    } else if self.current.text == "("
                        && (!self.current.newline || self.parens != 0)
                    {
                        let opening = self.advance()?.span;
                        self.parens += 1;
                        let mut args = Vec::new();
                        while self.current.text != ")" {
                            let (arg, h) = self.argument(depth + 1)?;
                            height = height.max(h + 1);
                            args.push(arg);
                            if !self.eat(",")? {
                                break;
                            }
                        }
                        self.close_paren(opening, args.last())?;
                        ExprKind::Call(name, args)
                    } else {
                        ExprKind::Var(name)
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

    fn argument(&mut self, depth: usize) -> ParseResult<(Expr, usize)> {
        if self.current.text != "mut" {
            return self.pratt(depth, 0);
        }
        let start = self.advance()?.span.start;
        let name = self.name("a variable name after mut")?;
        if !matches!(self.current.text, "," | ")" | ";" | "}" | "") {
            return Err(Diagnostic::new(
                "E0213",
                self.current.span,
                "A mut argument must be a single variable.",
            )
            .help("Pass the variable directly, for example damage(mut player, 25)."));
        }
        let span = Span::new(start, name.span.end);
        Ok((Expr::new(ExprKind::Mut(name), span), 1))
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
        ExprKind::Binary(..) | ExprKind::Field(..) => false,
        ExprKind::Unary(_, operand) => unique_closer(operand),
        ExprKind::Call(_, args) => args.len() <= 1 && args.iter().all(unique_closer),
        _ => true,
    }
}

// Parse at the declared precision. In particular, parsing as f64 and then
// narrowing to f32 could round twice near a halfway value.
fn float_literal(token: Token<'_>) -> ParseResult<ExprKind> {
    let invalid = |_| Diagnostic::new("E0214", token.span, "Invalid floating-point literal.");
    let (digits, kind, width, value) = if let Some(digits) = token.text.strip_suffix("f32") {
        let value = digits.parse::<f32>().map_err(invalid)?;
        (digits, ExprKind::F32(value), "f32", f64::from(value))
    } else {
        let digits = token.text.strip_suffix("f64").unwrap_or(token.text);
        let value = digits.parse::<f64>().map_err(invalid)?;
        (digits, ExprKind::F64(value), "f64", value)
    };
    if !value.is_finite() {
        return Err(Diagnostic::new(
            "E0215",
            token.span,
            format!("This number is too large to represent as {width}."),
        )
        .help(if width == "f32" {
            "The largest finite f32 is 3.4028235e38f32. Larger values may fit in f64."
        } else {
            "The largest finite float is 1.7976931348623157e308."
        }));
    }
    // Keep subnormals and exact zero. Ignore the exponent digits when
    // deciding whether the written value was zero (for example, 0e-100).
    if value == 0.0
        && digits
            .bytes()
            .take_while(|b| !matches!(b, b'e' | b'E'))
            .any(|b| matches!(b, b'1'..=b'9'))
    {
        return Err(Diagnostic::new(
            "E0216",
            token.span,
            format!("This nonzero number rounds to zero as {width}."),
        )
        .help(if width == "f32" {
            "Write 1.4e-45f32 for the smallest positive f32. Smaller values may fit in f64."
        } else {
            "Write 5e-324 for the smallest positive float."
        }));
    }
    Ok(kind)
}

// Exclude obvious non-numeric syntax before proposing >=. The type checker
// verifies names and calls when Reaper checks the candidate.
fn plausible_number(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Int(_)
            | ExprKind::F32(_)
            | ExprKind::F64(_)
            | ExprKind::Call(..)
            | ExprKind::Var(_)
            | ExprKind::Field(..)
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
    fn invalid_float_token_is_diagnosed() {
        let error = float_literal(Token {
            text: "1e",
            kind: Kind::Float,
            span: Span::new(0, 2),
            newline: false,
        })
        .unwrap_err();
        assert_eq!(error.code, "E0214");
    }

    #[test]
    fn floating_widths_and_aliases_are_explicit() {
        let program = parse(
            "struct Point { x: f32, y: f64 }
            fn scale(n: float) -> f64 { let step: f32 = 0.1f32; return n * 3.5e2f64 }",
        )
        .unwrap();
        assert_eq!(program.structs[0].fields[0].1, Type::F32);
        assert_eq!(program.structs[0].fields[1].1, Type::F64);
        assert_eq!(program.functions[0].params[0].1, Type::F64);
        assert_eq!(program.functions[0].ret, Type::F64);
        assert!(matches!(
            program.functions[0].body[0].kind,
            StmtKind::Let(_, Some(Type::F32), _)
        ));
        for (text, want) in [
            ("1e-3", 0.001),
            ("1.25", 1.25),
            ("3.5E+2f64", 350.0),
            ("9f64", 9.0),
        ] {
            let ExprKind::F64(n) = initializer(text).kind else {
                panic!("{text}")
            };
            assert_eq!(n, want);
        }
        for (text, want) in [("1f32", 1.0), ("1.0f32", 1.0), ("0.5e1f32", 5.0)] {
            let ExprKind::F32(n) = initializer(text).kind else {
                panic!("{text}")
            };
            assert_eq!(n, want);
        }
    }

    #[test]
    fn parse_at_target_precision_and_preserve_subnormals() {
        // Just above the midpoint between 1.0f32 and its successor. Going
        // through f64 would lose the final digit and round back to 1.0f32.
        let text = "1.0000000596046447753906250000000000001f32";
        let ExprKind::F32(n) = initializer(text).kind else {
            panic!()
        };
        assert_eq!(n.to_bits(), 1.0f32.to_bits() + 1);
        let ExprKind::F32(tiny) = initializer("1.4e-45f32").kind else {
            panic!()
        };
        assert_eq!(tiny.to_bits(), 1);
        let ExprKind::F64(tiny) = initializer("5e-324").kind else {
            panic!()
        };
        assert_eq!(tiny.to_bits(), 1);
        for text in ["0f32", "0.0E-9999f32", "0e9999", "000.0e+1f64"] {
            assert!(
                matches!(
                    initializer(text).kind,
                    ExprKind::F32(0.0) | ExprKind::F64(0.0)
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn reject_nonfinite_or_underflowing_literals_without_guessing_an_edit() {
        for (text, code) in [
            ("3.5e38f32", "E0215"),
            ("1.8e308f64", "E0215"),
            ("1e999", "E0215"),
            ("1.0e-46f32", "E0216"),
            ("1e-324", "E0216"),
            ("1.0e-9999f64", "E0216"),
        ] {
            let source = format!("fn main() {{ if n => {text} {{ return }} }}");
            let error = parse(&source).unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(&source[error.span.start..error.span.end], text);
            assert!(error.edit.is_none());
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
                "fn f() { if 1f32 => 2.5f32 {} }",
                "E0208",
                "fn f() { if 1f32 >= 2.5f32 {} }",
            ),
            (
                "fn f() { if p.x => 1e-3 {} }",
                "E0208",
                "fn f() { if p.x >= 1e-3 {} }",
            ),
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
            "fn f() { let x = copy(player.health }",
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
    fn forward_struct_types_named_fields_and_explicit_mutation() {
        let source = r#"
            fn damage(mut player: Player, amount: int) {
                player.health = max(0, player.health - amount)
            }
            fn main() {
                let player: Player = Player {
                    health: 100
                    name: "Andrew",
                }
                damage(mut player, 25)
                print(player.health)
            }
            struct Flags { visible: bool }
            struct Player {
                health: int  // no comma needed on a line break
                name: str
            }
        "#;
        let program = parse(source).unwrap();
        let def = &program.structs[1];
        assert_eq!(def.name.text, "Player");
        assert_eq!(def.fields[0].1, Type::Int);
        assert_eq!(def.fields[1].1, Type::Str);
        assert!(source[def.span.start..def.span.end].starts_with("struct Player"));
        let damage = &program.functions[0];
        assert!(damage.params[0].0.mutable);
        assert_eq!(damage.params[0].1, Type::Struct(1));
        assert!(!damage.params[1].0.mutable);
        let StmtKind::SetField(var, field, _, Type::Void) = &damage.body[0].kind else {
            panic!("expected a field assignment")
        };
        assert_eq!((&*var.text, &*field.text), ("player", "health"));
        let main = &program.functions[1];
        let StmtKind::Let(_, Some(Type::Struct(1)), init) = &main.body[0].kind else {
            panic!()
        };
        let ExprKind::Construct(name, values) = &init.kind else {
            panic!()
        };
        assert_eq!(name.text, "Player");
        assert_eq!(values[0].0.text, "health");
        assert!(matches!(values[0].1.kind, ExprKind::Int(100)));
        let StmtKind::Expr(call) = &main.body[1].kind else {
            panic!()
        };
        let ExprKind::Call(_, args) = &call.kind else {
            panic!()
        };
        assert!(matches!(args[0].kind, ExprKind::Mut(_)));
        assert_eq!(&source[args[0].span.start..args[0].span.end], "mut player");
    }

    #[test]
    fn field_access_precedes_unary_and_compound_assignment_desugars_once() {
        let source = r#"
            struct Point { x: int, y: int, }
            fn move_x(mut p: Point, mut count: int) -> Point {
                p.x += -Point { y: 2, x: 3 }.x
                count -= 1
                return p
            }
            fn main() { print(move_x(mut p, mut k).x) }
        "#;
        let program = parse(source).unwrap();
        let f = &program.functions[0];
        assert_eq!(f.ret, Type::Struct(0));
        assert!(f.params[1].0.mutable);
        let StmtKind::SetField(_, _, value, _) = &f.body[0].kind else {
            panic!()
        };
        let ExprKind::Binary(lhs, Binary::Add, rhs) = &value.kind else {
            panic!()
        };
        assert!(matches!(lhs.kind, ExprKind::Field(..)));
        let ExprKind::Unary(Unary::Neg, operand) = &rhs.kind else {
            panic!()
        };
        assert!(matches!(operand.kind, ExprKind::Field(..)));
        assert_eq!(
            &source[operand.span.start..operand.span.end],
            "Point { y: 2, x: 3 }.x"
        );
    }

    #[test]
    fn only_real_declarations_disambiguate_literals_from_blocks() {
        let source = r#"
            // struct Pretend {}
            struct Switch { flag: bool }
            fn main() {
                print("struct Fake { }")
                let flag = true
                if flag { print("on") }
                if Fake { print("also a condition") }
                while Pretend { break }
                if Switch { flag: true }.flag { print("value") }
            }
        "#;
        let program = parse(source).unwrap();
        assert_eq!(program.structs.len(), 1);
        let body = &program.functions[0].body;
        for stmt in &body[2..4] {
            let StmtKind::If(condition, _, _) = &stmt.kind else {
                panic!()
            };
            assert!(matches!(condition.kind, ExprKind::Var(_)));
        }
        let StmtKind::If(condition, _, _) = &body[5].kind else {
            panic!()
        };
        assert!(matches!(condition.kind, ExprKind::Field(..)));
        assert!(parse("// struct Foo {} \nfn f(x: Foo) {}").is_err());
    }

    #[test]
    fn rejects_unsupported_struct_fields_and_mutation_targets() {
        for (source, code) in [
            ("struct snake { x: int }", "E0211"),
            ("struct _A { x: int }", "E0211"),
            ("struct A { child: B } struct B { ok: bool }", "E0212"),
            ("struct A { x: int y: int }", "E0201"),
            (
                "struct A { x: int } fn f() { let a = A { x: 1 y: 2 } }",
                "E0201",
            ),
            ("fn f() { g(mut p.x) }", "E0213"),
            ("fn f() { g(mut x + y) }", "E0213"),
            ("fn f() { g((mut x)) }", "E0201"),
            ("fn f() { let a = mut b }", "E0201"),
            ("fn f() { get().x += 1 }", "E0205"),
            ("fn f() { p.part.x = 1 }", "E0205"),
            ("fn f() { (p.x) = 1 }", "E0205"),
        ] {
            assert_eq!(parse(source).unwrap_err().code, code, "{source}");
        }
    }

    #[test]
    fn bounded_struct_literals_can_contain_field_reads() {
        let nested = |n| {
            format!(
                "fn main() {{ let x = {}1{} }} struct Point {{ x: int }}",
                "Point { x: ".repeat(n),
                " }.x".repeat(n),
            )
        };
        parse(&nested(30)).unwrap();
        assert_eq!(parse(&nested(10_000)).unwrap_err().code, "E0206");
    }

    #[test]
    fn recursion_and_expression_tree_height_are_bounded() {
        for body in [
            format!("let a = {}1", "(".repeat(10_000)),
            format!("let a = {}1", "1+".repeat(10_000)),
            format!("let a = {}1", "f(".repeat(10_000)),
            format!("let a = p{}", ".x".repeat(10_000)),
            "if true {".repeat(10_000),
            "if false {} else ".repeat(10_000),
        ] {
            let error = parse(&format!("fn main() {{ {body} }}")).unwrap_err();
            assert_eq!(error.code, "E0206");
        }
    }
}
