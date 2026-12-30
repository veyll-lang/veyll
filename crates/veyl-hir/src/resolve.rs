//! Name resolution for Veyll AST to HIR (v0.2).

use crate::{
    BranchKind, HirBinaryOp, HirBlock, HirBranch, HirBranchArm, HirConst, HirConstraint, HirEnum,
    HirExpr, HirField, HirFunction, HirImpl, HirLet, HirLiteral, HirMatchArm, HirModule, HirParam,
    HirPattern, HirState, HirStmt, HirStruct, HirTemporalAccess, HirTemporalIndex, HirTest,
    HirTrait, HirTraitMethod, HirTransition, HirType, HirTypeParam, HirUnaryOp, HirVariant,
    Invertibility, Quantifier,
};
use std::collections::BTreeMap;
use veyl_diag::Diagnostic;
use veyl_syntax::ast::*;
use veyl_syntax::span::{FileId, Span};

/// Resolver for converting AST to HIR with name resolution.
pub struct Resolver {
    file_id: FileId,
    state_names: BTreeMap<String, Span>,
    const_names: BTreeMap<String, Span>,
    struct_names: BTreeMap<String, Span>,
    enum_names: BTreeMap<String, Vec<String>>,
    trait_names: BTreeMap<String, Span>,
    constraint_names: BTreeMap<String, Span>,
    branch_names: BTreeMap<String, Span>,
    function_names: BTreeMap<String, Span>,
    local_vars: BTreeMap<String, Span>,
    temporal_param: Option<String>,
    errors: Vec<Diagnostic>,
}

fn is_builtin_fn(name: &str) -> bool {
    matches!(
        name,
        "sin"
            | "cos"
            | "abs"
            | "sqrt"
            | "len"
            | "push"
            | "map_new"
            | "map_get"
            | "map_set"
            | "min"
            | "max"
    )
}

impl Resolver {
    pub fn new(file_id: FileId) -> Self {
        let mut enum_names = BTreeMap::new();
        enum_names.insert(
            "Option".to_string(),
            vec!["Some".to_string(), "None".to_string()],
        );
        enum_names.insert(
            "Result".to_string(),
            vec!["Ok".to_string(), "Err".to_string()],
        );

        let mut trait_names = BTreeMap::new();
        for builtin_trait in ["Reversible", "Hashable", "Eq", "Ord", "Display"] {
            trait_names.insert(builtin_trait.to_string(), Span::default());
        }

        Self {
            file_id,
            state_names: BTreeMap::new(),
            const_names: BTreeMap::new(),
            struct_names: BTreeMap::new(),
            enum_names,
            trait_names,
            constraint_names: BTreeMap::new(),
            branch_names: BTreeMap::new(),
            function_names: BTreeMap::new(),
            local_vars: BTreeMap::new(),
            temporal_param: None,
            errors: Vec::new(),
        }
    }

