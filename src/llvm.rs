//! Native code generation from the checked tree, using LLVM's textual IR.
//! Local slots are all allocated in the entry block. Even an unoptimized loop
//! reuses a fixed stack frame, and LLVM can promote the slots to SSA registers.

use crate::ast::*;
use crate::diagnostic::Lines;
use crate::graph::{Definition, Graph};
use std::collections::HashMap;
use std::fmt::{self, Arguments, Write};

const PRELUDE: &str = r#"source_filename = "scythe"

declare void @sc_print_int(i64)
declare void @sc_print_f32(float)
declare void @sc_print_f64(double)
declare void @sc_print_bool(i64)
declare void @sc_print_str(ptr)
declare i64 @sc_read_int()
declare double @sc_read_float()
declare i64 @sc_random(i64)
declare i64 @llvm.smin.i64(i64, i64)
declare i64 @llvm.smax.i64(i64, i64)
declare float @llvm.minnum.f32(float, float)
declare double @llvm.minnum.f64(double, double)
declare float @llvm.maxnum.f32(float, float)
declare double @llvm.maxnum.f64(double, double)
declare float @llvm.fabs.f32(float)
declare double @llvm.fabs.f64(double)
declare float @llvm.sqrt.f32(float)
declare double @llvm.sqrt.f64(double)
declare i64 @sc_equal(ptr, ptr)
declare void @sc_assert(i64, i64) cold
declare void @sc_overflow(i64) cold noreturn
declare void @sc_invalid_int(i64) cold noreturn
declare i64 @sc_div(i64, i64, i64) cold
declare i64 @sc_rem(i64, i64, i64) cold

declare {i64, i1} @llvm.sadd.with.overflow.i64(i64, i64)
declare {i64, i1} @llvm.ssub.with.overflow.i64(i64, i64)
declare {i64, i1} @llvm.smul.with.overflow.i64(i64, i64)
"#;

struct IrType(Type);

impl fmt::Display for IrType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Type::Int => f.write_str("i64"),
            Type::F32 => f.write_str("float"),
            Type::F64 => f.write_str("double"),
            Type::Bool => f.write_str("i1"),
            Type::Str => f.write_str("ptr"),
            Type::Void => f.write_str("void"),
            Type::Struct(index) => write!(f, "%s{index}"),
        }
    }
}

fn float_suffix(t: Type) -> &'static str {
    match t {
        Type::F32 => "f32",
        Type::F64 => "f64",
        _ => unreachable!("expected a floating-point type"),
    }
}

// LLVM's hexadecimal float spelling uses binary64 bits even for a float.
// Widening the already rounded f32 is exact, including subnormals and -0.
fn float_literal(n: f64) -> String {
    format!("0x{:016X}", n.to_bits())
}

pub fn emit(program: &Program, source: &str, tests: bool) -> String {
    module(program, source, tests, &[])
}

/// Reaper test mode. Each nonempty range identifies the replacement text in
/// the final candidate. The corresponding bit reports evaluation of the
/// smallest enclosing expression, not merely entry into its function.
pub fn emit_probed(program: &Program, source: &str, edits: &[Span]) -> String {
    module(program, source, true, edits)
}

fn module(program: &Program, source: &str, tests: bool, edits: &[Span]) -> String {
    let lines = Lines::new(source);
    let mut literals = Literals::default();
    let mut ir = String::from(PRELUDE);
    let mut probes: Vec<_> = edits
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, span)| span.start < span.end)
        .collect();
    if !probes.is_empty() {
        ir.push_str("declare void @sc_hit(i64)\n");
    }
    for (index, def) in program.structs.iter().enumerate() {
        write!(ir, "%s{index} = type {{ ").unwrap();
        for (field, (_, t)) in def.fields.iter().enumerate() {
            if field != 0 {
                ir.push_str(", ");
            }
            write!(ir, "{}", IrType(*t)).unwrap();
        }
        ir.push_str(" }\n");
    }
    // Analyze the whole file, then omit functions this entry cannot call.
    // In particular, test helpers should add no code to a normal build.
    let graph = Graph::new(program);
    let main = graph.function("main");
    let needed = if tests {
        graph.reachable((0..program.tests.len()).map(Definition::Test))
    } else {
        graph.reachable(main.map(Definition::Function))
    };
    for index in needed {
        let f = &program.functions[index];
        let name = format!("sc_fn_{}", f.name.text);
        Procedure::new(&lines, &mut literals, &mut probes)
            .define(&mut ir, &name, &f.params, f.ret, &f.body);
    }
    if tests {
        for (index, test) in program.tests.iter().enumerate() {
            let name = format!("sc_case_{index}");
            Procedure::new(&lines, &mut literals, &mut probes).define(
                &mut ir,
                &name,
                &[],
                Type::Void,
                &test.body,
            );
        }
        test_dispatch(&mut ir, program.tests.len());
    } else {
        ir.push_str("\ndefine i32 @main() {\n");
        if main.is_some_and(|i| program.functions[i].ret == Type::Int) {
            ir.push_str("  %result = call i64 @sc_fn_main()\n  %status = trunc i64 %result to i32\n  ret i32 %status\n");
        } else {
            ir.push_str("  call void @sc_fn_main()\n  ret i32 0\n");
        }
        ir.push_str("}\n");
    }
    ir.push_str(&literals.definitions);
    ir
}

