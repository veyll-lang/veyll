//! Type checking for Veyll HIR (v0.2).

use crate::{
    HirBinaryOp, HirBlock, HirBranch, HirConst, HirConstraint, HirExpr, HirFunction, HirImpl,
    HirLiteral, HirModule, HirPattern, HirState, HirStmt, HirTemporalIndex, HirTest, HirType,
    HirTypeParam, HirUnaryOp,
};
use std::collections::{BTreeMap, BTreeSet};
use veyl_diag::Diagnostic;
use veyl_syntax::span::{ByteIndex, Location, Span};

type FnSig = (Vec<HirTypeParam>, Vec<HirType>, Option<HirType>);

/// Type checker for Veyll HIR.
pub struct TypeChecker {
    state_types: BTreeMap<String, HirType>,
    const_types: BTreeMap<String, HirType>,
    struct_fields: BTreeMap<String, BTreeMap<String, HirType>>,
    enum_variants: BTreeMap<String, BTreeMap<String, Vec<HirType>>>,
    trait_impls: BTreeMap<String, BTreeSet<String>>,
    impl_methods: BTreeMap<(String, String), (Vec<HirType>, Option<HirType>)>,
    constraint_names: BTreeMap<String, ()>,
    branch_signatures: BTreeMap<String, Vec<HirType>>,
    function_signatures: BTreeMap<String, FnSig>,
    active_type_params: BTreeSet<String>,
    local_vars: BTreeMap<String, HirType>,
    temporal_param: Option<String>,
    errors: Vec<Diagnostic>,
}

impl Default for TypeChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeChecker {
    pub fn new() -> Self {
        let mut enum_variants = BTreeMap::new();
        let mut opt_map = BTreeMap::new();
        opt_map.insert("Some".to_string(), vec![HirType::Any]);
        opt_map.insert("None".to_string(), vec![]);
        enum_variants.insert("Option".to_string(), opt_map);

        let mut res_map = BTreeMap::new();
        res_map.insert("Ok".to_string(), vec![HirType::Any]);
        res_map.insert("Err".to_string(), vec![HirType::Any]);
        enum_variants.insert("Result".to_string(), res_map);

        let mut trait_impls = BTreeMap::new();
        for prim in ["Int", "Float", "Bool", "String"] {
            let mut set = BTreeSet::new();
            for tr in ["Reversible", "Hashable", "Eq", "Ord", "Display"] {
                set.insert(tr.to_string());
            }
            trait_impls.insert(prim.to_string(), set);
        }

        Self {
            state_types: BTreeMap::new(),
            const_types: BTreeMap::new(),
            struct_fields: BTreeMap::new(),
            enum_variants,
            trait_impls,
            impl_methods: BTreeMap::new(),
            constraint_names: BTreeMap::new(),
            branch_signatures: BTreeMap::new(),
            function_signatures: BTreeMap::new(),
            active_type_params: BTreeSet::new(),
            local_vars: BTreeMap::new(),
            temporal_param: None,
            errors: Vec::new(),
        }
    }

    pub fn check_module(&mut self, hir: &HirModule) -> Result<(), Vec<Diagnostic>> {
        for s in &hir.structs {
            let mut fields = BTreeMap::new();
            for f in &s.fields {
                fields.insert(f.name.clone(), f.ty.clone());
            }
            self.struct_fields.insert(s.name.clone(), fields);
        }
        for e in &hir.enums {
            let mut variants = BTreeMap::new();
            for v in &e.variants {
                variants.insert(v.name.clone(), v.fields.clone());
            }
            self.enum_variants.insert(e.name.clone(), variants);
        }
        for state in &hir.states {
            self.state_types
                .insert(state.name.clone(), state.ty.clone());
        }
        for c in &hir.consts {
            self.const_types.insert(c.name.clone(), c.ty.clone());
        }
        for constraint in &hir.constraints {
            self.constraint_names.insert(constraint.name.clone(), ());
        }
        for branch in &hir.branches {
            let param_types = branch.params.iter().map(|p| p.ty.clone()).collect();
            self.branch_signatures
                .insert(branch.name.clone(), param_types);
        }
        for func in &hir.functions {
            let param_types = func.params.iter().map(|p| p.ty.clone()).collect();
            self.function_signatures.insert(
                func.name.clone(),
                (
                    func.type_params.clone(),
                    param_types,
                    func.return_type.clone(),
                ),
            );
        }
        for im in &hir.impls {
            if let Some(tn) = &im.trait_name {
                self.trait_impls
                    .entry(im.target_type.clone())
                    .or_default()
                    .insert(tn.clone());
            }
            for m in &im.methods {
                let param_types: Vec<HirType> = m.params.iter().map(|p| p.ty.clone()).collect();
                self.function_signatures.insert(
                    format!("{}::{}", im.target_type, m.name),
                    (
                        m.type_params.clone(),
                        param_types.clone(),
                        m.return_type.clone(),
                    ),
                );
                self.impl_methods.insert(
                    (im.target_type.clone(), m.name.clone()),
                    (param_types, m.return_type.clone()),
                );
            }
        }

        for state in &hir.states {
            self.check_state(state)?;
        }
        for c in &hir.consts {
            self.check_const(c)?;
        }
        for constraint in &hir.constraints {
            self.check_constraint(constraint)?;
        }
        for branch in &hir.branches {
            self.check_branch(branch)?;
        }
        for func in &hir.functions {
            self.check_function(func)?;
        }
        for im in &hir.impls {
            self.check_impl(im)?;
        }
        for test in &hir.tests {
            self.check_test(test)?;
        }

        if !self.errors.is_empty() {
            return Err(self.errors.clone());
        }
        Ok(())
    }

