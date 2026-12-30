//! Hand-written recursive-descent parser for Veyll v0.2.

#![allow(clippy::result_large_err)]

use crate::ast::*;
use crate::lexer::Token;
use crate::span::{ByteIndex, FileId, SourceFile, Span};
use crate::Diagnostic;

/// Parser for Veyll tokens.
pub struct Parser {
    file_id: FileId,
    source: String,
    source_file: SourceFile,
    tokens: Vec<(Token, Span)>,
    pos: usize,
}

impl Parser {
    pub fn new(file_id: FileId, source: &str, tokens: Vec<(Token, Span)>) -> Self {
        let source_file =
            SourceFile::new(file_id, format!("file_{}", file_id.0), source.to_string());
        Self {
            file_id,
            source: source.to_string(),
            source_file,
            tokens,
            pos: 0,
        }
    }

    pub fn parse(&mut self) -> (Module, Vec<Diagnostic>) {
        let mut items = Vec::new();
        let mut errors = Vec::new();
        let mut no_prelude = false;
        let mut module_doc = Vec::new();

        while let Token::InnerDocComment(line) = self.current_token().clone() {
            for l in line.lines() {
                module_doc.push(l.to_string());
            }
            self.advance();
        }

        if matches!(self.current_token(), Token::Hash) {
            self.advance();
            if let Err(e) = (|| -> Result<(), Diagnostic> {
                self.consume(Token::Not, "Expected '!' after '#' in inner attribute")?;
                self.consume(Token::LBracket, "Expected '[' after '#!'")?;
                let attr = self.consume_ident("Expected inner attribute name")?;
                if attr.0 != "no_prelude" {
                    return Err(self.error(format!("Unknown inner attribute '#![{}]'", attr.0)));
                }
                self.consume(Token::RBracket, "Expected ']' after inner attribute")?;
                no_prelude = true;
                Ok(())
            })() {
                errors.push(e);
                self.synchronize();
            }
        }

        while !self.is_at_end() {
            while let Token::InnerDocComment(line) = self.current_token().clone() {
                for l in line.lines() {
                    module_doc.push(l.to_string());
                }
                self.advance();
            }
            if self.is_at_end() {
                break;
            }
            match self.parse_item() {
                Ok(item) => items.push(item),
                Err(e) => {
                    errors.push(e);
                    self.synchronize();
                }
            }
        }

        let start = ByteIndex(0);
        let loc = self.source_file.location(start);
        let module = Module {
            file_id: self.file_id,
            no_prelude,
            doc: module_doc,
            items,
            span: Span::new(start, start, loc, loc),
        };

        (module, errors)
    }

    fn parse_optional_intrinsic(&mut self) -> Result<Option<String>, Diagnostic> {
        if !matches!(self.current_token(), Token::At) {
            return Ok(None);
        }
        self.advance();
        let attr_name = self.consume_ident("Expected attribute name after '@'")?;
        if attr_name.0 != "intrinsic" {
            return Err(self.error(format!("Unknown attribute '@{}'", attr_name.0)));
        }
        self.consume(Token::LParen, "Expected '(' after '@intrinsic'")?;
        let intrinsic_name = match self.current_token().clone() {
            Token::String(s) => {
                self.advance();
                s
            }
            _ => {
                return Err(self.error("Expected string literal in @intrinsic(\"...\")".to_string()))
            }
        };
        self.consume(Token::RParen, "Expected ')' after @intrinsic argument")?;
        Ok(Some(intrinsic_name))
    }

    fn parse_item(&mut self) -> Result<Item, Diagnostic> {
        let mut doc = Vec::new();
        while let Token::DocComment(line) = self.current_token().clone() {
            for l in line.lines() {
                doc.push(l.to_string());
            }
            self.advance();
        }

        let mut intrinsic = self.parse_optional_intrinsic()?;

        let is_pub = if matches!(self.current_token(), Token::Pub) {
            self.advance();
            true
        } else {
            false
        };

        if intrinsic.is_none() {
            intrinsic = self.parse_optional_intrinsic()?;
        }

        if intrinsic.is_some() && !matches!(self.current_token(), Token::Fn) {
            return Err(
                self.error("@intrinsic(...) is only supported on fn declarations".to_string())
            );
        }

        match self.current_token() {
            Token::Mod => self.parse_mod_decl(is_pub, doc).map(Item::Mod),
            Token::Use => self.parse_use_decl(is_pub).map(Item::Use),
            Token::State => self.parse_state_decl(is_pub, doc).map(Item::State),
            Token::Const => self.parse_const_decl(is_pub, doc).map(Item::Const),
            Token::Struct => self.parse_struct_decl(is_pub, doc).map(Item::Struct),
            Token::Enum => self.parse_enum_decl(is_pub, doc).map(Item::Enum),
            Token::Trait => self.parse_trait_decl(is_pub, doc).map(Item::Trait),
            Token::Impl => self.parse_impl_decl(doc).map(Item::Impl),
            Token::Constraint | Token::Invariant => {
                self.parse_constraint_decl(doc).map(Item::Constraint)
            }
            Token::Branch => self.parse_branch_decl(is_pub, doc).map(Item::Branch),
            Token::Fn => self
                .parse_function_decl(is_pub, doc, intrinsic)
                .map(Item::Function),
            Token::Test => self.parse_test_decl().map(Item::Test),
            Token::Let => self.parse_let_stmt().map(Item::Let),
            _ => Err(self.error(format!("Unexpected token: {}", self.current_token()))),
        }
    }

    fn eat_semicolon(&mut self) {
        if matches!(self.current_token(), Token::Semicolon) {
            self.advance();
        }
    }

