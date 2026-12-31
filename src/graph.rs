//! Direct call sites and transitive dependencies of a checked program.
//!
//! Indices refer to the current Program, never to a persisted identity. Iterating
//! definitions, callers or reachability results preserves declaration order
//! within each kind. No observable result depends on hash map iteration.

use crate::ast::{Block, Expr, ExprKind, Program, Span, StmtKind};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Definition {
    Function(usize),
    Test(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call<'a> {
    pub name: &'a str,
    /// The callee token, excluding arguments and parentheses.
    pub span: Span,
    /// None identifies a built-in. Name resolution has already succeeded.
    pub function: Option<usize>,
}

pub struct Graph<'a> {
    functions: HashMap<&'a str, usize>,
    names: Vec<&'a str>,
    sites: Vec<Vec<Call<'a>>>,
    callers: HashMap<&'a str, Vec<Definition>>,
}

impl<'a> Graph<'a> {
    pub fn new(program: &'a Program) -> Self {
        let names: Vec<_> = program
            .functions
            .iter()
            .map(|f| f.name.text.as_str())
            .collect();
        let functions = names
            .iter()
            .enumerate()
            .map(|(i, &name)| (name, i))
            .collect();
        let mut graph = Self {
            functions,
            names,
            sites: Vec::with_capacity(program.functions.len() + program.tests.len()),
            callers: HashMap::new(),
        };
        for (i, f) in program.functions.iter().enumerate() {
            graph.record(Definition::Function(i), &f.body);
        }
        for (i, test) in program.tests.iter().enumerate() {
            graph.record(Definition::Test(i), &test.body);
        }
        graph
    }

    fn record(&mut self, owner: Definition, body: &'a Block) {
        let mut sites = Vec::new();
        collect(body, &mut sites);
        for call in &mut sites {
            call.function = self.function(call.name);
            let incoming = self.callers.entry(call.name).or_default();
            // Each owner is visited once, with all its sites grouped together.
            if incoming.last() != Some(&owner) {
                incoming.push(owner);
            }
        }
        self.sites.push(sites);
    }

    pub fn function(&self, name: &str) -> Option<usize> {
        self.functions.get(name).copied()
    }

    /// Calls appear in source order, including duplicate and nested uses.
    pub fn calls(&self, owner: Definition) -> &[Call<'a>] {
        let slot = match owner {
            Definition::Function(i) => {
                assert!(i < self.names.len(), "unknown function index");
                i
            }
            Definition::Test(i) => self.names.len() + i,
        };
        &self.sites[slot]
    }

    /// Unique direct callers, functions first and then tests.
    pub fn callers(&self, name: &str) -> Vec<Definition> {
        self.callers.get(name).cloned().unwrap_or_default()
    }

    /// All user functions needed by the roots, including any function roots.
    /// Both sides of branches are traversed, even for constant conditions.
    pub fn reachable(&self, roots: impl IntoIterator<Item = Definition>) -> Vec<usize> {
        let mut needed = vec![false; self.names.len()];
        let mut pending: Vec<_> = roots.into_iter().collect();
        while let Some(owner) = pending.pop() {
            if let Definition::Function(i) = owner {
                if needed[i] {
                    continue;
                }
                needed[i] = true;
            }
            for call in self.calls(owner) {
                if let Some(i) = call.function {
                    pending.push(Definition::Function(i));
                }
            }
        }
        indices(needed)
    }

    /// Walk the reverse edges iteratively. A recursive cycle contributes each
    /// test at most once, and a long chain of calls cannot exhaust the stack.
    pub fn tests_reaching(&self, function: usize) -> Vec<usize> {
        let mut seen = vec![false; self.names.len()];
        let mut tests = vec![false; self.sites.len() - self.names.len()];
        let mut pending = vec![function];
        while let Some(i) = pending.pop() {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            if let Some(parents) = self.callers.get(self.names[i]) {
                for &owner in parents {
                    match owner {
                        Definition::Function(f) => pending.push(f),
                        Definition::Test(t) => tests[t] = true,
                    }
                }
            }
        }
        indices(tests)
    }
}

fn indices(bits: Vec<bool>) -> Vec<usize> {
    bits.into_iter()
        .enumerate()
        .filter_map(|(i, yes)| yes.then_some(i))
        .collect()
}

