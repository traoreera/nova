//! Appels : directs, indirects, méthodes (statiques, `dyn`, auto-déréf de `Box`), `await`, slot d'exception.

use super::*;

pub(super) fn eval_call(
    callee: &Expr,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let path = match &callee.kind {
        ExprKind::Path(path) => path,
        // `base.méthode(...)` : champ, indice ou résultat d'appel comme
        // receveur (le parseur ne fusionne en chemin que `ident.méthode`)
        ExprKind::FieldAccess { base, field } => {
            return eval_field_method_call(callee, base, &field.name, args, type_args, gen);
        }
        // `(s.op)(3)`, `(pick(1))(2)` : le callee est une valeur `fn(..)`
        _ => return emit_indirect_call(callee, args, gen),
    };
    // `f(3)` avec `f` liaison locale de type `fn(..)` : appel par pointeur
    if path.segments.len() == 1
        && gen.lookup(&path.segments[0].name).is_some()
        && matches!(expr_ty(callee, gen), Ty::FnPtr { .. })
    {
        return emit_indirect_call(callee, args, gen);
    }
    if path.segments.len() == 1
        && path.segments[0].name == "try_as"
        && !gen.program.functions.contains_key("try_as")
    {
        return emit_try_as(args, type_args, gen);
    }

    if path.segments.len() == 1
        && path.segments[0].name == "spawn"
        && !gen.program.functions.contains_key("spawn")
    {
        return emit_spawn(args, gen);
    }

    if path.segments.len() == 1
        && path.segments[0].name == "block_on"
        && !gen.program.functions.contains_key("block_on")
    {
        return emit_block_on(args, gen);
    }

    // builtin `String.from(&str) -> string` : copie dans un buffer
    // alloué ({ ptr, i64 len }, NUL-terminé)
    if path.segments.len() == 2
        && path.segments[0].name == "String"
        && path.segments[1].name == "from"
    {
        return emit_string_from(args, gen);
    }

    // builtins `mem.*` (§4.4) : allocation et accès mémoire bruts
    if path.segments.len() == 2 && path.segments[0].name == "mem" {
        return emit_mem_call(&path.segments[1].name, args, type_args, gen);
    }

    // builtin `print` : affichage runtime via printf
    if path.segments.len() == 1
        && path.segments[0].name == "print"
        && !gen.program.functions.contains_key("print")
    {
        return emit_print(args, gen);
    }

    // variante d'enum : `Some(x)`, `Ok(v)`, `Enum::Var(x)`…
    // (une fonction utilisateur du même nom reste prioritaire,
    // comme dans le typage)
    let shadowed_by_fn =
        path.segments.len() == 1 && gen.program.functions.contains_key(&path.segments[0].name);
    if !shadowed_by_fn {
        if let Some((e, v)) = variant_ref(path, gen) {
            return eval_variant_call(&e, &v, args, gen);
        }
    }

    // méthode : x.m(args) — le receveur devient le 1er argument (self)
    if path.segments.len() == 2 {
        return eval_path_method_call(callee, path, args, type_args, gen);
    }

    let name = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
    emit_free_call(name, args, type_args, gen, callee.span)
}

/// `base.méthode(...)` : champ, indice ou résultat d'appel comme receveur
/// (le parseur ne fusionne en chemin que `ident.méthode`).
fn eval_field_method_call(
    callee: &Expr,
    base: &Expr,
    method: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let mut recv_ty = expr_ty(base, gen);
    let derefed;
    let base: &Expr = if box_autoderef(gen, callee.span) {
        recv_ty = box_receiver_ty(&recv_ty);
        derefed = box_receiver(base);
        &derefed
    } else {
        base
    };
    if dyn_target(&recv_ty).is_some() {
        return emit_dyn_method_call(base, &recv_ty, method, args, gen);
    }
    let Some((type_name, slot, msig)) = resolve_method(gen, callee.span, &recv_ty, method) else {
        return Err(CodegenError::new(format!(
            "méthode '{}' introuvable sur '{}'",
            method,
            recv_ty.display()
        )));
    };
    let call = MethodCall {
        recv_expr: base,
        recv_ty: &recv_ty,
        msig,
        type_name: &type_name,
        method: &slot,
        site: callee.span,
    };
    emit_method_call(&call, args, type_args, gen)
}

