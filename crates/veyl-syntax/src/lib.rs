//! veyl-syntax — Lexer, AST, and recursive-descent parser for .vyl files

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod span;

use ast::*;
use lexer::Lexer;
use parser::Parser;
use span::{Span, FileId};

/// Parse a .vyl source file into an AST with diagnostics.
pub fn parse_file(file_id: FileId, source: &str) -> ParseResult<Module> {
    let mut lexer = Lexer::new(file_id, source);
    let (tokens, lex_errors) = lexer.tokenize();

    let mut parser = Parser::new(file_id, source, tokens);
    let (module, parse_errors) = parser.parse();

    let mut all_errors = lex_errors;
    all_errors.extend(parse_errors);

    ParseResult {
        module,
        errors: all_errors,
    }
}

/// Result of parsing a file.
pub struct ParseResult<T> {
    pub module: T,
    pub errors: Vec<Diagnostic>,
}

/// A diagnostic error/warning with source span information.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub labels: Vec<Label>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

/// A labeled span for diagnostic rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Token;

    #[test]
    fn test_lexer_tokens_and_utf8_comments() {
        let src = "// π/2 — temporal test\nstate Balance(t) : Int = 1000\nconst G : Float = 9.81\ncommit ~> Balance(t + 1) = Balance(t) - 100\n";
        let mut lexer = Lexer::new(FileId::new(0), src);
        let (tokens, errs) = lexer.tokenize();
        assert!(errs.is_empty(), "unexpected lex errors: {:?}", errs);
        assert_eq!(tokens[0].0, Token::State);
        assert_eq!(tokens[0].1.start_loc.line, 2);
        assert_eq!(tokens[0].1.start_loc.column, 1);
        assert!(tokens.iter().any(|(t, _)| matches!(t, Token::Const)));
        assert!(tokens.iter().any(|(t, _)| matches!(t, Token::Arrow)));
    }

    #[test]
    fn test_parse_ledger_syntax() {
        let src = r#"
state Balance(t) : Int = 1000

constraint NonNeg {
  forall t: Balance(t) >= 0
}

branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}

fn main() {
  settle(400)
  settle(700)
}
"#;
        let res = parse_file(FileId::new(0), src);
        assert!(res.errors.is_empty(), "parse errors: {:?}", res.errors);
        assert_eq!(res.module.items.len(), 4);
    }

    #[test]
    fn test_parse_pendulum_and_consensus() {
        let pendulum = include_str!("../../../examples/pendulum.vyl");
        let res_p = parse_file(FileId::new(0), pendulum);
        assert!(res_p.errors.is_empty(), "pendulum parse errors: {:?}", res_p.errors);

        let consensus = include_str!("../../../examples/consensus.vyl");
        let res_c = parse_file(FileId::new(1), consensus);
        assert!(res_c.errors.is_empty(), "consensus parse errors: {:?}", res_c.errors);
    }

    #[test]
    fn test_parse_error_recovery() {
        let src = "state Broken(t) : = 10\nstate Ok(t) : Int = 5\n";
        let res = parse_file(FileId::new(0), src);
        assert!(!res.errors.is_empty());
    }

    #[test]
    fn test_parse_v02_constructs() {
        let src = r#"
use std::math
mod helpers

pub struct Transfer<T> {
  from: String,
  amount: T,
}

pub enum Status {
  Pending,
  Settled(Int),
}

state Balance(t) : Int = 1000
state Items(t) : List<Int> = [1, 2, 3]

invariant Bounded {
  forall t in 0..10: Balance(t) >= 0
}

fn check_status(s: Status, x: Int) : Int {
  let t = Transfer { from: "alice", amount: x }
  let pair = (t.from, Items(0)[0])
  if x > 0 {
    for i in 0..3 {
      assume i >= 0
    }
    while false {
      return 0
    }
  } else {
    return 1
  }
  return match s {
    Status::Pending => 0,
    Status::Settled(v) => v,
    _ => 0,
  }
}

test basic_check {
  assert 10 % 3 == 1
}
"#;
        let res = parse_file(FileId::new(0), src);
        assert!(res.errors.is_empty(), "v0.2 parse errors: {:?}", res.errors);
        assert_eq!(res.module.items.len(), 9);
    }
}