    pub fn resolve_module(mut self, ast: Module) -> Result<HirModule, Vec<Diagnostic>> {
        let mut states = Vec::new();
        let mut consts = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut traits = Vec::new();
        let mut impls = Vec::new();
        let mut constraints = Vec::new();
        let mut branches = Vec::new();
        let mut functions = Vec::new();
        let mut tests = Vec::new();

        // First pass: collect all top-level names
        for item in &ast.items {
            match item {
                Item::State(s) => {
                    if self.state_names.contains_key(&s.name.0) {
                        self.error(format!("Duplicate state '{}'", s.name.0), s.span);
                    } else {
                        self.state_names.insert(s.name.0.clone(), s.span);
                    }
                }
                Item::Const(c) => {
                    if self.const_names.contains_key(&c.name.0) {
                        self.error(format!("Duplicate constant '{}'", c.name.0), c.span);
                    } else {
                        self.const_names.insert(c.name.0.clone(), c.span);
                    }
                }
                Item::Struct(st) => {
                    if self.struct_names.contains_key(&st.name.0) {
                        self.error(format!("Duplicate struct '{}'", st.name.0), st.span);
                    } else {
                        self.struct_names.insert(st.name.0.clone(), st.span);
                    }
                }
                Item::Enum(en) => {
                    if self.enum_names.contains_key(&en.name.0) {
                        self.error(format!("Duplicate enum '{}'", en.name.0), en.span);
                    } else {
                        let vars = en.variants.iter().map(|v| v.name.0.clone()).collect();
                        self.enum_names.insert(en.name.0.clone(), vars);
                    }
                }
                Item::Trait(tr) => {
                    self.trait_names.insert(tr.name.0.clone(), tr.span);
                }
                Item::Impl(_) => {}
                Item::Constraint(c) => {
                    if self.constraint_names.contains_key(&c.name.0) {
                        self.error(format!("Duplicate constraint '{}'", c.name.0), c.span);
                    } else {
                        self.constraint_names.insert(c.name.0.clone(), c.span);
                    }
                }
                Item::Branch(b) => {
                    if self.branch_names.contains_key(&b.name.0) {
                        self.error(format!("Duplicate branch '{}'", b.name.0), b.span);
                    } else {
                        self.branch_names.insert(b.name.0.clone(), b.span);
                    }
                }
                Item::Function(f) => {
                    if self.function_names.contains_key(&f.name.0) {
                        self.error(format!("Duplicate function '{}'", f.name.0), f.span);
                    } else {
                        self.function_names.insert(f.name.0.clone(), f.span);
                    }
                }
                Item::Mod(_) | Item::Use(_) | Item::Test(_) | Item::Let(_) => {}
            }
        }

        // Second pass: resolve each item
        for item in ast.items {
            match item {
                Item::Mod(_) | Item::Use(_) => {}
                Item::State(s) => states.push(self.resolve_state(s)?),
                Item::Const(c) => consts.push(self.resolve_const(c)?),
                Item::Struct(st) => structs.push(self.resolve_struct(st)?),
                Item::Enum(en) => enums.push(self.resolve_enum(en)?),
                Item::Trait(tr) => traits.push(self.resolve_trait(tr)?),
                Item::Impl(im) => impls.push(self.resolve_impl(im)?),
                Item::Constraint(c) => constraints.push(self.resolve_constraint(c)?),
                Item::Branch(b) => branches.push(self.resolve_branch(b)?),
                Item::Function(f) => functions.push(self.resolve_function(f)?),
                Item::Test(t) => tests.push(self.resolve_test(t)?),
                Item::Let(l) => {
                    self.error(
                        "Top-level let statements are not supported".to_string(),
                        l.span,
                    );
                }
            }
        }

        if !self.errors.is_empty() {
            return Err(self.errors);
        }

        Ok(HirModule {
            file_id: self.file_id,
            doc: ast.doc,
            states,
            consts,
            structs,
            enums,
            traits,
            impls,
            constraints,
            branches,
            functions,
            tests,
            span: ast.span,
        })
    }

    fn resolve_type_params(&self, tps: Vec<TypeParam>) -> Vec<HirTypeParam> {
        tps.into_iter()
            .map(|tp| HirTypeParam {
                name: tp.name.0,
                bounds: tp.bounds.into_iter().map(|b| b.0).collect(),
            })
            .collect()
    }

    fn resolve_trait(&mut self, ast: TraitDecl) -> Result<HirTrait, Vec<Diagnostic>> {
        let mut methods = Vec::new();
        for m in ast.methods {
            let mut params = Vec::new();
            for p in m.params {
                params.push(HirParam {
                    name: p.name.0,
                    ty: self.resolve_type(p.ty)?,
                    span: p.span,
                });
            }
            let return_type = m.return_type.map(|t| self.resolve_type(t)).transpose()?;
            methods.push(HirTraitMethod {
                name: m.name.0,
                params,
                return_type,
                span: m.span,
            });
        }
        Ok(HirTrait {
            is_pub: ast.is_pub,
            doc: ast.doc,
            name: ast.name.0,
            methods,
            span: ast.span,
        })
    }

