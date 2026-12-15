//! Évaluation des expressions : point d'entrée, coercions `dyn`, unaires et binaires.

use super::*;

/// Évalue une expression → (type LLVM, valeur SSA).
pub(super) fn eval_expr(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let value = eval_expr_inner(expr, gen)?;
    // coercion `&T → &dyn I` acceptée par le vérificateur sur cette expression
    if let Some(Ty::Adt { name, args }) = gen.binding_ty(&types::coerce_key(expr.span)) {
        if name == "@dyn" && args.len() == 2 {
            return coerce_to_dyn(value, &args[0], &args[1], gen);
        }
        if name == "@dynbox" && args.len() == 2 {
            return coerce_box_to_dyn(value, &args[0], &args[1], gen);
        }
    }
    Ok(value)
}

/// `Box<T>` → `Box<dyn I>` : la boîte `{ ptr }` devient `{ { ptr, vtable } }`.
pub(super) fn coerce_box_to_dyn(
    (lty, value): (LTy, String),
    source: &Ty,
    dyn_ty: &Ty,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if lty != LTy::Struct(vec![LTy::Ptr]) {
        return Err(CodegenError {
            message: format!(
                "coercion vers 'Box<{}>' : la représentation de 'Box<{}>' est inattendue",
                dyn_ty.display(),
                source.display()
            ),
        });
    }
    let vtable = gen.vtable_global(source, dyn_ty)?;
    let thin = gen.fresh_var("box_ptr");
    let first = gen.fresh_var("dyn_data");
    let fat = gen.fresh_var("dyn_fat");
    let boxed = gen.fresh_var("dyn_box");
    let _ = writeln!(gen.out, "  {thin} = extractvalue {{ ptr }} {value}, 0");
    let _ = writeln!(
        gen.out,
        "  {first} = insertvalue {{ ptr, ptr }} undef, ptr {thin}, 0"
    );
    let _ = writeln!(
        gen.out,
        "  {fat} = insertvalue {{ ptr, ptr }} {first}, ptr {vtable}, 1"
    );
    let _ = writeln!(
        gen.out,
        "  {boxed} = insertvalue {{ {{ ptr, ptr }} }} undef, {{ ptr, ptr }} {fat}, 0"
    );
    Ok((LTy::Struct(vec![dyn_fat()]), boxed))
}

/// `&T` (pointeur mince) → `&dyn I` : `{ donnée, vtable de (T, I) }`.
pub(super) fn coerce_to_dyn(
    (lty, value): (LTy, String),
    source: &Ty,
    dyn_ty: &Ty,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if lty != LTy::Ptr {
        return Err(CodegenError {
            message: format!(
                "coercion vers '{}' : '{}' n'est pas une référence mince",
                dyn_ty.display(),
                source.display()
            ),
        });
    }
    let vtable = gen.vtable_global(source, dyn_ty)?;
    let first = gen.fresh_var("dyn_data");
    let fat = gen.fresh_var("dyn_fat");
    let _ = writeln!(
        gen.out,
        "  {first} = insertvalue {{ ptr, ptr }} undef, ptr {value}, 0"
    );
    let _ = writeln!(
        gen.out,
        "  {fat} = insertvalue {{ ptr, ptr }} {first}, ptr {vtable}, 1"
    );
    Ok((dyn_fat(), fat))
}