    fn add_error(&mut self, message: String, span: Span) {
        self.errors.push(Diagnostic::error(message, span));
    }

    fn check_const(&mut self, c: &HirConst) -> Result<(), Vec<Diagnostic>> {
        let actual_ty = self.infer_expr(&c.value)?;
        self.unify(&c.ty, &actual_ty, c.span, "constant initializer")?;
        Ok(())
    }

    fn check_state(&mut self, state: &HirState) -> Result<(), Vec<Diagnostic>> {
        self.temporal_param = Some(state.temporal_param.clone());
        let expected_ty = &state.ty;
        let actual_ty = self.infer_expr(&state.initial_value)?;
        self.unify(expected_ty, &actual_ty, state.span, "state initial value")?;
        self.temporal_param = None;
        Ok(())
    }

    fn check_constraint(&mut self, constraint: &HirConstraint) -> Result<(), Vec<Diagnostic>> {
        self.temporal_param = Some(constraint.temporal_param.clone());
        if let Some((start, end)) = &constraint.range {
            let s_ty = self.infer_expr(start)?;
            let e_ty = self.infer_expr(end)?;
            self.unify(
                &HirType::Int,
                &s_ty,
                constraint.span,
                "temporal range start",
            )?;
            self.unify(&HirType::Int, &e_ty, constraint.span, "temporal range end")?;
        }
        let body_ty = self.infer_expr(&constraint.body)?;
        self.unify(&HirType::Bool, &body_ty, constraint.span, "constraint body")?;
        self.temporal_param = None;
        Ok(())
    }

    fn check_branch(&mut self, branch: &HirBranch) -> Result<(), Vec<Diagnostic>> {
        for param in &branch.params {
            self.local_vars.insert(param.name.clone(), param.ty.clone());
        }
        self.temporal_param = Some("t".to_string());

        for arm in &branch.arms {
            for trans in &arm.transitions {
                self.check_transition(trans)?;
            }
        }

        self.temporal_param = None;
        for param in &branch.params {
            self.local_vars.remove(&param.name);
        }
        Ok(())
    }

    fn check_transition(&mut self, trans: &crate::HirTransition) -> Result<(), Vec<Diagnostic>> {
        if !matches!(trans.lhs, HirExpr::TemporalAccess(_)) {
            self.add_error(
                "Transition LHS must be a temporal state access (e.g., State(t + 1))".to_string(),
                trans.span,
            );
        }
        let lhs_ty = self.infer_expr(&trans.lhs)?;
        let rhs_ty = self.infer_expr(&trans.rhs)?;
        self.unify(&lhs_ty, &rhs_ty, trans.span, "transition")?;
        Ok(())
    }

    fn check_function(&mut self, func: &HirFunction) -> Result<(), Vec<Diagnostic>> {
        let saved_tp = self.active_type_params.clone();
        for tp in &func.type_params {
            self.active_type_params.insert(tp.name.clone());
        }
        for param in &func.params {
            self.local_vars.insert(param.name.clone(), param.ty.clone());
        }
        for req in &func.contract.requires {
            let req_ty = self.infer_expr(req)?;
            self.unify(&HirType::Bool, &req_ty, req.span(), "requires contract")?;
        }
        let result_ty = func.return_type.clone().unwrap_or(HirType::Any);
        let prev_result = self.local_vars.insert("result".to_string(), result_ty);
        for ens in &func.contract.ensures {
            let ens_ty = self.infer_expr(ens)?;
            self.unify(&HirType::Bool, &ens_ty, ens.span(), "ensures contract")?;
        }
        match prev_result {
            Some(old) => {
                self.local_vars.insert("result".to_string(), old);
            }
            None => {
                self.local_vars.remove("result");
            }
        }
        for st_name in &func.contract.modifies {
            if !self.state_types.contains_key(st_name) {
                self.add_error(
                    format!("Unknown state '{}' in modifies contract", st_name),
                    func.span,
                );
            }
        }
        if !(func.intrinsic.is_some() && func.body.stmts.is_empty()) {
            let body_ty = self.infer_block(&func.body)?;
            if let Some(expected) = &func.return_type {
                self.unify(expected, &body_ty, func.span, "function return")?;
            }
        }
        for param in &func.params {
            self.local_vars.remove(&param.name);
        }
        self.active_type_params = saved_tp;
        Ok(())
    }

