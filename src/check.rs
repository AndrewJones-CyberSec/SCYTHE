//! Resolve functions before checking bodies so forward references and
//! recursion work. The backend only needs binding numbers and concrete types.
use crate::{ast::*, diagnostic::Diagnostic};
use std::collections::HashMap;
type Checked<T> = Result<T, Diagnostic>;

#[derive(Clone, Copy)]
enum Parameter {
    Value(Type),
    Mutable(Type),
    Printable,
    Numeric,
    Floating,
    SameAsFirst,
}

#[derive(Clone, Copy)]
enum Returns {
    Fixed(Type),
    SameAsFirst,
}

struct Signature {
    params: Vec<Parameter>,
    ret: Returns,
    definition: Option<Span>,
}

type Signatures = HashMap<String, Signature>;

// Builtin overloads resolve during checking. A new builtin must declare its
// effects here so an input or random draw never becomes a cached test pass.
type Builtin = (&'static str, &'static [Parameter], Returns, bool);
const BUILTINS: &[Builtin] = {
    use Parameter::{Floating, Numeric, Printable, SameAsFirst, Value};
    use Returns::Fixed;
    use Type::*;
    &[
        // Name, parameter rules, result, deterministic without I/O.
        ("print", &[Printable], Fixed(Void), false),
        ("read_int", &[], Fixed(Int), false),
        ("read_float", &[], Fixed(F64), false),
        ("random", &[Value(Int)], Fixed(Int), false),
        ("min", &[Numeric, SameAsFirst], Returns::SameAsFirst, true),
        ("max", &[Numeric, SameAsFirst], Returns::SameAsFirst, true),
        ("abs", &[Floating], Returns::SameAsFirst, true),
        ("sqrt", &[Floating], Returns::SameAsFirst, true),
        ("is_nan", &[Floating], Fixed(Bool), true),
        ("is_finite", &[Floating], Fixed(Bool), true),
        ("float", &[Numeric], Fixed(F64), true),
        ("f64", &[Numeric], Fixed(F64), true),
        ("f32", &[Numeric], Fixed(F32), true),
        ("int", &[Numeric], Fixed(Int), true),
    ]
};

fn builtins() -> Signatures {
    BUILTINS
        .iter()
        .map(|&(name, params, ret, _)| {
            (
                name.to_owned(),
                Signature {
                    params: params.to_vec(),
                    ret,
                    definition: None,
                },
            )
        })
        .collect()
}

pub(crate) fn is_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|b| b.0 == name)
}

pub(crate) fn is_pure_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|&(n, _, _, pure)| pure && name == n)
}

pub fn check(program: &mut Program) -> Checked<()> {
    let mut signatures = builtins();
    let types = Types::new(&program.structs)?;
    for f in &program.functions {
        if let Some(&struct_id) = types.names.get(f.name.text.as_str()) {
            return Err(Diagnostic::new(
                "E0301",
                f.name.span,
                "a function cannot share its name with a struct",
            )
            .related(types.defs[struct_id].name.span, "struct declared here"));
        }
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
                params: f
                    .params
                    .iter()
                    .map(|(name, ty)| {
                        if name.mutable {
                            Parameter::Mutable(*ty)
                        } else {
                            Parameter::Value(*ty)
                        }
                    })
                    .collect(),
                ret: Returns::Fixed(f.ret),
                definition: Some(f.name.span),
            },
        );
    }
    for f in &mut program.functions {
        let mut context = Context::new(&signatures, &types, f.ret);
        for (name, ty) in &mut f.params {
            let writable = name.mutable || !matches!(ty, Type::Struct(_));
            context.bind(name, *ty, writable)?;
        }
        let stops = context.block(&mut f.body)?;
        if !stops && f.ret != Type::Void {
            return Err(Diagnostic::new(
                "E0501",
                f.name.span,
                format!(
                    "'{}' can finish without returning a value of type {}",
                    f.name.text,
                    f.ret.label(types.defs)
                ),
            )
            .help(format!(
                "Return a value of type {} on every path, including after loops.",
                f.ret.label(types.defs)
            )));
        }
    }
    let mut tests = HashMap::new();
    for test in &mut program.tests {
        if let Some(old) = tests.insert(test.name.text.clone(), test.name.span) {
            return Err(duplicate("test", &test.name, Some(old)));
        }
        Context::new(&signatures, &types, Type::Void).block(&mut test.body)?;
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

/// Newly declared types live in a single file-wide namespace. Layout is
/// declaration order, even if an initializer lists fields in a different order.
struct Types<'a> {
    defs: &'a [StructDef],
    names: HashMap<&'a str, usize>,
    fields: Vec<HashMap<&'a str, usize>>,
}

