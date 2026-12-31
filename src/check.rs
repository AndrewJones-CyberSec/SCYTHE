//! Resolve functions before checking bodies so forward references and
//! recursion work. The backend only needs binding numbers and concrete types.
use crate::{ast::*, diagnostic::Diagnostic};
use std::collections::HashMap;
type Checked<T> = Result<T, Diagnostic>;

#[derive(Debug)]
struct Signature {
    params: Vec<Type>,
    ret: Type,
    definition: Option<Span>,
}

type Signatures = HashMap<String, Signature>;

fn builtins() -> Signatures {
    use Type::*;
    [
        // print is overloaded. Its one parameter accepts any non-void type.
        ("print", vec![Void], Void),
        ("read_int", vec![], Int),
        ("random", vec![Int], Int),
        ("min", vec![Int, Int], Int),
        ("max", vec![Int, Int], Int),
    ]
    .into_iter()
    .map(|(name, params, ret)| {
        (
            name.to_owned(),
            Signature {
                params,
                ret,
                definition: None,
            },
        )
    })
    .collect()
}

pub(crate) fn is_builtin(name: &str) -> bool {
    builtins().contains_key(name)
}

pub fn check(program: &mut Program) -> Checked<()> {
    let mut signatures = builtins();
    for f in &program.functions {
        if let Some(previous) = signatures.get(&f.name.text) {
            return Err(duplicate("function", &f.name, previous.definition));
        }
        if f.name.text == "main"
            && (!f.params.is_empty() || !matches!(f.ret, Type::Void | Type::Int))
        {
            return Err(Diagnostic::new(
                "E0602",
                f.name.span,
                "main takes no arguments and may only return an int",
            )
            .help("Start with fn main() { ... } or fn main() -> int { ... }"));
        }
        signatures.insert(
            f.name.text.clone(),
            Signature {
                params: f.params.iter().map(|p| p.1).collect(),
                ret: f.ret,
                definition: Some(f.name.span),
            },
        );
    }
    for f in &mut program.functions {
        let mut context = Context::new(&signatures, f.ret);
        for (name, ty) in &mut f.params {
            context.bind(name, *ty, true)?;
        }
        let stops = context.block(&mut f.body)?;
        if !stops && f.ret != Type::Void {
            return Err(Diagnostic::new(
                "E0501",
                f.name.span,
                format!(
                    "'{}' can finish without returning a value of type {}",
                    f.name.text, f.ret
                ),
            )
            .help(format!(
                "Return a value of type {} on every path, including after loops.",
                f.ret
            )));
        }
    }
    let mut tests = HashMap::new();
    for test in &mut program.tests {
        if let Some(old) = tests.insert(test.name.text.clone(), test.name.span) {
            return Err(duplicate("test", &test.name, Some(old)));
        }
        Context::new(&signatures, Type::Void).block(&mut test.body)?;
    }
    Ok(())
}

pub fn require_main(program: &Program) -> Checked<()> {
    if !program.functions.iter().any(|f| f.name.text == "main") {
        return Err(
            Diagnostic::new("E0601", Span::default(), "no main function to run")
                .help("Add fn main() { ... } or use scythe test for a test file."),
        );
    }
    Ok(())
}

fn duplicate(what: &str, name: &Name, previous: Option<Span>) -> Diagnostic {
    let err = Diagnostic::new(
        "E0301",
        name.span,
        format!("{what} '{}' is already defined", name.text),
    );
    if let Some(span) = previous {
        err.related(span, "previous definition")
    } else {
        err.help("Choose a name that is not a built-in function.")
    }
}

#[derive(Clone, Copy)]
struct Binding {
    ty: Type,
    id: usize,
    writable: bool,
    span: Span,
}

struct Context<'a> {
    functions: &'a Signatures,
    scopes: Vec<HashMap<String, Binding>>,
    next: usize,
    ret: Type,
    loops: usize,
}

impl<'a> Context<'a> {
    fn new(functions: &'a Signatures, ret: Type) -> Self {
        Self {
            functions,
            scopes: vec![HashMap::new()],
            next: 0,
            ret,
            loops: 0,
        }
    }

    fn bind(&mut self, name: &mut Name, ty: Type, writable: bool) -> Checked<()> {
        let scope = self.scopes.last_mut().unwrap();
        if let Some(b) = scope.get(&name.text) {
            return Err(duplicate("variable", name, Some(b.span)));
        }
        name.id = self.next;
        self.next += 1;
        scope.insert(
            name.text.clone(),
            Binding {
                ty,
                id: name.id,
                writable,
                span: name.span,
            },
        );
        Ok(())
    }

