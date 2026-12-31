//! Front end, checker and native backend for the Scythe language.
pub mod ast;
pub mod cache;
pub mod check;
pub mod diagnostic;
pub mod format;
pub mod graph;
mod lexer;
pub mod llvm;
pub mod native;
pub mod parser;
pub mod query;
pub mod reaper;
pub mod source;

pub fn analyze(source: &str) -> Result<ast::Program, diagnostic::Diagnostic> {
    let mut program = parser::parse(source)?;
    check::check(&mut program)?;
    Ok(program)
}
