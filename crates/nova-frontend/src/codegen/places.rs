//! Tableaux, emplacements (`place_ptr`), littéraux de struct et accès aux champs.

use super::*;

pub(super) fn struct_info<'a>(
    name: &str,
    program: &'a Program,
) -> Result<&'a crate::resolve::StructInfo, CodegenError> {
    program
        .structs
        .get(name)
        .ok_or_else(|| CodegenError::new(format!("struct '{}' introuvable", name)))
}

/// Littéral `[e0, e1, …]` : `[N x T]` construit par insertvalue.
pub(super) fn eval_array_literal(
    elements: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if elements.is_empty() {
        return Err(CodegenError::new(
            "tableau vide : annotation de type requise",
        ));
    }
    let n = elements.len() as u64;
    // indice de type attendu : `[Option<i64>; 2]` → chaque élément Option<i64>
    let elem_hint = match gen.expected.take() {
        Some(Ty::Array { elem, .. }) => Some(*elem),
        other => {
            gen.expected = other;
            None
        }
    };
    // type élément = type LLVM du premier élément
    let (elem_lt, first) = {
        gen.expected = elem_hint.clone();
        let r = eval_expr(&elements[0], gen);
        gen.expected = None;
        let (t, v) = r?;
        (t, Some(v))
    };
    let arr = LTy::Array(n, Box::new(elem_lt.clone()));
    let mut result = String::new();
    // insertvalue [N x T] undef, T v, i
    let mut cur = "undef".to_string();
    for (i, el) in elements.iter().enumerate() {
        let v = if i == 0 {
            first.clone().unwrap()
        } else {
            gen.expected = elem_hint.clone();
            let r = eval_expr(el, gen);
            gen.expected = None;
            let (t, v) = r?;
            coerce(&v, &t, &elem_lt, gen)?
        };
        let next = gen.fresh_var("arr");
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} {}, {} {}, {}",
            next,
            arr.llvm(),
            cur,
            elem_lt.llvm(),
            v,
            i
        );
        cur = next;
        result = cur.clone();
    }
    let _ = result;
    Ok((arr, cur))
}

/// `base[index]` : GEP sur l'allocation du tableau + check de bornes.
/// Le base `Path` utilise directement son alloca ; sinon la valeur
/// est rangée dans un alloca temporaire.
pub(super) fn eval_index(
    base: &Expr,
    index: &Expr,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (ptr, arr) = array_place(base, gen)?;
    let LTy::Array(n, ref elem) = arr else {
        return Err(CodegenError::new("indexation sur un non-tableau"));
    };
    let (ity, ival) = eval_expr(index, gen)?;
    let i64t = LTy::Int {
        bits: 64,
        signed: true,
    };
    let iv = coerce(&ival, &ity, &i64t, gen)?;
    // check : indice non signé < N (négatif → huge → trap)
    let _ = writeln!(
        gen.out,
        "  call void @nova_rt_bounds(i64 {}, i64 {})",
        iv, n
    );
    let slot = gen.fresh_var("aidx");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i64 0, i64 {}",
        slot,
        arr.llvm(),
        ptr,
        iv
    );
    let t = gen.fresh_var("aval");
    let _ = writeln!(
        gen.out,
        "  {} = load {}, {} {}",
        t,
        elem.llvm(),
        ptr_ty(elem),
        slot
    );
    Ok(((**elem).clone(), t))
}

/// Adresse d'un tableau : alloca de la liaison, ou alloca temporaire
/// recevant la valeur évaluée.
pub(super) fn array_place(base: &Expr, gen: &mut FnGen) -> Result<(String, LTy), CodegenError> {
    if let ExprKind::Path(path) = &base.kind {
        if path.segments.len() == 1 {
            let name = &path.segments[0].name;
            if let Some((alloca, ty)) = gen.lookup(name) {
                if matches!(ty, LTy::Array(..)) {
                    return Ok((alloca, ty));
                }
            }
        }
    }
    let (t, v) = eval_expr(base, gen)?;
    if !matches!(t, LTy::Array(..)) {
        return Err(CodegenError::new("indexation sur un non-tableau"));
    }
    let alloca = gen.fresh_var("arrtmp");
    let _ = writeln!(gen.out, "  {} = alloca {}", alloca, t.llvm());
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        t.llvm(),
        v,
        ptr_ty(&t),
        alloca
    );
    Ok((alloca, t))
}

