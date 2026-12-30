//! Hand-written lexer for Veyll.

#![allow(clippy::result_large_err)]

use crate::span::{ByteIndex, FileId, SourceFile, Span};
use crate::Diagnostic;

/// Token types for Veyll.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    // Keywords
    State,
    Const,
    Constraint,
    Invariant,
    Branch,
    Fn,
    Let,
    Assert,
    Assume,
    Return,
    Commit,
    Revert,
    Forall,
    Exists,
    True,
    False,
    Mod,
    Use,
    Pub,
    Struct,
    Enum,
    If,
    Else,
    Match,
    For,
    In,
    While,
    Test,
    As,
    Trait,
    Impl,
    At,
    Hash,

    // Doc comment
    DocComment(String),
    InnerDocComment(String),

    // Types
    IntType,
    FloatType,
    BoolType,
    StringType,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
    Pipe,       // |
    Arrow,      // ~>
    FatArrow,   // =>
    Assign,     // =
    Colon,      // :
    ColonColon, // ::
    Comma,      // ,
    Semicolon,  // ;
    LParen,     // (
    RParen,     // )
    LBrace,     // {
    RBrace,     // }
    LBracket,   // [
    RBracket,   // ]
    Dot,        // .
    DotDot,     // ..

    // Literals/Identifiers
    Ident(String),
    Int(i64),
    Float(f64),
    String(String),

    // End of file
    Eof,
}

impl Token {
    pub fn is_eof(&self) -> bool {
        matches!(self, Token::Eof)
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::State => write!(f, "state"),
            Token::Const => write!(f, "const"),
            Token::Constraint => write!(f, "constraint"),
            Token::Invariant => write!(f, "invariant"),
            Token::Branch => write!(f, "branch"),
            Token::Fn => write!(f, "fn"),
            Token::Let => write!(f, "let"),
            Token::Assert => write!(f, "assert"),
            Token::Assume => write!(f, "assume"),
            Token::Return => write!(f, "return"),
            Token::Commit => write!(f, "commit"),
            Token::Revert => write!(f, "revert"),
            Token::Forall => write!(f, "forall"),
            Token::Exists => write!(f, "exists"),
            Token::True => write!(f, "true"),
            Token::False => write!(f, "false"),
            Token::Mod => write!(f, "mod"),
            Token::Use => write!(f, "use"),
            Token::Pub => write!(f, "pub"),
            Token::Struct => write!(f, "struct"),
            Token::Enum => write!(f, "enum"),
            Token::If => write!(f, "if"),
            Token::Else => write!(f, "else"),
            Token::Match => write!(f, "match"),
            Token::For => write!(f, "for"),
            Token::In => write!(f, "in"),
            Token::While => write!(f, "while"),
            Token::Test => write!(f, "test"),
            Token::As => write!(f, "as"),
            Token::Trait => write!(f, "trait"),
            Token::Impl => write!(f, "impl"),
            Token::At => write!(f, "@"),
            Token::Hash => write!(f, "#"),
            Token::DocComment(s) => write!(f, "///{}", s),
            Token::InnerDocComment(s) => write!(f, "//!{}", s),
            Token::IntType => write!(f, "Int"),
            Token::FloatType => write!(f, "Float"),
            Token::BoolType => write!(f, "Bool"),
            Token::StringType => write!(f, "String"),
            Token::Plus => write!(f, "+"),
            Token::Minus => write!(f, "-"),
            Token::Star => write!(f, "*"),
            Token::Slash => write!(f, "/"),
            Token::Percent => write!(f, "%"),
            Token::Eq => write!(f, "=="),
            Token::Ne => write!(f, "!="),
            Token::Lt => write!(f, "<"),
            Token::Le => write!(f, "<="),
            Token::Gt => write!(f, ">"),
            Token::Ge => write!(f, ">="),
            Token::And => write!(f, "&&"),
            Token::Or => write!(f, "||"),
            Token::Not => write!(f, "!"),
            Token::Pipe => write!(f, "|"),
            Token::Arrow => write!(f, "~>"),
            Token::FatArrow => write!(f, "=>"),
            Token::Assign => write!(f, "="),
            Token::Colon => write!(f, ":"),
            Token::ColonColon => write!(f, "::"),
            Token::Comma => write!(f, ","),
            Token::Semicolon => write!(f, ";"),
            Token::LParen => write!(f, "("),
            Token::RParen => write!(f, ")"),
            Token::LBrace => write!(f, "{{"),
            Token::RBrace => write!(f, "}}"),
            Token::LBracket => write!(f, "["),
            Token::RBracket => write!(f, "]"),
            Token::Dot => write!(f, "."),
            Token::DotDot => write!(f, ".."),
            Token::Ident(s) => write!(f, "{}", s),
            Token::Int(i) => write!(f, "{}", i),
            Token::Float(fl) => write!(f, "{}", fl),
            Token::String(s) => write!(f, "\"{}\"", s),
            Token::Eof => write!(f, "EOF"),
        }
    }
}