pub(super) fn eval_expr_inner(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    match &expr.kind {
        ExprKind::Literal(lit) => literal_val(lit, gen),
        ExprKind::Path(path) => {
            let name = &path.segments[0].name;
            let Some((alloca, ty)) = gen.lookup(name) else {
                // variante sans payload : `None`, `Option::None`…
                if let Some((e, v)) = variant_ref(path, gen) {
                    return eval_variant_path(&e, &v, gen);
                }
                // fonction nommée comme valeur : son adresse
                if let Some((joined, _)) = function_value(path, gen) {
                    let (_, _, llvm_name) = sig_of(&joined, gen.program)?;
                    return Ok((LTy::Ptr, format!("@{llvm_name}")));
                }
                return Err(CodegenError {
                    message: format!("variable '{}' inconnue", name),
                });
            };
            let t = gen.fresh_var("ld");
            let _ = writeln!(
                gen.out,
                "  {} = load {}, {} {}",
                t,
                ty.llvm(),
                ptr_ty(&ty),
                alloca
            );
            if path.segments.len() == 1 {
                return Ok((ty, t));
            }
            // accès aux champs suivants : extractvalue en chaîne
            let mut cur_lty = ty;
            let mut cur_sty = gen.binding_ty(name).unwrap_or(Ty::Error);
            let mut cur_val = t;
            for seg in path.segments.iter().skip(1) {
                // `p.f` avec `p: &S` : déréférencer la référence
                while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = &cur_sty {
                    let pointee = ty_llvm(inner, gen.program)?;
                    if matches!(pointee, LTy::Ptr) || matches!(inner.as_ref(), Ty::Str) {
                        return Err(CodegenError {
                            message: format!(
                                "accès à un champ à travers '{}' non supporté",
                                inner.display()
                            ),
                        });
                    }
                    let dl = gen.fresh_var("dref");
                    let _ = writeln!(
                        gen.out,
                        "  {} = load {}, ptr {}",
                        dl,
                        pointee.llvm(),
                        cur_val
                    );
                    cur_val = dl;
                    cur_lty = pointee;
                    cur_sty = (**inner).clone();
                }
                let (next_lty, next_val) =
                    extract_field(&cur_val, &cur_lty, &cur_sty, &seg.name, gen)?;
                cur_sty = field_ty_of(&cur_sty, &seg.name, gen);
                cur_lty = next_lty;
                cur_val = next_val;
            }
            Ok((cur_lty, cur_val))
        }
        ExprKind::Paren(inner) => eval_expr(inner, gen),
        ExprKind::Unary {
            op, expr: inner, ..
        } => eval_unary(*op, inner, gen),
        ExprKind::Binary {
            op, left, right, ..
        } => eval_binary(*op, left, right, gen),
        ExprKind::Cast {
            expr: inner, ty, ..
        } => {
            let (vty, val) = eval_expr(inner, gen)?;
            let target = ty_llvm(&gen.ty_of(ty), gen.program)?;
            let val = coerce(&val, &vty, &target, gen)?;
            Ok((target, val))
        }
        ExprKind::Call {
            callee,
            args,
            type_args,
        } => eval_call(callee, args, type_args, gen),
        ExprKind::StructLiteral { path, fields } => eval_struct_literal(path, fields, gen),
        ExprKind::FieldAccess { base, field } => eval_field_access(base, &field.name, gen),
        ExprKind::Borrow { expr: inner, .. } => {
            if !types::is_place_expr(inner) {
                // `&5`, `&(a + b)` : valeur temporaire copiable — elle est
                // rangée dans un emplacement de pile et l'on en prend
                // l'adresse (le vérificateur refuse les temporaires non
                // copiables, qu'il faudrait détruire)
                let hint = match gen.expected.take() {
                    Some(Ty::Ref { inner, .. }) => Some(*inner),
                    _ => None,
                };
                gen.expected = hint.clone();
                let r = eval_expr(inner, gen);
                gen.expected = None;
                let (mut lty, mut val) = r?;
                // un littéral entier est évalué en `i32` : le type attendu
                // (`&i64`) fixe la largeur réellement stockée, car l'adresse
                // est opaque et sera relue avec la largeur du type attendu
                if let Some(target) = hint.as_ref().and_then(|t| ty_llvm(t, gen.program).ok()) {
                    if target != lty {
                        val = coerce(&val, &lty, &target, gen)?;
                        lty = target;
                    }
                }
                let slot = gen.fresh_var("btmp");
                let _ = writeln!(gen.out, "  {} = alloca {}", slot, lty.llvm());
                let _ = writeln!(
                    gen.out,
                    "  store {} {}, {} {}",
                    lty.llvm(),
                    val,
                    ptr_ty(&lty),
                    slot
                );
                return Ok((LTy::Ptr, slot));
            }
            // `&*p` / `&mut *p` où `p` pointe vers un objet-interface : le
            // pointeur gras est déjà la référence
            if let ExprKind::Unary {
                op: UnaryOp::Deref,
                expr: pointer,
                ..
            } = &inner.kind
            {
                if dyn_target(&expr_ty(pointer, gen)).is_some() {
                    return eval_expr(pointer, gen);
                }
            }
            // `&x` / `&mut x` : adresse de l'emplacement ; toutes les
            // variables vivent dans des allocas, le pointeur est direct
            let (_lty, ptr, _sem) = place_ptr(inner, gen)?;
            // `&str` est un fat pointer : non produisible par `&`
            // (le type `str` n'est pas un emplacement valide)
            Ok((LTy::Ptr, ptr))
        }
        ExprKind::Index { base, index } => eval_index(base, index, gen),
        ExprKind::Try { expr, .. } => eval_question(expr, gen),
        ExprKind::Await { expr, .. } => eval_future_wait(expr, gen),
        ExprKind::ArrayLiteral { elements } => eval_array_literal(elements, gen),
    }
}