    fn check_impl(&mut self, im: &HirImpl) -> Result<(), Vec<Diagnostic>> {
        for m in &im.methods {
            self.check_function(m)?;
        }
        Ok(())
    }

    fn check_test(&mut self, test: &HirTest) -> Result<(), Vec<Diagnostic>> {
        let _ = self.infer_block(&test.body)?;
        Ok(())
    }

    fn infer_block(&mut self, block: &HirBlock) -> Result<HirType, Vec<Diagnostic>> {
        let saved = self.local_vars.clone();
        let mut last_ty = HirType::Int;
        for stmt in &block.stmts {
            match stmt {
                HirStmt::Let(l) => {
                    let value_ty = self.infer_expr(&l.value)?;
                    if let Some(ann_ty) = &l.ty {
                        self.unify(ann_ty, &value_ty, l.span, "let binding")?;
                    }
                    self.local_vars.insert(l.name.clone(), value_ty);
                }
                HirStmt::Assert(e, span) => {
                    let ty = self.infer_expr(e)?;
                    self.unify(&HirType::Bool, &ty, *span, "assert")?;
                }
                HirStmt::Assume(e, span) => {
                    let ty = self.infer_expr(e)?;
                    self.unify(&HirType::Bool, &ty, *span, "assume")?;
                }
                HirStmt::Return(e, _) => {
                    let ty = if let Some(expr) = e {
                        self.infer_expr(expr)?
                    } else {
                        HirType::Any
                    };
                    self.local_vars = saved;
                    return Ok(ty);
                }
                HirStmt::If {
                    cond,
                    then_block,
                    else_block,
                    span,
                } => {
                    let c_ty = self.infer_expr(cond)?;
                    self.unify(&HirType::Bool, &c_ty, *span, "if condition")?;
                    last_ty = self.infer_block(then_block)?;
                    if let Some(eb) = else_block {
                        let _ = self.infer_block(eb)?;
                    }
                }
                HirStmt::For {
                    var,
                    start,
                    end,
                    body,
                    span,
                } => {
                    let s_ty = self.infer_expr(start)?;
                    let e_ty = self.infer_expr(end)?;
                    self.unify(&HirType::Int, &s_ty, *span, "for start")?;
                    self.unify(&HirType::Int, &e_ty, *span, "for end")?;
                    let inner_saved = self.local_vars.clone();
                    self.local_vars.insert(var.clone(), HirType::Int);
                    last_ty = self.infer_block(body)?;
                    self.local_vars = inner_saved;
                }
                HirStmt::While { cond, body, span } => {
                    let c_ty = self.infer_expr(cond)?;
                    self.unify(&HirType::Bool, &c_ty, *span, "while condition")?;
                    last_ty = self.infer_block(body)?;
                }
                HirStmt::Expr(e) => {
                    last_ty = self.infer_expr(e)?;
                }
            }
        }
        self.local_vars = saved;
        Ok(last_ty)
    }

