//! Read-only navigation for one checked file. Calls are static graph edges,
//! including conditional and recursive calls. These commands never run code.
use crate::{
    ast::{Function, Name, Program, Span, StructDef, Type},
    check::is_builtin,
    diagnostic::{visible, Lines},
    graph::{Definition, Graph},
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fmt::Write};

/// A file without an entry or tests may just be a collection of helpers.
pub fn lint(program: &Program, file: &str, source: &str) -> (String, Vec<Value>) {
    let graph = Graph::new(program);
    let main = graph.function("main");
    if main.is_none() && program.tests.is_empty() {
        return (String::new(), Vec::new());
    }
    let roots = main
        .into_iter()
        .map(Definition::Function)
        .chain((0..program.tests.len()).map(Definition::Test));
    let mut live = graph.reachable(roots).into_iter().peekable();
    let mut text = String::new();
    let mut warnings = Vec::new();
    let lines = Lines::new(source);
    for (i, f) in program.functions.iter().enumerate() {
        if live.next_if_eq(&i).is_some() {
            continue;
        }
        let name = &f.name;
        let (line, col) = lines.location(source, name.span.start);
        let message = format!("No call path from main or a test reaches '{}'.", name.text);
        let _ = writeln!(
            text,
            "warning[W0001] {message}\n  --> {}:{line}:{col}",
            visible(file)
        );
        warnings.push(json!({"code":"W0001", "severity":"warning", "file":file,
            "name": name.text, "message":message, "span":lines.range(source,name.span)}));
    }
    (text, warnings)
}

/// The program and source must come from the same successful analysis.
pub fn query(
    command: &str,
    program: &Program,
    file: &str,
    source: &str,
    symbol: Option<&str>,
) -> Result<(String, Value), String> {
    let view = View {
        program,
        file,
        display_file: visible(file),
        source,
        lines: Lines::new(source),
    };
    match (command, symbol) {
        ("map", None) => return Ok(view.map()),
        ("map", Some(_)) => return Err("usage: scythe map FILE.scy".into()),
        ("inspect" | "dependencies" | "callers", _) => {}
        _ => return Err(format!("unknown query '{command}'")),
    }
    let name = symbol.ok_or_else(|| format!("usage: scythe {command} FILE.scy NAME"))?;
    if command == "inspect" {
        if let Some(def) = program.structs.iter().find(|s| s.name.text == name) {
            return Ok(view.inspect_struct(def));
        }
    }
    let graph = Graph::new(program);
    let index = graph.function(name);
    if command == "callers" && (index.is_some() || is_builtin(name)) {
        return Ok(view.callers(&graph, name));
    }
    let index = index.ok_or_else(|| {
        format!(
            "No function named '{name}' is defined in {file}. Use scythe map to list definitions."
        )
    })?;
    if command == "inspect" {
        Ok(view.inspect(&graph, index))
    } else {
        Ok(view.dependencies(&graph, index))
    }
}

struct View<'a> {
    program: &'a Program,
    file: &'a str,
    display_file: String,
    source: &'a str,
    lines: Lines,
}

