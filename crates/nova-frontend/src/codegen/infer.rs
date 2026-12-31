//! Types sémantiques des expressions vus du codegen (retours d'appels, champs, instanciations).

use super::*;

/// Type d'une variante d'enum nommée par `path` (`None`, `Couleur::Rouge`) ;
/// les arguments de type de l'enum restent à déduire (`Ty::Error`).
fn unit_variant_ty(path: &crate::ast::Path, gen: &FnGen) -> Option<Ty> {
    let (e, _) = variant_ref(path, gen)?;
    let nparams = gen
        .program
        .enums
        .get(&e)
        .map(|i| i.type_params.len())
        .unwrap_or(0);
    Some(Ty::Adt {
        name: e,
        args: vec![Ty::Error; nparams],
    })
}

/// Type statique approximatif d'une expression (pour coercions et tags).
pub(super) fn expr_ty(expr: &Expr, gen: &FnGen) -> Ty {
    match &expr.kind {
        ExprKind::Literal(lit) => literal_ty(lit),
        ExprKind::Path(path) => {
            if path.segments.len() == 1 {
                // TypeEnv, puis liaisons cachées du MIR (`__nova_tmp_N`)
                if let Some(ty) = gen.sem_ty(&path.segments[0].name) {
                    return ty;
                }
                // variante sans payload : `None`, `Option::None`…
                if let Some(ty) = unit_variant_ty(path, gen) {
                    return ty;
                }
                if let Some((_, fn_ty)) = function_value(path, gen) {
                    return fn_ty;
                }
                return Ty::Error;
            }
            if let Some((_, fn_ty)) = function_value(path, gen) {
                return fn_ty;
            }
            // `Couleur::Rouge` : variante sans payload qualifiée (receveur de
            // `Couleur::Rouge.nom()`, `p.a` n'en est pas une : `p` est une liaison)
            if gen.binding_ty(&path.segments[0].name).is_none() {
                if let Some(ty) = unit_variant_ty(path, gen) {
                    return ty;
                }
            }
            // chaîne d'accès aux champs : p.a.b
            let mut ty = gen.binding_ty(&path.segments[0].name).unwrap_or(Ty::Error);
            for seg in path.segments.iter().skip(1) {
                ty = field_ty_of(&ty, &seg.name, gen);
            }
            ty
        }
        ExprKind::Paren(inner) => expr_ty(inner, gen),
        ExprKind::Unary {
            op, expr: inner, ..
        } => match op {
            UnaryOp::Not => Ty::Bool,
            UnaryOp::Deref => match expr_ty(inner, gen) {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
                _ => Ty::Error,
            },
            _ => expr_ty(inner, gen),
        },
        ExprKind::Binary { op, left, .. } => match op {
            BinaryOp::Eq
            | BinaryOp::NotEq
            | BinaryOp::Less
            | BinaryOp::LessEq
            | BinaryOp::Greater
            | BinaryOp::GreaterEq
            | BinaryOp::Or
            | BinaryOp::And => Ty::Bool,
            _ => expr_ty(left, gen),
        },
        ExprKind::Cast { ty, .. } => gen.ty_of(ty),
        ExprKind::Borrow {
            mutable,
            expr: inner,
            ..
        } => Ty::Ref {
            mutable: *mutable,
            inner: Box::new(expr_ty(inner, gen)),
        },
        ExprKind::Call {
            callee,
            args,
            type_args,
        } => call_ret_ty(callee, args, type_args, gen),
        ExprKind::Await { expr, .. } => match expr_ty(expr, gen) {
            Ty::Future(inner) => *inner,
            _ => Ty::Error,
        },
        ExprKind::FieldAccess { base, field } => field_ty(base, &field.name, gen),
        ExprKind::Index { base, .. } => match expr_ty(base, gen) {
            Ty::Array { elem, .. } => *elem,
            _ => Ty::Error,
        },
        ExprKind::Try { expr: inner, .. } => match expr_ty(inner, gen) {
            Ty::Adt { name, args }
                if (name == "Option" || name == "Result")
                    && gen.program.enums.contains_key(&name) =>
            {
                args.first().cloned().unwrap_or(Ty::Error)
            }
            _ => Ty::Error,
        },
        ExprKind::ArrayLiteral { elements } => {
            let elem = elements
                .first()
                .map(|e| expr_ty(e, gen))
                .unwrap_or(Ty::Error);
            Ty::Array {
                elem: Box::new(elem),
                len: elements.len() as u64,
            }
        }
        ExprKind::StructLiteral { path, fields } => {
            let name = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
            Ty::Adt {
                name: name.to_string(),
                args: struct_literal_args(name, fields, gen),
            }
        }
    }
}