    fn infer_expr(&mut self, expr: &HirExpr) -> Result<HirType, Vec<Diagnostic>> {
        match expr {
            HirExpr::Literal(lit) => Ok(self.literal_type(lit)),
            HirExpr::Var(name) => {
                if let Some(ty) = self.local_vars.get(name).cloned() {
                    Ok(ty)
                } else if let Some(ty) = self.const_types.get(name).cloned() {
                    Ok(ty)
                } else if let Some(ty) = self.state_types.get(name).cloned() {
                    self.add_error(
                        format!(
                            "State '{}' must be accessed with temporal index (e.g., {}(t))",
                            name, name
                        ),
                        Span::default(),
                    );
                    Ok(ty)
                } else if self.function_signatures.contains_key(name) {
                    self.add_error(
                        format!("Function '{}' used as value", name),
                        Span::default(),
                    );
                    Ok(HirType::Int)
                } else {
                    self.add_error(format!("Unknown variable '{}'", name), Span::default());
                    Ok(HirType::Int)
                }
            }
            HirExpr::TemporalAccess(ta) => {
                if let Some(state_ty) = self.state_types.get(&ta.base).cloned() {
                    self.check_temporal_index(&ta.index)?;
                    Ok(state_ty)
                } else {
                    let suggestion = closest_match(
                        &ta.base,
                        self.state_types
                            .keys()
                            .chain(self.function_signatures.keys())
                            .chain(self.branch_signatures.keys()),
                    );
                    let msg = match suggestion {
                        Some(cand) => format!(
                            "Unknown state or function '{}' (did you mean '{}' ?)",
                            ta.base, cand
                        ),
                        None => format!("Unknown state '{}'", ta.base),
                    };
                    self.add_error(msg, ta.span);
                    Ok(HirType::Int)
                }
            }
            HirExpr::Binary(op, lhs, rhs) => {
                let lhs_ty = self.infer_expr(lhs)?;
                let rhs_ty = self.infer_expr(rhs)?;
                self.binary_op_type(*op, &lhs_ty, &rhs_ty, expr.span())
            }
            HirExpr::Unary(op, inner) => {
                let expr_ty = self.infer_expr(inner)?;
                self.unary_op_type(*op, &expr_ty, expr.span())
            }
            HirExpr::Call(name, args) => {
                if matches!(name.as_str(), "sin" | "cos" | "sqrt") {
                    if args.len() != 1 {
                        self.add_error(
                            format!("Built-in '{}' expects 1 argument, got {}", name, args.len()),
                            expr.span(),
                        );
                    } else {
                        let arg_ty = self.infer_expr(&args[0])?;
                        self.unify(&HirType::Float, &arg_ty, args[0].span(), "math argument")?;
                    }
                    return Ok(HirType::Float);
                }
                if name == "abs" {
                    if args.len() != 1 {
                        self.add_error(
                            "Built-in 'abs' expects 1 argument".to_string(),
                            expr.span(),
                        );
                        return Ok(HirType::Float);
                    }
                    let arg_ty = self.infer_expr(&args[0])?;
                    if !matches!(arg_ty, HirType::Int | HirType::Float | HirType::Any) {
                        self.add_error(
                            format!("Built-in 'abs' expects Int or Float, found {}", arg_ty),
                            args[0].span(),
                        );
                    }
                    return Ok(arg_ty);
                }
                if matches!(name.as_str(), "min" | "max") {
                    if args.len() != 2 {
                        self.add_error(
                            format!("Built-in '{}' expects 2 arguments", name),
                            expr.span(),
                        );
                        return Ok(HirType::Int);
                    }
                    let a_ty = self.infer_expr(&args[0])?;
                    let b_ty = self.infer_expr(&args[1])?;
                    self.unify(&a_ty, &b_ty, expr.span(), name)?;
                    return Ok(a_ty);
                }
                if name == "len" {
                    if args.len() != 1 {
                        self.add_error(
                            "Built-in 'len' expects 1 argument".to_string(),
                            expr.span(),
                        );
                    } else {
                        let _ = self.infer_expr(&args[0])?;
                    }
                    return Ok(HirType::Int);
                }
                if name == "push" {
                    if args.len() != 2 {
                        self.add_error(
                            "Built-in 'push' expects 2 arguments".to_string(),
                            expr.span(),
                        );
                        return Ok(HirType::Any);
                    }
                    let list_ty = self.infer_expr(&args[0])?;
                    let _ = self.infer_expr(&args[1])?;
                    return Ok(list_ty);
                }
                if name == "map_new" {
                    return Ok(HirType::Generic(
                        "Map".to_string(),
                        vec![HirType::String, HirType::Any],
                    ));
                }
                if name == "map_get" {
                    for a in args {
                        let _ = self.infer_expr(a)?;
                    }
                    return Ok(HirType::Generic("Option".to_string(), vec![HirType::Any]));
                }
                if name == "map_set" {
                    for a in args {
                        let _ = self.infer_expr(a)?;
                    }
                    return Ok(HirType::Generic(
                        "Map".to_string(),
                        vec![HirType::String, HirType::Any],
                    ));
                }

                let func_sig = self.function_signatures.get(name).cloned();
                let branch_sig = self.branch_signatures.get(name).cloned();
                if let Some((type_params, param_types, ret_ty)) = func_sig {
                    if args.len() != param_types.len() {
                        self.add_error(
                            format!(
                                "Function '{}' expects {} arguments, got {}",
                                name,
                                param_types.len(),
                                args.len()
                            ),
                            expr.span(),
                        );
                        return Ok(ret_ty.unwrap_or(HirType::Any));
                    }
                    let mut subst: BTreeMap<String, HirType> = BTreeMap::new();
                    let tp_names: BTreeSet<String> =
                        type_params.iter().map(|tp| tp.name.clone()).collect();
                    for (arg, expected) in args.iter().zip(param_types.iter()) {
                        let arg_ty = self.infer_expr(arg)?;
                        self.bind_type_params(
                            expected,
                            &arg_ty,
                            &tp_names,
                            &mut subst,
                            arg.span(),
                        )?;
                    }
                    for tp in &type_params {
                        if let Some(concrete) = subst.get(&tp.name) {
                            let cname = concrete.to_string();
                            for bound in &tp.bounds {
                                let has_impl = self
                                    .trait_impls
                                    .get(&cname)
                                    .map(|s| s.contains(bound))
                                    .unwrap_or(false);
                                if !has_impl {
                                    self.add_error(
                                        format!(
                                            "Type `{}` does not implement trait `{}` required by `{}`",
                                            cname, bound, name
                                        ),
                                        expr.span(),
                                    );
                                }
                            }
                        }
                    }
                    let resolved_ret = match ret_ty {
                        Some(t) => Self::substitute_type_params(&t, &tp_names, &subst),
                        None => HirType::Any,
                    };
                    Ok(resolved_ret)
                } else if let Some(param_types) = branch_sig {
                    if args.len() != param_types.len() {
                        self.add_error(
                            format!(
                                "Branch '{}' expects {} arguments, got {}",
                                name,
                                param_types.len(),
                                args.len()
                            ),
                            expr.span(),
                        );
                    } else {
                        for (arg, expected) in args.iter().zip(param_types.iter()) {
                            let arg_ty = self.infer_expr(arg)?;
                            self.unify(expected, &arg_ty, arg.span(), "branch argument")?;
                        }
                    }
                    Ok(HirType::Int)
                } else if self.local_vars.contains_key(name) {
                    for arg in args {
                        let _ = self.infer_expr(arg)?;
                    }
                    Ok(HirType::Any)
                } else {
                    let suggestion = closest_match(
                        name,
                        self.function_signatures
                            .keys()
                            .chain(self.branch_signatures.keys()),
                    );
                    let msg = match suggestion {
                        Some(cand) => format!(
                            "Unknown function or branch '{}' (did you mean '{}' ?)",
                            name, cand
                        ),
                        None => format!("Unknown function or branch '{}'", name),
                    };
                    self.add_error(msg, expr.span());
                    Ok(HirType::Int)
                }
            }
            HirExpr::Quantified(_, var, body) => {
                self.local_vars.insert(var.clone(), HirType::Int);
                let body_ty = self.infer_expr(body)?;
                self.local_vars.remove(var);
                self.unify(
                    &HirType::Bool,
                    &body_ty,
                    body.span(),
                    "quantified expression",
                )?;
                Ok(HirType::Bool)
            }
            HirExpr::Closure { params, body, .. } => {
                let saved = self.local_vars.clone();
                for p in params {
                    self.local_vars.insert(p.clone(), HirType::Any);
                }
                let _ = self.infer_expr(body)?;
                self.local_vars = saved;
                Ok(HirType::Any)
            }
            HirExpr::List(elems) => {
                if elems.is_empty() {
                    Ok(HirType::Generic("List".to_string(), vec![HirType::Any]))
                } else {
                    let first_ty = self.infer_expr(&elems[0])?;
                    for e in &elems[1..] {
                        let t = self.infer_expr(e)?;
                        self.unify(&first_ty, &t, e.span(), "list element")?;
                    }
                    Ok(HirType::Generic("List".to_string(), vec![first_ty]))
                }
            }
            HirExpr::Tuple(elems) => {
                let mut tys = Vec::new();
                for e in elems {
                    tys.push(self.infer_expr(e)?);
                }
                Ok(HirType::Tuple(tys))
            }
            HirExpr::StructInit { name, fields, span } => {
                if let Some(def_fields) = self.struct_fields.get(name).cloned() {
                    for (fname, fexpr) in fields {
                        let actual = self.infer_expr(fexpr)?;
                        if let Some(expected) = def_fields.get(fname) {
                            self.unify(expected, &actual, fexpr.span(), "struct field")?;
                        } else {
                            self.add_error(
                                format!("Struct '{}' has no field '{}'", name, fname),
                                *span,
                            );
                        }
                    }
                }
                Ok(HirType::Custom(name.clone()))
            }
            HirExpr::FieldAccess { base, field, span } => {
                let base_ty = self.infer_expr(base)?;
                if let HirType::Custom(sname) = &base_ty {
                    if let Some(fields) = self.struct_fields.get(sname) {
                        if let Some(fty) = fields.get(field) {
                            return Ok(fty.clone());
                        }
                        self.add_error(
                            format!("Struct '{}' has no field '{}'", sname, field),
                            *span,
                        );
                    }
                }
                Ok(HirType::Any)
            }
            HirExpr::MethodCall {
                receiver,
                method,
                args,
                span,
            } => {
                let rec_ty = self.infer_expr(receiver)?;
                match method.as_str() {
                    "len" => return Ok(HirType::Int),
                    "to_string" => return Ok(HirType::String),
                    "is_some" | "is_none" | "is_ok" | "is_err" => return Ok(HirType::Bool),
                    _ => {}
                }
                let type_name = rec_ty.to_string();
                if let Some((param_types, ret_ty)) = self
                    .impl_methods
                    .get(&(type_name.clone(), method.clone()))
                    .cloned()
                {
                    let non_self_params: Vec<_> = param_types.into_iter().skip(1).collect();
                    if args.len() != non_self_params.len() {
                        self.add_error(
                            format!(
                                "Method '{}::{}' expects {} arguments, got {}",
                                type_name,
                                method,
                                non_self_params.len(),
                                args.len()
                            ),
                            *span,
                        );
                    } else {
                        for (a, exp) in args.iter().zip(non_self_params.iter()) {
                            let act = self.infer_expr(a)?;
                            self.unify(exp, &act, a.span(), "method argument")?;
                        }
                    }
                    Ok(ret_ty.unwrap_or(HirType::Any))
                } else {
                    for a in args {
                        let _ = self.infer_expr(a)?;
                    }
                    Ok(HirType::Any)
                }
            }
            HirExpr::Index { base, index, span } => {
                let base_ty = self.infer_expr(base)?;
                let idx_ty = self.infer_expr(index)?;
                self.unify(&HirType::Int, &idx_ty, *span, "list index")?;
                match base_ty {
                    HirType::Generic(ref g, ref args) if g == "List" && !args.is_empty() => {
                        Ok(args[0].clone())
                    }
                    _ => Ok(HirType::Any),
                }
            }
            HirExpr::VariantConstruct {
                enum_name,
                variant,
                args,
                span,
            } => {
                let mut inferred_args = Vec::with_capacity(args.len());
                if let Some(variants) = self.enum_variants.get(enum_name).cloned() {
                    if let Some(expected_args) = variants.get(variant) {
                        if expected_args.len() != args.len() {
                            self.add_error(
                                format!(
                                    "Variant '{}::{}' expects {} arguments, got {}",
                                    enum_name,
                                    variant,
                                    expected_args.len(),
                                    args.len()
                                ),
                                *span,
                            );
                        } else {
                            for (a, exp) in args.iter().zip(expected_args.iter()) {
                                let act = self.infer_expr(a)?;
                                self.unify(exp, &act, a.span(), "variant argument")?;
                                inferred_args.push(act);
                            }
                        }
                    } else {
                        self.add_error(
                            format!("Enum '{}' has no variant '{}'", enum_name, variant),
                            *span,
                        );
                    }
                }
                if enum_name == "Option" {
                    Ok(HirType::Generic(
                        "Option".to_string(),
                        vec![inferred_args.into_iter().next().unwrap_or(HirType::Any)],
                    ))
                } else if enum_name == "Result" {
                    let payload = inferred_args.into_iter().next().unwrap_or(HirType::Any);
                    let args_vec = if variant == "Err" {
                        vec![HirType::Any, payload]
                    } else {
                        vec![payload, HirType::Any]
                    };
                    Ok(HirType::Generic("Result".to_string(), args_vec))
                } else {
                    Ok(HirType::Custom(enum_name.clone()))
                }
            }
            HirExpr::If {
                cond,
                then_block,
                else_block,
            } => {
                let c_ty = self.infer_expr(cond)?;
                self.unify(&HirType::Bool, &c_ty, cond.span(), "if condition")?;
                let then_ty = self.infer_block(then_block)?;
                if let Some(eb) = else_block {
                    let else_ty = self.infer_block(eb)?;
                    self.unify(&then_ty, &else_ty, eb.span, "if/else branches")?;
                }
                Ok(then_ty)
            }
            HirExpr::Match {
                scrutinee, arms, ..
            } => {
                let scrut_ty = self.infer_expr(scrutinee)?;
                let mut result_ty = HirType::Any;
                for (i, arm) in arms.iter().enumerate() {
                    let saved = self.local_vars.clone();
                    self.bind_pattern_types(&arm.pattern, &scrut_ty);
                    let body_ty = self.infer_expr(&arm.body)?;
                    self.local_vars = saved;
                    if i == 0 {
                        result_ty = body_ty;
                    } else {
                        self.unify(&result_ty, &body_ty, arm.span, "match arm")?;
                    }
                }
                Ok(result_ty)
            }
        }
    }