impl<'a> Types<'a> {
    fn new(defs: &'a [StructDef]) -> Checked<Self> {
        let mut names = HashMap::new();
        let mut fields = Vec::new();
        for (id, def) in defs.iter().enumerate() {
            if let Some(prev) = names.insert(def.name.text.as_str(), id) {
                return Err(duplicate("struct", &def.name, Some(defs[prev].name.span)));
            }
            if def.fields.is_empty() {
                return Err(Diagnostic::new(
                    "E0404",
                    def.name.span,
                    "a struct needs at least one field",
                ));
            }
            let mut indices = HashMap::new();
            for (slot, (name, _)) in def.fields.iter().enumerate() {
                if let Some(prev) = indices.insert(name.text.as_str(), slot) {
                    return Err(duplicate("field", name, Some(def.fields[prev].0.span)));
                }
            }
            fields.push(indices);
        }
        Ok(Self {
            defs,
            names,
            fields,
        })
    }

    fn field(&self, ty: Type, name: &mut Name) -> Checked<Type> {
        let Type::Struct(id) = ty else {
            return Err(Diagnostic::new(
                "E0405",
                name.span,
                format!("a value of type {ty} has no fields"),
            ));
        };
        let def = &self.defs[id];
        let Some(&index) = self.fields[id].get(name.text.as_str()) else {
            return Err(Diagnostic::new(
                "E0305",
                name.span,
                format!("'{}' has no field '{}'", def.name.text, name.text),
            )
            .related(def.name.span, "struct declared here"));
        };
        name.id = index;
        Ok(def.fields[index].1)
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
    types: &'a Types<'a>,
    scopes: Vec<HashMap<String, Binding>>,
    next: usize,
    ret: Type,
    loops: usize,
}

impl<'a> Context<'a> {
    fn new(functions: &'a Signatures, types: &'a Types<'a>, ret: Type) -> Self {
        Self {
            functions,
            types,
            scopes: vec![HashMap::new()],
            next: 0,
            ret,
            loops: 0,
        }
    }

