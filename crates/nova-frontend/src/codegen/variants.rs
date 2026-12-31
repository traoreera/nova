//! `print`, construction et extraction de variantes d'enum, opérateur `?`.

use super::*;

/// Builtin `print(...)` : chaque argument suivi d'un espace, puis '\n'.
/// Dispatch sur le type statique (TypeEnv) ; les flottants f32 sont
/// promus en double pour `%g`, un `char` passe par `@nova_print_char` (UTF-8).
pub(super) fn emit_print(args: &[Expr], gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    // tous les arguments sont évalués avant le premier affichage : un
    // argument qui écrit lui-même (processus enfant, `print` imbriqué dans
    // une fonction) ne s'intercale pas au milieu de la ligne
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        let (t, v) = eval_expr(arg, gen)?;
        values.push((t, v, expr_ty(arg, gen)));
    }
    for (t, v, ty) in values {
        let (t, v, ty) = print_deref(t, v, ty, gen)?;
        match &ty {
            Ty::Bool => {
                let sel = gen.fresh_var("pb");
                let _ = writeln!(
                    gen.out,
                    "  {} = select i1 {}, ptr @.nova_fmt_true, ptr @.nova_fmt_false",
                    sel, v
                );
                let _ = writeln!(
                    gen.out,
                    "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_s, ptr {})",
                    sel
                );
            }
            Ty::Char => {
                let c32 = gen.fresh_var("pc");
                let _ = writeln!(gen.out, "  {} = trunc i64 {} to i32", c32, v);
                let _ = writeln!(gen.out, "  call void @nova_print_char(i32 {})", c32);
            }
            Ty::Int { signed, .. } => {
                let i64 = LTy::Int {
                    bits: 64,
                    signed: *signed,
                };
                let cv = coerce(&v, &t, &i64, gen)?;
                let fmt = if *signed {
                    "@.nova_fmt_i"
                } else {
                    "@.nova_fmt_u"
                };
                let _ = writeln!(
                    gen.out,
                    "  call i32 (ptr, ...) @printf(ptr {}, i64 {})",
                    fmt, cv
                );
            }
            Ty::Float { .. } => {
                let f64 = LTy::Float { bits: 64 };
                let cv = coerce(&v, &t, &f64, gen)?;
                let _ = writeln!(
                    gen.out,
                    "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_f, double {})",
                    cv
                );
            }
            Ty::String | Ty::Str => emit_print_text(&v, &t, gen),
            Ty::Ref { inner, .. } => {
                // &str → texte borné ; référence vers une valeur qui ne
                // s'affiche pas (structure, enum…) → son adresse
                if matches!(&**inner, Ty::Str) {
                    emit_print_text(&v, &t, gen);
                } else {
                    let _ = writeln!(
                        gen.out,
                        "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_p, ptr {})",
                        v
                    );
                }
            }
            Ty::RawPtr { .. } => {
                let _ = writeln!(
                    gen.out,
                    "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_p, ptr {})",
                    v
                );
            }
            Ty::Void => return Err(CodegenError::new("print ne peut pas afficher void")),
            other => {
                return Err(CodegenError::new(format!(
                    "print ne supporte pas le type '{}'",
                    other.display()
                )))
            }
        }
    }
    let _ = writeln!(gen.out, "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_nl)");
    Ok((LTy::Void, String::new()))
}

/// Valeur affichée par `print` (`nova.md` §23.23) : une référence vers un
/// scalaire ou un texte (`&i64`, `&mut bool`, `&string`, `&&f64`…) affiche
/// la valeur pointée, chargée à travers chaque `&` ; `&str` reste une vue
/// texte, et une référence vers un autre type garde son adresse.
fn print_deref(
    mut t: LTy,
    mut v: String,
    mut ty: Ty,
    gen: &mut FnGen,
) -> Result<(LTy, String, Ty), CodegenError> {
    while let Ty::Ref { inner, .. } = &ty {
        if !print_shows_through(inner) {
            break;
        }
        let pointee = ty_llvm(inner, gen.program)?;
        let loaded = gen.fresh_var("pderef");
        let _ = writeln!(gen.out, "  {} = load {}, ptr {}", loaded, pointee.llvm(), v);
        t = pointee;
        v = loaded;
        ty = (**inner).clone();
    }
    Ok((t, v, ty))
}