    fn resolve_impl(&mut self, ast: ImplDecl) -> Result<HirImpl, Vec<Diagnostic>> {
        let target_type = ast.target_type.0.clone();
        let trait_name = ast.trait_name.map(|t| t.0);
        if let Some(tn) = &trait_name {
            if !self.trait_names.contains_key(tn) {
                self.error(format!("Unknown trait '{}'", tn), ast.span);
            }
        }
        let mut methods = Vec::new();
        for mut m in ast.methods {
            for p in &mut m.params {
                if p.name.0 == "self" {
                    p.ty = Type::Custom(Ident::new(target_type.clone()));
                }
            }
            methods.push(self.resolve_function(m)?);
        }
        Ok(HirImpl {
            trait_name,
            target_type,
            methods,
            span: ast.span,
        })
    }

    fn resolve_struct(&mut self, ast: StructDecl) -> Result<HirStruct, Vec<Diagnostic>> {
        let mut fields = Vec::new();
        for f in ast.fields {
            fields.push(HirField {
                name: f.name.0,
                ty: self.resolve_type(f.ty)?,
                span: f.span,
            });
        }
        Ok(HirStruct {
            is_pub: ast.is_pub,
            doc: ast.doc,
            name: ast.name.0,
            type_params: self.resolve_type_params(ast.type_params),
            fields,
            span: ast.span,
        })
    }

    fn resolve_enum(&mut self, ast: EnumDecl) -> Result<HirEnum, Vec<Diagnostic>> {
        let mut variants = Vec::new();
        for v in ast.variants {
            let mut fields = Vec::new();
            for t in v.fields {
                fields.push(self.resolve_type(t)?);
            }
            variants.push(HirVariant {
                name: v.name.0,
                fields,
                span: v.span,
            });
        }
        Ok(HirEnum {
            is_pub: ast.is_pub,
            doc: ast.doc,
            name: ast.name.0,
            type_params: self.resolve_type_params(ast.type_params),
            variants,
            span: ast.span,
        })
    }

    fn resolve_const(&mut self, ast: ConstDecl) -> Result<HirConst, Vec<Diagnostic>> {
        let ty = self.resolve_type(ast.ty)?;
        let value = self.resolve_expr(ast.value)?;
        Ok(HirConst {
            is_pub: ast.is_pub,
            doc: ast.doc,
            name: ast.name.0,
            ty,
            value,
            span: ast.span,
        })
    }

    fn resolve_state(&mut self, ast: StateDecl) -> Result<HirState, Vec<Diagnostic>> {
        let temporal_param = ast.temporal_param.0.clone();
        self.temporal_param = Some(temporal_param.clone());
        let ty = self.resolve_type(ast.ty)?;
        let initial_value = self.resolve_expr(ast.initial_value)?;
        self.temporal_param = None;

        Ok(HirState {
            is_pub: ast.is_pub,
            doc: ast.doc,
            name: ast.name.0,
            temporal_param,
            ty,
            initial_value,
            span: ast.span,
        })
    }

    fn resolve_constraint(
        &mut self,
        ast: ConstraintDecl,
    ) -> Result<HirConstraint, Vec<Diagnostic>> {
        let temporal_param = ast.temporal_param.0.clone();
        self.temporal_param = Some(temporal_param.clone());

        let quantifier = match ast.quantifier {
            veyl_syntax::ast::Quantifier::Forall => Quantifier::Forall,
            veyl_syntax::ast::Quantifier::Exists => Quantifier::Exists,
        };

        let range = if let Some((s, e)) = ast.range {
            Some((self.resolve_expr(s)?, self.resolve_expr(e)?))
        } else {
            None
        };
        let body = self.resolve_expr(ast.body)?;
        self.temporal_param = None;

        Ok(HirConstraint {
            is_pub: true,
            doc: ast.doc,
            name: ast.name.0,
            is_invariant: ast.is_invariant,
            quantifier,
            temporal_param,
            range,
            body,
            span: ast.span,
        })
    }