impl View<'_> {
    fn location(&self, span: Span) -> String {
        let (line, column) = self.lines.location(self.source, span.start);
        format!("{}:{line}:{column}", self.display_file)
    }

    fn summary(&self, name: &Name, span: Span, signature: &str) -> Value {
        json!({
            "name": name.text, "signature": signature,
            "span": self.lines.range(self.source, span),
            "name_span": self.lines.range(self.source, name.span),
        })
    }

    fn map(&self) -> (String, Value) {
        let mut rows = Vec::new();
        let mut functions = Vec::new();
        let mut tests = Vec::new();
        let mut structs = Vec::new();
        for def in &self.program.structs {
            let signature = format!("struct {}", def.name.text);
            structs.push(self.summary(&def.name, def.span, &signature));
            rows.push((def.span, signature));
        }
        for f in &self.program.functions {
            let signature = signature(f, &self.program.structs);
            functions.push(self.summary(&f.name, f.span, &signature));
            rows.push((f.span, signature));
        }
        for t in &self.program.tests {
            let signature = format!("test {:?}", t.name.text);
            tests.push(self.summary(&t.name, t.span, &signature));
            rows.push((t.span, signature));
        }
        rows.sort_unstable_by_key(|(span, _)| span.start);
        let mut text = String::new();
        for (span, label) in rows {
            let _ = writeln!(text, "{}  {label}", self.location(span));
        }
        // Move the existing rows into the response. Re-serializing a large
        // file map through json! would duplicate the entire tree in memory.
        let mut result = json!({"file":self.file});
        result["structs"] = Value::Array(structs);
        result["functions"] = Value::Array(functions);
        result["tests"] = Value::Array(tests);
        (text, result)
    }

    fn definition_text(&self, span: Span) -> String {
        let mut text = format!("{}\n", self.location(span));
        for line in self.source[span.start..span.end]
            .lines()
            .flat_map(|line| line.split('\r'))
        {
            let _ = writeln!(text, "{}", visible(&line.replace('\t', "    ")));
        }
        text
    }

    fn inspect_struct(&self, def: &StructDef) -> (String, Value) {
        let mut row = self.summary(&def.name, def.span, &format!("struct {}", def.name.text));
        row["file"] = json!(self.file);
        row["definition"] = json!(&self.source[def.span.start..def.span.end]);
        row["fields"]=Value::Array(def.fields.iter().map(|(n,ty)|json!({
            "name":n.text,"type":ty.label(&self.program.structs),"name_span":self.lines.range(self.source,n.span)
        })).collect());
        (self.definition_text(def.span), row)
    }

    fn inspect(&self, graph: &Graph<'_>, index: usize) -> (String, Value) {
        let function = &self.program.functions[index];
        let definition = &self.source[function.span.start..function.span.end];
        let callees: BTreeSet<_> = graph
            .calls(Definition::Function(index))
            .iter()
            .map(|call| call.name)
            .collect();
        let tests: Vec<_> = graph
            .tests_reaching(index)
            .into_iter()
            .map(|id| self.program.tests[id].name.text.as_str())
            .collect();
        let mut text = self.definition_text(function.span);
        let _ = writeln!(text, "\nDirect calls    {}", list(callees.iter().copied()));
        let _ = writeln!(
            text,
            "Reaching tests  {}",
            list(tests.iter().map(|name| format!("{name:?}")))
        );
        let mut row = self.summary(
            &function.name,
            function.span,
            &signature(function, &self.program.structs),
        );
        row["file"] = json!(self.file);
        row["definition"] = json!(definition);
        row["callees"] = json!(callees);
        row["reaching_tests"] = json!(tests);
        (text, row)
    }

    fn callers(&self, graph: &Graph<'_>, name: &str) -> (String, Value) {
        let mut text = String::new();
        let mut callers = Vec::new();
        for owner in graph.callers(name) {
            let (kind, caller, span, label) = match owner {
                Definition::Function(i) => {
                    let f = &self.program.functions[i];
                    (
                        "function",
                        &f.name.text,
                        f.span,
                        format!("fn {}", f.name.text),
                    )
                }
                Definition::Test(i) => {
                    let t = &self.program.tests[i];
                    (
                        "test",
                        &t.name.text,
                        t.span,
                        format!("test {:?}", t.name.text),
                    )
                }
            };
            let mut sites = Vec::new();
            for call in graph.calls(owner).iter().filter(|call| call.name == name) {
                let _ = writeln!(text, "{}  {label} calls {name}", self.location(call.span));
                sites.push(self.lines.range(self.source, call.span));
            }
            let mut row = json!({
                "kind": kind, "name": caller, "span": self.lines.range(self.source, span),
            });
            row["sites"] = Value::Array(sites);
            callers.push(row);
        }
        if callers.is_empty() {
            let _ = writeln!(
                text,
                "No direct callers of {name} in {}.",
                self.display_file
            );
        }
        let mut result = json!({"file":self.file, "name":name});
        result["callers"] = Value::Array(callers);
        (text, result)
    }

    fn dependencies(&self, graph: &Graph<'_>, index: usize) -> (String, Value) {
        let name = &self.program.functions[index].name.text;
        let mut functions = Vec::new();
        let mut builtins = BTreeSet::new();
        for i in graph.reachable([Definition::Function(index)]) {
            // Keep the root's built-in calls, but never list it as its own
            // dependency, even when it participates in a recursive cycle.
            if i != index {
                functions.push(self.program.functions[i].name.text.as_str());
            }
            for call in graph.calls(Definition::Function(i)) {
                if call.function.is_none() {
                    builtins.insert(call.name);
                }
            }
        }
        let text = format!(
            "Dependencies of {name}\nFunctions  {}\nBuilt-ins  {}\n",
            list(functions.iter().copied()),
            list(builtins.iter().copied()),
        );
        (
            text,
            json!({"file":self.file, "name":name, "functions":functions, "builtins":builtins}),
        )
    }
}