    fn bind_pattern_types(&mut self, pat: &HirPattern, scrut_ty: &HirType) {
        match pat {
            HirPattern::Wildcard | HirPattern::Literal(_) => {}
            HirPattern::Var(name) => {
                self.local_vars.insert(name.clone(), scrut_ty.clone());
            }
            HirPattern::Variant {
                enum_name,
                variant,
                bindings,
            } => {
                let payload_tys = self
                    .enum_variants
                    .get(enum_name)
                    .and_then(|v| v.get(variant))
                    .cloned()
                    .unwrap_or_default();
                for (idx, b) in bindings.iter().enumerate() {
                    let ty = payload_tys.get(idx).cloned().unwrap_or(HirType::Any);
                    self.bind_pattern_types(b, &ty);
                }
            }
            HirPattern::Tuple(pats) => {
                if let HirType::Tuple(tys) = scrut_ty {
                    for (p, t) in pats.iter().zip(tys.iter()) {
                        self.bind_pattern_types(p, t);
                    }
                } else {
                    for p in pats {
                        self.bind_pattern_types(p, &HirType::Any);
                    }
                }
            }
        }
    }

    fn check_temporal_index(&mut self, index: &HirTemporalIndex) -> Result<(), Vec<Diagnostic>> {
        match index {
            HirTemporalIndex::Var(name) => {
                if let Some(tp) = &self.temporal_param {
                    if name != tp {
                        self.add_error(
                            format!(
                                "Temporal index '{}' does not match declared parameter '{}'",
                                name, tp
                            ),
                            Span::default(),
                        );
                    }
                }
            }
            HirTemporalIndex::Add(l, r) | HirTemporalIndex::Sub(l, r) => {
                self.check_temporal_index(l)?;
                self.check_temporal_index(r)?;
            }
            HirTemporalIndex::Literal(_) => {}
        }
        Ok(())
    }