/// Builtin `spawn(future)` : confie la future au runtime et rend son handle.
fn emit_spawn(args: &[Expr], gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let Some(future) = args.first() else {
        return Err(CodegenError::new("spawn exige une Future<T>"));
    };
    if args.len() != 1 {
        return Err(CodegenError::new("spawn attend exactement 1 argument"));
    }
    let (future_ty, future_value) = eval_expr(future, gen)?;
    if future_ty != LTy::Ptr {
        return Err(CodegenError::new(
            "la représentation d'une future doit être un pointeur",
        ));
    }
    let handle = gen.fresh_var("spawned_future");
    let _ = writeln!(
        gen.out,
        "  {} = call ptr @nova_rt_spawn(ptr {})",
        handle, future_value
    );
    null_moved_string(future, gen);
    Ok((LTy::Ptr, handle))
}

/// Builtin `block_on(future)` : attend la future jusqu'à son résultat.
fn emit_block_on(args: &[Expr], gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let Some(future) = args.first() else {
        return Err(CodegenError::new("block_on exige une Future<T>"));
    };
    if args.len() != 1 {
        return Err(CodegenError::new("block_on attend exactement 1 argument"));
    }
    eval_future_wait(future, gen)
}

/// Appel à deux segments : méthode `x.m(args)` sur une liaison, fonction
/// associée d'interface (`Type::f()`/`T::f()`), sinon fonction qualifiée `A::f`.
fn eval_path_method_call(
    callee: &Expr,
    path: &crate::ast::Path,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let recv_name = &path.segments[0].name;
    let method = &path.segments[1].name;
    let is_var = gen.lookup(recv_name).is_some() || gen.binding_ty(recv_name).is_some();
    if is_var {
        let mut recv_ty = gen.binding_ty(recv_name).unwrap_or(Ty::Error);
        // expression du receveur : Path simple (ou `b.ptr` pour une boîte
        // déréférencée automatiquement)
        let mut recv_expr = Expr {
            span: callee.span,
            kind: ExprKind::Path(crate::ast::Path {
                segments: vec![crate::ast::PathSegment {
                    name: recv_name.clone(),
                    span: callee.span,
                }],
                span: callee.span,
            }),
        };
        if box_autoderef(gen, callee.span) {
            recv_ty = box_receiver_ty(&recv_ty);
            recv_expr = box_receiver(&recv_expr);
        }
        if dyn_target(&recv_ty).is_some() {
            return emit_dyn_method_call(&recv_expr, &recv_ty, method, args, gen);
        }
        if let Some((type_name, slot, msig)) = resolve_method(gen, callee.span, &recv_ty, method) {
            let call = MethodCall {
                recv_expr: &recv_expr,
                recv_ty: &recv_ty,
                msig,
                type_name: &type_name,
                method: &slot,
                site: callee.span,
            };
            return emit_method_call(&call, args, type_args, gen);
        }
    }
    // fonction associée d'une interface : `Type::f()` ou `T::f()`
    if let Some((name, concrete)) = static_call_target(gen, callee.span, recv_name, method) {
        let pre = match (&concrete, sig_of(&name, gen.program)) {
            (Some(c), Ok((sig, _, _))) => impl_pre_bound(sig, c),
            _ => HashMap::new(),
        };
        return emit_free_call_bound(&name, args, type_args, gen, callee.span, &pre);
    }
    // sinon : fonction qualifiée A::f
    let joined = path
        .segments
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join("::");
    emit_free_call(&joined, args, type_args, gen, callee.span)
}