    fn resolve_branch(&mut self, ast: BranchDecl) -> Result<HirBranch, Vec<Diagnostic>> {
        let mut params = Vec::new();
        for param in ast.params {
            let ty = self.resolve_type(param.ty)?;
            self.local_vars.insert(param.name.0.clone(), param.span);
            params.push(HirParam {
                name: param.name.0,
                ty,
                span: param.span,
            });
        }

        self.temporal_param = Some("t".to_string());
        let mut arms = Vec::new();
        for arm in ast.arms {
            let mut transitions = Vec::new();
            for trans in arm.transitions {
                let lhs = self.resolve_expr(trans.lhs)?;
                let rhs = self.resolve_expr(trans.rhs)?;
                let invertibility = classify_invertibility(&lhs, &rhs);
                transitions.push(HirTransition {
                    lhs,
                    rhs,
                    invertibility,
                    span: trans.span,
                });
            }
            arms.push(HirBranchArm {
                kind: match arm.kind {
                    veyl_syntax::ast::BranchKind::Commit => BranchKind::Commit,
                    veyl_syntax::ast::BranchKind::Revert => BranchKind::Revert,
                },
                transitions,
                span: arm.span,
            });
        }
        self.temporal_param = None;

        for param in &params {
            self.local_vars.remove(&param.name);
        }

        Ok(HirBranch {
            is_pub: ast.is_pub,
            doc: ast.doc,
            name: ast.name.0,
            params,
            arms,
            span: ast.span,
        })
    }

    fn resolve_function(&mut self, ast: FunctionDecl) -> Result<HirFunction, Vec<Diagnostic>> {
        let mut params = Vec::new();
        for param in &ast.params {
            let ty = self.resolve_type(param.ty.clone())?;
            params.push(HirParam {
                name: param.name.0.clone(),
                ty,
                span: param.span,
            });
            self.local_vars.insert(param.name.0.clone(), param.span);
        }

        let return_type = ast.return_type.map(|t| self.resolve_type(t)).transpose()?;

        let mut requires = Vec::with_capacity(ast.contract.requires.len());
        for req in ast.contract.requires {
            requires.push(self.resolve_expr(req)?);
        }

        let prev_result = self.local_vars.insert("result".to_string(), ast.span);
        let mut ensures = Vec::with_capacity(ast.contract.ensures.len());
        for ens in ast.contract.ensures {
            ensures.push(self.resolve_expr(ens)?);
        }
        match prev_result {
            Some(old_span) => {
                self.local_vars.insert("result".to_string(), old_span);
            }
            None => {
                self.local_vars.remove("result");
            }
        }

        let modifies: Vec<String> = ast.contract.modifies.into_iter().map(|i| i.0).collect();
        let body = self.resolve_block(ast.body)?;

        for param in &ast.params {
            self.local_vars.remove(&param.name.0);
        }

        Ok(HirFunction {
            is_pub: ast.is_pub,
            doc: ast.doc,
            intrinsic: ast.intrinsic,
            name: ast.name.0,
            type_params: self.resolve_type_params(ast.type_params),
            params,
            return_type,
            contract: crate::HirContract {
                requires,
                ensures,
                modifies,
            },
            body,
            span: ast.span,
        })
    }

    fn resolve_test(&mut self, ast: TestDecl) -> Result<HirTest, Vec<Diagnostic>> {
        let body = self.resolve_block(ast.body)?;
        Ok(HirTest {
            name: ast.name.0,
            body,
            span: ast.span,
        })
    }

    fn resolve_block(&mut self, ast: Block) -> Result<HirBlock, Vec<Diagnostic>> {
        let saved_locals = self.local_vars.clone();
        let mut stmts = Vec::new();
        for stmt in ast.stmts {
            stmts.push(self.resolve_stmt(stmt)?);
        }
        self.local_vars = saved_locals;
        Ok(HirBlock {
            stmts,
            span: ast.span,
        })
    }