    fn bind_type_params(
        &mut self,
        expected: &HirType,
        actual: &HirType,
        tp_names: &BTreeSet<String>,
        subst: &mut BTreeMap<String, HirType>,
        span: Span,
    ) -> Result<(), Vec<Diagnostic>> {
        match (expected, actual) {
            (HirType::Custom(cname), _) if tp_names.contains(cname) => {
                if *actual != HirType::Any {
                    if let Some(prev) = subst.get(cname).cloned() {
                        self.unify(&prev, actual, span, "generic argument")?;
                    } else {
                        subst.insert(cname.clone(), actual.clone());
                    }
                }
                Ok(())
            }
            (HirType::Generic(en, ea), HirType::Generic(an, aa))
                if en == an && ea.len() == aa.len() =>
            {
                for (e, a) in ea.iter().zip(aa.iter()) {
                    self.bind_type_params(e, a, tp_names, subst, span)?;
                }
                Ok(())
            }
            (HirType::Tuple(ea), HirType::Tuple(aa)) if ea.len() == aa.len() => {
                for (e, a) in ea.iter().zip(aa.iter()) {
                    self.bind_type_params(e, a, tp_names, subst, span)?;
                }
                Ok(())
            }
            _ => self.unify(expected, actual, span, "function argument"),
        }
    }