/// Fonction NOVA nommée (`double`, `std::math::abs`) utilisée comme valeur
/// quand son premier segment n'est pas une liaison locale : `(nom de la
/// fonction, type `fn(..) -> R`)`. Le vérificateur n'admet que les fonctions
/// ordinaires (ni génériques, ni extern/export/async/unsafe).
pub(super) fn function_value(path: &crate::ast::Path, gen: &FnGen) -> Option<(String, Ty)> {
    let first = &path.segments.first()?.name;
    if gen.lookup(first).is_some() || gen.binding_ty(first).is_some() {
        return None;
    }
    let joined = path
        .segments
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join("::");
    let sig = gen.program.functions.get(&joined)?;
    let c_abi = sig.is_extern || sig.is_export;
    if sig.type_params.is_empty() {
        return Some((
            joined,
            Ty::FnPtr {
                params: sig.params.clone(),
                ret: Box::new(sig.ret.clone()),
                c_abi,
            },
        ));
    }
    // générique : instance choisie par le vérificateur (type attendu)
    let inst = function_value_instance(path, sig, gen)?;
    let at = |t: &Ty| {
        types::instantiate(
            &types::substitute_params(t.clone(), &sig.type_params),
            &sig.type_params,
            &inst,
        )
    };
    Some((
        joined,
        Ty::FnPtr {
            params: sig.params.iter().map(at).collect(),
            ret: Box::new(at(&sig.ret)),
            c_abi,
        },
    ))
}

/// Arguments de type d'une fonction générique prise comme valeur, tels que
/// le vérificateur les a enregistrés (`types::fn_value_inst_key`) et que la
/// monomorphisation les a substitués.
pub(super) fn function_value_instance(
    path: &crate::ast::Path,
    sig: &FnSig,
    gen: &FnGen,
) -> Option<Vec<Ty>> {
    match gen.binding_ty(&types::fn_value_inst_key(path))? {
        Ty::Adt { name, args }
            if name == "@inst"
                && args.len() == sig.type_params.len()
                && args
                    .iter()
                    .all(|t| !t.is_error() && !types::contains_type_param(t)) =>
        {
            Some(args)
        }
        _ => None,
    }
}

pub(super) fn literal_ty(lit: &Literal) -> Ty {
    match lit {
        Literal::Bool { .. } => Ty::Bool,
        Literal::Char { .. } => Ty::Char,
        Literal::Integer { text, .. } => {
            let (_d, suffix) = types::split_int_suffix(text);
            suffix.and_then(types::int_ty_named).unwrap_or(Ty::Int {
                signed: true,
                bits: 32,
            })
        }
        Literal::Float { text, .. } => {
            let (_d, suffix) = types::split_float_suffix(text);
            match suffix {
                Some("f32") => Ty::Float { bits: 32 },
                _ => Ty::Float { bits: 64 },
            }
        }
        Literal::String { .. } => Ty::Ref {
            mutable: false,
            inner: Box::new(Ty::Str),
        },
        Literal::CString { .. } => Ty::RawPtr {
            mutable: false,
            inner: Box::new(Ty::Int {
                signed: false,
                bits: 8,
            }),
        },
    }
}

