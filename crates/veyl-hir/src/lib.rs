//! veyl-hir — High-level IR, name resolution, and temporal type checker for Veyll v0.2

pub mod module_loader;
pub mod resolve;
pub mod typecheck;

use serde::{Deserialize, Serialize};
use veyl_diag::Diagnostic;
use veyl_syntax::span::{FileId, Span};

/// High-level representation of a Veyll module after name resolution and type checking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirModule {
    pub file_id: FileId,
    pub doc: Vec<String>,
    pub states: Vec<HirState>,
    pub consts: Vec<HirConst>,
    pub structs: Vec<HirStruct>,
    pub enums: Vec<HirEnum>,
    pub traits: Vec<HirTrait>,
    pub impls: Vec<HirImpl>,
    pub constraints: Vec<HirConstraint>,
    pub branches: Vec<HirBranch>,
    pub functions: Vec<HirFunction>,
    pub tests: Vec<HirTest>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirTypeParam {
    pub name: String,
    pub bounds: Vec<String>,
}

/// Resolved state declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirState {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub temporal_param: String,
    pub ty: HirType,
    pub initial_value: HirExpr,
    pub span: Span,
}

/// Resolved constant declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirConst {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub ty: HirType,
    pub value: HirExpr,
    pub span: Span,
}

/// Resolved struct declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirStruct {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub type_params: Vec<HirTypeParam>,
    pub fields: Vec<HirField>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirField {
    pub name: String,
    pub ty: HirType,
    pub span: Span,
}

/// Resolved enum declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirEnum {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub type_params: Vec<HirTypeParam>,
    pub variants: Vec<HirVariant>,
    pub span: Span,
}

/// Resolved trait declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirTrait {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub methods: Vec<HirTraitMethod>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirTraitMethod {
    pub name: String,
    pub params: Vec<HirParam>,
    pub return_type: Option<HirType>,
    pub span: Span,
}

/// Resolved impl block.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirImpl {
    pub trait_name: Option<String>,
    pub target_type: String,
    pub methods: Vec<HirFunction>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirVariant {
    pub name: String,
    pub fields: Vec<HirType>,
    pub span: Span,
}

/// Resolved constraint or invariant declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirConstraint {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub is_invariant: bool,
    pub quantifier: Quantifier,
    pub temporal_param: String,
    pub range: Option<(HirExpr, HirExpr)>,
    pub body: HirExpr,
    pub span: Span,
}

/// Resolved branch declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirBranch {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub name: String,
    pub params: Vec<HirParam>,
    pub arms: Vec<HirBranchArm>,
    pub span: Span,
}

/// Resolved branch arm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirBranchArm {
    pub kind: BranchKind,
    pub transitions: Vec<HirTransition>,
    pub span: Span,
}

/// Invertibility classification for `~>` transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Invertibility {
    /// Algebraically invertible in `State(t)` (e.g., `State(t) + delta`, `-State(t)`).
    Exact,
    /// Reversible via immutable `StateStore` delta log (e.g., overwrite or nonlinear).
    DeltaLogged,
}

/// Resolved transition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirTransition {
    pub lhs: HirExpr,
    pub rhs: HirExpr,
    pub invertibility: Invertibility,
    pub span: Span,
}

/// Resolved function contract (`requires`, `ensures`, `modifies`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HirContract {
    pub requires: Vec<HirExpr>,
    pub ensures: Vec<HirExpr>,
    pub modifies: Vec<String>,
}

/// Resolved function.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirFunction {
    pub is_pub: bool,
    pub doc: Vec<String>,
    pub intrinsic: Option<String>,
    pub name: String,
    pub type_params: Vec<HirTypeParam>,
    pub params: Vec<HirParam>,
    pub return_type: Option<HirType>,
    pub contract: HirContract,
    pub body: HirBlock,
    pub span: Span,
}

/// Resolved test block.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirTest {
    pub name: String,
    pub body: HirBlock,
    pub span: Span,
}

/// Parameter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirParam {
    pub name: String,
    pub ty: HirType,
    pub span: Span,
}

/// Block of statements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirBlock {
    pub stmts: Vec<HirStmt>,
    pub span: Span,
}

/// Statements in HIR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HirStmt {
    Let(HirLet),
    Assert(HirExpr, Span),
    Assume(HirExpr, Span),
    Return(Option<HirExpr>, Span),
    If {
        cond: HirExpr,
        then_block: HirBlock,
        else_block: Option<HirBlock>,
        span: Span,
    },
    For {
        var: String,
        start: HirExpr,
        end: HirExpr,
        body: HirBlock,
        span: Span,
    },
    While {
        cond: HirExpr,
        body: HirBlock,
        span: Span,
    },
    Expr(HirExpr),
}