/// Appel à travers un pointeur de fonction (`f(x)`, `(s.op)(x)`). Toute
/// fonction NOVA ordinaire reçoit un slot d'exception en dernier argument ;
/// l'adresse d'une telle fonction est donc appelable avec cette convention
/// quel que soit le site d'appel (le vérificateur écarte les `async`,
/// génériques et `unsafe`). Un `extern fn` (adresse d'une fonction
/// `@extern`/`@export`, ou reçue du C) suit l'ABI C : ni slot d'exception
/// ni vérification après l'appel.
pub(super) fn emit_indirect_call(
    callee: &Expr,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let Ty::FnPtr { params, ret, c_abi } = expr_ty(callee, gen) else {
        return Err(CodegenError::new(
            "appel indirect : le callee n'est pas un pointeur de fonction",
        ));
    };
    let (_, target) = eval_expr(callee, gen)?;
    let mut arg_strs = Vec::new();
    for (arg, param) in args.iter().zip(params.iter()) {
        gen.expected = Some(param.clone());
        let r = eval_expr(arg, gen);
        gen.expected = None;
        let (t, v) = r?;
        let expected = ty_llvm(param, gen.program)?;
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        null_moved_string(arg, gen);
    }
    let ret_lty = ty_llvm(&ret, gen.program)?;
    if c_abi {
        let call_args = arg_strs.join(", ");
        if ret_lty == LTy::Void {
            let _ = writeln!(gen.out, "  call void {}({})", target, call_args);
            return Ok((LTy::Void, String::new()));
        }
        let result = gen.fresh_var("ccall");
        let _ = writeln!(
            gen.out,
            "  {} = call {} {}({})",
            result,
            ret_lty.llvm(),
            target,
            call_args
        );
        return Ok((ret_lty, result));
    }
    let slot = gen.fresh_var("call_exc_out");
    let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", slot);
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} zeroinitializer, ptr {}",
        slot
    );
    arg_strs.push(format!("ptr {}", slot));
    let call_args = arg_strs.join(", ");
    if ret_lty == LTy::Void {
        let _ = writeln!(gen.out, "  call void {}({})", target, call_args);
        finish_exception_out_call(&slot, gen)?;
        return Ok((LTy::Void, String::new()));
    }
    let result = gen.fresh_var("icall");
    let _ = writeln!(
        gen.out,
        "  {} = call {} {}({})",
        result,
        ret_lty.llvm(),
        target,
        call_args
    );
    finish_exception_out_call(&slot, gen)?;
    Ok((ret_lty, result))
}

/// Fonction associée appelée en chemin `A::f(..)` (sans receveur) et choisie par
/// le vérificateur : `(nom MIR « Type::slot », type concret)`. `A` est soit un
/// type dont l'interface fournit `f` (`@slot`), soit un paramètre de type borné
/// (`@bound`), alors remplacé par son argument d'instance.
pub(super) fn static_call_target(
    gen: &FnGen,
    callee_span: crate::source::Span,
    first: &str,
    method: &str,
) -> Option<(String, Option<Ty>)> {
    let Ty::Adt { name, args } = gen.binding_ty(&types::call_slot_key(callee_span))? else {
        return None;
    };
    match (name.as_str(), args.first()) {
        ("@slot", Some(Ty::Adt { name: slot, .. })) => Some((format!("{first}::{slot}"), None)),
        (
            "@bound",
            Some(Ty::Adt {
                name: iface,
                args: iargs,
            }),
        ) => {
            let index = gen.subst_params.iter().position(|p| p == first)?;
            let concrete = gen.subst_args.get(index)?.clone();
            let imp = gen.program.find_impl(&concrete, iface, iargs)?;
            let key = types::method_owner_key(&concrete);
            Some((
                format!("{key}::{}", imp.slot(types::split_forced(method).0)),
                Some(concrete),
            ))
        }
        _ => None,
    }
}

/// `b.m(..)` où `b: Box<X>` et `Box` n'a pas de méthode `m` : le vérificateur a
/// enregistré un déréférencement automatique de la boîte.
pub(super) fn box_autoderef(gen: &FnGen, callee_span: crate::source::Span) -> bool {
    gen.binding_ty(&types::autoderef_key(callee_span)).is_some()
}

/// Receveur d'un appel déréférencé : le pointeur contenu `b.ptr` (de type `*mut X`).
pub(super) fn box_receiver(base: &Expr) -> Expr {
    Expr {
        span: base.span,
        kind: ExprKind::FieldAccess {
            base: Box::new(base.clone()),
            field: crate::ast::Identifier {
                name: "ptr".to_string(),
                span: base.span,
            },
        },
    }
}

/// Type du receveur `b.ptr` : `*mut X` pour `b: Box<X>` (à travers des références).
pub(super) fn box_receiver_ty(recv_ty: &Ty) -> Ty {
    match types::box_inner(recv_ty) {
        Some(inner) => Ty::RawPtr {
            mutable: true,
            inner: Box::new(inner.clone()),
        },
        None => recv_ty.clone(),
    }
}