use std::fmt;

/// Lexer that produces tokens with spans.
pub struct Lexer {
    source: String,
    source_file: SourceFile,
    char_indices: Vec<(usize, char)>,
    pos: usize,
}

impl Lexer {
    pub fn new(file_id: FileId, source: &str) -> Self {
        let source_file =
            SourceFile::new(file_id, format!("file_{}", file_id.0), source.to_string());
        let char_indices: Vec<(usize, char)> = source.char_indices().collect();
        Self {
            source: source.to_string(),
            source_file,
            char_indices,
            pos: 0,
        }
    }

    fn byte_offset(&self) -> usize {
        self.char_indices
            .get(self.pos)
            .map(|(b, _)| *b)
            .unwrap_or(self.source.len())
    }

    pub fn tokenize(&mut self) -> (Vec<(Token, Span)>, Vec<Diagnostic>) {
        let mut tokens = Vec::new();
        let mut diagnostics = Vec::new();

        while !self.is_at_end() {
            self.skip_whitespace_and_comments();
            if self.is_at_end() {
                break;
            }

            let start_byte = self.byte_offset();
            let start_loc = self.source_file.location(ByteIndex(start_byte));

            match self.scan_token() {
                Ok(token) => {
                    let end_byte = self.byte_offset();
                    let end_loc = self.source_file.location(ByteIndex(end_byte));
                    let span = Span::new(
                        ByteIndex(start_byte),
                        ByteIndex(end_byte),
                        start_loc,
                        end_loc,
                    );
                    tokens.push((token, span));
                }
                Err(e) => {
                    diagnostics.push(e);
                    // Advance to avoid infinite loop
                    self.advance();
                }
            }
        }

        // Add EOF token
        let end_pos = ByteIndex(self.source.len());
        let eof_span = self.source_file.span(end_pos, end_pos);
        tokens.push((Token::Eof, eof_span));

        (tokens, diagnostics)
    }