    fn substitute_type_params(
        ty: &HirType,
        tp_names: &BTreeSet<String>,
        subst: &BTreeMap<String, HirType>,
    ) -> HirType {
        match ty {
            HirType::Custom(name) if tp_names.contains(name) => {
                subst.get(name).cloned().unwrap_or(HirType::Any)
            }
            HirType::Generic(name, args) => HirType::Generic(
                name.clone(),
                args.iter()
                    .map(|a| Self::substitute_type_params(a, tp_names, subst))
                    .collect(),
            ),
            HirType::Tuple(elems) => HirType::Tuple(
                elems
                    .iter()
                    .map(|e| Self::substitute_type_params(e, tp_names, subst))
                    .collect(),
            ),
            HirType::Temporal(inner) => HirType::Temporal(Box::new(Self::substitute_type_params(
                inner, tp_names, subst,
            ))),
            other => other.clone(),
        }
    }

    fn literal_type(&self, lit: &HirLiteral) -> HirType {
        match lit {
            HirLiteral::Int(_) => HirType::Int,
            HirLiteral::Float(_) => HirType::Float,
            HirLiteral::Bool(_) => HirType::Bool,
            HirLiteral::String(_) => HirType::String,
        }
    }

    fn binary_op_type(
        &mut self,
        op: HirBinaryOp,
        lhs: &HirType,
        rhs: &HirType,
        span: Span,
    ) -> Result<HirType, Vec<Diagnostic>> {
        use HirBinaryOp::*;
        use HirType::*;
        match op {
            Add | Sub | Mul | Div | Mod => {
                self.unify(lhs, rhs, span, "arithmetic operation")?;
                match lhs {
                    Int | Float | Any => Ok(lhs.clone()),
                    String if op == Add => Ok(String),
                    _ => {
                        self.add_error(
                            format!("Arithmetic operation not supported on {}", lhs),
                            span,
                        );
                        Ok(Int)
                    }
                }
            }
            Eq | Ne | Lt | Le | Gt | Ge => {
                self.unify(lhs, rhs, span, "comparison")?;
                Ok(Bool)
            }
            And | Or => {
                self.unify(lhs, &Bool, span, "logical operation")?;
                self.unify(rhs, &Bool, span, "logical operation")?;
                Ok(Bool)
            }
        }
    }