/// Le pointé d'une référence que `print` affiche par sa valeur.
fn print_shows_through(pointee: &Ty) -> bool {
    match pointee {
        Ty::Bool | Ty::Char | Ty::Int { .. } | Ty::Float { .. } | Ty::String => true,
        Ty::Ref { inner, .. } => print_shows_through(inner),
        _ => false,
    }
}

/// Résout un chemin vers une variante d'enum : `Some`, `Option::Some`,
/// `None`, `Result::Ok`… Renvoie `(enum, variante)` ou `None`.
pub(super) fn variant_ref(path: &crate::ast::Path, gen: &FnGen) -> Option<(String, String)> {
    let segs: Vec<&str> = path.segments.iter().map(|s| s.name.as_str()).collect();
    match segs.len() {
        1 => {
            let name = segs[0];
            let mut found = None;
            for (enum_name, info) in &gen.program.enums {
                if info.variants.iter().any(|(v, _)| v == name) {
                    if found.is_some() {
                        return None; // ambigu : le typage a déjà diagnostiqué
                    }
                    found = Some(enum_name.clone());
                }
            }
            found.map(|e| (e, name.to_string()))
        }
        2 => {
            let (e, v) = (segs[0], segs[1]);
            let info = gen.program.enums.get(e)?;
            info.variants
                .iter()
                .any(|(vn, _)| vn == v)
                .then(|| (e.to_string(), v.to_string()))
        }
        _ => None,
    }
}

/// Infère les arguments de type d'un enum depuis les types des
/// arguments de variante (`Some(5)` → `Option<i64>`…). Les paramètres
/// non inférés restent `Ty::Error` (ty_llvm produira une erreur claire
/// demandant une annotation).
pub(super) fn infer_variant_args(
    enum_name: &str,
    vname: &str,
    arg_tys: &[Ty],
    gen: &FnGen,
) -> Result<Vec<Ty>, CodegenError> {
    let info = gen
        .program
        .enums
        .get(enum_name)
        .ok_or_else(|| CodegenError::new(format!("enum '{}' inconnu", enum_name)))?;
    let (_, payloads) = info
        .variants
        .iter()
        .find(|(v, _)| v == vname)
        .ok_or_else(|| CodegenError::new(format!("variante '{}.{}' inconnue", enum_name, vname)))?;
    if payloads.len() != arg_tys.len() {
        return Err(CodegenError::new(format!(
            "la variante '{}.{}' attend {} argument(s), {} fourni(s)",
            enum_name,
            vname,
            payloads.len(),
            arg_tys.len()
        )));
    }
    let mut map: HashMap<String, Ty> = HashMap::new();
    for (pty, aty) in payloads.iter().zip(arg_tys.iter()) {
        let expected = types::substitute_params(pty.clone(), &info.type_params);
        types::collect_type_params(&expected, aty, &mut map);
    }
    Ok(info
        .type_params
        .iter()
        .map(|p| map.get(p).cloned().unwrap_or(Ty::Error))
        .collect())
}

/// Construit une valeur d'enum : tag + insertvalue des champs payload.
/// `args` = types concrets des paramètres de l'enum ; `vals` = valeurs
/// SSA des champs dans l'ordre des slots de la variante.
pub(super) fn build_variant(
    enum_name: &str,
    vname: &str,
    args: &[Ty],
    vals: &[(LTy, String)],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let layout = enum_layout(enum_name, args, gen.program)?;
    let Some((tag, _, slots)) = layout.variants.iter().find(|(_, n, _)| n == vname) else {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' inconnue",
            enum_name, vname
        )));
    };
    if slots.len() != vals.len() {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' : nombre de champs incorrect",
            enum_name, vname
        )));
    }
    let cur = gen.fresh_var("evar");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
        cur,
        layout.lty.llvm(),
        tag
    );
    let mut result = cur;
    for ((slot_idx, slot_lt, _), (val_ty, val)) in slots.iter().zip(vals.iter()) {
        let v = coerce(val, val_ty, slot_lt, gen)?;
        let next = gen.fresh_var("efld");
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} {}, {} {}, {}",
            next,
            layout.lty.llvm(),
            result,
            slot_lt.llvm(),
            v,
            slot_idx
        );
        result = next;
    }
    Ok((layout.lty, result))
}