    fn scan_token(&mut self) -> Result<Token, Diagnostic> {
        let c = self.current_char();

        // Two-character operators (check first)
        if self.match_two_char("~>") {
            return Ok(Token::Arrow);
        }
        if self.match_two_char("=>") {
            return Ok(Token::FatArrow);
        }
        if self.match_two_char("::") {
            return Ok(Token::ColonColon);
        }
        if self.match_two_char("..") {
            return Ok(Token::DotDot);
        }
        if self.match_two_char("==") {
            return Ok(Token::Eq);
        }
        if self.match_two_char("!=") {
            return Ok(Token::Ne);
        }
        if self.match_two_char("<=") {
            return Ok(Token::Le);
        }
        if self.match_two_char(">=") {
            return Ok(Token::Ge);
        }
        if self.match_two_char("&&") {
            return Ok(Token::And);
        }
        if self.match_two_char("||") {
            return Ok(Token::Or);
        }

        // Single-character tokens
        match c {
            '/' if self.peek_char() == '/' && self.peek_char_at(2) == '/' => {
                self.advance(); // /
                self.advance(); // /
                self.advance(); // /
                let mut text = String::new();
                while !self.is_at_end() && self.current_char() != '\n' {
                    let ch = self.advance();
                    if ch != '\r' {
                        text.push(ch);
                    }
                }
                Ok(Token::DocComment(text.trim().to_string()))
            }
            '/' if self.peek_char() == '/' && self.peek_char_at(2) == '!' => {
                self.advance(); // /
                self.advance(); // /
                self.advance(); // !
                let mut text = String::new();
                while !self.is_at_end() && self.current_char() != '\n' {
                    let ch = self.advance();
                    if ch != '\r' {
                        text.push(ch);
                    }
                }
                Ok(Token::InnerDocComment(text.trim().to_string()))
            }
            '/' if self.peek_char() == '*'
                && self.peek_char_at(2) == '*'
                && self.peek_char_at(3) != '/' =>
            {
                Ok(self.scan_block_doc_comment(false))
            }
            '/' if self.peek_char() == '*' && self.peek_char_at(2) == '!' => {
                Ok(self.scan_block_doc_comment(true))
            }
            '+' => {
                self.advance();
                Ok(Token::Plus)
            }
            '-' => {
                self.advance();
                Ok(Token::Minus)
            }
            '*' => {
                self.advance();
                Ok(Token::Star)
            }
            '%' => {
                self.advance();
                Ok(Token::Percent)
            }
            '/' => {
                if self.peek_char() == '/' || self.peek_char() == '*' {
                    // Will be handled by skip_whitespace_and_comments
                    Err(self.error("Unexpected '/'".to_string()))
                } else {
                    self.advance();
                    Ok(Token::Slash)
                }
            }
            '<' => {
                self.advance();
                Ok(Token::Lt)
            }
            '>' => {
                self.advance();
                Ok(Token::Gt)
            }
            '!' => {
                self.advance();
                Ok(Token::Not)
            }
            '|' => {
                self.advance();
                Ok(Token::Pipe)
            }
            '=' => {
                self.advance();
                Ok(Token::Assign)
            }
            ':' => {
                self.advance();
                Ok(Token::Colon)
            }
            ',' => {
                self.advance();
                Ok(Token::Comma)
            }
            ';' => {
                self.advance();
                Ok(Token::Semicolon)
            }
            '(' => {
                self.advance();
                Ok(Token::LParen)
            }
            ')' => {
                self.advance();
                Ok(Token::RParen)
            }
            '{' => {
                self.advance();
                Ok(Token::LBrace)
            }
            '}' => {
                self.advance();
                Ok(Token::RBrace)
            }
            '[' => {
                self.advance();
                Ok(Token::LBracket)
            }
            ']' => {
                self.advance();
                Ok(Token::RBracket)
            }
            '.' => {
                self.advance();
                Ok(Token::Dot)
            }
            '@' => {
                self.advance();
                Ok(Token::At)
            }
            '#' => {
                self.advance();
                Ok(Token::Hash)
            }
            '"' => self.scan_string(),
            c if c.is_ascii_digit() => self.scan_number(),
            c if c.is_ascii_alphabetic() || c == '_' => self.scan_ident(),
            _ => Err(self.error(format!("Unexpected character: '{}'", c))),
        }
    }

    fn scan_string(&mut self) -> Result<Token, Diagnostic> {
        self.advance(); // consume opening quote
        let mut value = String::new();
        while !self.is_at_end() && self.current_char() != '"' {
            let ch = self.advance();
            if ch == '\\' && !self.is_at_end() {
                let esc = self.advance();
                match esc {
                    '"' => value.push('"'),
                    '\\' => value.push('\\'),
                    'n' => value.push('\n'),
                    'r' => value.push('\r'),
                    't' => value.push('\t'),
                    other => value.push(other),
                }
            } else {
                value.push(ch);
            }
        }
        if self.is_at_end() {
            return Err(self.error("Unterminated string".to_string()));
        }
        self.advance(); // consume closing quote
        Ok(Token::String(value))
    }

    fn scan_number(&mut self) -> Result<Token, Diagnostic> {
        let mut value = String::new();
        let mut is_float = false;

        while !self.is_at_end()
            && (self.current_char().is_ascii_digit()
                || self.current_char() == '.'
                || self.current_char() == '_')
        {
            if self.current_char() == '_' {
                self.advance();
                continue;
            }
            if self.current_char() == '.' {
                // Stop before range operator `..`
                if self.peek_char() == '.' || is_float {
                    break;
                }
                is_float = true;
            }
            value.push(self.current_char());
            self.advance();
        }

        if is_float {
            value
                .parse::<f64>()
                .map(Token::Float)
                .map_err(|_| self.error("Invalid float".to_string()))
        } else {
            value
                .parse::<i64>()
                .map(Token::Int)
                .map_err(|_| self.error("Invalid integer".to_string()))
        }
    }