/// The driver runs one test per process, so a trap cannot hide later failures.
fn test_dispatch(ir: &mut String, count: usize) {
    ir.push_str("\ndeclare void @llvm.trap()\ndefine void @sc_test(i64 %index) {\n  switch i64 %index, label %invalid [\n");
    for index in 0..count {
        writeln!(ir, "    i64 {index}, label %case{index}").unwrap();
    }
    ir.push_str("  ]\ninvalid:\n  call void @llvm.trap()\n  unreachable\n");
    for index in 0..count {
        writeln!(
            ir,
            "case{index}:\n  call void @sc_case_{index}()\n  ret void"
        )
        .unwrap();
    }
    ir.push_str("}\n");
}

#[derive(Default)]
struct Literals {
    ids: HashMap<String, usize>,
    definitions: String,
}

impl Literals {
    /// Pool by value in source order. Only literal bytes, never syntax, come
    /// from the string token. LLVM hex escapes encode UTF-8 one byte at a time.
    fn intern(&mut self, text: &str) -> String {
        if let Some(id) = self.ids.get(text) {
            return format!("@str{id}");
        }
        let id = self.ids.len();
        self.ids.insert(text.to_owned(), id);
        let out = &mut self.definitions;
        write!(
            out,
            "@str{id} = private unnamed_addr constant [{} x i8] c\"",
            text.len() + 1
        )
        .unwrap();
        for byte in text.bytes() {
            match byte {
                b' '..=b'~' if byte != b'"' && byte != b'\\' => out.push(byte as char),
                _ => write!(out, "\\{byte:02X}").unwrap(),
            }
        }
        out.push_str("\\00\"\n");
        format!("@str{id}")
    }
}

#[derive(Clone, Copy)]
struct Loop {
    next: usize,
    exit: usize,
}

/// Each procedure owns a separate register/label namespace. Track the current
/// block because even a single expression may branch (overflow or &&/||).
struct Procedure<'a> {
    lines: &'a Lines,
    strings: &'a mut Literals,
    probes: &'a mut Vec<(usize, Span)>,
    slots: String,
    body: String,
    serial: usize,
    current: usize,
    loops: Vec<Loop>,
}

impl<'a> Procedure<'a> {
    fn new(
        lines: &'a Lines,
        strings: &'a mut Literals,
        probes: &'a mut Vec<(usize, Span)>,
    ) -> Self {
        Self {
            lines,
            strings,
            probes,
            slots: String::new(),
            body: String::new(),
            serial: 0,
            current: 0,
            loops: Vec::new(),
        }
    }

    fn define(
        mut self,
        ir: &mut String,
        name: &str,
        params: &[(Name, Type)],
        ret: Type,
        body: &Block,
    ) {
        write!(ir, "\ndefine internal {} @{name}(", IrType(ret)).unwrap();
        for (index, (param, t)) in params.iter().enumerate() {
            if index > 0 {
                ir.push_str(", ");
            }
            if param.mutable {
                // The caller lends its slot directly. Exclusivity is checked
                // at every call, including forwards of a borrowed parameter.
                write!(ir, "ptr noalias %v{}", param.id).unwrap();
            } else {
                write!(ir, "{} %arg{index}", IrType(*t)).unwrap();
                self.slot(param, *t);
                self.store(param, *t, &format!("%arg{index}"));
            }
        }
        ir.push_str(") {\nb0:\n");
        if self.block(body) {
            // The checker has proved that every non-void function returns.
            self.body.push_str(if ret == Type::Void {
                "  ret void\n"
            } else {
                "  unreachable\n"
            });
        }
        ir.push_str(&self.slots);
        ir.push_str(&self.body);
        ir.push_str("}\n");
    }