pub(super) fn eval_unary(
    op: UnaryOp,
    inner: &Expr,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (ty, val) = eval_expr(inner, gen)?;
    let t = gen.fresh_var("un");
    match op {
        UnaryOp::Neg => {
            let instr = if matches!(ty, LTy::Float { .. }) {
                format!("fneg {} {}", ty.llvm(), val)
            } else {
                format!("sub {} 0, {}", ty.llvm(), val)
            };
            let _ = writeln!(gen.out, "  {} = {}", t, instr);
            Ok((ty, t))
        }
        UnaryOp::Not => {
            // opérande booléen : !x ; sinon comparé à 0
            let cond = if ty == LTy::Bool {
                val
            } else {
                let c = gen.fresh_var("nz");
                let _ = writeln!(gen.out, "  {} = icmp ne {} {}, 0", c, ty.llvm(), val);
                c
            };
            let _ = writeln!(gen.out, "  {} = xor i1 {}, true", t, cond);
            Ok((LTy::Bool, t))
        }
        UnaryOp::BitNot => {
            if !matches!(ty, LTy::Int { .. }) {
                return Err(CodegenError {
                    message: "'~' exige un entier".into(),
                });
            }
            let _ = writeln!(gen.out, "  {} = xor {} {}, -1", t, ty.llvm(), val);
            Ok((ty, t))
        }
        UnaryOp::Deref => {
            // `*p` en position valeur : charge le contenu pointé
            let pointee_sem = match expr_ty(inner, gen) {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
                _ => Ty::Error,
            };
            if ty != LTy::Ptr || matches!(pointee_sem, Ty::Str | Ty::Void) {
                return Err(CodegenError {
                    message: "déréférencement non supporté pour ce type".into(),
                });
            }
            let pointee = ty_llvm(&pointee_sem, gen.program)?;
            let _ = writeln!(gen.out, "  {} = load {}, ptr {}", t, pointee.llvm(), val);
            Ok((pointee, t))
        }
    }
}