/// `&dyn I`, `&mut dyn I`, `&&dyn I`… → (interface, arguments, nombre de
/// niveaux de référence). `Vec<&dyn I>::get(i)` rend un `&&dyn I`.
pub(super) fn dyn_target(recv_ty: &Ty) -> Option<(String, Vec<Ty>, usize)> {
    let mut depth = 0;
    let mut ty = recv_ty;
    while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = ty {
        depth += 1;
        ty = inner;
    }
    match ty {
        Ty::Dyn { interface, args } if depth >= 1 => Some((interface.clone(), args.clone(), depth)),
        _ => None,
    }
}

/// Signature (instanciée par les arguments de l'interface) de la méthode
/// `method` de `dyn interface`, et son indice dans la vtable.
pub(super) fn dyn_method_sig(
    program: &Program,
    interface: &str,
    iface_args: &[Ty],
    method: &str,
) -> Option<(usize, FnSig)> {
    let info = program.interfaces.get(interface)?;
    let index = dyn_slot_index(program, interface, method)?;
    let (_, sig, _) = info.methods.iter().find(|(name, _, _)| name == method)?;
    let mut sig = sig.clone();
    sig.params = sig
        .params
        .iter()
        .map(|p| types::instantiate(p, &info.type_params, iface_args))
        .collect();
    sig.ret = types::instantiate(&sig.ret, &info.type_params, iface_args);
    // les méthodes d'`impl` ont toujours un corps et un slot d'exception
    sig.has_body = true;
    sig.is_async = false;
    sig.is_extern = false;
    Some((index, sig))
}

/// `x.m(args)` où `x: &dyn I` : charge le pointeur de fonction dans la vtable
/// et l'appelle avec la donnée, comme `emit_method_call` appelle `Type::m`.
pub(super) fn emit_dyn_method_call(
    recv_expr: &Expr,
    recv_ty: &Ty,
    method: &str,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let Some((interface, iface_args, depth)) = dyn_target(recv_ty) else {
        return Err(CodegenError::new(format!(
            "appel de '{method}' : receveur '{}' non supporté pour un objet-interface",
            recv_ty.display()
        )));
    };
    let method = types::split_forced(method).0;
    let Some((index, sig)) = dyn_method_sig(gen.program, &interface, &iface_args, method) else {
        return Err(CodegenError::new(format!(
            "méthode '{method}' introuvable sur 'dyn {interface}'"
        )));
    };
    let (_, mut fat) = eval_expr(recv_expr, gen)?;
    // `&&dyn I` : la valeur est l'adresse du pointeur gras, que l'on charge
    // (un niveau de plus à chaque `&` supplémentaire)
    for level in (1..depth).rev() {
        let loaded = gen.fresh_var("dyn_deref");
        let ty = if level == 1 { "{ ptr, ptr }" } else { "ptr" };
        let _ = writeln!(gen.out, "  {loaded} = load {ty}, ptr {fat}");
        fat = loaded;
    }
    let data = gen.fresh_var("dyn_self");
    let vtable = gen.fresh_var("dyn_vtable");
    let _ = writeln!(gen.out, "  {data} = extractvalue {{ ptr, ptr }} {fat}, 0");
    let _ = writeln!(gen.out, "  {vtable} = extractvalue {{ ptr, ptr }} {fat}, 1");
    let mut arg_strs = vec![format!("ptr {data}")];
    for (arg, param) in args.iter().zip(sig.params.iter()) {
        gen.expected = Some(param.clone());
        let r = eval_expr(arg, gen);
        gen.expected = None;
        let (t, v) = r?;
        let expected = ty_llvm(param, gen.program)?;
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        null_moved_string(arg, gen);
    }
    let entry = gen.fresh_var("dyn_entry");
    let target = gen.fresh_var("dyn_fn");
    let _ = writeln!(
        gen.out,
        "  {entry} = getelementptr ptr, ptr {vtable}, i64 {index}"
    );
    let _ = writeln!(gen.out, "  {target} = load ptr, ptr {entry}");
    let ret = ty_llvm(&sig.ret, gen.program)?;
    let exception_out = begin_exception_out_call(&sig, gen);
    let mut call_args = arg_strs.join(", ");
    if let Some(slot) = &exception_out {
        call_args = format!("{call_args}, ptr {slot}");
    }
    if ret == LTy::Void {
        let _ = writeln!(gen.out, "  call void {target}({call_args})");
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        return Ok((LTy::Void, String::new()));
    }
    let result = gen.fresh_var("call");
    let _ = writeln!(
        gen.out,
        "  {result} = call {} {target}({call_args})",
        ret.llvm()
    );
    if let Some(slot) = exception_out {
        finish_exception_out_call(&slot, gen)?;
    }
    Ok((ret, result))
}