    fn fresh(&mut self) -> usize {
        self.serial += 1;
        self.serial
    }

    fn value(&mut self, instruction: Arguments<'_>) -> String {
        let reg = format!("%t{}", self.fresh());
        writeln!(self.body, "  {reg} = {instruction}").unwrap();
        reg
    }

    fn slot(&mut self, var: &Name, t: Type) {
        writeln!(self.slots, "  %v{} = alloca {}", var.id, IrType(t)).unwrap();
    }

    fn store(&mut self, var: &Name, t: Type, value: &str) {
        writeln!(self.body, "  store {} {value}, ptr %v{}", IrType(t), var.id).unwrap();
    }

    fn field_ptr(&mut self, base: &Name, t: Type, field: &Name) -> String {
        self.value(format_args!(
            "getelementptr inbounds {}, ptr %v{}, i32 0, i32 {}",
            IrType(t),
            base.id,
            field.id
        ))
    }

    fn label(&mut self, id: usize) {
        writeln!(self.body, "b{id}:").unwrap();
        self.current = id;
    }

    fn jump(&mut self, destination: usize) {
        writeln!(self.body, "  br label %b{destination}").unwrap();
    }

    fn branch(&mut self, condition: &str, yes: usize, no: usize) {
        writeln!(
            self.body,
            "  br i1 {condition}, label %b{yes}, label %b{no}"
        )
        .unwrap();
    }

    /// Each of these runtime calls terminates on the inputs on its failure
    /// edge. Keeping the call off the success path lets LLVM fold proven checks.
    fn trap_if(&mut self, invalid: &str, failure: Arguments<'_>) {
        let (fail, ok) = (self.fresh(), self.fresh());
        self.branch(invalid, fail, ok);
        self.label(fail);
        writeln!(self.body, "  call {failure}\n  unreachable").unwrap();
        self.label(ok);
    }

    /// False means all paths terminated, so the caller must not append a jump.
    fn block(&mut self, body: &Block) -> bool {
        for stmt in body {
            match &stmt.kind {
                StmtKind::Let(name, _, expr) | StmtKind::Assign(name, expr) => {
                    let value = self.expr(expr);
                    if matches!(stmt.kind, StmtKind::Let(..)) {
                        self.slot(name, expr.ty);
                    }
                    self.store(name, expr.ty, &value);
                }
                StmtKind::SetField(base, field, expr, t) => {
                    let value = self.expr(expr);
                    let address = self.field_ptr(base, *t, field);
                    writeln!(
                        self.body,
                        "  store {} {value}, ptr {address}",
                        IrType(expr.ty)
                    )
                    .unwrap();
                }
                StmtKind::Expr(expr) => {
                    self.expr(expr);
                }
                StmtKind::Assert(expr) => {
                    let value = self.expr(expr);
                    let failed = self.value(format_args!("xor i1 {value}, true"));
                    let line = self.lines.line(stmt.span.start);
                    self.trap_if(&failed, format_args!("void @sc_assert(i64 0, i64 {line})"));
                }
                StmtKind::Return(expr) => {
                    if let Some(e) = expr {
                        let v = self.expr(e);
                        writeln!(self.body, "  ret {} {v}", IrType(e.ty)).unwrap();
                    } else {
                        self.body.push_str("  ret void\n");
                    }
                    return false;
                }
                StmtKind::Break | StmtKind::Continue => {
                    let target = *self.loops.last().expect("checked loop control");
                    self.jump(if matches!(stmt.kind, StmtKind::Break) {
                        target.exit
                    } else {
                        target.next
                    });
                    return false;
                }
                StmtKind::If(condition, yes, no) => {
                    let cond = self.expr(condition);
                    let (then_block, else_block, merge) =
                        (self.fresh(), self.fresh(), self.fresh());
                    self.branch(&cond, then_block, else_block);
                    self.label(then_block);
                    let yes_falls_through = self.block(yes);
                    if yes_falls_through {
                        self.jump(merge);
                    }
                    self.label(else_block);
                    let no_falls_through = self.block(no);
                    if no_falls_through {
                        self.jump(merge);
                    }
                    if !yes_falls_through && !no_falls_through {
                        return false;
                    }
                    self.label(merge);
                }
                StmtKind::While(condition, body) => {
                    let (next, enter, exit) = (self.fresh(), self.fresh(), self.fresh());
                    self.jump(next);
                    self.label(next);
                    let cond = self.expr(condition);
                    self.branch(&cond, enter, exit);
                    self.label(enter);
                    self.loop_body(body, Loop { next, exit });
                    self.label(exit);
                }
                StmtKind::For {
                    var,
                    start,
                    end,
                    inclusive,
                    body,
                } => {
                    self.range(var, start, end, *inclusive, body);
                }
            }
        }
        true
    }