/// `Some(x)`, `Ok(v)`, `Enum::Var(a, b)` : évalue les arguments avec le
/// type attendu du champ payload, puis construit tag + payload.
pub(super) fn eval_variant_call(
    enum_name: &str,
    vname: &str,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let info = gen
        .program
        .enums
        .get(enum_name)
        .cloned()
        .ok_or_else(|| CodegenError::new(format!("enum '{}' inconnu", enum_name)))?;
    let payloads = info
        .variants
        .iter()
        .find(|(v, _)| v == vname)
        .map(|(_, p)| p.clone())
        .ok_or_else(|| CodegenError::new(format!("variante '{}.{}' inconnue", enum_name, vname)))?;
    if payloads.len() != args.len() {
        return Err(CodegenError::new(format!(
            "la variante '{}.{}' attend {} argument(s), {} fourni(s)",
            enum_name,
            vname,
            payloads.len(),
            args.len()
        )));
    }
    // arguments de type de l'enum : type attendu si le contexte fournit
    // déjà l'enum instancié, sinon inférence depuis les arguments
    let mut args_ty: Vec<Ty> = match gen.expected.take() {
        Some(Ty::Adt { name, args }) if name == *enum_name => args,
        _ => Vec::new(),
    };
    if args_ty.len() != info.type_params.len() {
        let arg_tys: Vec<Ty> = args.iter().map(|a| expr_ty(a, gen)).collect();
        args_ty = infer_variant_args(enum_name, vname, &arg_tys, gen)?;
    }
    // types concrets des champs payload → indices pour les sous-expressions
    let concrete: Vec<Ty> = payloads
        .iter()
        .map(|p| types::instantiate(p, &info.type_params, &args_ty))
        .collect();
    let mut vals = Vec::with_capacity(args.len());
    for (i, a) in args.iter().enumerate() {
        gen.expected = Some(concrete[i].clone());
        let r = eval_expr(a, gen);
        gen.expected = None;
        let (t, v) = r?;
        vals.push((t, v));
        null_moved_string(a, gen);
    }
    build_variant(enum_name, vname, &args_ty, &vals, gen)
}

/// Variante sans payload utilisée comme valeur : `None`, `Option::None`…
pub(super) fn eval_variant_path(
    enum_name: &str,
    vname: &str,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let info = gen
        .program
        .enums
        .get(enum_name)
        .cloned()
        .ok_or_else(|| CodegenError::new(format!("enum '{}' inconnu", enum_name)))?;
    let payloads = info
        .variants
        .iter()
        .find(|(v, _)| v == vname)
        .map(|(_, p)| p.clone())
        .ok_or_else(|| CodegenError::new(format!("variante '{}.{}' inconnue", enum_name, vname)))?;
    if !payloads.is_empty() {
        return Err(CodegenError::new(format!(
            "la variante '{}.{}' attend des arguments",
            enum_name, vname
        )));
    }
    let args_ty: Vec<Ty> = match gen.expected.take() {
        Some(Ty::Adt { name, args }) if name == *enum_name => args,
        _ => info.type_params.iter().map(|_| Ty::Error).collect(),
    };
    build_variant(enum_name, vname, &args_ty, &[], gen)
}