/// Méthode résolue d'un appel `recv.méthode(args)` : `recv_expr` est le
/// receveur (liaison, champ, indice, résultat d'appel…) et `recv_ty` son type
/// sémantique ; `method` est le slot résolu ; `site` est l'étendue du
/// `callee`, clé de l'instanciation enregistrée par le vérificateur.
pub(super) struct MethodCall<'a> {
    pub(super) recv_expr: &'a Expr,
    pub(super) recv_ty: &'a Ty,
    pub(super) msig: &'a FnSig,
    pub(super) type_name: &'a str,
    pub(super) method: &'a str,
    pub(super) site: crate::source::Span,
}

/// Appel de méthode `recv.méthode(args)` : le receveur devient le 1er
/// argument (`self`).
pub(super) fn emit_method_call(
    call: &MethodCall<'_>,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let MethodCall {
        recv_expr,
        recv_ty,
        msig,
        type_name,
        method,
        site,
    } = *call;
    let llvm_name = method_symbol(type_name, method, msig.is_export);
    // méthode générique : params d'impl liés par le
    // receveur, params propres inférés des arguments
    let inst_args = if msig.type_params.is_empty() {
        Vec::new()
    } else {
        let pre = impl_pre_bound(msig, recv_ty);
        let arg_tys = call_arg_tys(args, gen);
        instance_args(msig, type_args, &arg_tys, &pre, gen, site).ok_or_else(|| {
            CodegenError::new(format!(
                "arguments de type non inférés pour '{}.{}'",
                type_name, method
            ))
        })?
    };
    let self_sem = self_sem_ty(msig, type_name, &inst_args);
    // `&self`/`&mut self` → self passé par pointeur ;
    // `self` → par valeur (auto-déréférencement si le
    // receveur est une référence)
    let self_by_ref = msig.self_ref.is_some();
    let self_lt = if self_by_ref {
        LTy::Ptr
    } else {
        ty_llvm(&self_sem, gen.program)?
    };
    let recv_is_ref = matches!(recv_ty, Ty::Ref { .. } | Ty::RawPtr { .. });
    // `&self` sur une valeur temporaire (`make().len()`) : rangée dans un
    // emplacement le temps de l'appel, puis détruite (le typage garantit que
    // le résultat ne la référence pas)
    let temporary_self = self_by_ref
        && !recv_is_ref
        && !is_place_in(recv_expr, gen)
        && !is_ref_rooted_place(recv_expr, gen);
    let mut temporary: Option<(Ty, LTy, String)> = None;
    let mut arg_strs = Vec::new();
    let all: Vec<&Expr> = std::iter::once(recv_expr).chain(args.iter()).collect();
    for (i, a) in all.iter().enumerate() {
        gen.expected = if i == 0 {
            None
        } else {
            msig.params
                .get(i - 1)
                .map(|p| types::instantiate(p, &msig.type_params, &inst_args))
        };
        let r = if i == 0 && temporary_self {
            let (vt, value) = eval_expr(a, gen)?;
            let slot = gen.fresh_var("tmp_self");
            let _ = writeln!(gen.out, "  {} = alloca {}", slot, vt.llvm());
            let _ = writeln!(gen.out, "  store {} {}, ptr {}", vt.llvm(), value, slot);
            temporary = Some((recv_ty.clone(), vt, slot.clone()));
            Ok((LTy::Ptr, slot))
        } else if i == 0 {
            eval_method_receiver(a, recv_is_ref, self_by_ref, gen)
        } else {
            eval_expr(a, gen)
        };
        gen.expected = None;
        let (t, v) = r?;
        let expected = if i == 0 {
            self_lt.clone()
        } else {
            msig.params
                .get(i - 1)
                .map(|pt| types::instantiate(pt, &msig.type_params, &inst_args))
                .and_then(|pt| ty_llvm(&pt, gen.program).ok())
                .unwrap_or_else(|| t.clone())
        };
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        // le receveur `&self` est emprunté, pas déplacé ;
        // `self` par valeur déplace (sauf auto-déréférencement)
        if i != 0 || (!self_by_ref && !recv_is_ref) {
            null_moved_string(a, gen);
        }
    }
    let ret_sem = types::instantiate(&msig.ret, &msig.type_params, &inst_args);
    let ret = ty_llvm(&ret_sem, gen.program)?;
    let arg_str = arg_strs.join(", ");
    let exception_out = begin_exception_out_call(msig, gen);
    let call_name = if msig.type_params.is_empty() {
        internal_call_name(&llvm_name, msig)
    } else {
        instance_symbol(&llvm_name, &inst_args)
    };
    let call_args = if let Some(slot) = &exception_out {
        format!("{}, ptr {}", arg_str, slot)
    } else {
        arg_str
    };
    let tname = gen.fresh_var("call");
    if ret == LTy::Void {
        let _ = writeln!(gen.out, "  call void @{}({})", call_name, call_args);
        drop_temporary_self(temporary, gen)?;
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        return Ok((LTy::Void, String::new()));
    }
    let _ = writeln!(
        gen.out,
        "  {} = call {} @{}({})",
        tname,
        ret.llvm(),
        call_name,
        call_args
    );
    // détruite avant le test d'exception : libérée sur les deux chemins
    drop_temporary_self(temporary, gen)?;
    if let Some(slot) = exception_out {
        finish_exception_out_call(&slot, gen)?;
    }
    Ok((ret, tname))
}