    fn loop_body(&mut self, body: &Block, targets: Loop) {
        self.loops.push(targets);
        if self.block(body) {
            self.jump(targets.next);
        }
        self.loops.pop();
    }

    fn range(&mut self, var: &Name, start: &Expr, end: &Expr, inclusive: bool, body: &Block) {
        // Evaluate both endpoints exactly once, before the first iteration.
        let first = self.expr(start);
        let last = self.expr(end);
        self.slot(var, Type::Int);
        self.store(var, Type::Int, &first);
        let (check, enter, next, exit) = (self.fresh(), self.fresh(), self.fresh(), self.fresh());
        self.jump(check);
        self.label(check);
        let i = self.value(format_args!("load i64, ptr %v{}", var.id));
        let cmp = if inclusive { "sle" } else { "slt" };
        let within = self.value(format_args!("icmp {cmp} i64 {i}, {last}"));
        self.branch(&within, enter, exit);
        self.label(enter);
        self.loop_body(body, Loop { next, exit });
        self.label(next);
        if inclusive {
            // A continue on an inclusive MAX endpoint must also skip the add.
            let done = self.value(format_args!("icmp eq i64 {i}, {last}"));
            let step = self.fresh();
            self.branch(&done, exit, step);
            self.label(step);
        }
        let incremented = self.value(format_args!("add nsw i64 {i}, 1"));
        self.store(var, Type::Int, &incremented);
        self.jump(check);
        self.label(exit);
    }

    fn expr(&mut self, e: &Expr) -> String {
        let result = match &e.kind {
            ExprKind::Int(n) => n.to_string(),
            ExprKind::F32(n) => float_literal(f64::from(*n)),
            ExprKind::F64(n) => float_literal(*n),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Str(s) => self.strings.intern(s),
            ExprKind::Var(v) => self.value(format_args!("load {}, ptr %v{}", IrType(e.ty), v.id)),
            ExprKind::Mut(v) => format!("%v{}", v.id),
            ExprKind::Construct(_, fields) => {
                // Evaluate in source order but place each result at its
                // declaration index. No heap or temporary buffer is needed.
                let mut aggregate = String::from("zeroinitializer");
                for (field, expr) in fields {
                    let value = self.expr(expr);
                    aggregate = self.value(format_args!(
                        "insertvalue {} {aggregate}, {} {value}, {}",
                        IrType(e.ty),
                        IrType(expr.ty),
                        field.id
                    ));
                }
                aggregate
            }
            ExprKind::Field(base, field) => {
                if let ExprKind::Var(var) = &base.kind {
                    // Read only this field, even in an unoptimized build.
                    let address = self.field_ptr(var, base.ty, field);
                    self.record_hits(base.span);
                    self.value(format_args!("load {}, ptr {address}", IrType(e.ty)))
                } else {
                    // A constructor or function return already holds a value.
                    let value = self.expr(base);
                    self.value(format_args!(
                        "extractvalue {} {value}, {}",
                        IrType(base.ty),
                        field.id
                    ))
                }
            }
            ExprKind::Call(name, args) => self.call(name, args, e.ty),
            ExprKind::Unary(op, arg) => {
                let val = self.expr(arg);
                match op {
                    Unary::Not => self.value(format_args!("xor i1 {val}, true")),
                    Unary::Neg if arg.ty.is_float() => {
                        self.value(format_args!("fneg {} {val}", IrType(arg.ty)))
                    }
                    Unary::Neg => self.arithmetic("ssub", "0", &val, self.lines.line(e.span.start)),
                }
            }
            ExprKind::Binary(lhs, op, rhs) => {
                let a = self.expr(lhs);
                if matches!(op, Binary::And | Binary::Or) {
                    self.short_circuit(&a, *op, rhs)
                } else {
                    let b = self.expr(rhs);
                    self.binary(*op, lhs.ty, &a, &b, e.span)
                }
            }
        };
        self.record_hits(e.span);
        result
    }