/// `expr?` : sur `Some`/`Ok` produit le payload ; sur `None`/`Err`
/// retourne immédiatement l'enum du type de retour enrichi.
pub(super) fn eval_question(inner: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let (vty, val) = eval_expr(inner, gen)?;
    let _ = vty;
    let sty = expr_ty(inner, gen);
    let Some((ename, args)) = as_enum(&sty, gen.program) else {
        return Err(CodegenError::new(
            "'?' sur une valeur qui n'est pas un enum",
        ));
    };
    let (ok_name, err_name) = match ename.as_str() {
        "Option" => ("Some", "None"),
        "Result" => ("Ok", "Err"),
        _ => {
            return Err(CodegenError::new(format!(
                "'?' non défini pour '{}'",
                ename
            )))
        }
    };
    let layout = enum_layout(&ename, &args, gen.program)?;
    let find = |n: &str| {
        layout
            .variants
            .iter()
            .find(|(_, vn, _)| vn == n)
            .map(|(t, _, s)| (*t, s.clone()))
    };
    let Some((ok_tag, ok_slots)) = find(ok_name) else {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' manquante",
            ename, ok_name
        )));
    };
    let Some((err_tag, _)) = find(err_name) else {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' manquante",
            ename, err_name
        )));
    };
    if ok_slots.len() != 1 {
        return Err(CodegenError::new(
            "'?' exige une variante de succès à un seul champ",
        ));
    }
    let (ok_slot_idx, ok_slot_lt, _) = ok_slots[0].clone();

    // tag = extractvalue 0
    let tagv = gen.fresh_var("qtag");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, 0",
        tagv,
        layout.lty.llvm(),
        val
    );
    let cmp = gen.fresh_var("qcmp");
    let _ = writeln!(gen.out, "  {} = icmp eq i64 {}, {}", cmp, tagv, ok_tag);
    let ok_b = gen.fresh_block("qok");
    let err_b = gen.fresh_block("qerr");
    let join_b = gen.fresh_block("qjoin");
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}",
        cmp, ok_b, err_b
    );

    // bloc succès : extraire le payload
    let _ = writeln!(gen.out, "{}:", ok_b);
    let payload = gen.fresh_var("qpay");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        payload,
        layout.lty.llvm(),
        val,
        ok_slot_idx
    );
    let _ = writeln!(gen.out, "  br label %{}", join_b);

    // bloc erreur : construire l'enum du type de retour et retourner
    let _ = writeln!(gen.out, "{}:", err_b);
    emit_question_early_return(&ename, err_name, &layout, &val, gen)?;

    // bloc de jointure : le payload est la valeur de l'expression
    let _ = writeln!(gen.out, "{}:", join_b);
    let _ = err_tag;
    Ok((ok_slot_lt, payload))
}

/// Bloc d'erreur de `expr?` : reconstruit la variante d'erreur (`None`/`Err`)
/// dans l'enum du type de retour, payload converti champ à champ, puis `ret`.
fn emit_question_early_return(
    ename: &str,
    err_name: &str,
    layout: &EnumLayout,
    val: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let Some((rename, rargs)) = as_enum(&gen.ret_sem, gen.program) else {
        return Err(CodegenError::new(
            "'?' exige un type de retour Option/Result",
        ));
    };
    if rename != ename {
        return Err(CodegenError::new(format!(
            "'?' : retour '{}' incompatible avec '{}'",
            rename, ename
        )));
    }
    let rlayout = enum_layout(&rename, &rargs, gen.program)?;
    let Some((ret_err_tag, ret_err_slots)) = rlayout
        .variants
        .iter()
        .find(|(_, vn, _)| vn == err_name)
        .map(|(t, _, s)| (*t, s.clone()))
    else {
        return Err(CodegenError::new(format!(
            "variante retour '{}.{}' manquante",
            rename, err_name
        )));
    };
    let inner_err_slots = layout
        .variants
        .iter()
        .find(|(_, vn, _)| vn == err_name)
        .map(|(_, _, s)| s.clone())
        .unwrap_or_default();
    if inner_err_slots.len() != ret_err_slots.len() {
        return Err(CodegenError::new(
            "'?' : payload d'erreur incompatible avec le retour",
        ));
    }
    let rcur = gen.fresh_var("rqret");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
        rcur,
        rlayout.lty.llvm(),
        ret_err_tag
    );
    let mut rresult = rcur;
    for ((inner_idx, _, inner_ty), (ret_idx, ret_lt, _)) in
        inner_err_slots.iter().zip(ret_err_slots.iter())
    {
        let sub = gen.fresh_var("rqpay");
        let _ = writeln!(
            gen.out,
            "  {} = extractvalue {} {}, {}",
            sub,
            layout.lty.llvm(),
            val,
            inner_idx
        );
        let inner_lt = ty_llvm(inner_ty, gen.program)?;
        let subv = coerce(&sub, &inner_lt, ret_lt, gen)?;
        let next = gen.fresh_var("rqfld");
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} {}, {} {}, {}",
            next,
            rlayout.lty.llvm(),
            rresult,
            ret_lt.llvm(),
            subv,
            ret_idx
        );
        rresult = next;
    }
    // le retour anticipé quitte la fonction : les liaisons vivantes sont
    // détruites comme pour un `return`
    for drop in gen.unwind.return_drops.clone() {
        emit_drop_local(&drop, gen)?;
    }
    let _ = writeln!(gen.out, "  ret {} {}", rlayout.lty.llvm(), rresult);
    Ok(())
}
