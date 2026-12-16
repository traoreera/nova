//! Monomorphisation : instances génériques, balayage des appels et des destructeurs à instancier.

use super::*;

/// Arguments de type concrets pour un appel à une signature
/// générique, ou `None` si un paramètre reste non lié. `pre_bound`
/// contient les paramètres d'`impl` déjà fixés par le receveur.
pub(super) fn instance_args(
    sig: &FnSig,
    type_args: &[crate::ast::TypeArg],
    arg_tys: &[Ty],
    pre_bound: &HashMap<String, Ty>,
    gen: &FnGen,
    site: crate::source::Span,
) -> Option<Vec<Ty>> {
    // le vérificateur a vu les types attendus et a lié les littéraux en
    // dernier ; la redécouverte depuis les seuls arguments (`0` → `i32`)
    // n'est qu'un repli
    recorded_instance_args(sig, gen, site)
        .or_else(|| instance_args_from_call(sig, type_args, arg_tys, pre_bound, gen))
}

/// Instanciation résolue par le vérificateur pour l'appel dont le
/// `callee` occupe `site` : couvre les paramètres que les arguments ne
/// déterminent pas (`let v: Vec<i64> = Vec::new()`). Dans une instance
/// monomorphisée, le `TypeEnv` est déjà substitué par `monomorphize`.
pub(super) fn recorded_instance_args(
    sig: &FnSig,
    gen: &FnGen,
    site: crate::source::Span,
) -> Option<Vec<Ty>> {
    match gen.binding_ty(&types::call_inst_key(site))? {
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

pub(super) fn instance_args_from_call(
    sig: &FnSig,
    type_args: &[crate::ast::TypeArg],
    arg_tys: &[Ty],
    pre_bound: &HashMap<String, Ty>,
    gen: &FnGen,
) -> Option<Vec<Ty>> {
    let n_impl = sig.impl_param_count.min(sig.type_params.len());
    let tail = &sig.type_params[n_impl..];
    let mut bound = pre_bound.clone();
    let explicit: Vec<Ty> = type_args
        .iter()
        .filter_map(|a| match a {
            crate::ast::TypeArg::Type(t) => Some(gen.ty_of(t)),
            _ => None,
        })
        .collect();
    if !explicit.is_empty() {
        if explicit.len() != tail.len() {
            return None;
        }
        for (p, t) in tail.iter().zip(explicit.iter()) {
            bound.insert(p.clone(), t.clone());
        }
    }
    if !sig.type_params.iter().all(|p| bound.contains_key(p)) {
        // inférence depuis les types des arguments
        let mut subst: HashMap<String, Ty> = HashMap::new();
        for (arg_ty, param) in arg_tys.iter().zip(sig.params.iter()) {
            let param_form = types::substitute_params(param.clone(), &sig.type_params);
            types::collect_type_params(&param_form, arg_ty, &mut subst);
        }
        for (p, t) in subst {
            bound.entry(p).or_insert(t);
        }
    }
    let args: Vec<Ty> = sig
        .type_params
        .iter()
        .map(|p| bound.get(p).cloned())
        .collect::<Option<Vec<_>>>()?;
    args.iter()
        .all(|t| !t.is_error() && !types::contains_type_param(t))
        .then_some(args)
}

/// Nom du type ADT visé par un receveur (`T`, `&T` ou `*T`), vide sinon.
/// Méthode que `recv.plain(..)` appelle : `(clé du type, slot, signature)`.
/// Le slot est celui que le vérificateur a choisi pour ce site (`@slot` : choix
/// direct ; `@bound` : méthode d'interface via une borne `T: I`, résolue ici
/// parce que le type concret du receveur est enfin connu). À défaut
/// d'enregistrement, l'unique candidate de ce nom.
pub(super) fn resolve_method<'p>(
    gen: &FnGen<'p>,
    callee_span: crate::source::Span,
    recv_ty: &Ty,
    plain: &str,
) -> Option<(String, String, &'p FnSig)> {
    let program: &'p Program = gen.program;
    let type_name = types::method_owner_key(recv_ty);
    if type_name.is_empty() {
        return None;
    }
    let plain = types::split_forced(plain).0;
    if let Some(Ty::Adt { name, args }) = gen.binding_ty(&types::call_slot_key(callee_span)) {
        match (name.as_str(), args.first()) {
            ("@slot", Some(Ty::Adt { name: slot, .. })) => {
                let sig = program.methods.get(&(type_name.clone(), slot.clone()))?;
                return Some((type_name, slot.clone(), sig));
            }
            ("@bound", Some(Ty::Adt { name: iface, args })) => {
                let mut concrete = recv_ty;
                while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = concrete {
                    concrete = inner;
                }
                if let Some(imp) = program.find_impl(concrete, iface, args) {
                    let slot = imp.slot(plain);
                    if let Some(sig) = program.methods.get(&(type_name.clone(), slot.clone())) {
                        return Some((type_name, slot, sig));
                    }
                }
            }
            _ => {}
        }
    }
    program
        .lookup_method(&type_name, plain)
        .map(|(slot, sig)| (type_name.clone(), slot.clone(), sig))
}

/// Lie les paramètres de type de l'`impl` d'une méthode au type
/// concret du receveur (`self_form` de la signature).
pub(super) fn impl_pre_bound(sig: &FnSig, recv_ty: &Ty) -> HashMap<String, Ty> {
    let mut bound = HashMap::new();
    let n_impl = sig.impl_param_count.min(sig.type_params.len());
    if n_impl == 0 {
        return bound;
    }
    let impl_params = &sig.type_params[..n_impl];
    if let Some(form) = &sig.self_form {
        let inner = match recv_ty {
            Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => &**inner,
            other => other,
        };
        let param_form = types::substitute_params(form.clone(), impl_params);
        types::collect_type_params(&param_form, inner, &mut bound);
    }
    bound
}

/// Type des arguments d'appel pour la monomorphisation.
pub(super) fn call_arg_tys(args: &[Expr], gen: &FnGen) -> Vec<Ty> {
    args.iter().map(|a| expr_ty(a, gen)).collect()
}

/// Inspecte un appel et enfile l'instance générique nécessaire.
pub(super) fn scan_call(
    callee: &Expr,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
    pending: &mut Vec<(String, Vec<Ty>)>,
    done: &HashSet<String>,
) -> Result<(), CodegenError> {
    // `base.méthode(...)` : instance générique de la méthode du receveur
    if let ExprKind::FieldAccess { base, field } = &callee.kind {
        let mut recv_ty = expr_ty(base, gen);
        if box_autoderef(gen, callee.span) {
            recv_ty = box_receiver_ty(&recv_ty);
        }
        let Some((type_name, slot, msig)) = resolve_method(gen, callee.span, &recv_ty, &field.name)
        else {
            return Ok(());
        };
        if msig.type_params.is_empty() {
            return Ok(());
        }
        let pre = impl_pre_bound(msig, &recv_ty);
        let arg_tys = call_arg_tys(args, gen);
        if let Some(iargs) = instance_args(msig, type_args, &arg_tys, &pre, gen, callee.span) {
            let orig = format!("{type_name}::{slot}");
            let mir = instance_mir_name(&orig, &iargs);
            if !done.contains(&mir) {
                pending.push((orig, iargs));
            }
        }
        return Ok(());
    }
    let ExprKind::Path(path) = &callee.kind else {
        return Ok(());
    };
    let segs: Vec<&str> = path.segments.iter().map(|s| s.name.as_str()).collect();
    let mut free_name: Option<String> = None;
    let mut sig_ref: Option<&FnSig> = None;
    let mut pre_bound = HashMap::new();
    if segs.len() == 2 {
        let recv_ty = gen.sem_ty(segs[0]);
        let is_method = recv_ty.is_some();
        if is_method {
            let mut recv_ty = recv_ty.unwrap_or(Ty::Error);
            if box_autoderef(gen, callee.span) {
                recv_ty = box_receiver_ty(&recv_ty);
            }
            if let Some((type_name, slot, msig)) =
                resolve_method(gen, callee.span, &recv_ty, segs[1])
            {
                sig_ref = Some(msig);
                pre_bound = impl_pre_bound(msig, &recv_ty);
                free_name = Some(format!("{type_name}::{slot}"));
            }
        }
        if sig_ref.is_none() {
            // fonction associée d'une interface : `Type::f()` ou `T::f()`
            if let Some((name, concrete)) = static_call_target(gen, callee.span, segs[0], segs[1]) {
                if let Ok((sig, _, _)) = sig_of(&name, gen.program) {
                    if let Some(c) = &concrete {
                        pre_bound = impl_pre_bound(sig, c);
                    }
                    sig_ref = Some(sig);
                    free_name = Some(name);
                }
            }
        }
        if sig_ref.is_none() {
            // fonction qualifiée `A::f` ou méthode statique `Type::m`
            // (`sig_of` couvre les deux tables)
            let joined = segs.join("::");
            if let Ok((sig, _, _)) = sig_of(&joined, gen.program) {
                sig_ref = Some(sig);
                free_name = Some(joined);
            }
        }
    } else if segs.len() == 1 {
        let name = segs[0];
        // les builtins sans signature utilisateur sont ignorés
        // (même règle que `eval_call` : une fn utilisateur prime)
        let builtin = matches!(name, "try_as" | "spawn" | "block_on" | "print")
            && !gen.program.functions.contains_key(name);
        if !builtin {
            if let Some(sig) = gen.program.functions.get(name) {
                sig_ref = Some(sig);
                free_name = Some(name.to_string());
            }
        }
    }
    let (Some(orig), Some(sig)) = (free_name, sig_ref) else {
        return Ok(());
    };
    if sig.type_params.is_empty() {
        return Ok(());
    }
    let arg_tys = call_arg_tys(args, gen);
    if let Some(iargs) = instance_args(sig, type_args, &arg_tys, &pre_bound, gen, callee.span) {
        let mir = instance_mir_name(&orig, &iargs);
        if !done.contains(&mir) {
            pending.push((orig, iargs));
        }
    }
    Ok(())
}

/// Parcourt les expressions MIR à la recherche d'appels génériques.
pub(super) fn scan_expr(
    expr: &Expr,
    gen: &FnGen,
    pending: &mut Vec<(String, Vec<Ty>)>,
    done: &HashSet<String>,
) -> Result<(), CodegenError> {
    // coercion `&T → &dyn I` : la vtable référence les méthodes de l'impl, qui
    // doivent exister (instances d'un `impl` générique)
    if let Some(Ty::Adt { name, args }) = gen.binding_ty(&types::coerce_key(expr.span)) {
        if (name == "@dyn" || name == "@dynbox") && args.len() == 2 {
            // le destructeur du type concret est appelé par la vtable
            let mut seen = Vec::new();
            queue_drop_instances(&args[0], gen.program, pending, &mut seen);
            if let Ty::Dyn {
                interface,
                args: iface_args,
            } = &args[1]
            {
                for (orig, inst, _) in vtable_methods(gen.program, &args[0], interface, iface_args)?
                {
                    if !inst.is_empty() && !done.contains(&instance_mir_name(&orig, &inst)) {
                        pending.push((orig, inst));
                    }
                }
            }
        }
    }
    match &expr.kind {
        ExprKind::Call {
            callee,
            args,
            type_args,
        } => {
            scan_call(callee, args, type_args, gen, pending, done)?;
            match &callee.kind {
                ExprKind::Path(_) => {}
                ExprKind::FieldAccess { base, .. } => scan_expr(base, gen, pending, done)?,
                // appel indirect `(*v.get(0))(x)`, `table[i](x)`, `pick(c)(x)` : le
                // callee est lui-même une expression qui peut appeler des génériques
                other => scan_expr(
                    &Expr {
                        span: callee.span,
                        kind: other.clone(),
                    },
                    gen,
                    pending,
                    done,
                )?,
            }
            for a in args {
                scan_expr(a, gen, pending, done)?;
            }
        }
        ExprKind::FieldAccess { base, .. } => scan_expr(base, gen, pending, done)?,
        ExprKind::Index { base, index } => {
            scan_expr(base, gen, pending, done)?;
            scan_expr(index, gen, pending, done)?;
        }
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Paren(inner)
        | ExprKind::Try { expr: inner, .. }
        | ExprKind::Await { expr: inner, .. }
        | ExprKind::Borrow { expr: inner, .. }
        | ExprKind::Cast { expr: inner, .. } => scan_expr(inner, gen, pending, done)?,
        ExprKind::Binary { left, right, .. } => {
            scan_expr(left, gen, pending, done)?;
            scan_expr(right, gen, pending, done)?;
        }
        ExprKind::ArrayLiteral { elements } => {
            for e in elements {
                scan_expr(e, gen, pending, done)?;
            }
        }
        ExprKind::StructLiteral { fields, .. } => {
            for f in fields {
                scan_expr(&f.value, gen, pending, done)?;
            }
        }
        // fonction générique prise comme valeur : son instance doit exister
        ExprKind::Path(path) => {
            if let Some((joined, _)) = function_value(path, gen) {
                if let Some(sig) = gen.program.functions.get(&joined) {
                    if !sig.type_params.is_empty() {
                        if let Some(inst) = function_value_instance(path, sig, gen) {
                            if !done.contains(&instance_mir_name(&joined, &inst)) {
                                pending.push((joined, inst));
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Pré-remplit `sem_vars` (types des temporaires MIR `match_N`…)
/// dans l'ordre des blocs, puis collecte les appels génériques.
/// Enfile les instances `Type::drop` des types détruits implicitement
/// par une valeur de type `ty` : le destructeur utilisateur n'apparaît
/// pas dans le MIR, la monomorphisation doit le découvrir ici. Les
/// sous-types stockés par valeur (champs, payloads, args de génériques,
/// éléments de tableau) sont parcourus récursivement.
pub(super) fn queue_drop_instances(
    ty: &Ty,
    program: &Program,
    pending: &mut Vec<(String, Vec<Ty>)>,
    seen: &mut Vec<(String, Vec<Ty>)>,
) {
    match ty {
        Ty::Array { elem, .. } => queue_drop_instances(elem, program, pending, seen),
        Ty::Adt { name, args } => {
            if let Some(msig) = program.methods.get(&(name.clone(), "drop".to_string())) {
                if !msig.type_params.is_empty() {
                    let bound = impl_pre_bound(msig, ty);
                    if let Some(inst) = msig
                        .type_params
                        .iter()
                        .map(|p| bound.get(p).cloned())
                        .collect::<Option<Vec<_>>>()
                    {
                        if inst
                            .iter()
                            .all(|t| !t.is_error() && !types::contains_type_param(t))
                        {
                            pending.push((format!("{name}::drop"), inst));
                        }
                    }
                }
            }
            if seen.iter().any(|(n, a)| n == name && a == args) {
                return;
            }
            seen.push((name.clone(), args.clone()));
            for arg in args {
                queue_drop_instances(arg, program, pending, seen);
            }
            let children: Vec<Ty> = if let Some(info) = program.structs.get(name) {
                info.fields
                    .iter()
                    .map(|(_, fty)| types::instantiate(fty, &info.type_params, args))
                    .collect()
            } else if let Some(info) = program.enums.get(name) {
                info.variants
                    .iter()
                    .flat_map(|(_, payloads)| payloads.iter())
                    .map(|pty| types::instantiate(pty, &info.type_params, args))
                    .collect()
            } else {
                Vec::new()
            };
            for child in &children {
                queue_drop_instances(child, program, pending, seen);
            }
            seen.pop();
        }
        _ => {}
    }
}

pub(super) fn scan_function_calls(
    function: &MirFunction,
    env_map: &HashMap<String, Ty>,
    program: &Program,
    subst_params: &[String],
    subst_args: &[Ty],
    pending: &mut Vec<(String, Vec<Ty>)>,
    done: &HashSet<String>,
) -> Result<(), CodegenError> {
    let mut shared = GenShared::default();
    let mut gen = FnGen {
        program,
        fn_env: Some(env_map),
        out: String::new(),
        deferred: Vec::new(),
        deferred_n: 0,
        vars: HashMap::new(),
        sem_vars: HashMap::new(),
        ret_ty: LTy::Void,
        ret_sem: Ty::Void,
        expected: None,
        subst_params: subst_params.to_vec(),
        subst_args: subst_args.to_vec(),
        unwind: UnwindContext::default(),
        drop_flags: HashMap::new(),
        exception_out: None,
        globals: Vec::new(),
        shared: &mut shared,
    };
    for block in &function.blocks {
        if !block.alive {
            continue;
        }
        for stmt in &block.statements {
            match stmt {
                MirStatement::LetReturn { name, value } => {
                    let ty = expr_ty(value, &gen);
                    gen.sem_vars.insert(name.clone(), ty);
                }
                MirStatement::Let { name, value } => {
                    let ty = env_map
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| expr_ty(value, &gen));
                    gen.sem_vars.insert(name.clone(), ty);
                }
                MirStatement::LetVariant {
                    name,
                    subject,
                    variant,
                    field,
                } => {
                    let sty = gen.sem_ty(subject).unwrap_or(Ty::Error);
                    let slot_ty = variant_slot_ty(&sty, variant, *field, program);
                    gen.sem_vars.insert(name.clone(), slot_ty);
                }
                MirStatement::LetVariantRef {
                    name,
                    subject,
                    variant,
                    field,
                } => {
                    // sujet `&Enum` / `&mut Enum` : la liaison est `&Champ`
                    let ty = match gen.sem_ty(subject) {
                        Some(Ty::Ref { mutable, inner }) => Ty::Ref {
                            mutable,
                            inner: Box::new(variant_slot_ty(&inner, variant, *field, program)),
                        },
                        _ => Ty::Error,
                    };
                    gen.sem_vars.insert(name.clone(), ty);
                }
                _ => {}
            }
        }
    }
    // Toute liaison peut être détruite sur le chemin de propagation d'une
    // exception, que le codegen génère sans `Drop` MIR : sa valeur peut
    // avoir été déplacée (retournée) sur le chemin normal, et son
    // destructeur n'apparaître nulle part ailleurs. On instancie donc les
    // destructeurs de tous les types liés. (Les clés `@…` du TypeEnv ne
    // sont pas des liaisons.)
    // dans l'ordre des noms : l'ordre des instances enfilées fixe celui des
    // fonctions émises, que l'ordre d'une table de hachage rendrait variable
    let mut bound_tys: Vec<(&String, &Ty)> = env_map.iter().collect();
    bound_tys.sort_by(|a, b| a.0.cmp(b.0));
    let mut temporaries: Vec<(&String, &Ty)> = gen.sem_vars.iter().collect();
    temporaries.sort_by(|a, b| a.0.cmp(b.0));
    for (name, ty) in bound_tys.into_iter().chain(temporaries) {
        if !name.starts_with('@') && !ty.is_error() {
            let mut seen = Vec::new();
            queue_drop_instances(ty, program, pending, &mut seen);
        }
    }
    for block in &function.blocks {
        for stmt in &block.statements {
            match stmt {
                MirStatement::Let { value, .. } => {
                    scan_expr(value, &gen, pending, done)?;
                }
                MirStatement::Assign { target, value } => {
                    scan_expr(target, &gen, pending, done)?;
                    scan_expr(value, &gen, pending, done)?;
                    // l'ancienne valeur du cible est détruite : ses
                    // destructeurs imbriqués doivent aussi être instanciés
                    let ty = expr_ty(target, &gen);
                    if !ty.is_error() {
                        let mut seen = Vec::new();
                        queue_drop_instances(&ty, program, pending, &mut seen);
                    }
                }
                MirStatement::Eval(expr)
                | MirStatement::LetExc { value: expr, .. }
                | MirStatement::LetReturn { value: expr, .. } => {
                    scan_expr(expr, &gen, pending, done)?;
                }
                MirStatement::Drop { name } => {
                    if let Some(ty) = gen.sem_ty(name) {
                        let mut seen = Vec::new();
                        queue_drop_instances(&ty, program, pending, &mut seen);
                    }
                }
                _ => {}
            }
        }
        match &block.terminator {
            Terminator::Branch { condition, .. } => {
                scan_expr(condition, &gen, pending, done)?;
            }
            Terminator::Return { value: Some(value) } | Terminator::Raise { value } => {
                scan_expr(value, &gen, pending, done)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Crée les instances monomorphisées des fonctions génériques
/// appelées depuis les fonctions concrètes (et récursivement depuis
/// les instances). Retourne la table nom MIR → instance.
pub(super) fn monomorphize(
    functions: &mut Vec<MirFunction>,
    env: &mut TypeEnv,
    program: &Program,
) -> Result<HashMap<String, Instance>, CodegenError> {
    let mut instances = HashMap::new();
    let mut pending: Vec<(String, Vec<Ty>)> = Vec::new();
    let mut done: HashSet<String> = HashSet::new();
    // graines : toutes les fonctions non génériques du module
    for f in functions.iter() {
        let Ok((sig, _, _)) = sig_of(&f.name, program) else {
            continue;
        };
        if !sig.type_params.is_empty() {
            continue;
        }
        let Some(env_map) = env.get(&f.name) else {
            continue;
        };
        scan_function_calls(f, env_map, program, &[], &[], &mut pending, &done)?;
    }
    while let Some((orig, args)) = pending.pop() {
        let mir_name = instance_mir_name(&orig, &args);
        if !done.insert(mir_name.clone()) {
            continue;
        }
        let (sig, _, _) = sig_of(&orig, program)?;
        let Some(template) = functions.iter().find(|f| f.name == orig).cloned() else {
            return Err(CodegenError {
                message: format!("gabarit MIR introuvable pour '{orig}'"),
            });
        };
        let mut inst_fn = template;
        inst_fn.name = mir_name.clone();
        // TypeEnv de l'instance : mêmes liaisons, types substitués
        let mut ienv = HashMap::new();
        if let Some(orig_env) = env.get(&orig) {
            for (k, v) in orig_env {
                ienv.insert(k.clone(), types::instantiate(v, &sig.type_params, &args));
            }
        }
        env.insert(mir_name.clone(), ienv);
        instances.insert(
            mir_name.clone(),
            Instance {
                orig: orig.clone(),
                args: args.clone(),
            },
        );
        // le corps de l'instance peut appeler d'autres génériques
        let env_map = env.get(&mir_name).cloned().unwrap_or_default();
        scan_function_calls(
            &inst_fn,
            &env_map,
            program,
            &sig.type_params,
            &args,
            &mut pending,
            &done,
        )?;
        functions.push(inst_fn);
    }
    Ok(instances)
}

/// Signature effective d'une fonction MIR : libre ou méthode.
/// Retourne (sig, est_méthode, nom LLVM).
pub(super) fn sig_of<'a>(
    name: &str,
    program: &'a Program,
) -> Result<(&'a FnSig, bool, String), CodegenError> {
    if let Some(sig) = program.functions.get(name) {
        let llvm_name = if sig.is_extern || sig.is_export {
            name.rsplit("::").next().unwrap_or(name).to_string()
        } else {
            function_symbol(name)
        };
        return Ok((sig, false, llvm_name));
    }
    // méthode : nom MIR « Type::méthode »
    if let Some((type_name, method)) = name.rsplit_once("::") {
        if let Some(sig) = program
            .methods
            .get(&(type_name.to_string(), method.to_string()))
        {
            let llvm_name = method_symbol(type_name, method, sig.is_export);
            return Ok((sig, true, llvm_name));
        }
    }
    Err(CodegenError {
        message: format!("signature introuvable pour '{name}'"),
    })
}

/// Symbole LLVM d'une fonction NOVA ordinaire. Le préfixe `nova.` (un `.`
/// est impossible dans un identifiant C) sépare les fonctions NOVA des
/// symboles C : une fonction `sin` ou `strlen` du programme ne heurte ni
/// libm ni la libc. `@extern`/`@export` gardent leur nom C nu.
pub(super) fn function_symbol(name: &str) -> String {
    format!("nova.{}", sanitize(name))
}

/// Symbole LLVM d'une méthode `Type::méthode` : même espace que
/// [`function_symbol`], sauf une méthode `@export("C")`, appelée par le C
/// sous le nom `Type_méthode` que lui donne `nova header`.
pub(super) fn method_symbol(type_name: &str, method: &str, exported: bool) -> String {
    let base = format!("{}_{}", sanitize(type_name), sanitize(method));
    if exported {
        base
    } else {
        format!("nova.{base}")
    }
}

/// Radical d'un symbole pour en dériver d'autres (`nova_async_body_…`) :
/// sans le préfixe `nova.` de [`function_symbol`].
pub(super) fn symbol_stem(llvm_name: &str) -> String {
    sanitize(llvm_name.strip_prefix("nova.").unwrap_or(llvm_name))
}

pub(super) fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Une instance monomorphisée : fonction générique instanciée avec
/// des arguments de type concrets.
pub(crate) struct Instance {
    /// nom de la fonction générique d'origine (ou `Type::méthode`)
    pub orig: String,
    /// arguments de type concrets, alignés sur `sig.type_params`
    pub args: Vec<Ty>,
}

/// Nom MIR d'une instance : `id#i64`, `Box::get#i64`…
pub(super) fn instance_mir_name(orig: &str, args: &[Ty]) -> String {
    format!("{}#{}", orig, instance_argsig(args))
}

pub(super) fn instance_argsig(args: &[Ty]) -> String {
    args.iter()
        .map(|t| t.display())
        .collect::<Vec<_>>()
        .join(",")
}

/// Symbole LLVM d'une instance : `id_i64`, `Box_get_i64`…
pub(super) fn instance_symbol(base_llvm: &str, args: &[Ty]) -> String {
    format!("{}_{}", base_llvm, sanitize(&instance_argsig(args)))
}

/// Type `self` concret d'une méthode : `self_form` de l'`impl`
/// instancié par les arguments de l'instance.
pub(super) fn self_sem_ty(sig: &FnSig, type_name: &str, inst_args: &[Ty]) -> Ty {
    let impl_params = &sig.type_params[..sig.impl_param_count.min(sig.type_params.len())];
    match &sig.self_form {
        Some(form) => {
            let param_form = types::substitute_params(form.clone(), impl_params);
            types::instantiate(&param_form, &sig.type_params, inst_args)
        }
        None => Ty::Adt {
            name: type_name.to_string(),
            args: Vec::new(),
        },
    }
}

/// Type sémantique du champ `field` de la variante `variant` d'un enum.
pub(super) fn variant_slot_ty(sty: &Ty, variant: &str, field: usize, program: &Program) -> Ty {
    as_enum(sty, program)
        .and_then(|(e, a)| enum_layout(&e, &a, program).ok())
        .and_then(|layout| {
            layout
                .variants
                .iter()
                .find(|(_, vn, _)| vn == variant)
                .and_then(|(_, _, slots)| slots.get(field))
                .map(|s| s.2.clone())
        })
        .unwrap_or(Ty::Error)
}