pub(super) fn call_ret_ty(
    callee: &Expr,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Ty {
    // appel à travers un pointeur de fonction : `f(x)` ou `(s.op)(x)`
    let indirect = match &callee.kind {
        ExprKind::Path(path) if path.segments.len() == 1 => gen
            .lookup(&path.segments[0].name)
            .is_some_and(|_| matches!(expr_ty(callee, gen), Ty::FnPtr { .. })),
        // un chemin à plusieurs segments (`m.f(..)`) ou une méthode
        // (`FieldAccess`) n'est jamais un appel indirect
        ExprKind::Path(_) | ExprKind::FieldAccess { .. } => false,
        // `(s.op)(x)`, `table[i](x)`, `pick(c)(x)` : valeur de type `fn(..)`
        _ => true,
    };
    if indirect {
        if let Ty::FnPtr { ret, .. } = expr_ty(callee, gen) {
            return *ret;
        }
        return Ty::Error;
    }
    // `base.méthode(...)` : type de retour de la méthode du receveur
    if let ExprKind::FieldAccess { base, field } = &callee.kind {
        let recv_ty = expr_ty(base, gen);
        return method_ret_ty(callee, recv_ty, &field.name, args, type_args, gen)
            .unwrap_or(Ty::Error);
    }
    let ExprKind::Path(path) = &callee.kind else {
        return Ty::Error;
    };
    if let Some(ty) = runtime_builtin_ret_ty(path, args, type_args, gen) {
        return ty;
    }
    // builtins `mem.*` (§4.4)
    if path.segments.len() == 2
        && path.segments[0].name == "mem"
        && !gen.program.functions.contains_key("mem::alloc")
    {
        return mem_builtin_ret_ty(&path.segments[1].name, type_args, gen);
    }
    if path.segments.len() == 1 {
        return free_call_ret_ty(callee, path, args, type_args, gen);
    }
    if path.segments.len() == 2 {
        if let Some(ty) = path_method_ret_ty(callee, path, args, type_args, gen) {
            return ty;
        }
    }
    let _ = args;
    Ty::Error
}

/// Type de retour d'une méthode sur un receveur de type `recv_ty` (après
/// auto-déréférencement de `Box`) ; `None` si la méthode est introuvable.
fn method_ret_ty(
    callee: &Expr,
    mut recv_ty: Ty,
    method: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Option<Ty> {
    if box_autoderef(gen, callee.span) {
        recv_ty = box_receiver_ty(&recv_ty);
    }
    if let Some((interface, iface_args, _)) = dyn_target(&recv_ty) {
        return Some(
            dyn_method_sig(
                gen.program,
                &interface,
                &iface_args,
                types::split_forced(method).0,
            )
            .map(|(_, sig)| sig.ret)
            .unwrap_or(Ty::Error),
        );
    }
    let (_, _, sig) = resolve_method(gen, callee.span, &recv_ty, method)?;
    Some(generic_ret_ty(
        sig,
        type_args,
        args,
        &impl_pre_bound(sig, &recv_ty),
        gen,
        callee.span,
    ))
}

/// Builtins du runtime non masqués par une fonction utilisateur :
/// `try_as<T>`, `spawn`, `block_on` et `String::from`.
fn runtime_builtin_ret_ty(
    path: &crate::ast::Path,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Option<Ty> {
    if path.segments.len() == 1
        && path.segments[0].name == "try_as"
        && !gen.program.functions.contains_key("try_as")
    {
        let target = match type_args.first() {
            Some(crate::ast::TypeArg::Type(t)) => gen.ty_of(t),
            _ => Ty::Error,
        };
        return Some(Ty::Adt {
            name: "Result".to_string(),
            args: vec![
                target,
                Ty::Adt {
                    name: "ConversionError".to_string(),
                    args: vec![],
                },
            ],
        });
    }
    if path.segments.len() == 1
        && path.segments[0].name == "spawn"
        && !gen.program.functions.contains_key("spawn")
    {
        return Some(
            args.first()
                .map(|arg| expr_ty(arg, gen))
                .and_then(|ty| ty.as_future().cloned())
                .map(|ty| Ty::Future(Box::new(ty)))
                .unwrap_or(Ty::Error),
        );
    }
    if path.segments.len() == 1
        && path.segments[0].name == "block_on"
        && !gen.program.functions.contains_key("block_on")
    {
        return Some(
            args.first()
                .map(|arg| expr_ty(arg, gen))
                .and_then(|ty| ty.as_future().cloned())
                .unwrap_or(Ty::Error),
        );
    }
    if path.segments.len() == 2
        && path.segments[0].name == "String"
        && path.segments[1].name == "from"
    {
        return Some(Ty::String);
    }
    None
}

/// Type de retour du builtin `mem.<name>` (§4.4).
fn mem_builtin_ret_ty(name: &str, type_args: &[crate::ast::TypeArg], gen: &FnGen) -> Ty {
    let u8_ptr = || Ty::RawPtr {
        mutable: true,
        inner: Box::new(Ty::Int {
            signed: false,
            bits: 8,
        }),
    };
    let usize_ty = || Ty::Int {
        signed: false,
        bits: 64,
    };
    match name {
        "alloc" | "alloc_aligned" | "realloc" => u8_ptr(),
        "cast" => type_args
            .first()
            .and_then(|a| match a {
                crate::ast::TypeArg::Type(t) => Some(Ty::RawPtr {
                    mutable: true,
                    inner: Box::new(gen.ty_of(t)),
                }),
                _ => None,
            })
            .unwrap_or(Ty::Error),
        "read" | "addr" => type_args
            .first()
            .and_then(|a| match a {
                crate::ast::TypeArg::Type(t) => {
                    let ty = gen.ty_of(t);
                    if name == "addr" {
                        Some(Ty::RawPtr {
                            mutable: true,
                            inner: Box::new(ty),
                        })
                    } else {
                        Some(ty)
                    }
                }
                _ => None,
            })
            .unwrap_or(Ty::Error),
        "size_of" | "align_of" | "str_len" | "hash" => usize_ty(),
        "equal" | "is_null" => Ty::Bool,
        "str_ptr" => Ty::RawPtr {
            mutable: false,
            inner: Box::new(Ty::Int {
                signed: false,
                bits: 8,
            }),
        },
        "str_from_raw" => Ty::Ref {
            mutable: false,
            inner: Box::new(Ty::Str),
        },
        "string_from_raw" => Ty::String,
        _ => Ty::Void,
    }
}

/// Appel à un seul segment : `print`, fonction libre ou constructeur de
/// variante (`Some(x)` → `Option<T de x>`).
fn free_call_ret_ty(
    callee: &Expr,
    path: &crate::ast::Path,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Ty {
    let name = &path.segments[0].name;
    if name == "print" && !gen.program.functions.contains_key(name) {
        return Ty::Void;
    }
    if let Some(sig) = gen.program.functions.get(name) {
        return generic_ret_ty(sig, type_args, args, &HashMap::new(), gen, callee.span);
    }
    // variante d'enum : Some(x) → Option<T de x>…
    if let Some((e, v)) = variant_ref(path, gen) {
        let arg_tys: Vec<Ty> = args.iter().map(|a| expr_ty(a, gen)).collect();
        if let Ok(eargs) = infer_variant_args(&e, &v, &arg_tys, gen) {
            return Ty::Adt {
                name: e,
                args: eargs,
            };
        }
        return Ty::Error;
    }
    Ty::Error
}

/// Appel à deux segments : méthode `x.m(...)` sur une liaison, fonction
/// associée d'interface (`Type::f()`/`T::f()`), puis fonction qualifiée.
fn path_method_ret_ty(
    callee: &Expr,
    path: &crate::ast::Path,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Option<Ty> {
    // méthode : x.m(...) — type du receveur via env
    let recv = &path.segments[0].name;
    let method = &path.segments[1].name;
    if let Some(recv_ty) = gen.binding_ty(recv) {
        if let Some(ty) = method_ret_ty(callee, recv_ty, method, args, type_args, gen) {
            return Some(ty);
        }
    }
    // fonction associée d'une interface : `Type::f()` ou `T::f()`
    if let Some((name, concrete)) = static_call_target(gen, callee.span, recv, method) {
        if let Ok((sig, _, _)) = sig_of(&name, gen.program) {
            let pre = concrete
                .as_ref()
                .map(|c| impl_pre_bound(sig, c))
                .unwrap_or_default();
            return Some(generic_ret_ty(sig, type_args, args, &pre, gen, callee.span));
        }
    }
    // fonction qualifiée A::f ou méthode statique Type::m
    let joined = path
        .segments
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join("::");
    if let Ok((sig, _, _)) = sig_of(&joined, gen.program) {
        return Some(generic_ret_ty(
            sig,
            type_args,
            args,
            &HashMap::new(),
            gen,
            callee.span,
        ));
    }
    None
}

/// Arguments de type d'un littéral `Box { v: 5 }` → `[i64]` :
/// inférés en associant les paramètres de la struct aux types des
/// champs fournis (miroir du typage).
pub(super) fn struct_literal_args(
    name: &str,
    fields: &[crate::ast::StructLiteralField],
    gen: &FnGen,
) -> Vec<Ty> {
    let Some(info) = gen.program.structs.get(name) else {
        return Vec::new();
    };
    if info.type_params.is_empty() {
        return Vec::new();
    }
    // le type attendu (`let w: Wrap<i64> = Wrap { last: 5 }`, type de retour)
    // fixe les arguments, comme dans le vérificateur
    if let Some(Ty::Adt {
        name: expected_name,
        args,
    }) = &gen.expected
    {
        if expected_name == name && args.len() == info.type_params.len() {
            return args.clone();
        }
    }
    let mut bound: HashMap<String, Ty> = HashMap::new();
    for f in fields {
        let Some((_, decl)) = info.fields.iter().find(|(n, _)| n == &f.name.name) else {
            continue;
        };
        let param_form = types::substitute_params(decl.clone(), &info.type_params);
        let val_ty = expr_ty(&f.value, gen);
        types::collect_type_params(&param_form, &val_ty, &mut bound);
    }
    info.type_params
        .iter()
        .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
        .collect()
}

/// Type de retour d'un appel : instancié pour les signatures
/// génériques, identique sinon.
pub(super) fn generic_ret_ty(
    sig: &FnSig,
    type_args: &[crate::ast::TypeArg],
    args: &[Expr],
    pre_bound: &HashMap<String, Ty>,
    gen: &FnGen,
    site: crate::source::Span,
) -> Ty {
    if sig.type_params.is_empty() {
        return sig.ret.clone();
    }
    let arg_tys = call_arg_tys(args, gen);
    match instance_args(sig, type_args, &arg_tys, pre_bound, gen, site) {
        Some(iargs) => types::instantiate(&sig.ret, &sig.type_params, &iargs),
        None => sig.ret.clone(),
    }
}

/// Type d'un champ dans un Ty ADT (structs).
pub(super) fn field_ty_of(bty: &Ty, field: &str, gen: &FnGen) -> Ty {
    // les accès `p.f` traversent les références (`p: &S`)
    let bty = match bty {
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => &**inner,
        other => other,
    };
    if let Ty::Adt { name, args } = bty {
        if let Some(info) = gen.program.structs.get(name) {
            if let Some((_, ty)) = info.fields.iter().find(|(n, _)| n == field) {
                return types::instantiate(ty, &info.type_params, args);
            }
        }
    }
    Ty::Error
}

/// Extrait un champ d'une valeur struct LLVM.
/// `sty` = type sémantique de la struct (pour le nom et l'index).
pub(super) fn extract_field(
    val: &str,
    lty: &LTy,
    sty: &Ty,
    field: &str,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let adt_name = match sty {
        Ty::Adt { name, .. } => name.clone(),
        _ => String::new(),
    };
    let info = gen
        .program
        .structs
        .get(&adt_name)
        .ok_or_else(|| CodegenError::new(format!("champ '{}' sur un non-struct", field)))?;
    let idx = info
        .fields
        .iter()
        .position(|(n, _)| n == field)
        .ok_or_else(|| {
            CodegenError::new(format!("champ '{}' inconnu sur '{}'", field, adt_name))
        })?;
    let field_ty = info.fields[idx].1.clone();
    let field_lt = ty_llvm(&field_ty, gen.program)?;
    let LTy::Struct(fields) = lty else {
        return Err(CodegenError::new("extractvalue sur un non-struct"));
    };
    let _ = fields;
    let t = gen.fresh_var("fld");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        t,
        lty.llvm(),
        val,
        idx
    );
    Ok((field_lt, t))
}

pub(super) fn field_ty(base: &Expr, field: &str, gen: &FnGen) -> Ty {
    field_ty_of(&expr_ty(base, gen), field, gen)
}