// ------------------------------------------------------------------
// emplacements et références (`&`, `&mut`, `*`)
// ------------------------------------------------------------------

/// Avance `(lty, ptr, sem)` à travers un champ de struct :
/// déréférence les références intermédiaires puis GEP sur le champ.
pub(super) fn place_field_step(
    lty: &mut LTy,
    ptr: &mut String,
    sem: &mut Ty,
    field: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    // `p.f` avec `p: &S` (ou `&&S`) : charger le pointeur puis le
    // contenu pointé jusqu'au porteur de la struct
    #[allow(clippy::while_let_loop)] // `while let` emprunterait `sem`
    loop {
        let inner = match &*sem {
            Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => (**inner).clone(),
            _ => break,
        };
        let pointee = ty_llvm(&inner, gen.program)?;
        if matches!(inner, Ty::Str) {
            return Err(CodegenError::new(format!(
                "accès à un champ à travers '{}' non supporté",
                inner.display()
            )));
        }
        // charger la référence : la valeur stockée EST l'adresse
        // de l'objet — c'est elle qu'on veut pour le GEP suivant
        let dl = gen.fresh_var("pderef");
        let _ = writeln!(gen.out, "  {} = load ptr, ptr {}", dl, *ptr);
        *ptr = dl;
        *lty = pointee;
        *sem = inner;
    }
    let (adt, adt_args) = match sem {
        Ty::Adt { name, args } => (name.clone(), args.clone()),
        _ => {
            return Err(CodegenError::new(format!(
                "champ '{}' sur un non-struct",
                field
            )))
        }
    };
    let info = gen
        .program
        .structs
        .get(&adt)
        .ok_or_else(|| CodegenError::new(format!("type '{}' inconnu", adt)))?;
    let idx = info
        .fields
        .iter()
        .position(|(n, _)| n == field)
        .ok_or_else(|| CodegenError::new(format!("champ '{}' inconnu sur '{}'", field, adt)))?;
    let container = lty.llvm();
    let LTy::Struct(fields) = &*lty else {
        return Err(CodegenError::new("accès à un champ sur un non-struct"));
    };
    let next_lty = fields
        .get(idx)
        .cloned()
        .ok_or_else(|| CodegenError::new("index de champ hors limites"))?;
    // le type déclaré du champ (`L`) devient celui de l'instance (`User`)
    let next_sem = types::instantiate(&info.fields[idx].1, &info.type_params, &adt_args);
    let slot = gen.fresh_var("pfld");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i32 0, i32 {}",
        slot, container, *ptr, idx
    );
    *ptr = slot;
    *lty = next_lty;
    *sem = next_sem;
    Ok(())
}

/// Type (une référence) que le typage a enregistré pour l'appel `expr` quand
/// il sert de base à un accès de champ (`types::call_ref_key`).
pub(super) fn call_ref_ty(expr: &Expr, gen: &FnGen) -> Option<Ty> {
    gen.sem_ty(&types::call_ref_key(expr.span))
}

/// `f().a.b` où `f()` rend une référence : emplacement atteint à travers elle,
/// que l'appel de méthode emprunte sur place plutôt que de le copier.
pub(super) fn is_ref_rooted_place(expr: &Expr, gen: &FnGen) -> bool {
    match &expr.kind {
        ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => match &base.kind {
            ExprKind::Call { .. } => call_ref_ty(base, gen).is_some(),
            _ => is_ref_rooted_place(base, gen),
        },
        ExprKind::Paren(inner) => is_ref_rooted_place(inner, gen),
        _ => false,
    }
}