/// Détruit la valeur temporaire empruntée par `&self` une fois l'appel fini.
fn drop_temporary_self(
    temporary: Option<(Ty, LTy, String)>,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let Some((sem, lty, slot)) = temporary else {
        return Ok(());
    };
    if sem.is_copyable() {
        return Ok(());
    }
    let value = gen.fresh_var("tmp_self_v");
    let _ = writeln!(gen.out, "  {} = load {}, ptr {}", value, lty.llvm(), slot);
    emit_deep_free(&sem, &lty, &value, gen)
}

/// Évalue le receveur `self` : `&self` reçoit l'adresse du receveur (ou la
/// référence elle-même) ; `self` par valeur déréférence une éventuelle référence.
fn eval_method_receiver(
    recv: &Expr,
    recv_is_ref: bool,
    self_by_ref: bool,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if self_by_ref {
        if recv_is_ref {
            // `&&T`, `&&&T`… : une indirection de trop par niveau (la méthode
            // reçoit l'adresse de la valeur) ; une vue `&str` se range dans un
            // emplacement pour devenir l'adresse d'un `string` (même
            // disposition `{ptr, len}`)
            let mut levels: usize = 0;
            let mut base = expr_ty(recv, gen);
            while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = base {
                levels += 1;
                base = *inner;
            }
            let (t, mut v) = eval_expr(recv, gen)?;
            let is_text_view = base == Ty::Str;
            let loads = if is_text_view {
                levels.saturating_sub(2)
            } else {
                levels.saturating_sub(1)
            };
            for _ in 0..loads {
                let next = gen.fresh_var("drecv");
                let _ = writeln!(gen.out, "  {next} = load ptr, ptr {v}");
                v = next;
            }
            if is_text_view && levels == 1 {
                let slot = gen.fresh_var("view_self");
                let _ = writeln!(gen.out, "  {slot} = alloca {}", t.llvm());
                let _ = writeln!(gen.out, "  store {} {v}, ptr {slot}", t.llvm());
                return Ok((LTy::Ptr, slot));
            }
            Ok((t, v))
        } else {
            // adresse du receveur : `ptr` direct
            place_ptr(recv, gen).map(|(_, p, _)| (LTy::Ptr, p))
        }
    } else if recv_is_ref {
        // auto-déréférencement : charge la valeur
        let v = eval_expr(recv, gen)?.1;
        let pointee_sem = match expr_ty(recv, gen) {
            Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
            _ => Ty::Error,
        };
        let pointee = ty_llvm(&pointee_sem, gen.program)?;
        let d = gen.fresh_var("drecv");
        let _ = writeln!(gen.out, "  {} = load {}, ptr {}", d, pointee.llvm(), v);
        Ok((pointee, d))
    } else {
        eval_expr(recv, gen)
    }
}

