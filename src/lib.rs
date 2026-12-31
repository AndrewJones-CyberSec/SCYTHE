//! Front end, checker and native backend for the Scythe language.
pub mod ast;
pub mod diagnostic;
pub mod llvm;
mod lexer;
pub mod parser;
pub mod check;
pub mod native;

pub fn analyze(source:&str) -> Result<ast::Program,diagnostic::Diagnostic> {
    let mut program=parser::parse(source)?;
    check::check(&mut program)?;
    Ok(program)
}