    fn bind(&mut self, name: &mut Name, ty: Type, writable: bool) -> Checked<()> {
        if let Some(&id) = self.types.names.get(name.text.as_str()) {
            return Err(Diagnostic::new(
                "E0301",
                name.span,
                format!("'{}' is already a struct name", name.text),
            )
            .related(self.types.defs[id].name.span, "struct declared here")
            .help("Give the variable a different name, for example a lowercase name."));
        }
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

    // Only failed expression reads get suggestions. Never redirect a write
    // or a mutable argument. Two matching bindings (even shadowed) are ambiguous.
    fn suggest_variable(&self, error: Diagnostic, name: &Name) -> Diagnostic {
        if name.text.len() < 3 || self.functions.contains_key(&name.text) {
            return error;
        }
        let mut matches = self
            .scopes
            .iter()
            .flatten()
            .filter(|(key, _)| one_typo(&name.text, key));
        match (matches.next(), matches.next()) {
            (Some((candidate, binding)), None) if candidate.len() >= 3 => error
                .help(format!("Did you mean the variable '{candidate}'?"))
                .related(binding.span, "possible match declared here")
                .edit(name.span, candidate),
            _ => error,
        }
    }

    fn writable(&self, name: &mut Name) -> Checked<Binding> {
        let binding = self.resolve(name)?;
        if binding.writable {
            return Ok(binding);
        }
        if matches!(binding.ty, Type::Struct(_)) {
            return Err(Diagnostic::new(
                "E0701",
                name.span,
                format!("'{}' is a read-only struct parameter", name.text),
            )
            .related(binding.span, "parameter declared here")
            .help(
                "Use mut at both the parameter and the call site to change the caller's value.",
            ));
        }
        Err(
            Diagnostic::new("E0304", name.span, "a for-loop counter is read-only")
                .related(binding.span, "counter declared here")
                .help("Use a separate let binding for a value that changes."),
        )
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
                    self.expect(value.span, *required, ty)?;
                }
                self.bind(name, ty, true)?;
            }
            Assign(name, value) => {
                let binding = self.writable(name)?;
                self.require(value, binding.ty)
                    .map_err(|e| e.related(binding.span, "variable declared here"))?;
            }
            SetField(base, field, value, ty) => {
                *ty = self.writable(base)?.ty;
                let required = self.types.field(*ty, field)?;
                self.require(value, required)?;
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
                self.expect(stmt.span, self.ret, actual)?;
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
        self.expect(expr.span, required, actual)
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

    fn numeric(&self, expr: &mut Expr) -> Checked<Type> {
        let ty = self.value(expr)?;
        self.expect_numeric(expr.span, ty, false)?;
        Ok(ty)
    }

    fn expect_numeric(&self, span: Span, actual: Type, float_only: bool) -> Checked<()> {
        if actual.is_float() || (!float_only && actual.is_numeric()) {
            return Ok(());
        }
        let found = actual.label(self.types.defs);
        let wanted = if float_only {
            "float or f32"
        } else {
            "int, float or f32"
        };
        Err(
            Diagnostic::new("E0401", span, format!("expected {wanted}, found {found}"))
                .expected(wanted, found)
                .help(if float_only {
                    "Use a decimal such as 4.0 or convert a number with float(...) or f32(...)."
                } else {
                    "Use a number such as 42, 0.5 or 0.5f32."
                }),
        )
    }

    fn expr(&self, expr: &mut Expr) -> Checked<Type> {
        use Binary::*;
        use Type::*;
        expr.ty = match &mut expr.kind {
            ExprKind::Int(_) => Int,
            ExprKind::F32(_) => F32,
            ExprKind::F64(_) => F64,
            ExprKind::Str(_) => Str,
            ExprKind::Bool(_) => Bool,
            ExprKind::Var(name) => {
                self.resolve(name)
                    .map_err(|err| self.suggest_variable(err, name))?
                    .ty
            }
            ExprKind::Mut(name) => {
                return Err(Diagnostic::new(
                    "E0702",
                    name.span,
                    "mut must be a direct argument to a mutable parameter",
                ))
            }
            ExprKind::Construct(name, fields) => self.construct(name, fields)?,
            ExprKind::Field(base, field) => {
                let ty = self.value(base)?;
                self.types
                    .field(ty, field)
                    .map_err(|err| self.suggest_field(err, ty, field))?
            }
            ExprKind::Call(name, args) => self.call(name, args)?,
            ExprKind::Unary(Unary::Not, arg) => {
                self.require(arg, Bool)?;
                Bool
            }
            ExprKind::Unary(Unary::Neg, arg) => self.numeric(arg)?,
            ExprKind::Binary(left, op, right) => {
                let operand = match op {
                    Eq | Ne => {
                        let ty = self.value(left)?;
                        if matches!(ty, Struct(_)) {
                            return Err(Diagnostic::new(
                                "E0406",
                                expr.span,
                                "compare individual fields instead of whole structs",
                            ));
                        }
                        ty
                    }
                    And | Or => {
                        self.require(left, Bool)?;
                        Bool
                    }
                    _ => self.numeric(left)?,
                };
                self.require(right, operand)?;
                match op {
                    Add | Sub | Mul | Div | Rem => operand,
                    _ => Bool,
                }
            }
        };
        Ok(expr.ty)
    }

    // Only suggest edits to a field being read. Assigning to a different
    // field or changing a struct initializer needs a human decision.
    fn suggest_field(&self, error: Diagnostic, ty: Type, field: &Name) -> Diagnostic {
        let Type::Struct(id) = ty else {
            return error;
        };
        if field.text.len() < 3 {
            return error;
        }
        let mut choices = self.types.defs[id]
            .fields
            .iter()
            .filter(|(f, _)| one_typo(&field.text, &f.text));
        match (choices.next(), choices.next()) {
            (Some((candidate, _)), None) => error
                .help(format!("Did you mean the field '{}'?", candidate.text))
                .edit(field.span, &candidate.text),
            _ => error,
        }
    }

    fn construct(&self, name: &mut Name, fields: &mut [(Name, Expr)]) -> Checked<Type> {
        let Some(&id) = self.types.names.get(name.text.as_str()) else {
            return Err(Diagnostic::new(
                "E0306",
                name.span,
                format!("unknown struct '{}'", name.text),
            ));
        };
        name.id = id;
        let def = &self.types.defs[id];
        let ty = Type::Struct(id);
        let mut initialized = vec![None; def.fields.len()];
        for (field, value) in fields {
            let required = self.types.field(ty, field)?;
            if let Some(prev) = initialized[field.id].replace(field.span) {
                return Err(duplicate("initializer for field", field, Some(prev)));
            }
            self.require(value, required)?;
        }
        if let Some(missing) = initialized.iter().position(Option::is_none) {
            let (field, required) = &def.fields[missing];
            return Err(Diagnostic::new(
                "E0407",
                name.span,
                format!("missing field '{}' in {}", field.text, name.text),
            )
            .related(field.span, format!("expected a value of type {required}")));
        }
        Ok(ty)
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
        let mut exclusive = HashMap::new();
        let mut first = Type::Void;
        for (i, (arg, &param)) in args.iter_mut().zip(&sig.params).enumerate() {
            let mutable = matches!(param, Parameter::Mutable(_));
            let actual = match (&mut arg.kind, mutable) {
                (ExprKind::Mut(var), true) => {
                    let binding = self.writable(var)?;
                    if let Some(prev) = exclusive.insert(binding.id, var.span) {
                        return Err(alias(var.span, prev));
                    }
                    arg.ty = binding.ty;
                    binding.ty
                }
                (ExprKind::Mut(_), false) => {
                    return Err(Diagnostic::new(
                        "E0702",
                        arg.span,
                        "this parameter does not accept mut",
                    )
                    .help("Pass the value without mut."))
                }
                (_, true) => {
                    return Err(Diagnostic::new(
                        "E0703",
                        arg.span,
                        format!("'{}' requires a mutable argument here", name.text),
                    )
                    .help("Pass a local variable as mut name to allow changes to it."))
                }
                (_, false) => self.value(arg)?,
            };
            if i == 0 {
                first = actual;
            }
            match param {
                Parameter::Value(ty) | Parameter::Mutable(ty) => {
                    self.expect(arg.span, ty, actual)
                        .map_err(|e| match sig.definition {
                            Some(span) => e.related(span, "function declared here"),
                            None => e,
                        })?;
                }
                Parameter::SameAsFirst => self.expect(arg.span, first, actual)?,
                Parameter::Numeric => self.expect_numeric(arg.span, actual, false)?,
                Parameter::Floating => self.expect_numeric(arg.span, actual, true)?,
                Parameter::Printable if matches!(actual, Type::Struct(_)) => {
                    return Err(Diagnostic::new(
                        "E0408",
                        arg.span,
                        "print accepts a number, bool or str",
                    )
                    .help("Choose a field to print, for example print(player.name)."));
                }
                Parameter::Printable => {}
            }
        }
        if !exclusive.is_empty() {
            for arg in args {
                if !matches!(arg.kind, ExprKind::Mut(_)) {
                    reject_aliases(arg, &exclusive)?;
                }
            }
        }
        Ok(match sig.ret {
            Returns::Fixed(ty) => ty,
            Returns::SameAsFirst => first,
        })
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

    fn expect(&self, span: Span, wanted: Type, actual: Type) -> Checked<()> {
        if wanted == actual {
            return Ok(());
        }
        let expected = wanted.label(self.types.defs);
        let found = actual.label(self.types.defs);
        Err(
            Diagnostic::new("E0401", span, format!("expected {expected}, found {found}"))
                .expected(expected, found)
                .help(match wanted {
                    Type::Int if actual.is_float() => "For decimal arithmetic, convert the integer with float(...) or f32(...). Use int(...) only to discard a fraction. It traps on non-finite or out-of-range input.",
                    Type::Int => "Use a whole number such as 42.",
                    Type::F32 => "Use a single-precision literal such as 0.5f32 or convert explicitly with f32(...).",
                    Type::F64 => "Use a decimal such as 0.5 or convert explicitly with float(...).",
                    Type::Bool => "Use true, false or a comparison such as score > 0.",
                    Type::Str => "Use text in double quotes.",
                    Type::Void => "Remove the return value or declare a return type with ->.",
                    Type::Struct(_) => "Use a value of the declared struct type.",
                }),
        )
    }
}

fn alias(span: Span, previous: Span) -> Diagnostic {
    Diagnostic::new(
        "E0704",
        span,
        "the same variable cannot be used twice in a call that borrows it mutably",
    )
    .related(previous, "mutable argument")
    .help("Read the other value into a separate let binding before the call.")
}

/// Mut arguments are exclusive for the entire call. Look inside all other
/// arguments, including nested calls, field reads and initializers.
fn reject_aliases(expr: &Expr, exclusive: &HashMap<usize, Span>) -> Checked<()> {
    match &expr.kind {
        ExprKind::Var(n) | ExprKind::Mut(n) => {
            if let Some(&prev) = exclusive.get(&n.id) {
                return Err(alias(n.span, prev));
            }
        }
        ExprKind::Unary(_, e) | ExprKind::Field(e, _) => reject_aliases(e, exclusive)?,
        ExprKind::Binary(lhs, _, rhs) => {
            reject_aliases(lhs, exclusive)?;
            reject_aliases(rhs, exclusive)?;
        }
        ExprKind::Call(_, args) => {
            for arg in args {
                reject_aliases(arg, exclusive)?;
            }
        }
        ExprKind::Construct(_, fields) => {
            for (_, e) in fields {
                reject_aliases(e, exclusive)?;
            }
        }
        ExprKind::Int(_)
        | ExprKind::F32(_)
        | ExprKind::F64(_)
        | ExprKind::Str(_)
        | ExprKind::Bool(_) => {}
    }
    Ok(())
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
