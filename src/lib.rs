//! Front end, checker and native backend for the Scythe language.
pub mod ast;
pub mod check;
pub mod diagnostic;
mod lexer;
pub mod llvm;
pub mod native;
pub mod parser;

pub fn analyze(source: &str) -> Result<ast::Program, diagnostic::Diagnostic> {
    let mut program = parser::parse(source)?;
    check::check(&mut program)?;
    Ok(program)
}

pub mod graph;
pub mod reaper;