    fn parse_mod_decl(&mut self, is_pub: bool, doc: Vec<String>) -> Result<ModDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Mod, "Expected 'mod'")?;
        let name = self.consume_ident("Expected module name")?;
        self.eat_semicolon();
        let end_span = self.previous_span();
        Ok(ModDecl {
            is_pub,
            doc,
            name,
            span: start_span.merge(end_span),
        })
    }

    fn parse_use_decl(&mut self, is_pub: bool) -> Result<UseDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Use, "Expected 'use'")?;
        let mut path = vec![self.consume_ident("Expected module path")?];
        let mut items = Vec::new();
        while matches!(self.current_token(), Token::ColonColon) {
            self.advance();
            if matches!(self.current_token(), Token::LBrace) {
                self.advance();
                while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
                    let item_name = self.consume_ident("Expected imported item name")?;
                    let item_alias = if matches!(self.current_token(), Token::As) {
                        self.advance();
                        Some(self.consume_ident("Expected alias name after 'as'")?)
                    } else {
                        None
                    };
                    items.push((item_name, item_alias));
                    if matches!(self.current_token(), Token::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.consume(Token::RBrace, "Expected '}' after grouped use items")?;
                break;
            } else {
                path.push(self.consume_ident("Expected identifier after '::'")?);
            }
        }
        let alias = if items.is_empty() && matches!(self.current_token(), Token::As) {
            self.advance();
            Some(self.consume_ident("Expected alias name after 'as'")?)
        } else {
            None
        };
        self.eat_semicolon();
        let end_span = self.previous_span();
        Ok(UseDecl {
            is_pub,
            path,
            items,
            alias,
            span: start_span.merge(end_span),
        })
    }

    fn parse_type_params(&mut self) -> Result<Vec<TypeParam>, Diagnostic> {
        let mut params = Vec::new();
        if matches!(self.current_token(), Token::Lt) {
            self.advance();
            if !matches!(self.current_token(), Token::Gt) {
                loop {
                    let name = self.consume_ident("Expected type parameter")?;
                    let mut bounds = Vec::new();
                    if matches!(self.current_token(), Token::Colon) {
                        self.advance();
                        loop {
                            bounds.push(self.consume_ident("Expected trait bound")?);
                            if !matches!(self.current_token(), Token::Plus) {
                                break;
                            }
                            self.advance();
                        }
                    }
                    params.push(TypeParam { name, bounds });
                    if !matches!(self.current_token(), Token::Comma) {
                        break;
                    }
                    self.advance();
                }
            }
            self.consume(Token::Gt, "Expected '>'")?;
        }
        Ok(params)
    }

    fn parse_struct_decl(
        &mut self,
        is_pub: bool,
        doc: Vec<String>,
    ) -> Result<StructDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Struct, "Expected 'struct'")?;
        let name = self.consume_ident("Expected struct name")?;
        let type_params = self.parse_type_params()?;
        self.consume(Token::LBrace, "Expected '{'")?;

        let mut fields = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            let f_start = self.current_span();
            let f_name = self.consume_ident("Expected field name")?;
            self.consume(Token::Colon, "Expected ':'")?;
            let f_ty = self.parse_type()?;
            let f_end = self.previous_span();
            fields.push(StructField {
                name: f_name,
                ty: f_ty,
                span: f_start.merge(f_end),
            });
            if matches!(self.current_token(), Token::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.consume(Token::RBrace, "Expected '}'")?;
        let end_span = self.previous_span();
        Ok(StructDecl {
            is_pub,
            doc,
            name,
            type_params,
            fields,
            span: start_span.merge(end_span),
        })
    }

    fn parse_enum_decl(&mut self, is_pub: bool, doc: Vec<String>) -> Result<EnumDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Enum, "Expected 'enum'")?;
        let name = self.consume_ident("Expected enum name")?;
        let type_params = self.parse_type_params()?;
        self.consume(Token::LBrace, "Expected '{'")?;

        let mut variants = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            let v_start = self.current_span();
            let v_name = self.consume_ident("Expected variant name")?;
            let mut fields = Vec::new();
            if matches!(self.current_token(), Token::LParen) {
                self.advance();
                if !matches!(self.current_token(), Token::RParen) {
                    loop {
                        fields.push(self.parse_type()?);
                        if !matches!(self.current_token(), Token::Comma) {
                            break;
                        }
                        self.advance();
                    }
                }
                self.consume(Token::RParen, "Expected ')'")?;
            }
            let v_end = self.previous_span();
            variants.push(EnumVariant {
                name: v_name,
                fields,
                span: v_start.merge(v_end),
            });
            if matches!(self.current_token(), Token::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.consume(Token::RBrace, "Expected '}'")?;
        let end_span = self.previous_span();
        Ok(EnumDecl {
            is_pub,
            doc,
            name,
            type_params,
            variants,
            span: start_span.merge(end_span),
        })
    }

    fn parse_trait_decl(
        &mut self,
        is_pub: bool,
        doc: Vec<String>,
    ) -> Result<TraitDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Trait, "Expected 'trait'")?;
        let name = self.consume_ident("Expected trait name")?;
        self.consume(Token::LBrace, "Expected '{'")?;
        let mut methods = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            let m_start = self.current_span();
            self.consume(Token::Fn, "Expected 'fn' in trait")?;
            let m_name = self.consume_ident("Expected method name")?;
            let params = self.parse_fn_params()?;
            let return_type = if matches!(self.current_token(), Token::Colon) {
                self.advance();
                Some(self.parse_type()?)
            } else {
                None
            };
            self.eat_semicolon();
            methods.push(TraitMethod {
                name: m_name,
                params,
                return_type,
                span: m_start.merge(self.previous_span()),
            });
        }
        self.consume(Token::RBrace, "Expected '}'")?;
        Ok(TraitDecl {
            is_pub,
            doc,
            name,
            methods,
            span: start_span.merge(self.previous_span()),
        })
    }

    fn parse_impl_decl(&mut self, doc: Vec<String>) -> Result<ImplDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Impl, "Expected 'impl'")?;
        let first = self.consume_ident("Expected type or trait name")?;
        let (trait_name, target_type) = if matches!(self.current_token(), Token::For) {
            self.advance();
            let target = self.consume_ident("Expected target type after 'for'")?;
            (Some(first), target)
        } else {
            (None, first)
        };
        self.consume(Token::LBrace, "Expected '{'")?;
        let mut methods = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            let mut m_doc = Vec::new();
            while let Token::DocComment(line) = self.current_token().clone() {
                m_doc.push(line);
                self.advance();
            }
            let mut m_intrinsic = self.parse_optional_intrinsic()?;
            let m_pub = if matches!(self.current_token(), Token::Pub) {
                self.advance();
                true
            } else {
                false
            };
            if m_intrinsic.is_none() {
                m_intrinsic = self.parse_optional_intrinsic()?;
            }
            methods.push(self.parse_function_decl(m_pub, m_doc, m_intrinsic)?);
        }
        self.consume(Token::RBrace, "Expected '}'")?;
        Ok(ImplDecl {
            doc,
            trait_name,
            target_type,
            methods,
            span: start_span.merge(self.previous_span()),
        })
    }

    fn parse_const_decl(
        &mut self,
        is_pub: bool,
        doc: Vec<String>,
    ) -> Result<ConstDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Const, "Expected 'const'")?;
        let name = self.consume_ident("Expected constant name")?;
        self.consume(Token::Colon, "Expected ':'")?;
        let ty = self.parse_type()?;
        self.consume(Token::Assign, "Expected '='")?;
        let value = self.parse_expr()?;
        self.eat_semicolon();
        let end_span = self.previous_span();
        Ok(ConstDecl {
            is_pub,
            doc,
            name,
            ty,
            value,
            span: start_span.merge(end_span),
        })
    }

    fn parse_state_decl(
        &mut self,
        is_pub: bool,
        doc: Vec<String>,
    ) -> Result<StateDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::State, "Expected 'state'")?;
        let name = self.consume_ident("Expected state name")?;
        self.consume(Token::LParen, "Expected '('")?;
        let temporal_param = self.consume_ident("Expected temporal parameter")?;
        self.consume(Token::RParen, "Expected ')'")?;
        self.consume(Token::Colon, "Expected ':'")?;
        let ty = self.parse_type()?;
        self.consume(Token::Assign, "Expected '='")?;
        let initial_value = self.parse_expr()?;
        self.eat_semicolon();
        let end_span = self.previous_span();
        Ok(StateDecl {
            is_pub,
            doc,
            name,
            temporal_param,
            ty,
            initial_value,
            span: start_span.merge(end_span),
        })
    }

    fn parse_constraint_decl(&mut self, doc: Vec<String>) -> Result<ConstraintDecl, Diagnostic> {
        let start_span = self.current_span();
        let is_invariant = match self.current_token() {
            Token::Constraint => {
                self.advance();
                false
            }
            Token::Invariant => {
                self.advance();
                true
            }
            _ => return Err(self.error("Expected 'constraint' or 'invariant'".to_string())),
        };

        let name = self.consume_ident("Expected constraint name")?;
        self.consume(Token::LBrace, "Expected '{'")?;

        let quantifier = match self.current_token() {
            Token::Forall => {
                self.advance();
                Quantifier::Forall
            }
            Token::Exists => {
                self.advance();
                Quantifier::Exists
            }
            _ => return Err(self.error("Expected 'forall' or 'exists'".to_string())),
        };

        let temporal_param = self.consume_ident("Expected temporal parameter")?;
        let range = if matches!(self.current_token(), Token::In) {
            self.advance();
            let start_e = self.parse_add_sub()?;
            self.consume(Token::DotDot, "Expected '..' in temporal range")?;
            let end_e = self.parse_add_sub()?;
            Some((start_e, end_e))
        } else {
            None
        };

        self.consume(Token::Colon, "Expected ':'")?;
        let body = self.parse_expr()?;
        self.consume(Token::RBrace, "Expected '}'")?;

        let end_span = self.previous_span();
        Ok(ConstraintDecl {
            doc,
            name,
            is_invariant,
            quantifier,
            temporal_param,
            range,
            body,
            span: start_span.merge(end_span),
        })
    }

    fn parse_branch_decl(
        &mut self,
        is_pub: bool,
        doc: Vec<String>,
    ) -> Result<BranchDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Branch, "Expected 'branch'")?;
        let name = self.consume_ident("Expected branch name")?;

        let mut params = Vec::new();
        if matches!(self.current_token(), Token::LParen) {
            self.advance();
            if !matches!(self.current_token(), Token::RParen) {
                loop {
                    let param_name = self.consume_ident("Expected parameter name")?;
                    self.consume(Token::Colon, "Expected ':'")?;
                    let ty = self.parse_type()?;
                    params.push(Param {
                        name: param_name,
                        ty,
                        span: self.previous_span(),
                    });
                    if !matches!(self.current_token(), Token::Comma) {
                        break;
                    }
                    self.advance();
                    if matches!(self.current_token(), Token::RParen) {
                        break;
                    }
                }
            }
            self.consume(Token::RParen, "Expected ')'")?;
        }

        self.consume(Token::LBrace, "Expected '{'")?;
        let mut arms = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            arms.push(self.parse_branch_arm()?);
        }
        self.consume(Token::RBrace, "Expected '}'")?;

        let end_span = self.previous_span();
        Ok(BranchDecl {
            is_pub,
            doc,
            name,
            params,
            arms,
            span: start_span.merge(end_span),
        })
    }

    fn parse_branch_arm(&mut self) -> Result<BranchArm, Diagnostic> {
        let start_span = self.current_span();
        let kind = match self.current_token() {
            Token::Commit => {
                self.advance();
                BranchKind::Commit
            }
            Token::Revert => {
                self.advance();
                BranchKind::Revert
            }
            _ => return Err(self.error("Expected 'commit' or 'revert'".to_string())),
        };

        self.consume(Token::Arrow, "Expected '~>'")?;

        let mut transitions = Vec::new();
        transitions.push(self.parse_transition()?);
        while !matches!(
            self.current_token(),
            Token::Commit | Token::Revert | Token::RBrace
        ) && !self.is_at_end()
        {
            transitions.push(self.parse_transition()?);
        }

        let end_span = self.previous_span();
        Ok(BranchArm {
            kind,
            transitions,
            span: start_span.merge(end_span),
        })
    }

    fn parse_transition(&mut self) -> Result<Transition, Diagnostic> {
        let start_span = self.current_span();
        let lhs = self.parse_expr()?;
        self.consume(Token::Assign, "Expected '='")?;
        let rhs = self.parse_expr()?;
        self.eat_semicolon();
        let end_span = self.previous_span();
        Ok(Transition {
            lhs,
            rhs,
            span: start_span.merge(end_span),
        })
    }

    fn parse_fn_params(&mut self) -> Result<Vec<Param>, Diagnostic> {
        self.consume(Token::LParen, "Expected '('")?;
        let mut params = Vec::new();
        if !matches!(self.current_token(), Token::RParen) {
            loop {
                let param_span = self.current_span();
                let param_name = self.consume_ident("Expected parameter name")?;
                let ty = if param_name.0 == "self" && !matches!(self.current_token(), Token::Colon)
                {
                    Type::Custom(Ident::new("Self"))
                } else {
                    self.consume(Token::Colon, "Expected ':'")?;
                    self.parse_type()?
                };
                params.push(Param {
                    name: param_name,
                    ty,
                    span: param_span.merge(self.previous_span()),
                });
                if !matches!(self.current_token(), Token::Comma) {
                    break;
                }
                self.advance();
                if matches!(self.current_token(), Token::RParen) {
                    break;
                }
            }
        }
        self.consume(Token::RParen, "Expected ')'")?;
        Ok(params)
    }

    fn parse_function_decl(
        &mut self,
        is_pub: bool,
        doc: Vec<String>,
        intrinsic: Option<String>,
    ) -> Result<FunctionDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Fn, "Expected 'fn'")?;
        let name = self.consume_ident("Expected function name")?;
        let type_params = self.parse_type_params()?;
        let params = self.parse_fn_params()?;

        let return_type = if matches!(self.current_token(), Token::Colon) {
            self.advance();
            Some(self.parse_type()?)
        } else {
            None
        };

        let mut contract = FunctionContract::default();
        while let Token::Ident(kw) = self.current_token() {
            match kw.as_str() {
                "requires" => {
                    self.advance();
                    contract.requires.push(self.parse_expr()?);
                }
                "ensures" => {
                    self.advance();
                    contract.ensures.push(self.parse_expr()?);
                }
                "modifies" => {
                    self.advance();
                    loop {
                        contract
                            .modifies
                            .push(self.consume_ident("Expected state name after 'modifies'")?);
                        if !matches!(self.current_token(), Token::Comma) {
                            break;
                        }
                        self.advance();
                    }
                }
                _ => break,
            }
        }

        let body = if intrinsic.is_some() && !matches!(self.current_token(), Token::LBrace) {
            self.eat_semicolon();
            Block {
                stmts: Vec::new(),
                span: self.previous_span(),
            }
        } else {
            self.parse_braced_block()?
        };
        let end_span = self.previous_span();
        Ok(FunctionDecl {
            is_pub,
            doc,
            intrinsic,
            name,
            type_params,
            params,
            return_type,
            contract,
            body,
            span: start_span.merge(end_span),
        })
    }

    fn parse_test_decl(&mut self) -> Result<TestDecl, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Test, "Expected 'test'")?;
        let name = self.consume_ident("Expected test name")?;
        let body = self.parse_braced_block()?;
        let end_span = self.previous_span();
        Ok(TestDecl {
            name,
            body,
            span: start_span.merge(end_span),
        })
    }

    fn parse_let_stmt(&mut self) -> Result<LetStmt, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Let, "Expected 'let'")?;
        let name = self.consume_ident("Expected variable name")?;
        let ty = if matches!(self.current_token(), Token::Colon) {
            self.advance();
            Some(self.parse_type()?)
        } else {
            None
        };
        self.consume(Token::Assign, "Expected '='")?;
        let value = self.parse_expr()?;
        self.eat_semicolon();
        let end_span = self.previous_span();
        Ok(LetStmt {
            name,
            ty,
            value,
            span: start_span.merge(end_span),
        })
    }

    fn parse_braced_block(&mut self) -> Result<Block, Diagnostic> {
        self.consume(Token::LBrace, "Expected '{'")?;
        let block = self.parse_block()?;
        self.consume(Token::RBrace, "Expected '}'")?;
        Ok(block)
    }

    fn parse_block(&mut self) -> Result<Block, Diagnostic> {
        let start_span = self.current_span();
        let mut stmts = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            stmts.push(self.parse_stmt()?);
        }
        let end_span = self.previous_span();
        Ok(Block {
            stmts,
            span: start_span.merge(end_span),
        })
    }

    fn parse_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        match self.current_token() {
            Token::Let => self.parse_let_stmt().map(Stmt::Let),
            Token::Assert => {
                let start = self.current_span();
                self.advance();
                let expr = self.parse_expr()?;
                self.eat_semicolon();
                Ok(Stmt::Assert(expr, start.merge(self.previous_span())))
            }
            Token::Assume => {
                let start = self.current_span();
                self.advance();
                let expr = self.parse_expr()?;
                self.eat_semicolon();
                Ok(Stmt::Assume(expr, start.merge(self.previous_span())))
            }
            Token::Return => {
                let start = self.current_span();
                self.advance();
                let expr = if matches!(self.current_token(), Token::Semicolon | Token::RBrace) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.eat_semicolon();
                Ok(Stmt::Return(expr, start.merge(self.previous_span())))
            }
            Token::If => {
                let start = self.current_span();
                let (cond, then_block, else_block) = self.parse_if_parts()?;
                Ok(Stmt::If {
                    cond,
                    then_block,
                    else_block,
                    span: start.merge(self.previous_span()),
                })
            }
            Token::For => {
                let start_span = self.current_span();
                self.advance();
                let var = self.consume_ident("Expected loop variable")?;
                self.consume(Token::In, "Expected 'in'")?;
                let start = self.parse_add_sub()?;
                self.consume(Token::DotDot, "Expected '..'")?;
                let end = self.parse_add_sub()?;
                let body = self.parse_braced_block()?;
                Ok(Stmt::For {
                    var,
                    start,
                    end,
                    body,
                    span: start_span.merge(self.previous_span()),
                })
            }
            Token::While => {
                let start_span = self.current_span();
                self.advance();
                let cond = self.parse_expr()?;
                let body = self.parse_braced_block()?;
                Ok(Stmt::While {
                    cond,
                    body,
                    span: start_span.merge(self.previous_span()),
                })
            }
            _ => {
                let expr = self.parse_expr()?;
                self.eat_semicolon();
                Ok(Stmt::Expr(expr))
            }
        }
    }

    fn parse_if_parts(&mut self) -> Result<(Expr, Block, Option<Block>), Diagnostic> {
        self.consume(Token::If, "Expected 'if'")?;
        let cond = self.parse_expr()?;
        let then_block = self.parse_braced_block()?;
        let else_block = if matches!(self.current_token(), Token::Else) {
            self.advance();
            if matches!(self.current_token(), Token::If) {
                let start = self.current_span();
                let (c, tb, eb) = self.parse_if_parts()?;
                let end = self.previous_span();
                Some(Block {
                    stmts: vec![Stmt::If {
                        cond: c,
                        then_block: tb,
                        else_block: eb,
                        span: start.merge(end),
                    }],
                    span: start.merge(end),
                })
            } else {
                Some(self.parse_braced_block()?)
            }
        } else {
            None
        };
        Ok((cond, then_block, else_block))
    }

    fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_logical_or()
    }

    fn parse_logical_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_logical_and()?;
        while matches!(self.current_token(), Token::Or) {
            self.advance();
            let rhs = self.parse_logical_and()?;
            expr = Expr::Binary(BinaryOp::Or, Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    fn parse_logical_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_comparison()?;
        while matches!(self.current_token(), Token::And) {
            self.advance();
            let rhs = self.parse_comparison()?;
            expr = Expr::Binary(BinaryOp::And, Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    fn parse_comparison(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_add_sub()?;
        loop {
            let op = match self.current_token() {
                Token::Eq => {
                    self.advance();
                    BinaryOp::Eq
                }
                Token::Ne => {
                    self.advance();
                    BinaryOp::Ne
                }
                Token::Lt => {
                    self.advance();
                    BinaryOp::Lt
                }
                Token::Le => {
                    self.advance();
                    BinaryOp::Le
                }
                Token::Gt => {
                    self.advance();
                    BinaryOp::Gt
                }
                Token::Ge => {
                    self.advance();
                    BinaryOp::Ge
                }
                _ => break,
            };
            let rhs = self.parse_add_sub()?;
            expr = Expr::Binary(op, Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    fn parse_add_sub(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_mul_div()?;
        loop {
            let op = match self.current_token() {
                Token::Plus => {
                    self.advance();
                    BinaryOp::Add
                }
                Token::Minus => {
                    self.advance();
                    BinaryOp::Sub
                }
                _ => break,
            };
            let rhs = self.parse_mul_div()?;
            expr = Expr::Binary(op, Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    fn parse_mul_div(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_unary()?;
        loop {
            let op = match self.current_token() {
                Token::Star => {
                    self.advance();
                    BinaryOp::Mul
                }
                Token::Slash => {
                    self.advance();
                    BinaryOp::Div
                }
                Token::Percent => {
                    self.advance();
                    BinaryOp::Mod
                }
                _ => break,
            };
            let rhs = self.parse_unary()?;
            expr = Expr::Binary(op, Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        match self.current_token() {
            Token::Minus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary(UnaryOp::Neg, Box::new(expr)))
            }
            Token::Not => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary(UnaryOp::Not, Box::new(expr)))
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.current_token() {
                Token::Dot => {
                    self.advance();
                    let field = self.consume_ident("Expected field or method name after '.'")?;
                    if matches!(self.current_token(), Token::LParen) {
                        self.advance();
                        let args = self.parse_call_args()?;
                        self.consume(Token::RParen, "Expected ')'")?;
                        let span = self.previous_span();
                        expr = Expr::MethodCall {
                            receiver: Box::new(expr),
                            method: field,
                            args,
                            span,
                        };
                    } else {
                        let span = self.previous_span();
                        expr = Expr::FieldAccess {
                            base: Box::new(expr),
                            field,
                            span,
                        };
                    }
                }
                Token::LBracket => {
                    let start = self.current_span();
                    self.advance();
                    let index = self.parse_expr()?;
                    self.consume(Token::RBracket, "Expected ']'")?;
                    let span = start.merge(self.previous_span());
                    expr = Expr::Index {
                        base: Box::new(expr),
                        index: Box::new(index),
                        span,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        match self.current_token().clone() {
            Token::Int(i) => {
                self.advance();
                Ok(Expr::Literal(Literal::Int(i)))
            }
            Token::Float(f) => {
                self.advance();
                Ok(Expr::Literal(Literal::Float(f)))
            }
            Token::String(s) => {
                self.advance();
                Ok(Expr::Literal(Literal::String(s)))
            }
            Token::True => {
                self.advance();
                Ok(Expr::Literal(Literal::Bool(true)))
            }
            Token::False => {
                self.advance();
                Ok(Expr::Literal(Literal::Bool(false)))
            }
            Token::LBracket => {
                self.advance();
                let mut elems = Vec::new();
                if !matches!(self.current_token(), Token::RBracket) {
                    loop {
                        elems.push(self.parse_expr()?);
                        if !matches!(self.current_token(), Token::Comma) {
                            break;
                        }
                        self.advance();
                        if matches!(self.current_token(), Token::RBracket) {
                            break;
                        }
                    }
                }
                self.consume(Token::RBracket, "Expected ']'")?;
                Ok(Expr::List(elems))
            }
            Token::If => {
                let (cond, then_block, else_block) = self.parse_if_parts()?;
                Ok(Expr::If {
                    cond: Box::new(cond),
                    then_block,
                    else_block,
                })
            }
            Token::Match => self.parse_match_expr(),
            Token::Or => {
                let start_span = self.current_span();
                self.advance();
                let body = self.parse_expr()?;
                let span = start_span.merge(self.previous_span());
                Ok(Expr::Closure {
                    params: Vec::new(),
                    body: Box::new(body),
                    span,
                })
            }
            Token::Pipe => {
                let start_span = self.current_span();
                self.advance();
                let mut params = Vec::new();
                if !matches!(self.current_token(), Token::Pipe) {
                    loop {
                        params.push(self.consume_ident("Expected closure parameter name")?);
                        if !matches!(self.current_token(), Token::Comma) {
                            break;
                        }
                        self.advance();
                    }
                }
                self.consume(Token::Pipe, "Expected '|' after closure parameters")?;
                let body = self.parse_expr()?;
                let span = start_span.merge(self.previous_span());
                Ok(Expr::Closure {
                    params,
                    body: Box::new(body),
                    span,
                })
            }
            Token::Ident(name) => {
                let start_span = self.current_span();
                let ident = Ident::new(name.clone());
                self.advance();

                if matches!(self.current_token(), Token::ColonColon) {
                    let mut path = vec![ident];
                    while matches!(self.current_token(), Token::ColonColon) {
                        self.advance();
                        path.push(self.consume_ident("Expected identifier after '::'")?);
                    }
                    if matches!(self.current_token(), Token::LParen) {
                        self.advance();
                        let args = self.parse_call_args()?;
                        self.consume(Token::RParen, "Expected ')'")?;
                        return Ok(Expr::PathCall(path, args));
                    }
                    return Ok(Expr::Path(path));
                }

                if matches!(self.current_token(), Token::LBrace)
                    && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && self.looks_like_struct_init()
                {
                    self.advance(); // consume '{'
                    let mut fields = Vec::new();
                    while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
                        let f_name = self.consume_ident("Expected field name")?;
                        self.consume(Token::Colon, "Expected ':'")?;
                        let f_val = self.parse_expr()?;
                        fields.push((f_name, f_val));
                        if matches!(self.current_token(), Token::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.consume(Token::RBrace, "Expected '}'")?;
                    let span = start_span.merge(self.previous_span());
                    return Ok(Expr::StructInit {
                        name: ident,
                        fields,
                        span,
                    });
                }

                if matches!(self.current_token(), Token::LParen) {
                    self.advance(); // consume '('
                    let saved_pos = self.pos;
                    if let Ok(index) = self.parse_temporal_index() {
                        if matches!(self.current_token(), Token::RParen) {
                            self.advance();
                            let span = start_span.merge(self.previous_span());
                            return Ok(Expr::TemporalAccess(TemporalAccess {
                                base: ident,
                                index,
                                span,
                            }));
                        }
                    }
                    self.pos = saved_pos;
                    let args = self.parse_call_args()?;
                    self.consume(Token::RParen, "Expected ')'")?;
                    Ok(Expr::Call(ident, args))
                } else {
                    Ok(Expr::Ident(ident))
                }
            }
            Token::LParen => {
                self.advance();
                if matches!(self.current_token(), Token::RParen) {
                    self.advance();
                    return Ok(Expr::Tuple(Vec::new()));
                }
                let first = self.parse_expr()?;
                if matches!(self.current_token(), Token::Comma) {
                    let mut elems = vec![first];
                    while matches!(self.current_token(), Token::Comma) {
                        self.advance();
                        if matches!(self.current_token(), Token::RParen) {
                            break;
                        }
                        elems.push(self.parse_expr()?);
                    }
                    self.consume(Token::RParen, "Expected ')'")?;
                    Ok(Expr::Tuple(elems))
                } else {
                    self.consume(Token::RParen, "Expected ')'")?;
                    Ok(Expr::Paren(Box::new(first)))
                }
            }
            Token::Forall | Token::Exists => self.parse_quantified(),
            _ => Err(self.error(format!(
                "Unexpected token in expression: {}",
                self.current_token()
            ))),
        }
    }

    fn looks_like_struct_init(&self) -> bool {
        let next1 = self.tokens.get(self.pos + 1).map(|(t, _)| t);
        let next2 = self.tokens.get(self.pos + 2).map(|(t, _)| t);
        matches!(next1, Some(Token::RBrace))
            || (matches!(next1, Some(Token::Ident(_))) && matches!(next2, Some(Token::Colon)))
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, Diagnostic> {
        let mut args = Vec::new();
        if !matches!(self.current_token(), Token::RParen) {
            loop {
                args.push(self.parse_expr()?);
                if !matches!(self.current_token(), Token::Comma) {
                    break;
                }
                self.advance();
                if matches!(self.current_token(), Token::RParen) {
                    break;
                }
            }
        }
        Ok(args)
    }

    fn parse_match_expr(&mut self) -> Result<Expr, Diagnostic> {
        let start_span = self.current_span();
        self.consume(Token::Match, "Expected 'match'")?;
        let scrutinee = self.parse_expr()?;
        self.consume(Token::LBrace, "Expected '{'")?;
        let mut arms = Vec::new();
        while !matches!(self.current_token(), Token::RBrace) && !self.is_at_end() {
            let arm_start = self.current_span();
            let pattern = self.parse_pattern()?;
            self.consume(Token::FatArrow, "Expected '=>'")?;
            let body = if matches!(self.current_token(), Token::LBrace) {
                self.advance(); // consume '{'
                let then_block = self.parse_block()?;
                self.consume(Token::RBrace, "Expected '}'")?;
                Expr::If {
                    cond: Box::new(Expr::Literal(Literal::Bool(true))),
                    then_block,
                    else_block: None,
                }
            } else {
                self.parse_expr()?
            };
            if matches!(self.current_token(), Token::Comma) {
                self.advance();
            }
            arms.push(MatchArm {
                pattern,
                body,
                span: arm_start.merge(self.previous_span()),
            });
        }
        self.consume(Token::RBrace, "Expected '}'")?;
        let span = start_span.merge(self.previous_span());
        Ok(Expr::Match {
            scrutinee: Box::new(scrutinee),
            arms,
            span,
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        match self.current_token().clone() {
            Token::Int(i) => {
                self.advance();
                Ok(Pattern::Literal(Literal::Int(i)))
            }
            Token::Float(f) => {
                self.advance();
                Ok(Pattern::Literal(Literal::Float(f)))
            }
            Token::String(s) => {
                self.advance();
                Ok(Pattern::Literal(Literal::String(s)))
            }
            Token::True => {
                self.advance();
                Ok(Pattern::Literal(Literal::Bool(true)))
            }
            Token::False => {
                self.advance();
                Ok(Pattern::Literal(Literal::Bool(false)))
            }
            Token::LParen => {
                self.advance();
                let mut pats = Vec::new();
                if !matches!(self.current_token(), Token::RParen) {
                    loop {
                        pats.push(self.parse_pattern()?);
                        if !matches!(self.current_token(), Token::Comma) {
                            break;
                        }
                        self.advance();
                    }
                }
                self.consume(Token::RParen, "Expected ')'")?;
                Ok(Pattern::Tuple(pats))
            }
            Token::Ident(name) => {
                self.advance();
                if name == "_" {
                    return Ok(Pattern::Wildcard);
                }
                let mut path = vec![Ident::new(name)];
                while matches!(self.current_token(), Token::ColonColon) {
                    self.advance();
                    path.push(self.consume_ident("Expected variant name after '::'")?);
                }
                if matches!(self.current_token(), Token::LParen) {
                    self.advance();
                    let mut bindings = Vec::new();
                    if !matches!(self.current_token(), Token::RParen) {
                        loop {
                            bindings.push(self.parse_pattern()?);
                            if !matches!(self.current_token(), Token::Comma) {
                                break;
                            }
                            self.advance();
                        }
                    }
                    self.consume(Token::RParen, "Expected ')'")?;
                    Ok(Pattern::Variant { path, bindings })
                } else if path.len() > 1 {
                    Ok(Pattern::Variant {
                        path,
                        bindings: Vec::new(),
                    })
                } else {
                    Ok(Pattern::Ident(path.into_iter().next().unwrap()))
                }
            }
            _ => Err(self.error(format!("Expected pattern, got {}", self.current_token()))),
        }
    }

    fn parse_temporal_index(&mut self) -> Result<TemporalIndex, Diagnostic> {
        self.parse_temporal_add_sub()
    }

    fn parse_temporal_add_sub(&mut self) -> Result<TemporalIndex, Diagnostic> {
        let mut index = self.parse_temporal_mul_div()?;
        loop {
            let op = match self.current_token() {
                Token::Plus => {
                    self.advance();
                    Some(1)
                }
                Token::Minus => {
                    self.advance();
                    Some(-1)
                }
                _ => None,
            };
            if let Some(sign) = op {
                let rhs = self.parse_temporal_mul_div()?;
                if sign == 1 {
                    index = TemporalIndex::Add(Box::new(index), Box::new(rhs));
                } else {
                    index = TemporalIndex::Sub(Box::new(index), Box::new(rhs));
                }
            } else {
                break;
            }
        }
        Ok(index)
    }

    fn parse_temporal_mul_div(&mut self) -> Result<TemporalIndex, Diagnostic> {
        self.parse_temporal_primary()
    }

    fn parse_temporal_primary(&mut self) -> Result<TemporalIndex, Diagnostic> {
        match self.current_token() {
            Token::Ident(name) => {
                let ident = Ident::new(name.clone());
                self.advance();
                Ok(TemporalIndex::Var(ident))
            }
            Token::Int(i) => {
                let val = *i;
                self.advance();
                Ok(TemporalIndex::Literal(val))
            }
            Token::LParen => {
                self.advance();
                let index = self.parse_temporal_add_sub()?;
                self.consume(Token::RParen, "Expected ')'")?;
                Ok(index)
            }
            _ => Err(self.error(format!(
                "Expected temporal index, got {}",
                self.current_token()
            ))),
        }
    }

    fn parse_quantified(&mut self) -> Result<Expr, Diagnostic> {
        let quantifier = match self.current_token() {
            Token::Forall => {
                self.advance();
                Quantifier::Forall
            }
            Token::Exists => {
                self.advance();
                Quantifier::Exists
            }
            _ => return Err(self.error("Expected 'forall' or 'exists'".to_string())),
        };

        let var = self.consume_ident("Expected variable name")?;
        self.consume(Token::Colon, "Expected ':'")?;
        let body = self.parse_expr()?;
        Ok(Expr::Quantified(quantifier, var, Box::new(body)))
    }

    fn parse_type(&mut self) -> Result<Type, Diagnostic> {
        if matches!(self.current_token(), Token::LParen) {
            self.advance();
            let mut elems = Vec::new();
            if !matches!(self.current_token(), Token::RParen) {
                loop {
                    elems.push(self.parse_type()?);
                    if !matches!(self.current_token(), Token::Comma) {
                        break;
                    }
                    self.advance();
                }
            }
            self.consume(Token::RParen, "Expected ')'")?;
            return Ok(Type::Tuple(elems));
        }

        let token = self.current_token().clone();
        let base = match token {
            Token::IntType => {
                self.advance();
                Type::Int
            }
            Token::FloatType => {
                self.advance();
                Type::Float
            }
            Token::BoolType => {
                self.advance();
                Type::Bool
            }
            Token::StringType => {
                self.advance();
                Type::String
            }
            Token::Ident(name) => {
                let ident = Ident::new(name);
                self.advance();
                if matches!(self.current_token(), Token::Lt) {
                    self.advance();
                    let mut args = Vec::new();
                    if !matches!(self.current_token(), Token::Gt) {
                        loop {
                            args.push(self.parse_type()?);
                            if !matches!(self.current_token(), Token::Comma) {
                                break;
                            }
                            self.advance();
                        }
                    }
                    self.consume(Token::Gt, "Expected '>'")?;
                    Type::Generic(ident, args)
                } else {
                    Type::Custom(ident)
                }
            }
            _ => return Err(self.error(format!("Expected type, got {}", self.current_token()))),
        };

        if matches!(self.current_token(), Token::LParen) {
            self.advance();
            let _temporal_param = self.consume_ident("Expected temporal parameter")?;
            self.consume(Token::RParen, "Expected ')'")?;
            Ok(Type::Temporal(Box::new(base)))
        } else {
            Ok(base)
        }
    }

    // Helper methods
    fn current_token(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .map(|(t, _)| t)
            .unwrap_or(&Token::Eof)
    }

    fn current_span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .map(|(_, s)| *s)
            .unwrap_or_else(|| {
                let end = ByteIndex(self.source.len());
                self.source_file.span(end, end)
            })
    }

    fn previous_span(&self) -> Span {
        if self.pos > 0 {
            self.tokens[self.pos - 1].1
        } else {
            self.current_span()
        }
    }

    fn advance(&mut self) -> &Token {
        if !self.is_at_end() {
            self.pos += 1;
        }
        self.tokens
            .get(self.pos - 1)
            .map(|(t, _)| t)
            .unwrap_or(&Token::Eof)
    }

    fn is_at_end(&self) -> bool {
        matches!(self.current_token(), Token::Eof)
    }

    fn consume(&mut self, expected: Token, msg: &str) -> Result<(), Diagnostic> {
        if std::mem::discriminant(self.current_token()) == std::mem::discriminant(&expected) {
            self.advance();
            Ok(())
        } else {
            Err(self.error(msg.to_string()))
        }
    }

    fn consume_ident(&mut self, msg: &str) -> Result<Ident, Diagnostic> {
        if let Token::Ident(name) = self.current_token().clone() {
            self.advance();
            Ok(Ident::new(name))
        } else {
            Err(self.error(msg.to_string()))
        }
    }

    fn error(&self, msg: String) -> Diagnostic {
        Diagnostic {
            severity: crate::Severity::Error,
            message: msg,
            span: self.current_span(),
            labels: vec![],
            notes: vec![],
        }
    }

    fn synchronize(&mut self) {
        self.advance();
        while !self.is_at_end() {
            if matches!(
                self.tokens.get(self.pos - 1).map(|(t, _)| t),
                Some(Token::Semicolon)
            ) {
                return;
            }
            match self.current_token() {
                Token::DocComment(_)
                | Token::Pub
                | Token::Mod
                | Token::Use
                | Token::State
                | Token::Const
                | Token::Struct
                | Token::Enum
                | Token::Trait
                | Token::Impl
                | Token::Constraint
                | Token::Invariant
                | Token::Branch
                | Token::Fn
                | Token::Test
                | Token::Let => return,
                _ => {
                    self.advance();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{fmt::format_vyl_lossless, parse_file, span::FileId};

    #[test]
    fn test_parse_intrinsic_fn() {
        let src = r#"
@intrinsic("veyl.core.identity")
pub fn id<T>(x: T) : T
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.module.items.len(), 1);
        let formatted = format_vyl_lossless(src).unwrap();
        assert!(formatted.contains("@intrinsic(\"veyl.core.identity\")"));
    }

    #[test]
    fn test_parse_grouped_use_imports() {
        let src = r#"
use std::math::{clamp, Pi as PI, square,}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        match &parsed.module.items[0] {
            crate::ast::Item::Use(u) => {
                assert_eq!(u.path.len(), 2);
                assert_eq!(u.items.len(), 3);
                assert_eq!(u.items[0].0 .0, "clamp");
                assert_eq!(u.items[1].0 .0, "Pi");
                assert_eq!(u.items[1].1.as_ref().unwrap().0, "PI");
                assert_eq!(u.items[2].0 .0, "square");
            }
            other => panic!("Expected Use item, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_no_prelude_directive() {
        let src = "#![no_prelude]\npub fn f(x: Int) : Int { return x }\n";
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert!(parsed.module.no_prelude);
        assert_eq!(parsed.module.items.len(), 1);
    }

    #[test]
    fn test_parse_closure_expr() {
        let src = "fn main() { let f = |x, y| x + y\n let g = || 42 }\n";
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    }

    #[test]
    fn test_parse_trailing_commas() {
        let src = r#"
fn add_two(a: Int, b: Int,) : Int {
  let xs = [1, 2, 3,]
  return a + b + xs[0]
}
fn main() {
  let r = add_two(10, 20,)
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    }

    #[test]
    fn test_parse_function_contracts() {
        let src = r#"
state Balance(t) : Int = 100
fn withdraw(amount: Int) : Int
  requires amount > 0
  ensures result >= 0
  modifies Balance
{
  return 100 - amount
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        match &parsed.module.items[1] {
            crate::ast::Item::Function(f) => {
                assert_eq!(f.contract.requires.len(), 1);
                assert_eq!(f.contract.ensures.len(), 1);
                assert_eq!(f.contract.modifies.len(), 1);
                assert_eq!(f.contract.modifies[0].0, "Balance");
            }
            other => panic!("Expected Function, got {:?}", other),
        }
    }

    #[test]
    fn test_lex_numeric_underscores_and_match_block_arm() {
        let src = r#"
fn compute(x: Int) : Int {
    let big: Int = 1_000_000
    let pi_approx: Float = 3.14_159
    let res = match x {
        1 => {
            let y = big + 1
            y
        },
        _ => 0,
    }
    return res
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.module.items.len(), 1);
    }

    #[test]
    fn test_parse_outer_and_inner_doc_comments() {
        let src = r#"//! Module overview line 1
/*!
 * Module overview block line 2
 */
#![no_prelude]

/**
 * Outer block doc for Balance.
 */
pub state Balance(t) : Int = 100

/// Outer line doc for mod sub.
pub mod sub
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.module.doc.len(), 2);
        assert!(parsed.module.doc[0].contains("Module overview line 1"));
        assert!(parsed.module.doc[1].contains("Module overview block line 2"));
        match &parsed.module.items[0] {
            crate::ast::Item::State(s) => {
                assert!(s.is_pub);
                assert_eq!(s.doc, vec!["Outer block doc for Balance."]);
            }
            other => panic!("Expected State, got {:?}", other),
        }
        match &parsed.module.items[1] {
            crate::ast::Item::Mod(m) => {
                assert!(m.is_pub);
                assert_eq!(m.doc, vec!["Outer line doc for mod sub."]);
            }
            other => panic!("Expected Mod, got {:?}", other),
        }
    }
}