fn signature(f: &Function, defs: &[StructDef]) -> String {
    let mut result = format!("fn {}(", f.name.text);
    for (i, (name, ty)) in f.params.iter().enumerate() {
        if i > 0 {
            result.push_str(", ");
        }
        if name.mutable {
            result.push_str("mut ");
        }
        let _ = write!(result, "{}: {}", name.text, ty.label(defs));
    }
    result.push(')');
    if f.ret != Type::Void {
        let _ = write!(result, " -> {}", f.ret.label(defs));
    }
    result
}

fn list(values: impl Iterator<Item = impl AsRef<str>>) -> String {
    let mut result = String::new();
    for value in values {
        if !result.is_empty() {
            result.push_str(", ");
        }
        result.push_str(value.as_ref());
    }
    if result.is_empty() {
        "none".into()
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze;

    #[test]
    fn cycles_are_finite_and_dependencies_exclude_the_root() {
        let source = r#"
            fn a() { b(); print(1) }
            fn other() { print(random(3)) }
            fn b() { a(); a(); print(max(1, 2)) }
            test "both" { a(); b() }
            test "unrelated" { other() }
            test "indirect" { b() }
        "#;
        let program = analyze(source).unwrap();
        let run = |cmd| {
            query(cmd, &program, "cycle.scy", source, Some("a"))
                .unwrap()
                .1
        };
        let dependencies = run("dependencies");
        assert_eq!(dependencies["functions"], json!(["b"]));
        assert_eq!(dependencies["builtins"], json!(["max", "print"]));
        let info = run("inspect");
        assert_eq!(info["callees"], json!(["b", "print"]));
        assert_eq!(info["reaching_tests"], json!(["both", "indirect"]));
        let calls = run("callers");
        assert_eq!(calls["callers"][0]["name"], "b");
        assert_eq!(calls["callers"][0]["sites"].as_array().unwrap().len(), 2);
        assert_eq!(calls["callers"][1]["name"], "both");
    }

    #[test]
    fn exact_utf8_spans_and_original_definition_survive_terminal_sanitizing() {
        let definition = "fn f() {\r\n\tprint(\"🚀\x1b\")\r}";
        let source = format!("// λ\r\n  {definition} // trailing");
        let program = analyze(&source).unwrap();
        let (text, info) = query("inspect", &program, "a\x1b.scy", &source, Some("f")).unwrap();
        assert!(!text.contains('\x1b'));
        assert!(text.contains("print(\"🚀 \")\n}"));
        assert_eq!(info["definition"], definition);
        assert_eq!(info["span"]["line"], 2);
        assert_eq!(info["span"]["column"], 3);
        assert_eq!(info["span"]["end_line"], 4);
        assert_eq!(info["span"]["start"], source.find("fn f").unwrap());
        assert_eq!(info["name_span"]["start"], source.find("f()").unwrap());
        assert_eq!(info["name_span"]["end"], source.find("()").unwrap());
    }

    #[test]
    fn unused_builtin_has_empty_callers_but_unknown_symbols_are_errors() {
        let source = "fn main() {}";
        let program = analyze(source).unwrap();
        let run = |cmd, name| query(cmd, &program, "a.scy", source, name);
        let (text, result) = run("callers", Some("print")).unwrap();
        assert!(text.contains("No direct callers"));
        assert_eq!(result["callers"], json!([]));
        assert!(run("callers", Some("missing")).is_err());
        assert!(run("inspect", Some("print")).is_err());
        assert!(run("dependencies", None).is_err());
        assert!(run("map", Some("main")).is_err());
        assert!(run("unknown", Some("main")).is_err());
    }
}