/// Let statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirLet {
    pub name: String,
    pub ty: Option<HirType>,
    pub value: HirExpr,
    pub span: Span,
}

/// HIR Expressions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HirExpr {
    Literal(HirLiteral),
    Var(String),
    TemporalAccess(HirTemporalAccess),
    Binary(HirBinaryOp, Box<HirExpr>, Box<HirExpr>),
    Unary(HirUnaryOp, Box<HirExpr>),
    Call(String, Vec<HirExpr>),
    Quantified(Quantifier, String, Box<HirExpr>),
    List(Vec<HirExpr>),
    Tuple(Vec<HirExpr>),
    StructInit {
        name: String,
        fields: Vec<(String, HirExpr)>,
        span: Span,
    },
    FieldAccess {
        base: Box<HirExpr>,
        field: String,
        span: Span,
    },
    MethodCall {
        receiver: Box<HirExpr>,
        method: String,
        args: Vec<HirExpr>,
        span: Span,
    },
    Index {
        base: Box<HirExpr>,
        index: Box<HirExpr>,
        span: Span,
    },
    VariantConstruct {
        enum_name: String,
        variant: String,
        args: Vec<HirExpr>,
        span: Span,
    },
    If {
        cond: Box<HirExpr>,
        then_block: HirBlock,
        else_block: Option<HirBlock>,
    },
    Match {
        scrutinee: Box<HirExpr>,
        arms: Vec<HirMatchArm>,
        span: Span,
    },
    Closure {
        params: Vec<String>,
        body: Box<HirExpr>,
        span: Span,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirMatchArm {
    pub pattern: HirPattern,
    pub body: HirExpr,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HirPattern {
    Wildcard,
    Literal(HirLiteral),
    Var(String),
    Variant {
        enum_name: String,
        variant: String,
        bindings: Vec<HirPattern>,
    },
    Tuple(Vec<HirPattern>),
}

/// Temporal access: `Balance(t + 1)`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HirTemporalAccess {
    pub base: String,
    pub index: HirTemporalIndex,
    pub span: Span,
}

/// Temporal index expressions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HirTemporalIndex {
    Var(String),
    Add(Box<HirTemporalIndex>, Box<HirTemporalIndex>),
    Sub(Box<HirTemporalIndex>, Box<HirTemporalIndex>),
    Literal(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quantifier {
    Forall,
    Exists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HirBinaryOp {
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
pub enum HirUnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum HirLiteral {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
}

/// HIR Types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HirType {
    Int,
    Float,
    Bool,
    String,
    Temporal(Box<HirType>),
    Generic(String, Vec<HirType>),
    Tuple(Vec<HirType>),
    Custom(String),
    Any,
}

impl std::fmt::Display for HirType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HirType::Int => write!(f, "Int"),
            HirType::Float => write!(f, "Float"),
            HirType::Bool => write!(f, "Bool"),
            HirType::String => write!(f, "String"),
            HirType::Temporal(inner) => write!(f, "{}(t)", inner),
            HirType::Generic(name, args) => {
                let s: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                write!(f, "{}<{}>", name, s.join(", "))
            }
            HirType::Tuple(elems) => {
                let s: Vec<String> = elems.iter().map(|e| e.to_string()).collect();
                write!(f, "({})", s.join(", "))
            }
            HirType::Custom(name) => write!(f, "{}", name),
            HirType::Any => write!(f, "_"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BranchKind {
    Commit,
    Revert,
}

/// Convert AST to HIR with name resolution and type checking.
pub fn lower_module(ast: veyl_syntax::ast::Module) -> Result<HirModule, Vec<Diagnostic>> {
    let resolver = resolve::Resolver::new(ast.file_id);
    let hir = resolver.resolve_module(ast)?;
    let mut typechecker = typecheck::TypeChecker::new();
    typechecker.check_module(&hir)?;
    Ok(hir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use veyl_syntax::{parse_file, span::FileId};

    #[test]
    fn test_lower_valid_ledger_and_pendulum() {
        let ledger = r#"
state Balance(t) : Int = 1000
constraint NonNeg { forall t: Balance(t) >= 0 }
branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}
fn main() {
  settle(400)
}
"#;
        let parsed = parse_file(FileId::new(0), ledger);
        assert!(parsed.errors.is_empty());
        let hir = lower_module(parsed.module).expect("ledger HIR should succeed");
        assert_eq!(hir.states.len(), 1);
        assert_eq!(hir.constraints.len(), 1);
        assert_eq!(hir.branches.len(), 1);
        assert_eq!(hir.functions.len(), 1);
        assert_eq!(
            hir.branches[0].arms[0].transitions[0].invertibility,
            Invertibility::Exact
        );

        let pendulum = include_str!("../../../examples/pendulum.vyl");
        let parsed_p = parse_file(FileId::new(1), pendulum);
        assert!(parsed_p.errors.is_empty());
        let hir_p = lower_module(parsed_p.module).expect("pendulum HIR should succeed");
        assert_eq!(hir_p.consts.len(), 3);
    }

    #[test]
    fn test_lower_v02_structs_enums_match_loops() {
        let src = r#"
struct Transfer { from: String, amount: Int }
enum EscrowState { Pending, Released(Int) }
state Balance(t) : Int = 1000
invariant Bounded { forall t in 0..5: Balance(t) >= 0 }

fn eval(s: EscrowState, t: Transfer) : Int {
  let items = [10, 20]
  for i in 0..2 {
    assume items[i] > 0
  }
  if t.amount > 0 {
    return match s {
      EscrowState::Pending => t.amount,
      EscrowState::Released(v) => v,
    }
  } else {
    return 0
  }
}

test t1 {
  assert 10 % 3 == 1
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let hir = lower_module(parsed.module).expect("v0.2 HIR should succeed");
        assert_eq!(hir.structs.len(), 1);
        assert_eq!(hir.enums.len(), 1);
        assert_eq!(hir.tests.len(), 1);
    }

    #[test]
    fn test_lower_catches_errors() {
        let dup_state = "state X(t) : Int = 1\nstate X(t) : Int = 2\n";
        let p = parse_file(FileId::new(0), dup_state);
        assert!(lower_module(p.module).is_err());

        let type_mismatch = "state X(t) : Int = \"hello\"\n";
        let p2 = parse_file(FileId::new(0), type_mismatch);
        assert!(lower_module(p2.module).is_err());

        let unindexed_state = "state X(t) : Int = 1\nconstraint C { forall t: X >= 0 }\n";
        let p3 = parse_file(FileId::new(0), unindexed_state);
        assert!(lower_module(p3.module).is_err());
    }

    #[test]
    fn test_lower_v05_traits_generics_and_bound_errors() {
        let ok_src = r#"
struct Entry { amount: Int }
trait Summarize { fn value(self) : Int }
impl Summarize for Entry {
  fn value(self) : Int { return self.amount }
}
fn same<T: Eq>(a: T, b: T) : Bool { return a == b }
fn main() {
  let e = Entry { amount: 10 }
  let x = e.value()
  let b = same(x, 10)
}
"#;
        let p = parse_file(FileId::new(0), ok_src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert!(lower_module(p.module).is_ok());

        // Calling `same` with `Entry` (which does not impl `Eq`) must fail bound check
        let bad_bound = r#"
struct Entry { amount: Int }
fn same<T: Eq>(a: T, b: T) : Bool { return a == b }
fn main() {
  let a = Entry { amount: 1 }
  let b = Entry { amount: 1 }
  same(a, b)
}
"#;
        let p2 = parse_file(FileId::new(0), bad_bound);
        assert!(p2.errors.is_empty());
        assert!(lower_module(p2.module).is_err());
    }

    #[test]
    fn test_lower_v078_static_associated_fn_and_did_you_mean() {
        let ok_src = r#"
struct Pair { a: Int, b: Int }
impl Pair {
  fn make(x: Int, y: Int) : Pair { return Pair { a: x, b: y } }
}
fn main() {
  let p = Pair::make(1, 2)
}
"#;
        let p = parse_file(FileId::new(0), ok_src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert!(lower_module(p.module).is_ok());

        let typo_src = r#"
fn compute_sum(x: Int) : Int { return x }
fn main() {
  let y = comput_sum(5)
}
"#;
        let p2 = parse_file(FileId::new(0), typo_src);
        let errs = lower_module(p2.module).unwrap_err();
        assert!(errs
            .iter()
            .any(|d| d.message.contains("did you mean 'compute_sum'")));
    }

    #[test]
    fn test_lower_v08_function_contracts() {
        let ok_src = r#"
state Balance(t) : Int = 100
fn debit(amount: Int) : Int
  requires amount > 0
  ensures result >= 0
  modifies Balance
{
  return 100 - amount
}
"#;
        let p = parse_file(FileId::new(0), ok_src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();
        assert_eq!(h.functions[0].contract.requires.len(), 1);
        assert_eq!(h.functions[0].contract.ensures.len(), 1);
        assert_eq!(h.functions[0].contract.modifies, vec!["Balance"]);

        let bad_mod = r#"
fn f(x: Int) : Int modifies UnknownState { return x }
"#;
        let p_bad = parse_file(FileId::new(0), bad_mod);
        assert!(lower_module(p_bad.module).is_err());

        let bad_req = r#"
fn f(x: Int) : Int requires x + 1 { return x }
"#;
        let p_req = parse_file(FileId::new(0), bad_req);
        assert!(lower_module(p_req.module).is_err());
    }
}