/// Pointeur vers l'emplacement désigné par `expr` :
/// `(LTy du contenu, pointeur SSA, Ty sémantique du contenu)`.
/// Utilisé pour `&`/`&mut`, les cibles d'affectation et `*p`.
pub(super) fn place_ptr(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String, Ty), CodegenError> {
    match &expr.kind {
        ExprKind::Paren(inner) => place_ptr(inner, gen),
        // appel qui rend une référence, base d'un accès (`v.get_mut(i).champ`) :
        // la référence est rangée dans un emplacement, que `place_field_step`
        // charge puis suit comme celle d'une liaison de type `&T`
        ExprKind::Call { .. } if call_ref_ty(expr, gen).is_some() => {
            let sem = call_ref_ty(expr, gen).unwrap_or(Ty::Error);
            gen.expected = None;
            let (lty, val) = eval_expr(expr, gen)?;
            let slot = gen.fresh_var("rref");
            let _ = writeln!(gen.out, "  {} = alloca {}", slot, lty.llvm());
            let _ = writeln!(gen.out, "  store {} {}, ptr {}", lty.llvm(), val, slot);
            Ok((lty, slot, sem))
        }
        ExprKind::Path(path) => {
            let name = &path.segments[0].name;
            let Some((alloca, lty)) = gen.lookup(name) else {
                return Err(CodegenError::new(format!("emplacement '{}' inconnu", name)));
            };
            let mut sem = gen.sem_ty(name).unwrap_or(Ty::Error);
            let mut cur_lty = lty;
            let mut cur_ptr = alloca;
            for seg in path.segments.iter().skip(1) {
                place_field_step(&mut cur_lty, &mut cur_ptr, &mut sem, &seg.name, gen)?;
            }
            Ok((cur_lty, cur_ptr, sem))
        }
        ExprKind::FieldAccess { base, field } => {
            let (mut lty, mut ptr, mut sem) = place_ptr(base, gen)?;
            place_field_step(&mut lty, &mut ptr, &mut sem, &field.name, gen)?;
            Ok((lty, ptr, sem))
        }
        ExprKind::Index { base, index } => {
            let (mut lty, mut ptr, mut sem) = place_ptr(base, gen)?;
            // auto-déréférencement : `p[i]` n'est pas typé, mais
            // `(*p)[i]` passe par Deref — par sécurité on déréférence
            // aussi les références portées par la base
            while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = &sem {
                let pointee = ty_llvm(inner, gen.program)?;
                let dl = gen.fresh_var("pderef");
                let _ = writeln!(gen.out, "  {} = load ptr, ptr {}", dl, ptr);
                ptr = dl;
                lty = pointee;
                sem = (**inner).clone();
            }
            let LTy::Array(n, ref elem) = lty else {
                return Err(CodegenError::new("indexation sur un non-tableau"));
            };
            let (ity, ival) = eval_expr(index, gen)?;
            let i64t = LTy::Int {
                bits: 64,
                signed: true,
            };
            let iv = coerce(&ival, &ity, &i64t, gen)?;
            let _ = writeln!(
                gen.out,
                "  call void @nova_rt_bounds(i64 {}, i64 {})",
                iv, n
            );
            let slot = gen.fresh_var("aidx");
            let _ = writeln!(
                gen.out,
                "  {} = getelementptr {}, ptr {}, i64 0, i64 {}",
                slot,
                lty.llvm(),
                ptr,
                iv
            );
            let elem_sem = match &sem {
                Ty::Array { elem, .. } => (**elem).clone(),
                _ => Ty::Error,
            };
            Ok(((**elem).clone(), slot, elem_sem))
        }
        ExprKind::Unary {
            op: UnaryOp::Deref,
            expr: inner,
            ..
        } => {
            let (ty, val) = eval_expr(inner, gen)?;
            if ty != LTy::Ptr {
                return Err(CodegenError::new(
                    "déréférencement d'une valeur non pointeur",
                ));
            }
            let pointee_sem = match expr_ty(inner, gen) {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
                _ => Ty::Error,
            };
            let pointee = ty_llvm(&pointee_sem, gen.program)?;
            Ok((pointee, val, pointee_sem))
        }
        _ => Err(CodegenError::new("emplacement invalide pour une référence")),
    }
}

