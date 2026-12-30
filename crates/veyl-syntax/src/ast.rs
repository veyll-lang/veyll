//! Abstract Syntax Tree for Veyll v0.2

use crate::span::{FileId, Span};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A complete Veyll module (source file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Module {
    pub file_id: FileId,
    pub no_prelude: bool,
    pub doc: Vec<String>,
    pub items: Vec<Item>,
    pub span: Span,
}

/// Top-level items in a module.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Item {
    Mod(ModDecl),
    Use(UseDecl),
    State(StateDecl),
    Const(ConstDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Trait(TraitDecl),
    Impl(ImplDecl),
    Constraint(ConstraintDecl),
    Branch(BranchDecl),
    Function(FunctionDecl),
    Test(TestDecl),
    Let(LetStmt),
}

/// Module declaration: `mod foo`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub span: Span,
}

/// Use import declaration: `use std::math`, `use std::math::{clamp, PI}`, or `use std::math::clamp as c`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UseDecl {
    pub is_pub: bool,
    pub path: Vec<Ident>,
    pub items: Vec<(Ident, Option<Ident>)>,
    pub alias: Option<Ident>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeParam {
    pub name: Ident,
    pub bounds: Vec<Ident>,
}

/// State declaration: `state Name(t) : Type = initial_value`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub temporal_param: Ident,
    pub ty: Type,
    pub initial_value: Expr,
    pub span: Span,
}

/// Constant declaration: `const Name : Type = value`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub ty: Type,
    pub value: Expr,
    pub span: Span,
}

/// Struct declaration: `struct Transfer<T> { from: String, amount: T }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub type_params: Vec<TypeParam>,
    pub fields: Vec<StructField>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructField {
    pub name: Ident,
    pub ty: Type,
    pub span: Span,
}

/// Enum declaration: `enum EscrowState { Pending, Released(Int), Refunded }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnumDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub type_params: Vec<TypeParam>,
    pub variants: Vec<EnumVariant>,
    pub span: Span,
}

/// Trait declaration: `trait Name { fn m(self, x: Int) : Int }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraitDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub methods: Vec<TraitMethod>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraitMethod {
    pub name: Ident,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub span: Span,
}

/// Impl block: `impl Trait for Type { ... }` or `impl Type { ... }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImplDecl {
    pub doc: Vec<String>,
    pub trait_name: Option<Ident>,
    pub target_type: Ident,
    pub methods: Vec<FunctionDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnumVariant {
    pub name: Ident,
    pub fields: Vec<Type>,
    pub span: Span,
}

/// Constraint or invariant declaration:
/// `constraint Name { forall t [in a..b]: Expr }` or `invariant Name { forall t: Expr }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstraintDecl {
    pub doc: Vec<String>,
    pub name: Ident,
    pub is_invariant: bool,
    pub quantifier: Quantifier,
    pub temporal_param: Ident,
    pub range: Option<(Expr, Expr)>,
    pub body: Expr,
    pub span: Span,
}

/// Branch declaration: `branch Name(params) { commit ~> ... revert ~> ... }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: Ident,
    pub params: Vec<Param>,
    pub arms: Vec<BranchArm>,
    pub span: Span,
}

/// A branch arm (commit or revert).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchArm {
    pub kind: BranchKind,
    pub transitions: Vec<Transition>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BranchKind {
    Commit,
    Revert,
}

/// Reversible transition: `LHS = RHS`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub lhs: Expr,
    pub rhs: Expr,
    pub span: Span,
}

/// Function contract clauses: `requires`, `ensures`, and `modifies`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FunctionContract {
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub modifies: Vec<Ident>,
}

/// Function declaration: `fn Name<T>(params) : Type [contracts] { body }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionDecl {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub intrinsic: Option<String>,
    pub name: Ident,
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub contract: FunctionContract,
    pub body: Block,
    pub span: Span,
}

/// Test declaration: `test Name { body }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestDecl {
    pub name: Ident,
    pub body: Block,
    pub span: Span,
}

/// Parameter: `name : Type`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: Ident,
    pub ty: Type,
    pub span: Span,
}

/// Let statement: `let name : Type = expr`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LetStmt {
    pub name: Ident,
    pub ty: Option<Type>,
    pub value: Expr,
    pub span: Span,
}

/// Block of statements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

/// Statements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Stmt {
    Let(LetStmt),
    Assert(Expr, Span),
    Assume(Expr, Span),
    Return(Option<Expr>, Span),
    If {
        cond: Expr,
        then_block: Block,
        else_block: Option<Block>,
        span: Span,
    },
    For {
        var: Ident,
        start: Expr,
        end: Expr,
        body: Block,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    Expr(Expr),
}

/// Expressions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    Literal(Literal),
    Ident(Ident),
    TemporalAccess(TemporalAccess),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Call(Ident, Vec<Expr>),
    Path(Vec<Ident>),
    PathCall(Vec<Ident>, Vec<Expr>),
    Quantified(Quantifier, Ident, Box<Expr>),
    Paren(Box<Expr>),
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    StructInit {
        name: Ident,
        fields: Vec<(Ident, Expr)>,
        span: Span,
    },
    FieldAccess {
        base: Box<Expr>,
        field: Ident,
        span: Span,
    },
    MethodCall {
        receiver: Box<Expr>,
        method: Ident,
        args: Vec<Expr>,
        span: Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    If {
        cond: Box<Expr>,
        then_block: Block,
        else_block: Option<Block>,
    },
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Closure {
        params: Vec<Ident>,
        body: Box<Expr>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Pattern {
    Wildcard,
    Literal(Literal),
    Ident(Ident),
    Variant {
        path: Vec<Ident>,
        bindings: Vec<Pattern>,
    },
    Tuple(Vec<Pattern>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemporalAccess {
    pub base: Ident,
    pub index: TemporalIndex,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TemporalIndex {
    Var(Ident),
    Add(Box<TemporalIndex>, Box<TemporalIndex>),
    Sub(Box<TemporalIndex>, Box<TemporalIndex>),
    Literal(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quantifier {
    Forall,
    Exists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ident(pub String);

impl Ident {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
}

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Type {
    Int,
    Float,
    Bool,
    String,
    Temporal(Box<Type>),
    Generic(Ident, Vec<Type>),
    Tuple(Vec<Type>),
    Custom(Ident),
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Int => write!(f, "Int"),
            Type::Float => write!(f, "Float"),
            Type::Bool => write!(f, "Bool"),
            Type::String => write!(f, "String"),
            Type::Temporal(inner) => write!(f, "{}(t)", inner),
            Type::Generic(name, args) => {
                let s: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                write!(f, "{}<{}>", name, s.join(", "))
            }
            Type::Tuple(elems) => {
                let s: Vec<String> = elems.iter().map(|e| e.to_string()).collect();
                write!(f, "({})", s.join(", "))
            }
            Type::Custom(name) => write!(f, "{}", name),
        }
    }
}