// The parser bounds syntax nesting. A call records an edge without entering
// the called body, so source recursion never causes recursion in this walk.
fn collect<'a>(body: &'a Block, sites: &mut Vec<Call<'a>>) {
    for statement in body {
        match &statement.kind {
            StmtKind::Let(_, _, e)
            | StmtKind::Assign(_, e)
            | StmtKind::SetField(_, _, e, _)
            | StmtKind::Expr(e)
            | StmtKind::Assert(e)
            | StmtKind::Return(Some(e)) => expression(e, sites),
            StmtKind::Return(None) | StmtKind::Continue | StmtKind::Break => {}
            StmtKind::If(cond, yes, no) => {
                expression(cond, sites);
                collect(yes, sites);
                collect(no, sites);
            }
            StmtKind::While(cond, body) => {
                expression(cond, sites);
                collect(body, sites);
            }
            StmtKind::For {
                start, end, body, ..
            } => {
                expression(start, sites);
                expression(end, sites);
                collect(body, sites);
            }
        }
    }
}

fn expression<'a>(e: &'a Expr, sites: &mut Vec<Call<'a>>) {
    match &e.kind {
        ExprKind::Call(name, args) => {
            sites.push(Call {
                name: &name.text,
                span: name.span,
                function: None,
            });
            for arg in args {
                expression(arg, sites);
            }
        }
        ExprKind::Binary(a, _, b) => {
            expression(a, sites);
            expression(b, sites);
        }
        ExprKind::Construct(_, members) => {
            for (_, value) in members {
                expression(value, sites);
            }
        }
        ExprKind::Field(inner, _) | ExprKind::Unary(_, inner) => expression(inner, sites),
        ExprKind::Mut(_) => {}
        ExprKind::Int(_)
        | ExprKind::F32(_)
        | ExprKind::F64(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::Var(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Definition::{Function, Test};

    #[test]
    fn nested_repeated_calls_distinguish_builtins_and_lexical_sites() {
        let source = r#"
            fn id(x: int) -> int { return x }
            fn main() { print(max(id(-id(2)), id(4))) }
            test "identity" { assert id(9) == 9 }
        "#;
        let program = crate::analyze(source).unwrap();
        let graph = Graph::new(&program);
        let sites = graph.calls(Function(1));
        assert_eq!(graph.function("id"), Some(0));
        assert_eq!(graph.function("max"), None);
        assert_eq!(graph.callers("id"), [Function(1), Test(0)]);
        assert_eq!(graph.callers("print"), [Function(1)]);
        assert!(graph.callers("unknown").is_empty());
        assert_eq!(
            sites
                .iter()
                .map(|s| (s.name, s.function))
                .collect::<Vec<_>>(),
            [
                ("print", None),
                ("max", None),
                ("id", Some(0)),
                ("id", Some(0)),
                ("id", Some(0))
            ]
        );
        for call in sites {
            assert_eq!(&source[call.span.start..call.span.end], call.name);
        }
        assert!(sites
            .windows(2)
            .all(|pair| pair[0].span.end < pair[1].span.start));
    }

    #[test]
    fn recursive_cycles_support_forward_and_reverse_queries() {
        let program = crate::analyze(
            r#"
            fn a() { b() }
            fn other() {}
            fn b() { a(); leaf() }
            fn leaf() {}
            test "a" { a(); b() }
            test "unrelated" { other() }
            test "b" { b() }
            test "leaf" { leaf() }
        "#,
        )
        .unwrap();
        let graph = Graph::new(&program);
        assert_eq!(graph.reachable([Test(0)]), [0, 2, 3]);
        assert_eq!(graph.reachable([Function(3), Test(1)]), [1, 3]);
        assert_eq!(graph.tests_reaching(3), [0, 2, 3]);
        assert_eq!(graph.tests_reaching(0), [0, 2]);
        assert_eq!(graph.tests_reaching(1), [1]);
    }

    #[test]
    fn long_call_chains_do_not_require_a_recursive_graph_walk() {
        use std::fmt::Write;

        let mut source = String::from("fn link_0() {}\n");
        for i in 1..2048 {
            writeln!(source, "fn link_{i}() {{ link_{}() }}", i - 1).unwrap();
        }
        source.push_str("test \"last\" { link_2047() }");
        let program = crate::analyze(&source).unwrap();
        let graph = Graph::new(&program);
        assert_eq!(graph.reachable([Test(0)]).len(), 2048);
        assert_eq!(graph.tests_reaching(0), [0]);
    }

    #[test]
    fn traverses_conditions_both_arms_bounds_and_loop_bodies() {
        let program = crate::analyze(
            r#"
            fn n() -> int { return 1 }
            fn main() {
                let a = n()
                if n() == 1 { a = n() } else { a = n() }
                while n() < a { a = n(); break }
                for i in n()..n() { assert i < n() }
            }
        "#,
        )
        .unwrap();
        let graph = Graph::new(&program);
        assert_eq!(graph.calls(Function(1)).len(), 9);
        assert_eq!(graph.reachable([Function(1)]), [0, 1]);
        assert!(graph.tests_reaching(0).is_empty());
    }
}