pub(super) fn eval_future_wait(
    future: &Expr,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let future_sem = expr_ty(future, gen);
    let result_sem = future_sem.as_future().cloned().ok_or_else(|| {
        CodegenError::new(format!(
            "poll attend Future<T>, reçu '{}'",
            future_sem.display()
        ))
    })?;
    let result_ty = ty_llvm(&result_sem, gen.program)?;
    let (future_ty, future_val) = eval_expr(future, gen)?;
    if future_ty != LTy::Ptr {
        return Err(CodegenError::new(
            "la représentation d'une future doit être un pointeur",
        ));
    }
    null_moved_string(future, gen);

    let poll_label = gen.fresh_block("future_poll");
    let pending_label = gen.fresh_block("future_pending");
    let ready_label = gen.fresh_block("future_ready");
    let output_ptr = if result_ty == LTy::Void {
        "null".to_string()
    } else {
        let slot = gen.fresh_var("future_result");
        let _ = writeln!(gen.out, "  {} = alloca {}", slot, result_ty.llvm());
        slot
    };
    let exception_slot = gen.fresh_var("future_exception");
    let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", exception_slot);
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} zeroinitializer, ptr {}",
        exception_slot
    );
    let _ = writeln!(gen.out, "  br label %{}", poll_label);
    let _ = writeln!(gen.out, "{}:", poll_label);
    let poll_slot = gen.fresh_var("future_poll_slot");
    let poll_fn = gen.fresh_var("future_poll_fn");
    let ready = gen.fresh_var("future_is_ready");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {{ ptr, ptr }}, ptr {}, i32 0, i32 {}",
        poll_slot,
        future_val,
        abi::FUTURE_POLL_SLOT
    );
    let _ = writeln!(gen.out, "  {} = load ptr, ptr {}", poll_fn, poll_slot);
    let _ = writeln!(
        gen.out,
        "  {} = call i1 {}(ptr {}, ptr {}, ptr {})",
        ready, poll_fn, future_val, output_ptr, exception_slot
    );
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}",
        ready, ready_label, pending_label
    );
    let _ = writeln!(gen.out, "{}:", pending_label);
    gen.out.push_str("  call void @nova_rt_fiber_yield()\n");
    let _ = writeln!(gen.out, "  br label %{}", poll_label);
    let _ = writeln!(gen.out, "{}:", ready_label);
    let _ = writeln!(gen.out, "  call void @nova_future_drop(ptr {})", future_val);
    gen.out.push_str("  call void @nova_rt_fiber_yield()\n");
    finish_exception_out_call(&exception_slot, gen)?;

    if result_ty == LTy::Void {
        Ok((LTy::Void, String::new()))
    } else {
        let result = gen.fresh_var("future_value");
        let _ = writeln!(
            gen.out,
            "  {} = load {}, ptr {}",
            result,
            result_ty.llvm(),
            output_ptr
        );
        Ok((result_ty, result))
    }
}

pub(super) fn internal_call_name(llvm_name: &str, sig: &FnSig) -> String {
    if sig.is_export && !sig.is_async {
        format!("nova_body_{}", sanitize(llvm_name))
    } else {
        llvm_name.to_string()
    }
}

pub(super) fn begin_exception_out_call(sig: &FnSig, gen: &mut FnGen) -> Option<String> {
    if !sig.has_body || sig.is_async || sig.is_extern {
        return None;
    }
    let slot = gen.fresh_var("call_exc_out");
    let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", slot);
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} zeroinitializer, ptr {}",
        slot
    );
    Some(slot)
}