    fn resolve(&self, name: &mut Name) -> Checked<Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(b) = scope.get(&name.text) {
                name.id = b.id;
                return Ok(*b);
            }
        }
        Err(Diagnostic::new(
            "E0302",
            name.span,
            format!("unknown variable '{}'", name.text),
        )
        .help("Check the spelling or use let to define it before this line."))
    }

    /// True if every path leaves this block via return, break or continue.
    fn block(&mut self, body: &mut Block) -> Checked<bool> {
        let mut stops = false;
        for statement in body {
            if stops {
                return Err(
                    Diagnostic::new("E0502", statement.span, "this statement cannot run")
                        .help("The previous statement leaves the block on every path."),
                );
            }
            stops = self.statement(statement)?;
        }
        Ok(stops)
    }

    fn nested(
        &mut self,
        body: &mut Block,
        iterator: Option<&mut Name>,
        in_loop: bool,
    ) -> Checked<bool> {
        self.scopes.push(HashMap::new());
        if let Some(name) = iterator {
            self.bind(name, Type::Int, false)?;
        }
        self.loops += usize::from(in_loop);
        let stops = self.block(body)?;
        self.loops -= usize::from(in_loop);
        self.scopes.pop();
        Ok(stops)
    }

    fn statement(&mut self, stmt: &mut Stmt) -> Checked<bool> {
        use StmtKind::*;
        match &mut stmt.kind {
            Let(name, annotation, value) => {
                let ty = self.value(value)?;
                if let Some(required) = annotation {
                    expect(value.span, *required, ty)?;
                }
                self.bind(name, ty, true)?;
            }
            Assign(name, value) => {
                let binding = self.resolve(name)?;
                if !binding.writable {
                    return Err(Diagnostic::new(
                        "E0304",
                        name.span,
                        "a for-loop counter is read-only",
                    )
                    .related(binding.span, "counter declared here")
                    .help("Use a separate let binding for a value that changes."));
                }
                self.require(value, binding.ty)
                    .map_err(|e| e.related(binding.span, "variable declared here"))?;
            }
            Expr(expr) => {
                if !matches!(expr.kind, ExprKind::Call(..)) {
                    return Err(Diagnostic::new(
                        "E0503",
                        expr.span,
                        "a bare expression has no effect",
                    )
                    .help("Use print(...) to show it or let to store it."));
                }
                self.expr(expr)?;
            }
            Return(value) => {
                let actual = if let Some(expr) = value {
                    self.value(expr)?
                } else {
                    Type::Void
                };
                expect(stmt.span, self.ret, actual)?;
                return Ok(true);
            }
            Assert(expr) => self.require(expr, Type::Bool)?,
            If(condition, yes, no) => {
                self.require(condition, Type::Bool)?;
                let then_exits = self.nested(yes, None, false)?;
                let else_exits = self.nested(no, None, false)?;
                return Ok(then_exits && else_exits);
            }
            While(condition, body) => {
                self.require(condition, Type::Bool)?;
                self.nested(body, None, true)?;
            }
            For {
                var,
                start,
                end,
                body,
                ..
            } => {
                self.require(start, Type::Int)?;
                self.require(end, Type::Int)?;
                self.nested(body, Some(var), true)?;
            }
            Break | Continue => {
                if self.loops == 0 {
                    return Err(
                        Diagnostic::new("E0504", stmt.span, "loop control outside a loop")
                            .help("Use break or continue inside a while or for block."),
                    );
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn require(&self, expr: &mut Expr, required: Type) -> Checked<()> {
        let actual = self.value(expr)?;
        expect(expr.span, required, actual)
    }

    fn value(&self, expr: &mut Expr) -> Checked<Type> {
        let ty = self.expr(expr)?;
        if ty == Type::Void {
            return Err(Diagnostic::new(
                "E0402",
                expr.span,
                "this function does not return a value",
            )
            .help("Use a function that returns a value, or put this call on its own line."));
        }
        Ok(ty)
    }

    fn expr(&self, expr: &mut Expr) -> Checked<Type> {
        use Binary::*;
        use Type::*;
        expr.ty = match &mut expr.kind {
            ExprKind::Int(_) => Int,
            ExprKind::Str(_) => Str,
            ExprKind::Bool(_) => Bool,
            ExprKind::Var(name) => self.resolve(name)?.ty,
            ExprKind::Call(name, args) => self.call(name, args)?,
            ExprKind::Unary(op, arg) => {
                let ty = match op {
                    Unary::Neg => Int,
                    Unary::Not => Bool,
                };
                self.require(arg, ty)?;
                ty
            }
            ExprKind::Binary(left, op, right) => {
                let (operand, result) = match op {
                    Eq | Ne => (self.value(left)?, Bool),
                    Lt | Le | Gt | Ge => (Int, Bool),
                    And | Or => (Bool, Bool),
                    Add | Sub | Mul | Div | Rem => (Int, Int),
                };
                if !matches!(op, Eq | Ne) {
                    self.require(left, operand)?;
                }
                self.require(right, operand)?;
                result
            }
        };
        Ok(expr.ty)
    }

    fn call(&self, name: &Name, args: &mut [Expr]) -> Checked<Type> {
        let Some(sig) = self.functions.get(&name.text) else {
            return Err(self.unknown_function(name, args.len()));
        };
        if args.len() != sig.params.len() {
            let n = sig.params.len();
            let mut error = Diagnostic::new(
                "E0403",
                name.span,
                format!(
                    "'{}' expects {n} argument{}, found {}",
                    name.text,
                    if n == 1 { "" } else { "s" },
                    args.len()
                ),
            )
            .expected(n.to_string(), args.len().to_string());
            if let Some(span) = sig.definition {
                error = error.related(span, "function declared here");
            }
            return Err(error);
        }
        for (arg, &param) in args.iter_mut().zip(&sig.params) {
            let actual = self.value(arg)?;
            if param != Type::Void {
                expect(arg.span, param, actual).map_err(|e| match sig.definition {
                    Some(span) => e.related(span, "function declared here"),
                    None => e,
                })?;
            }
        }
        Ok(sig.ret)
    }

    fn unknown_function(&self, name: &Name, arity: usize) -> Diagnostic {
        let err = Diagnostic::new(
            "E0303",
            name.span,
            format!("unknown function '{}'", name.text),
        );
        if name.text.len() < 3 || self.scopes.iter().any(|s| s.contains_key(&name.text)) {
            return err
                .help("Check the spelling and make sure the function is defined in this file.");
        }
        let mut matches = self
            .functions
            .iter()
            .filter(|(key, sig)| sig.params.len() == arity && one_typo(&name.text, key));
        if let (Some((candidate, sig)), None) = (matches.next(), matches.next()) {
            let correction = err
                .help(format!("Did you mean '{candidate}'?"))
                .edit(name.span, candidate);
            if let Some(span) = sig.definition {
                correction.related(span, "possible match")
            } else {
                correction
            }
        } else {
            err.help("No unique spelling correction. Check the function name and argument count.")
        }
    }
}

fn expect(span: Span, wanted: Type, actual: Type) -> Checked<()> {
    if wanted == actual {
        return Ok(());
    }
    Err(
        Diagnostic::new("E0401", span, format!("expected {wanted}, found {actual}"))
            .expected(wanted.to_string(), actual.to_string())
            .help(match wanted {
                Type::Int => "Use a whole number such as 42.",
                Type::Bool => "Use true, false or a comparison such as score > 0.",
                Type::Str => "Use text in double quotes.",
                Type::Void => "Remove the return value or declare a return type with ->.",
            }),
    )
}

/// One insertion, deletion, substitution or adjacent swap. Identifiers are ASCII.
fn one_typo(a: &str, b: &str) -> bool {
    let (a, b) = if a.len() <= b.len() {
        (a.as_bytes(), b.as_bytes())
    } else {
        (b.as_bytes(), a.as_bytes())
    };
    if b.len() - a.len() > 1 {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if b.len() > a.len() {
        return a[i..] == b[i + 1..];
    }
    i < a.len()
        && (a[i + 1..] == b[i + 1..]
            || (i + 1 < a.len()
                && a[i] == b[i + 1]
                && a[i + 1] == b[i]
                && a[i + 2..] == b[i + 2..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn analyze(source: &str) -> Checked<()> {
        check(&mut crate::parser::parse(source)?)
    }
    #[test]
    fn function_correction_is_unique_or_absent() {
        for name in ["pritn", "prnt", "pront", "prints", "pprint"] {
            let err = analyze(&format!("fn main() {{ {name}(1) }}")).unwrap_err();
            assert_eq!(err.edit.unwrap().replacement, "print");
        }
        for text in [
            "fn main() { pritn(1, 2) }",
            "fn main() { let prnt = 0; prnt(1) }",
            "fn main() { prnt(1) } fn punt(x:int) {}",
        ] {
            let err = analyze(text).unwrap_err();
            assert_eq!(err.code, "E0303");
            assert!(err.edit.is_none());
        }
    }
    #[test]
    fn rejects_invalid_types_control_flow_and_scopes() {
        for (source, code) in [
            ("fn main() { let x = print(1) }", "E0402"),
            ("fn foo(n:int) -> int { if n == 1 { return 1 } }", "E0501"),
            ("fn foo(n:int) { let n = 0 }", "E0301"),
            ("fn main() { if true { let n = 1 } print(n) }", "E0302"),
            ("fn main() { let a = 3; a = \"hello\" }", "E0401"),
            ("fn main() { for i in 0..3 { i += 1 } }", "E0304"),
            ("fn main() { break }", "E0504"),
            ("fn main() { return; print(1) }", "E0502"),
            ("fn print() {}", "E0301"),
            ("fn main() -> bool { return true }", "E0602"),
            ("fn main() { assert true == 1 }", "E0401"),
            ("fn main() { let x = read_int(1) }", "E0403"),
            ("test \"one\" {} test \"one\" {}", "E0301"),
        ] {
            assert_eq!(analyze(source).unwrap_err().code, code, "{source}");
        }
    }
    #[test]
    fn recursive_calls_and_nested_scopes() {
        analyze(
            "fn main() { print(sum(5)) }
         fn sum(n:int) -> int { if n == 0 { return 0 } else { let n=n-1; return sum(n) + n + 1 } }",
        )
        .unwrap();
    }
}
