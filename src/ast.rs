//! Single-file Scythe syntax. The checker fills expression types and binding IDs
//! before passing the tree to a backend.
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Clone, Debug)]
pub struct Name {
    pub text: String,
    pub span: Span,
    /// Function-local binding, assigned by the checker for variables.
    pub id: usize,
    /// True only on an explicitly mutable function parameter declaration.
    pub mutable: bool,
}
impl Name {
    pub fn new(text: String, span: Span) -> Self {
        Self {
            text,
            span,
            id: 0,
            mutable: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Int,
    F32,
    F64,
    Bool,
    Str,
    Void,
    Struct(usize),
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Type::Int => "int",
            Type::F32 => "f32",
            Type::F64 => "float",
            Type::Bool => "bool",
            Type::Str => "str",
            Type::Void => "void",
            Type::Struct(_) => "struct",
        })
    }
}

#[derive(Debug)]
pub struct StructDef {
    pub span: Span,
    pub name: Name,
    pub fields: Vec<(Name, Type)>,
}

#[derive(Debug)]
pub struct Program {
    pub structs: Vec<StructDef>,
    pub functions: Vec<Function>,
    pub tests: Vec<Test>,
}
#[derive(Debug)]
pub struct Function {
    pub span: Span,
    pub name: Name,
    pub params: Vec<(Name, Type)>,
    pub ret: Type,
    pub body: Block,
}
#[derive(Debug)]
pub struct Test {
    pub span: Span,
    pub name: Name,
    pub body: Block,
}

pub type Block = Vec<Stmt>;
#[derive(Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}
#[derive(Debug)]
pub enum StmtKind {
    Let(Name, Option<Type>, Expr),
    Assign(Name, Expr),
    SetField(Name, Name, Expr, Type),
    Expr(Expr),
    Return(Option<Expr>),
    Assert(Expr),
    If(Expr, Block, Block),
    While(Expr, Block),
    For {
        var: Name,
        start: Expr,
        end: Expr,
        inclusive: bool,
        body: Block,
    },
    Break,
    Continue,
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    pub ty: Type,
}
impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self {
            kind,
            span,
            ty: Type::Void,
        }
    }
}
#[derive(Debug)]
pub enum ExprKind {
    Int(i64),
    F32(f32),
    F64(f64),
    Bool(bool),
    Str(String),
    Var(Name),
    Construct(Name, Vec<(Name, Expr)>),
    Field(Box<Expr>, Name),
    Mut(Name),
    Call(Name, Vec<Expr>),
    Unary(Unary, Box<Expr>),
    Binary(Box<Expr>, Binary, Box<Expr>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl Type {
    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    pub fn is_numeric(self) -> bool {
        self == Self::Int || self.is_float()
    }

    /// Keep diagnostics and symbol queries source-level even though struct
    /// types are small indices in a checked tree.
    pub fn label(self, types: &[StructDef]) -> &str {
        match self {
            Type::Int => "int",
            Type::F32 => "f32",
            Type::F64 => "float",
            Type::Bool => "bool",
            Type::Str => "str",
            Type::Void => "void",
            Type::Struct(i) => &types[i].name.text,
        }
    }
}