    fn resolve_stmt(&mut self, ast: Stmt) -> Result<HirStmt, Vec<Diagnostic>> {
        match ast {
            Stmt::Let(l) => Ok(HirStmt::Let(self.resolve_let(l)?)),
            Stmt::Assert(e, span) => Ok(HirStmt::Assert(self.resolve_expr(e)?, span)),
            Stmt::Assume(e, span) => Ok(HirStmt::Assume(self.resolve_expr(e)?, span)),
            Stmt::Return(e, span) => Ok(HirStmt::Return(
                e.map(|e| self.resolve_expr(e)).transpose()?,
                span,
            )),
            Stmt::If {
                cond,
                then_block,
                else_block,
                span,
            } => Ok(HirStmt::If {
                cond: self.resolve_expr(cond)?,
                then_block: self.resolve_block(then_block)?,
                else_block: else_block.map(|b| self.resolve_block(b)).transpose()?,
                span,
            }),
            Stmt::For {
                var,
                start,
                end,
                body,
                span,
            } => {
                let start_e = self.resolve_expr(start)?;
                let end_e = self.resolve_expr(end)?;
                let saved = self.local_vars.clone();
                self.local_vars.insert(var.0.clone(), span);
                let body_b = self.resolve_block(body)?;
                self.local_vars = saved;
                Ok(HirStmt::For {
                    var: var.0,
                    start: start_e,
                    end: end_e,
                    body: body_b,
                    span,
                })
            }
            Stmt::While { cond, body, span } => Ok(HirStmt::While {
                cond: self.resolve_expr(cond)?,
                body: self.resolve_block(body)?,
                span,
            }),
            Stmt::Expr(e) => Ok(HirStmt::Expr(self.resolve_expr(e)?)),
        }
    }

    fn resolve_let(&mut self, ast: LetStmt) -> Result<HirLet, Vec<Diagnostic>> {
        let name = ast.name.0.clone();
        self.local_vars.insert(name.clone(), ast.span);
        let ty = ast.ty.map(|t| self.resolve_type(t)).transpose()?;
        let value = self.resolve_expr(ast.value)?;
        Ok(HirLet {
            name,
            ty,
            value,
            span: ast.span,
        })
    }