    fn scan_ident(&mut self) -> Result<Token, Diagnostic> {
        let mut value = String::new();
        while !self.is_at_end()
            && (self.current_char().is_ascii_alphanumeric() || self.current_char() == '_')
        {
            value.push(self.current_char());
            self.advance();
        }

        Ok(match value.as_str() {
            "state" => Token::State,
            "const" => Token::Const,
            "constraint" => Token::Constraint,
            "invariant" => Token::Invariant,
            "branch" => Token::Branch,
            "fn" => Token::Fn,
            "let" => Token::Let,
            "assert" => Token::Assert,
            "assume" => Token::Assume,
            "return" => Token::Return,
            "commit" => Token::Commit,
            "revert" => Token::Revert,
            "forall" => Token::Forall,
            "exists" => Token::Exists,
            "true" => Token::True,
            "false" => Token::False,
            "mod" => Token::Mod,
            "use" => Token::Use,
            "pub" => Token::Pub,
            "struct" => Token::Struct,
            "enum" => Token::Enum,
            "if" => Token::If,
            "else" => Token::Else,
            "match" => Token::Match,
            "for" => Token::For,
            "in" => Token::In,
            "while" => Token::While,
            "test" => Token::Test,
            "as" => Token::As,
            "trait" => Token::Trait,
            "impl" => Token::Impl,
            "Int" => Token::IntType,
            "Float" => Token::FloatType,
            "Bool" => Token::BoolType,
            "String" => Token::StringType,
            _ => Token::Ident(value),
        })
    }

    fn match_two_char(&mut self, expected: &str) -> bool {
        if self.pos + 1 < self.char_indices.len() {
            let s: String = [
                self.char_indices[self.pos].1,
                self.char_indices[self.pos + 1].1,
            ]
            .iter()
            .collect();
            if s == expected {
                self.pos += 2;
                return true;
            }
        }
        false
    }

    fn scan_block_doc_comment(&mut self, is_inner: bool) -> Token {
        self.advance(); // /
        self.advance(); // *
        self.advance(); // * or !
        let mut raw = String::new();
        while !self.is_at_end() {
            if self.current_char() == '*' && self.peek_char() == '/' {
                self.advance(); // *
                self.advance(); // /
                break;
            }
            let ch = self.advance();
            if ch != '\r' {
                raw.push(ch);
            }
        }
        let cleaned_lines: Vec<String> = raw
            .lines()
            .map(|line| {
                let t = line.trim_start();
                if let Some(rest) = t.strip_prefix('*') {
                    rest.strip_prefix(' ').unwrap_or(rest).to_string()
                } else {
                    line.trim().to_string()
                }
            })
            .collect();
        let joined = cleaned_lines.join("\n").trim().to_string();
        if is_inner {
            Token::InnerDocComment(joined)
        } else {
            Token::DocComment(joined)
        }
    }

    fn skip_whitespace_and_comments(&mut self) {
        while !self.is_at_end() {
            let c = self.current_char();
            if c.is_whitespace() {
                self.advance();
            } else if c == '/'
                && self.peek_char() == '/'
                && self.peek_char_at(2) != '/'
                && self.peek_char_at(2) != '!'
            {
                // Regular line comment (preserve /// and //! doc comments as tokens)
                while !self.is_at_end() && self.current_char() != '\n' {
                    self.advance();
                }
            } else if c == '/'
                && self.peek_char() == '*'
                && !((self.peek_char_at(2) == '*' && self.peek_char_at(3) != '/')
                    || self.peek_char_at(2) == '!')
            {
                // Block comment (preserve /** ... */ and /*! ... */ doc comments as tokens)
                self.advance(); // /
                self.advance(); // *
                while !self.is_at_end() {
                    if self.current_char() == '*' && self.peek_char() == '/' {
                        self.advance(); // *
                        self.advance(); // /
                        break;
                    }
                    self.advance();
                }
            } else {
                break;
            }
        }
    }

    fn current_char(&self) -> char {
        self.char_indices
            .get(self.pos)
            .map(|(_, c)| *c)
            .unwrap_or('\0')
    }

    fn peek_char(&self) -> char {
        self.char_indices
            .get(self.pos + 1)
            .map(|(_, c)| *c)
            .unwrap_or('\0')
    }

    fn peek_char_at(&self, offset: usize) -> char {
        self.char_indices
            .get(self.pos + offset)
            .map(|(_, c)| *c)
            .unwrap_or('\0')
    }

    fn advance(&mut self) -> char {
        let c = self.current_char();
        self.pos += 1;
        c
    }

    fn is_at_end(&self) -> bool {
        self.pos >= self.char_indices.len()
    }

    fn error(&self, msg: String) -> Diagnostic {
        let pos = ByteIndex(self.byte_offset().min(self.source.len()));
        let span = self.source_file.span(pos, pos);
        Diagnostic {
            severity: crate::Severity::Error,
            message: msg,
            span,
            labels: vec![],
            notes: vec![],
        }
    }
}