pub(super) fn eval_binary(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    // opérations dont le résultat a le type des opérandes : le type attendu
    // (`let big: i64 = 3000000000 * 2`) va aux deux opérandes, pour que les
    // littéraux se calculent à la bonne largeur et non en `i32`
    let operand_expected = if matches!(
        op,
        BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::Rem
            | BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::Shl
            | BinaryOp::Shr
    ) {
        gen.expected
            .clone()
            .filter(|t| matches!(t, Ty::Int { .. } | Ty::Float { .. }))
    } else {
        None
    };
    gen.expected = operand_expected.clone();
    let left_result = eval_expr(left, gen);
    gen.expected = operand_expected;
    let right_result = eval_expr(right, gen);
    gen.expected = None;
    let (lty, lval) = left_result?;
    let (rty, rval) = right_result?;
    let is_cmp = matches!(
        op,
        BinaryOp::Eq
            | BinaryOp::NotEq
            | BinaryOp::Less
            | BinaryOp::LessEq
            | BinaryOp::Greater
            | BinaryOp::GreaterEq
    );
    let is_logic = matches!(op, BinaryOp::Or | BinaryOp::And);

    // type commun : booléen pour logique, sinon type de gauche
    // (le typage a déjà validé la compatibilité)
    let common = if is_logic {
        LTy::Bool
    } else if is_cmp {
        if lty == LTy::Bool && rty == LTy::Bool {
            LTy::Bool
        } else {
            numeric_common(&lty, &rty)
        }
    } else {
        numeric_common(&lty, &rty)
    };
    let lval = coerce(&lval, &lty, &common, gen)?;
    let rval = coerce(&rval, &rty, &common, gen)?;

    let t = gen.fresh_var("bin");
    let is_float = matches!(common, LTy::Float { .. });
    let instr = match op {
        BinaryOp::Add => {
            if is_float {
                format!("fadd {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!("add {} {}, {}", common.llvm(), lval, rval)
            }
        }
        BinaryOp::Sub => {
            if is_float {
                format!("fsub {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!("sub {} {}, {}", common.llvm(), lval, rval)
            }
        }
        BinaryOp::Mul => {
            if is_float {
                format!("fmul {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!("mul {} {}, {}", common.llvm(), lval, rval)
            }
        }
        BinaryOp::Div => {
            if is_float {
                format!("fdiv {} {}, {}", common.llvm(), lval, rval)
            } else {
                emit_div_check(&lval, &rval, &common, gen)?;
                let op = if int_signed(&common) { "sdiv" } else { "udiv" };
                format!("{} {} {}, {}", op, common.llvm(), lval, rval)
            }
        }
        BinaryOp::Rem => {
            if is_float {
                return Err(CodegenError {
                    message: "'%' sur flottant non supporté".into(),
                });
            }
            emit_div_check(&lval, &rval, &common, gen)?;
            let op = if int_signed(&common) { "srem" } else { "urem" };
            format!("{} {} {}, {}", op, common.llvm(), lval, rval)
        }
        BinaryOp::BitAnd => format!("and {} {}, {}", common.llvm(), lval, rval),
        BinaryOp::BitOr => format!("or {} {}, {}", common.llvm(), lval, rval),
        BinaryOp::BitXor => format!("xor {} {}, {}", common.llvm(), lval, rval),
        BinaryOp::Shl => {
            emit_shift_check(&rval, &common, gen)?;
            format!("shl {} {}, {}", common.llvm(), lval, rval)
        }
        BinaryOp::Shr => {
            emit_shift_check(&rval, &common, gen)?;
            let op = if int_signed(&common) { "ashr" } else { "lshr" };
            format!("{} {} {}, {}", op, common.llvm(), lval, rval)
        }
        BinaryOp::Eq => {
            if is_float {
                format!("fcmp oeq {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!("icmp eq {} {}, {}", common.llvm(), lval, rval)
            }
        }
        BinaryOp::NotEq => {
            if is_float {
                format!("fcmp une {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!("icmp ne {} {}, {}", common.llvm(), lval, rval)
            }
        }
        BinaryOp::Less => {
            if is_float {
                format!("fcmp olt {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!(
                    "icmp {}lt {} {}, {}",
                    int_cmp_prefix(&common),
                    common.llvm(),
                    lval,
                    rval
                )
            }
        }
        BinaryOp::LessEq => {
            if is_float {
                format!("fcmp ole {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!(
                    "icmp {}le {} {}, {}",
                    int_cmp_prefix(&common),
                    common.llvm(),
                    lval,
                    rval
                )
            }
        }
        BinaryOp::Greater => {
            if is_float {
                format!("fcmp ogt {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!(
                    "icmp {}gt {} {}, {}",
                    int_cmp_prefix(&common),
                    common.llvm(),
                    lval,
                    rval
                )
            }
        }
        BinaryOp::GreaterEq => {
            if is_float {
                format!("fcmp oge {} {}, {}", common.llvm(), lval, rval)
            } else {
                format!(
                    "icmp {}ge {} {}, {}",
                    int_cmp_prefix(&common),
                    common.llvm(),
                    lval,
                    rval
                )
            }
        }
        BinaryOp::Or => format!("or i1 {}, {}", lval, rval),
        BinaryOp::And => format!("and i1 {}, {}", lval, rval),
    };
    let _ = writeln!(gen.out, "  {} = {}", t, instr);
    if is_cmp || is_logic {
        Ok((LTy::Bool, t))
    } else {
        Ok((common, t))
    }
}

/// Type commun pour les opérandes : priorise le non-booléen,
/// puis le plus large en bits. Le typage a déjà validé la
/// compatibilité ; ceci ne sert qu'à choisir la représentation LLVM.
pub(super) fn numeric_common(l: &LTy, r: &LTy) -> LTy {
    match (l, r) {
        (LTy::Float { bits: a }, LTy::Float { bits: b }) => LTy::Float { bits: (*a).max(*b) },
        (LTy::Float { .. }, _) => l.clone(),
        (_, LTy::Float { .. }) => r.clone(),
        (LTy::Bool, other) | (other, LTy::Bool) if !matches!(other, LTy::Bool) => other.clone(),
        (
            LTy::Int {
                bits: a,
                signed: sa,
            },
            LTy::Int {
                bits: b,
                signed: sb,
            },
        ) => {
            if a >= b {
                LTy::Int {
                    bits: *a,
                    signed: *sa,
                }
            } else {
                LTy::Int {
                    bits: *b,
                    signed: *sb,
                }
            }
        }
        _ => l.clone(),
    }
}