    fn unary_op_type(
        &mut self,
        op: HirUnaryOp,
        expr: &HirType,
        span: Span,
    ) -> Result<HirType, Vec<Diagnostic>> {
        use HirType::*;
        use HirUnaryOp::*;
        match op {
            Neg => match expr {
                Int | Float | Any => Ok(expr.clone()),
                _ => {
                    self.add_error(format!("Negation not supported on {}", expr), span);
                    Ok(Int)
                }
            },
            Not => {
                self.unify(expr, &Bool, span, "logical not")?;
                Ok(Bool)
            }
        }
    }

    fn unify(
        &mut self,
        expected: &HirType,
        actual: &HirType,
        span: Span,
        context: &str,
    ) -> Result<(), Vec<Diagnostic>> {
        if !self.types_equal(expected, actual) {
            self.add_error(
                format!(
                    "Type mismatch in {}: expected {}, found {}",
                    context, expected, actual
                ),
                span,
            );
        }
        Ok(())
    }

    fn types_equal(&self, a: &HirType, b: &HirType) -> bool {
        match (a, b) {
            (HirType::Any, _) | (_, HirType::Any) => true,
            (HirType::Int, HirType::Int)
            | (HirType::Float, HirType::Float)
            | (HirType::Bool, HirType::Bool)
            | (HirType::String, HirType::String) => true,
            (HirType::Temporal(a), HirType::Temporal(b)) => self.types_equal(a, b),
            (HirType::Generic(na, aa), HirType::Generic(nb, ab)) => {
                na == nb
                    && aa.len() == ab.len()
                    && aa
                        .iter()
                        .zip(ab.iter())
                        .all(|(x, y)| self.types_equal(x, y))
            }
            (HirType::Tuple(ta), HirType::Tuple(tb)) => {
                ta.len() == tb.len()
                    && ta
                        .iter()
                        .zip(tb.iter())
                        .all(|(x, y)| self.types_equal(x, y))
            }
            (HirType::Custom(a), HirType::Custom(b)) => {
                a == b || self.active_type_params.contains(a) || self.active_type_params.contains(b)
            }
            _ => false,
        }
    }
}

trait ExprSpan {
    fn span(&self) -> Span;
}

impl ExprSpan for HirExpr {
    fn span(&self) -> Span {
        match self {
            HirExpr::TemporalAccess(ta) => ta.span,
            HirExpr::StructInit { span, .. }
            | HirExpr::FieldAccess { span, .. }
            | HirExpr::MethodCall { span, .. }
            | HirExpr::Index { span, .. }
            | HirExpr::VariantConstruct { span, .. }
            | HirExpr::Match { span, .. }
            | HirExpr::Closure { span, .. } => *span,
            HirExpr::Binary(_, l, r) => l.span().merge(r.span()),
            HirExpr::Unary(_, e) => e.span(),
            HirExpr::Call(_, args) => args.first().map(|a| a.span()).unwrap_or_else(|| {
                Span::new(
                    ByteIndex(0),
                    ByteIndex(0),
                    Location::new(1, 1),
                    Location::new(1, 1),
                )
            }),
            HirExpr::Quantified(_, _, body) => body.span(),
            _ => Span::new(
                ByteIndex(0),
                ByteIndex(0),
                Location::new(1, 1),
                Location::new(1, 1),
            ),
        }
    }
}

fn closest_match<'a, I>(target: &str, candidates: I) -> Option<&'a str>
where
    I: IntoIterator<Item = &'a String>,
{
    let mut best: Option<(&'a str, usize)> = None;
    for cand in candidates {
        let d = levenshtein(target, cand);
        if d <= 2 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((cand.as_str(), d));
        }
    }
    best.map(|(s, _)| s)
}

#[allow(clippy::needless_range_loop)]
fn levenshtein(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mut dp = vec![vec![0usize; bc.len() + 1]; ac.len() + 1];
    for i in 0..=ac.len() {
        dp[i][0] = i;
    }
    for j in 0..=bc.len() {
        dp[0][j] = j;
    }
    for i in 1..=ac.len() {
        for j in 1..=bc.len() {
            let cost = usize::from(ac[i - 1] != bc[j - 1]);
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }
    dp[ac.len()][bc.len()]
}