pub(super) fn finish_exception_out_call(slot: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    let pair = gen.fresh_var("call_exc_pair");
    let tag = gen.fresh_var("call_exc_tag");
    let raised = gen.fresh_var("call_raised");
    let fail_label = gen.fresh_block("call_fail");
    let continue_label = gen.fresh_block("call_continue");
    let _ = writeln!(gen.out, "  {} = load {{ ptr, i64 }}, ptr {}", pair, slot);
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {{ ptr, i64 }} {}, 0",
        tag, pair
    );
    let _ = writeln!(gen.out, "  {} = icmp ne ptr {}, null", raised, tag);
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}\n{}:",
        raised, fail_label, continue_label, fail_label
    );

    let target = gen.unwind.target.clone();
    let drops = gen.unwind.drops.clone();
    if let Some((name, block)) = target {
        let Some((alloca, LTy::ExcPair)) = gen.lookup(&name) else {
            return Err(CodegenError::new(format!(
                "slot d'exception '{}' introuvable",
                name
            )));
        };
        let _ = writeln!(gen.out, "  store {{ ptr, i64 }} {}, ptr {}", pair, alloca);
        for drop in &drops {
            emit_drop_local(drop, gen)?;
        }
        let _ = writeln!(gen.out, "  br label %bb{}\n{}:", block, continue_label);
    } else {
        for drop in &drops {
            emit_drop_local(drop, gen)?;
        }
        let Some(exception_out) = gen.exception_out.clone() else {
            return Err(CodegenError::new(
                "aucune sortie d'exception pour une fonction NOVA",
            ));
        };
        let _ = writeln!(
            gen.out,
            "  store {{ ptr, i64 }} {}, ptr {}",
            pair, exception_out
        );
        if gen.ret_ty == LTy::Void {
            gen.out.push_str("  ret void\n");
        } else {
            let _ = writeln!(gen.out, "  ret {} zeroinitializer", gen.ret_ty.llvm());
        }
        let _ = writeln!(gen.out, "{}:", continue_label);
    }
    Ok(())
}

pub(super) fn emit_free_call(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
    site: crate::source::Span,
) -> Result<(LTy, String), CodegenError> {
    emit_free_call_bound(name, args, type_args, gen, site, &HashMap::new())
}

/// Comme `emit_free_call`, avec des paramètres d'`impl` déjà liés (fonction
/// associée `T::f()` d'un `impl` générique : le type concret de `T` les fixe).
pub(super) fn emit_free_call_bound(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
    site: crate::source::Span,
    pre_bound: &HashMap<String, Ty>,
) -> Result<(LTy, String), CodegenError> {
    let (sig, _is_method, llvm_name) = sig_of(name, gen.program)?;
    // fonction générique : calcul des arguments de type concrets,
    // l'appel vise l'instance monomorphisée
    let inst_args = if sig.type_params.is_empty() {
        Vec::new()
    } else {
        let arg_tys = call_arg_tys(args, gen);
        instance_args(sig, type_args, &arg_tys, pre_bound, gen, site).ok_or_else(|| {
            CodegenError::new(format!("arguments de type non inférés pour '{name}'"))
        })?
    };
    let call_name = if sig.type_params.is_empty() {
        internal_call_name(&llvm_name, sig)
    } else {
        instance_symbol(&llvm_name, &inst_args)
    };
    let mut arg_strs = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let param = sig
            .params
            .get(i)
            .map(|p| types::instantiate(p, &sig.type_params, &inst_args));
        gen.expected = param.clone();
        let r = eval_expr(a, gen);
        gen.expected = None;
        let (t, v) = r?;
        let expected = param
            .and_then(|pt| ty_llvm(&pt, gen.program).ok())
            .unwrap_or(t.clone());
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        null_moved_string(a, gen);
    }
    let ret_sem = types::instantiate(&sig.ret, &sig.type_params, &inst_args);
    let ret = ty_llvm(&ret_sem, gen.program)?;
    let arg_str = arg_strs.join(", ");
    let exception_out = begin_exception_out_call(sig, gen);
    let call_args = if let Some(slot) = &exception_out {
        if arg_str.is_empty() {
            format!("ptr {}", slot)
        } else {
            format!("{}, ptr {}", arg_str, slot)
        }
    } else {
        arg_str
    };
    let t = gen.fresh_var("call");
    if ret == LTy::Void {
        let _ = writeln!(gen.out, "  call void @{}({})", call_name, call_args);
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        Ok((LTy::Void, String::new()))
    } else {
        let _ = writeln!(
            gen.out,
            "  {} = call {} @{}({})",
            t,
            ret.llvm(),
            call_name,
            call_args
        );
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        Ok((ret, t))
    }
}

// ------------------------------------------------------------------
// structs
// ------------------------------------------------------------------