    fn resolve_expr(&mut self, ast: Expr) -> Result<HirExpr, Vec<Diagnostic>> {
        match ast {
            Expr::Literal(l) => Ok(HirExpr::Literal(self.resolve_literal(l))),
            Expr::Ident(i) => {
                let name = i.0;
                if self.local_vars.contains_key(&name)
                    || self.const_names.contains_key(&name)
                    || self.state_names.contains_key(&name)
                    || self.function_names.contains_key(&name)
                {
                    Ok(HirExpr::Var(name))
                } else {
                    self.error(format!("Unknown identifier '{}'", name), Span::default());
                    Ok(HirExpr::Var(name))
                }
            }
            Expr::TemporalAccess(ta) => {
                let base_name = ta.base.0.clone();
                if !self.state_names.contains_key(&base_name)
                    && (self.branch_names.contains_key(&base_name)
                        || self.function_names.contains_key(&base_name)
                        || self.local_vars.contains_key(&base_name)
                        || is_builtin_fn(&base_name))
                {
                    let arg_expr = self.temporal_index_to_hir_expr(&ta.index)?;
                    Ok(HirExpr::Call(base_name, vec![arg_expr]))
                } else {
                    Ok(HirExpr::TemporalAccess(HirTemporalAccess {
                        base: base_name,
                        index: self.resolve_temporal_index(ta.index)?,
                        span: ta.span,
                    }))
                }
            }
            Expr::Binary(op, lhs, rhs) => Ok(HirExpr::Binary(
                self.resolve_binary_op(op),
                Box::new(self.resolve_expr(*lhs)?),
                Box::new(self.resolve_expr(*rhs)?),
            )),
            Expr::Unary(op, expr) => Ok(HirExpr::Unary(
                self.resolve_unary_op(op),
                Box::new(self.resolve_expr(*expr)?),
            )),
            Expr::Call(name, args) => {
                let mut hir_args = Vec::new();
                for arg in args {
                    hir_args.push(self.resolve_expr(arg)?);
                }
                Ok(HirExpr::Call(name.0, hir_args))
            }
            Expr::Path(path) => {
                if path.len() == 2 && self.enum_names.contains_key(&path[0].0) {
                    Ok(HirExpr::VariantConstruct {
                        enum_name: path[0].0.clone(),
                        variant: path[1].0.clone(),
                        args: Vec::new(),
                        span: Span::default(),
                    })
                } else {
                    let name = path.last().map(|i| i.0.clone()).unwrap_or_default();
                    Ok(HirExpr::Var(name))
                }
            }
            Expr::PathCall(path, args) => {
                let mut hir_args = Vec::new();
                for a in args {
                    hir_args.push(self.resolve_expr(a)?);
                }
                if path.len() == 2 && self.enum_names.contains_key(&path[0].0) {
                    Ok(HirExpr::VariantConstruct {
                        enum_name: path[0].0.clone(),
                        variant: path[1].0.clone(),
                        args: hir_args,
                        span: Span::default(),
                    })
                } else if path.len() == 2
                    && path[0]
                        .0
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_uppercase())
                {
                    let fn_name = format!("{}::{}", path[0].0, path[1].0);
                    Ok(HirExpr::Call(fn_name, hir_args))
                } else {
                    let fn_name = path.last().map(|i| i.0.clone()).unwrap_or_default();
                    Ok(HirExpr::Call(fn_name, hir_args))
                }
            }
            Expr::Quantified(q, var, body) => {
                let saved = self.local_vars.clone();
                self.local_vars.insert(var.0.clone(), Span::default());
                let resolved_body = self.resolve_expr(*body)?;
                self.local_vars = saved;
                Ok(HirExpr::Quantified(
                    match q {
                        veyl_syntax::ast::Quantifier::Forall => Quantifier::Forall,
                        veyl_syntax::ast::Quantifier::Exists => Quantifier::Exists,
                    },
                    var.0,
                    Box::new(resolved_body),
                ))
            }
            Expr::Closure { params, body, span } => {
                let saved = self.local_vars.clone();
                let mut param_names = Vec::with_capacity(params.len());
                for p in params {
                    self.local_vars.insert(p.0.clone(), span);
                    param_names.push(p.0);
                }
                let resolved_body = self.resolve_expr(*body)?;
                self.local_vars = saved;
                Ok(HirExpr::Closure {
                    params: param_names,
                    body: Box::new(resolved_body),
                    span,
                })
            }
            Expr::Paren(e) => self.resolve_expr(*e),
            Expr::List(elems) => {
                let mut hir_elems = Vec::new();
                for e in elems {
                    hir_elems.push(self.resolve_expr(e)?);
                }
                Ok(HirExpr::List(hir_elems))
            }
            Expr::Tuple(elems) => {
                let mut hir_elems = Vec::new();
                for e in elems {
                    hir_elems.push(self.resolve_expr(e)?);
                }
                Ok(HirExpr::Tuple(hir_elems))
            }
            Expr::StructInit { name, fields, span } => {
                if !self.struct_names.contains_key(&name.0) {
                    self.error(format!("Unknown struct '{}'", name.0), span);
                }
                let mut hir_fields = Vec::new();
                for (fname, fval) in fields {
                    hir_fields.push((fname.0, self.resolve_expr(fval)?));
                }
                Ok(HirExpr::StructInit {
                    name: name.0,
                    fields: hir_fields,
                    span,
                })
            }
            Expr::FieldAccess { base, field, span } => Ok(HirExpr::FieldAccess {
                base: Box::new(self.resolve_expr(*base)?),
                field: field.0,
                span,
            }),
            Expr::MethodCall {
                receiver,
                method,
                args,
                span,
            } => {
                let rec = self.resolve_expr(*receiver)?;
                let mut hir_args = Vec::with_capacity(args.len());
                for a in args {
                    hir_args.push(self.resolve_expr(a)?);
                }
                Ok(HirExpr::MethodCall {
                    receiver: Box::new(rec),
                    method: method.0,
                    args: hir_args,
                    span,
                })
            }
            Expr::Index { base, index, span } => Ok(HirExpr::Index {
                base: Box::new(self.resolve_expr(*base)?),
                index: Box::new(self.resolve_expr(*index)?),
                span,
            }),
            Expr::If {
                cond,
                then_block,
                else_block,
            } => Ok(HirExpr::If {
                cond: Box::new(self.resolve_expr(*cond)?),
                then_block: self.resolve_block(then_block)?,
                else_block: else_block.map(|b| self.resolve_block(b)).transpose()?,
            }),
            Expr::Match {
                scrutinee,
                arms,
                span,
            } => {
                let scrut = self.resolve_expr(*scrutinee)?;
                let mut hir_arms = Vec::new();
                for arm in arms {
                    let saved = self.local_vars.clone();
                    let pat = self.resolve_pattern(arm.pattern)?;
                    let body = self.resolve_expr(arm.body)?;
                    self.local_vars = saved;
                    hir_arms.push(HirMatchArm {
                        pattern: pat,
                        body,
                        span: arm.span,
                    });
                }
                Ok(HirExpr::Match {
                    scrutinee: Box::new(scrut),
                    arms: hir_arms,
                    span,
                })
            }
        }
    }

    fn resolve_pattern(&mut self, pat: Pattern) -> Result<HirPattern, Vec<Diagnostic>> {
        match pat {
            Pattern::Wildcard => Ok(HirPattern::Wildcard),
            Pattern::Literal(l) => Ok(HirPattern::Literal(self.resolve_literal(l))),
            Pattern::Ident(i) => {
                self.local_vars.insert(i.0.clone(), Span::default());
                Ok(HirPattern::Var(i.0))
            }
            Pattern::Variant { path, bindings } => {
                let enum_name = if path.len() >= 2 {
                    path[0].0.clone()
                } else {
                    String::new()
                };
                let variant = path.last().map(|i| i.0.clone()).unwrap_or_default();
                let mut hir_bindings = Vec::new();
                for b in bindings {
                    hir_bindings.push(self.resolve_pattern(b)?);
                }
                Ok(HirPattern::Variant {
                    enum_name,
                    variant,
                    bindings: hir_bindings,
                })
            }
            Pattern::Tuple(pats) => {
                let mut hir_pats = Vec::new();
                for p in pats {
                    hir_pats.push(self.resolve_pattern(p)?);
                }
                Ok(HirPattern::Tuple(hir_pats))
            }
        }
    }

    fn temporal_index_to_hir_expr(
        &mut self,
        index: &TemporalIndex,
    ) -> Result<HirExpr, Vec<Diagnostic>> {
        match index {
            TemporalIndex::Var(v) => {
                let name = v.0.clone();
                if !self.local_vars.contains_key(&name)
                    && !self.const_names.contains_key(&name)
                    && self.temporal_param.as_deref() != Some(&name)
                {
                    self.error(format!("Unknown identifier '{}'", name), Span::default());
                }
                Ok(HirExpr::Var(name))
            }
            TemporalIndex::Literal(i) => Ok(HirExpr::Literal(HirLiteral::Int(*i))),
            TemporalIndex::Add(l, r) => Ok(HirExpr::Binary(
                HirBinaryOp::Add,
                Box::new(self.temporal_index_to_hir_expr(l)?),
                Box::new(self.temporal_index_to_hir_expr(r)?),
            )),
            TemporalIndex::Sub(l, r) => Ok(HirExpr::Binary(
                HirBinaryOp::Sub,
                Box::new(self.temporal_index_to_hir_expr(l)?),
                Box::new(self.temporal_index_to_hir_expr(r)?),
            )),
        }
    }

    fn resolve_temporal_index(
        &mut self,
        ast: TemporalIndex,
    ) -> Result<HirTemporalIndex, Vec<Diagnostic>> {
        match ast {
            TemporalIndex::Var(v) => Ok(HirTemporalIndex::Var(v.0)),
            TemporalIndex::Add(l, r) => Ok(HirTemporalIndex::Add(
                Box::new(self.resolve_temporal_index(*l)?),
                Box::new(self.resolve_temporal_index(*r)?),
            )),
            TemporalIndex::Sub(l, r) => Ok(HirTemporalIndex::Sub(
                Box::new(self.resolve_temporal_index(*l)?),
                Box::new(self.resolve_temporal_index(*r)?),
            )),
            TemporalIndex::Literal(i) => Ok(HirTemporalIndex::Literal(i)),
        }
    }

    fn resolve_type(&mut self, ast: Type) -> Result<HirType, Vec<Diagnostic>> {
        match ast {
            Type::Int => Ok(HirType::Int),
            Type::Float => Ok(HirType::Float),
            Type::Bool => Ok(HirType::Bool),
            Type::String => Ok(HirType::String),
            Type::Temporal(inner) => Ok(HirType::Temporal(Box::new(self.resolve_type(*inner)?))),
            Type::Generic(name, args) => {
                let mut hir_args = Vec::new();
                for a in args {
                    hir_args.push(self.resolve_type(a)?);
                }
                Ok(HirType::Generic(name.0, hir_args))
            }
            Type::Tuple(elems) => {
                let mut hir_elems = Vec::new();
                for e in elems {
                    hir_elems.push(self.resolve_type(e)?);
                }
                Ok(HirType::Tuple(hir_elems))
            }
            Type::Custom(name) => {
                if name.0 == "Fn" || name.0 == "Any" {
                    Ok(HirType::Any)
                } else {
                    Ok(HirType::Custom(name.0))
                }
            }
        }
    }

    fn resolve_literal(&mut self, ast: Literal) -> HirLiteral {
        match ast {
            Literal::Int(i) => HirLiteral::Int(i),
            Literal::Float(f) => HirLiteral::Float(f),
            Literal::Bool(b) => HirLiteral::Bool(b),
            Literal::String(s) => HirLiteral::String(s),
        }
    }

    fn resolve_binary_op(&self, op: BinaryOp) -> HirBinaryOp {
        match op {
            BinaryOp::Add => HirBinaryOp::Add,
            BinaryOp::Sub => HirBinaryOp::Sub,
            BinaryOp::Mul => HirBinaryOp::Mul,
            BinaryOp::Div => HirBinaryOp::Div,
            BinaryOp::Mod => HirBinaryOp::Mod,
            BinaryOp::Eq => HirBinaryOp::Eq,
            BinaryOp::Ne => HirBinaryOp::Ne,
            BinaryOp::Lt => HirBinaryOp::Lt,
            BinaryOp::Le => HirBinaryOp::Le,
            BinaryOp::Gt => HirBinaryOp::Gt,
            BinaryOp::Ge => HirBinaryOp::Ge,
            BinaryOp::And => HirBinaryOp::And,
            BinaryOp::Or => HirBinaryOp::Or,
        }
    }

    fn resolve_unary_op(&self, op: UnaryOp) -> HirUnaryOp {
        match op {
            UnaryOp::Neg => HirUnaryOp::Neg,
            UnaryOp::Not => HirUnaryOp::Not,
        }
    }

    fn error(&mut self, message: String, span: Span) {
        self.errors
            .push(Diagnostic::error(message, span).with_file(self.file_id));
    }
}