    fn record_hits(&mut self, span: Span) {
        // Walk postorder so a child consumes its probe before its parent.
        // In particular, an unevaluated RHS must leave its bit clear even
        // when its short-circuit parent produces a value.
        if !self.probes.is_empty() {
            self.probes.retain(|(index, edit)| {
                if span.start <= edit.start && edit.end <= span.end {
                    writeln!(self.body, "  call void @sc_hit(i64 {index})").unwrap();
                    false
                } else {
                    true
                }
            });
        }
    }

    fn short_circuit(&mut self, lhs: &str, op: Binary, rhs: &Expr) -> String {
        let before = self.current;
        let (right, merge) = (self.fresh(), self.fresh());
        if op == Binary::And {
            self.branch(lhs, right, merge);
        } else {
            self.branch(lhs, merge, right);
        }
        self.label(right);
        let value = self.expr(rhs);
        let after = self.current;
        self.jump(merge);
        self.label(merge);
        self.value(format_args!(
            "phi i1 [ {lhs}, %b{before} ], [ {value}, %b{after} ]"
        ))
    }

    fn binary(&mut self, op: Binary, t: Type, lhs: &str, rhs: &str, span: Span) -> String {
        use Binary::*;
        if t.is_float() {
            // No fast-math flags. NaN compares unequal even to itself.
            let instruction = match op {
                Add => "fadd",
                Sub => "fsub",
                Mul => "fmul",
                Div => "fdiv",
                Rem => "frem",
                Eq => "fcmp oeq",
                Ne => "fcmp une",
                Lt => "fcmp olt",
                Le => "fcmp ole",
                Gt => "fcmp ogt",
                Ge => "fcmp oge",
                And | Or => unreachable!("logical operators require booleans"),
            };
            return self.value(format_args!("{instruction} {} {lhs}, {rhs}", IrType(t)));
        }
        let predicate = match op {
            And | Or => unreachable!("short-circuit operands require branches"),
            Add | Sub | Mul => {
                let name = match op {
                    Add => "sadd",
                    Sub => "ssub",
                    _ => "smul",
                };
                return self.arithmetic(name, lhs, rhs, self.lines.line(span.start));
            }
            Div | Rem => {
                let name = if op == Div { "div" } else { "rem" };
                return self.division(name, lhs, rhs, self.lines.line(span.start));
            }
            Eq | Ne if t == Type::Str => {
                let equal = self.value(format_args!("call i64 @sc_equal(ptr {lhs}, ptr {rhs})"));
                let pred = if op == Eq { "ne" } else { "eq" };
                return self.value(format_args!("icmp {pred} i64 {equal}, 0"));
            }
            Eq => "eq",
            Ne => "ne",
            Lt => "slt",
            Le => "sle",
            Gt => "sgt",
            Ge => "sge",
        };
        self.value(format_args!("icmp {predicate} {} {lhs}, {rhs}", IrType(t)))
    }

    fn arithmetic(&mut self, name: &str, a: &str, b: &str, line: usize) -> String {
        let pair = self.value(format_args!(
            "call {{i64, i1}} @llvm.{name}.with.overflow.i64(i64 {a}, i64 {b})"
        ));
        let overflow = self.value(format_args!("extractvalue {{i64, i1}} {pair}, 1"));
        self.trap_if(&overflow, format_args!("void @sc_overflow(i64 {line})"));
        self.value(format_args!("extractvalue {{i64, i1}} {pair}, 0"))
    }