pub(super) fn eval_struct_literal(
    path: &crate::ast::Path,
    fields: &[crate::ast::StructLiteralField],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let name = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
    let info = struct_info(name, gen.program)?;
    // arguments de type inférés des champs (`Box { v: 5 }` → `Box<i64>`)
    let sargs = struct_literal_args(name, fields, gen);
    let lty = ty_llvm(
        &Ty::Adt {
            name: name.to_string(),
            args: sargs.clone(),
        },
        gen.program,
    )?;
    // valeurs évaluées dans l'ordre des champs déclarés
    let mut vals: Vec<Option<(usize, LTy, String)>> = vec![None; info.fields.len()];
    for f in fields {
        let idx = info
            .fields
            .iter()
            .position(|(n, _)| n == &f.name.name)
            .ok_or_else(|| {
                CodegenError::new(format!("champ '{}' inconnu sur '{}'", f.name.name, name))
            })?;
        let fty = types::instantiate(&info.fields[idx].1, &info.type_params, &sargs);
        gen.expected = Some(fty);
        let r = eval_expr(&f.value, gen);
        gen.expected = None;
        let (t, v) = r?;
        vals[idx] = Some((idx, t, v));
    }
    // insertvalue produit toujours le type struct complet :
    // on part de `undef` et on insère champ par champ
    let mut result: Option<String> = None;
    for (i, slot) in vals.iter().enumerate() {
        let Some((_, t, v)) = slot else {
            return Err(CodegenError::new(format!(
                "champ manquant dans le littéral '{}'",
                name
            )));
        };
        let field_lt = match &lty {
            LTy::Struct(fs) => fs[i].clone(),
            _ => t.clone(),
        };
        let v = coerce(v, t, &field_lt, gen)?;
        let tmp = gen.fresh_var("sl");
        let base = result.clone().unwrap_or_else(|| "undef".to_string());
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} {}, {} {}, {}",
            tmp,
            lty.llvm(),
            base,
            field_lt.llvm(),
            v,
            i
        );
        result = Some(tmp);
    }
    Ok((lty, result.unwrap_or_else(|| "undef".to_string())))
}

/// Charge à travers les références : `(lty, val)` où `val` est un
/// pointeur `ptr` et `sem` un `Ty::Ref`/`RawPtr` → charge le contenu
/// pointé, en boucle (`&&T`). S'arrête sur les fat pointers (`&str`).
pub(super) fn load_through_refs(
    mut lty: LTy,
    mut val: String,
    mut sem: Ty,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = &sem {
        if lty != LTy::Ptr {
            break;
        }
        let pointee = ty_llvm(inner, gen.program)?;
        let d = gen.fresh_var("dref");
        let _ = writeln!(gen.out, "  {} = load {}, ptr {}", d, pointee.llvm(), val);
        val = d;
        lty = pointee;
        sem = (**inner).clone();
    }
    Ok((lty, val))
}

pub(super) fn eval_field_access(
    base: &Expr,
    field: &str,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (bty, bval) = eval_expr(base, gen)?;
    // `(*p).f` / `self.f` avec `self: &Self` : la base peut être une
    // référence — charger la valeur pointée avant extractvalue
    let base_sem = expr_ty(base, gen);
    let (bty, bval) = load_through_refs(bty, bval, base_sem.clone(), gen)?;
    let LTy::Struct(fields) = &bty else {
        return Err(CodegenError::new("accès à un champ sur un non-struct"));
    };
    // retrouver l'index du champ via le Ty ADT (à travers les refs)
    let mut adt_sem = gen.env_ty(base);
    while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = &adt_sem {
        adt_sem = (**inner).clone();
    }
    let adt_name = match adt_sem {
        Ty::Adt { name, .. } => name,
        _ => String::new(),
    };
    let idx = gen
        .program
        .structs
        .get(&adt_name)
        .and_then(|info| info.fields.iter().position(|(n, _)| n == field))
        .ok_or_else(|| CodegenError::new(format!("champ '{}' inconnu", field)))?;
    let field_ty = fields
        .get(idx)
        .cloned()
        .ok_or_else(|| CodegenError::new("index de champ hors limites"))?;
    let t = gen.fresh_var("fld");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        t,
        bty.llvm(),
        bval,
        idx
    );
    // champ copiable lu sur un temporaire possédé (`f()?.port`) : le champ
    // est copié, le reste du temporaire est détruit tout de suite
    let field_sem = gen
        .program
        .structs
        .get(&adt_name)
        .and_then(|info| info.fields.get(idx))
        .map(|(_, ty)| ty.clone());
    let temporary = matches!(
        base.kind,
        ExprKind::Call { .. } | ExprKind::Try { .. } | ExprKind::Await { .. }
    );
    if temporary
        && !matches!(base_sem, Ty::Ref { .. } | Ty::RawPtr { .. })
        && !base_sem.is_copyable()
        && field_sem.is_some_and(|ty| ty.is_copyable())
    {
        emit_deep_free(&base_sem, &bty, &bval, gen)?;
    }
    Ok((field_ty, t))
}

// ------------------------------------------------------------------
// littéraux
// ------------------------------------------------------------------