fn classify_invertibility(lhs: &HirExpr, rhs: &HirExpr) -> Invertibility {
    let state_name = match lhs {
        HirExpr::TemporalAccess(ta) => &ta.base,
        _ => return Invertibility::DeltaLogged,
    };

    match rhs {
        HirExpr::Binary(HirBinaryOp::Add | HirBinaryOp::Sub, l, r) => {
            if (is_state_at_t(l, state_name) && !mentions_state(r, state_name))
                || (is_state_at_t(r, state_name)
                    && !mentions_state(l, state_name)
                    && matches!(rhs, HirExpr::Binary(HirBinaryOp::Add, _, _)))
            {
                Invertibility::Exact
            } else {
                Invertibility::DeltaLogged
            }
        }
        HirExpr::Unary(HirUnaryOp::Neg, inner) if is_state_at_t(inner, state_name) => {
            Invertibility::Exact
        }
        _ => Invertibility::DeltaLogged,
    }
}

fn is_state_at_t(expr: &HirExpr, state_name: &str) -> bool {
    matches!(
        expr,
        HirExpr::TemporalAccess(ta)
            if ta.base == state_name && matches!(ta.index, HirTemporalIndex::Var(_))
    )
}

fn mentions_state(expr: &HirExpr, state_name: &str) -> bool {
    match expr {
        HirExpr::TemporalAccess(ta) => ta.base == state_name,
        HirExpr::Binary(_, l, r) => mentions_state(l, state_name) || mentions_state(r, state_name),
        HirExpr::Unary(_, e) => mentions_state(e, state_name),
        HirExpr::Call(_, args) => args.iter().any(|a| mentions_state(a, state_name)),
        _ => false,
    }
}