    fn division(&mut self, op: &str, a: &str, b: &str, line: usize) -> String {
        // LLVM's signed division and remainder are both undefined for zero
        // divisors and MIN / -1. Only take the native operation on valid inputs.
        let zero = self.value(format_args!("icmp eq i64 {b}, 0"));
        let neg_one = self.value(format_args!("icmp eq i64 {b}, -1"));
        let min = self.value(format_args!("icmp eq i64 {a}, {}", i64::MIN));
        let overflow = self.value(format_args!("and i1 {min}, {neg_one}"));
        let invalid = self.value(format_args!("or i1 {zero}, {overflow}"));
        self.trap_if(
            &invalid,
            format_args!("i64 @sc_{op}(i64 {a}, i64 {b}, i64 {line})"),
        );
        self.value(format_args!("s{op} i64 {a}, {b}"))
    }

    fn convert(&mut self, arg: &Expr, target: Type, span: Span) -> String {
        let value = self.expr(arg);
        if arg.ty == target {
            return value;
        }
        let from = IrType(arg.ty);
        let operation = match (arg.ty, target) {
            (Type::Int, Type::F32 | Type::F64) => "sitofp",
            (Type::F32, Type::F64) => "fpext",
            (Type::F64, Type::F32) => "fptrunc",
            (Type::F32 | Type::F64, Type::Int) => {
                // fptosi produces poison on non-finite or out-of-range input.
                // Both widths represent ±2^63 exactly, unlike i64::MAX. Use
                // unordered comparisons so NaN also goes to the failure block.
                let low = self.value(format_args!("fcmp ult {from} {value}, 0xC3E0000000000000"));
                let high = self.value(format_args!("fcmp uge {from} {value}, 0x43E0000000000000"));
                let invalid = self.value(format_args!("or i1 {low}, {high}"));
                let line = self.lines.line(span.start);
                self.trap_if(&invalid, format_args!("void @sc_invalid_int(i64 {line})"));
                "fptosi"
            }
            _ => unreachable!("checked numeric conversion"),
        };
        self.value(format_args!(
            "{operation} {from} {value} to {}",
            IrType(target)
        ))
    }

    fn float_unary(&mut self, name: &str, arg: &Expr) -> String {
        let value = self.expr(arg);
        let t = IrType(arg.ty);
        if name == "is_nan" {
            return self.value(format_args!("fcmp uno {t} {value}, {value}"));
        }
        let intrinsic = if name == "sqrt" { "sqrt" } else { "fabs" };
        let result = self.value(format_args!(
            "call {t} @llvm.{intrinsic}.{}({t} {value})",
            float_suffix(arg.ty)
        ));
        if name == "is_finite" {
            // abs(x) < +infinity excludes either infinity and every NaN.
            self.value(format_args!("fcmp olt {t} {result}, 0x7FF0000000000000"))
        } else {
            result
        }
    }

    fn float_extreme(&mut self, name: &str, args: &[Expr], t: Type) -> String {
        let a = self.expr(&args[0]);
        let b = self.expr(&args[1]);
        let ty = IrType(t);
        let suffix = float_suffix(t);
        // minnum/maxnum select the numeric operand when the other is NaN.
        // They leave signed-zero ties unspecified. Equal nonzero operands have
        // identical bits, so the same operation handles all ordered ties.
        let numeric = self.value(format_args!(
            "call {ty} @llvm.{name}num.{suffix}({ty} {a}, {ty} {b})"
        ));
        let equal = self.value(format_args!("fcmp oeq {ty} {a}, {b}"));
        let bits = if t == Type::F32 { "i32" } else { "i64" };
        let left = self.value(format_args!("bitcast {ty} {a} to {bits}"));
        let right = self.value(format_args!("bitcast {ty} {b} to {bits}"));
        let sign = if name == "min" { "or" } else { "and" };
        let tie = self.value(format_args!("{sign} {bits} {left}, {right}"));
        let tied = self.value(format_args!("bitcast {bits} {tie} to {ty}"));
        self.value(format_args!(
            "select i1 {equal}, {ty} {tied}, {ty} {numeric}"
        ))
    }

    fn call(&mut self, callee: &Name, args: &[Expr], ret: Type) -> String {
        let name = callee.text.as_str();
        match name {
            "int" | "float" | "f32" | "f64" => return self.convert(&args[0], ret, callee.span),
            "sqrt" | "abs" | "is_finite" | "is_nan" => return self.float_unary(name, &args[0]),
            "min" | "max" if ret.is_float() => return self.float_extreme(name, args, ret),
            _ => {}
        }
        // Materialize operands left-to-right, including calls with side effects.
        let mut arguments = String::new();
        for (index, arg) in args.iter().enumerate() {
            let val = self.expr(arg);
            if index > 0 {
                arguments.push_str(", ");
            }
            if matches!(arg.kind, ExprKind::Mut(_)) {
                write!(arguments, "ptr {val}").unwrap();
            } else if name == "print" && arg.ty == Type::Bool {
                let wide = self.value(format_args!("zext i1 {val} to i64"));
                write!(arguments, "i64 {wide}").unwrap();
            } else {
                write!(arguments, "{} {val}", IrType(arg.ty)).unwrap();
            }
        }
        let symbol = match name {
            "print" if args[0].ty.is_float() => format!("sc_print_{}", float_suffix(args[0].ty)),
            "print" => format!("sc_print_{}", args[0].ty),
            "min" | "max" => format!("llvm.s{name}.i64"),
            "random" | "read_int" | "read_float" => format!("sc_{name}"),
            _ => format!("sc_fn_{name}"),
        };
        if ret == Type::Void {
            writeln!(self.body, "  call void @{symbol}({arguments})").unwrap();
            String::new()
        } else {
            self.value(format_args!("call {} @{symbol}({arguments})", IrType(ret)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(source: &str, tests: bool) -> String {
        let mut program = crate::parser::parse(source).unwrap();
        crate::check::check(&mut program).unwrap();
        emit(&program, source, tests)
    }

    #[test]
    fn pools_utf8_strings_with_exact_byte_lengths_and_safe_escapes() {
        let mut pool = Literals::default();
        let string = "é\"\\\n";
        assert_eq!(pool.intern(string), "@str0");
        assert_eq!(pool.intern(""), "@str1");
        assert_eq!(pool.intern(string), "@str0");
        assert_eq!(
            pool.definitions,
            r#"@str0 = private unnamed_addr constant [6 x i8] c"\C3\A9\22\5C\0A\00"
@str1 = private unnamed_addr constant [1 x i8] c"\00"
"#
        );
    }

    #[test]
    fn inferred_and_explicit_locals_emit_identical_native_operations() {
        let source = "fn main() { let score = read_int(); print(score + 42) }";
        let inferred = compile(source, false);
        let explicit = compile(&source.replace("score =", "score: int ="), false);
        assert_eq!(inferred, explicit);
        assert!(inferred.contains("call {i64, i1} @llvm.sadd.with.overflow.i64"));
        assert!(inferred.contains("call void @sc_print_int(i64"));
    }

    #[test]
    fn float_literals_are_exact_and_fast_math_is_off() {
        let ir = compile(
            "fn main() { print(0.1 + read_float()); print(-0.1f32 * f32(read_float())) }",
            false,
        );
        assert!(ir.contains("fadd double 0x3FB999999999999A,"));
        assert!(ir.contains("fneg float 0x3FB99999A0000000"));
        assert!(ir.contains("fmul float "));
        assert!(!ir.contains(" fast "));
    }

    #[test]
    fn float_to_int_checks_nan_and_both_bounds_before_fptosi() {
        for (argument, ty) in [("read_float()", "double"), ("f32(read_float())", "float")] {
            let ir = compile(&format!("fn main() {{ print(int({argument})) }}"), false);
            let (guard, _) = ir.split_once(&format!("fptosi {ty} ")).unwrap();
            let (bounds, branch) = guard.split_once("br i1 ").unwrap();
            assert!(bounds.contains(&format!("fcmp ult {ty} ")));
            assert!(bounds.contains("0xC3E0000000000000"));
            assert!(bounds.contains(&format!("fcmp uge {ty} ")));
            assert!(bounds.contains("0x43E0000000000000"));
            assert!(branch.contains("call void @sc_invalid_int(i64 1)\n  unreachable"));
        }
    }

    #[test]
    fn loop_local_slots_are_in_the_entry_block() {
        let ir = compile(
            "fn main() { for i in 0..read_int() { let x = i + 1; print(x) } }",
            false,
        );
        let (entry, rest) = ir.split_once("  br ").unwrap();
        assert_eq!(entry.matches("alloca i64").count(), 2);
        assert!(!rest.contains("alloca"));
        assert!(!ir.contains("malloc"));
    }

    #[test]
    fn field_updates_borrow_one_stack_slot_without_copying_the_struct() {
        let ir = compile(
            r#"
            struct Player { ready: bool, name: str, health: int }
            fn tick(mut p: Player) { p.health -= 1 }
            fn main() {
                let p = Player { name: "Ali", health: 100, ready: true }
                tick(mut p)
                print(p.health)
            }"#,
            false,
        );
        assert!(ir.contains("%s0 = type { i1, ptr, i64 }"));
        assert!(ir.contains("define internal void @sc_fn_tick(ptr noalias %v0)"));
        assert!(ir.contains("call void @sc_fn_tick(ptr %v0)"));
        assert_eq!(ir.matches("alloca %s0").count(), 1);
        assert!(ir.contains("getelementptr inbounds %s0, ptr %v0, i32 0, i32 2"));
        assert!(!ir.contains("load %s0"));
        assert!(!ir.contains("malloc"));
    }

    #[test]
    fn field_access_preserves_probes_on_the_base_expression() {
        let src = r#"
            struct Flag { value: bool }
            fn enabled(f: Flag) -> bool { return (f).value }
            test "enabled" { assert enabled(Flag { value: true }) }
        "#;
        let program = crate::analyze(src).unwrap();
        let close = src.find(").value").unwrap();
        let ir = emit_probed(&program, src, &[Span::new(close, close + 1)]);
        assert_eq!(ir.matches("call void @sc_hit(i64 0)").count(), 1);
    }

    #[test]
    fn normal_build_omits_test_code_and_test_only_data() {
        let source = r#"
            fn main() { print("program-only") }
            fn helper() { print("test-only") }
            fn unused() { unused() }
            test "sample" { helper() }
        "#;
        let normal = compile(source, false);
        let tests = compile(source, true);
        assert!(normal.contains("define i32 @main()"));
        assert!(!normal.contains("@sc_test"));
        assert!(!normal.contains("test-only"));
        assert!(!normal.contains("@sc_fn_helper"));
        assert!(!normal.contains("@sc_fn_unused"));
        assert!(!tests.contains("define i32 @main()"));
        assert!(!tests.contains("program-only"));
        assert!(!tests.contains("@sc_fn_unused"));
        assert!(tests.contains("define void @sc_test(i64"));
        assert!(tests.contains("call void @sc_fn_helper()"));
        assert!(tests.contains("test-only"));
    }

    #[test]
    fn reaper_probes_belong_to_the_innermost_expression_on_the_taken_path() {
        let src = r#"
            fn main() { print("unused") }
            fn value(n: int) -> int { return n }
            fn valid(n: int) -> bool { return n == 0 || (value(n) >= 1) }
            test "short circuit" { assert valid(0) }
        "#;
        let program = crate::analyze(src).unwrap();
        let comparison = src.find(">=").unwrap();
        let call = src.find("value(n)").unwrap();
        let close = src.find("1)").unwrap() + 1;
        let unused = src.find("print").unwrap();
        let ir = emit_probed(
            &program,
            src,
            &[
                Span::new(comparison, comparison + 2),
                Span::new(call, call + 5),
                Span::new(call + 7, call + 8),
                Span::new(close, close + 1),
                Span::new(unused, unused + 5),
            ],
        );
        // The callee spelling and its closing parenthesis are both covered
        // after the call. The grouped comparison owns its operator and closer.
        // No probe leaks into the join block when the RHS is skipped.
        let (_, rhs) = ir.split_once("call i64 @sc_fn_value").unwrap();
        let (rhs, _) = rhs.split_once("br label").unwrap();
        let (call, cmp) = rhs.split_once("icmp sge").unwrap();
        assert!(call.contains("@sc_hit(i64 1)"));
        assert!(call.contains("@sc_hit(i64 2)"));
        assert!(cmp.contains("@sc_hit(i64 0)"));
        assert!(cmp.contains("@sc_hit(i64 3)"));
        assert_eq!(ir.matches("call void @sc_hit").count(), 4);
        assert!(!emit(&program, src, true).contains("sc_hit"));
        assert!(!emit(&program, src, false).contains("sc_hit"));
    }
}
