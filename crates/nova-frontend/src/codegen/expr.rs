//! Évaluation des expressions : point d'entrée, coercions `dyn`, unaires et binaires.

use super::*;

/// Évalue une expression → (type LLVM, valeur SSA).
pub(super) fn eval_expr(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let value = eval_expr_inner(expr, gen)?;
    // coercion acceptée par le vérificateur sur cette expression (`&T → &dyn I`,
    // `Box<T> → Box<dyn I>`, `&string → &str`)
    if let Some(Ty::Adt { name, args }) = gen.binding_ty(&types::coerce_key(expr.span)) {
        if name == "@dyn" && args.len() == 2 {
            return coerce_to_dyn(value, &args[0], &args[1], gen);
        }
        if name == "@dynbox" && args.len() == 2 {
            return coerce_box_to_dyn(value, &args[0], &args[1], gen);
        }
        // `&string` → `&str` : la paire `{ptr, len}` lue à l'adresse
        if name == "@strref" && value.0 == LTy::Ptr {
            let pair = gen.fresh_var("strview");
            let _ = writeln!(gen.out, "  {pair} = load {{ ptr, i64 }}, ptr {}", value.1);
            return Ok((str_fat(), pair));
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
        return Err(CodegenError::new(format!(
            "coercion vers 'Box<{}>' : la représentation de 'Box<{}>' est inattendue",
            dyn_ty.display(),
            source.display()
        )));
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
        return Err(CodegenError::new(format!(
            "coercion vers '{}' : '{}' n'est pas une référence mince",
            dyn_ty.display(),
            source.display()
        )));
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
        ExprKind::Path(path) => eval_path_value(path, gen),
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
        ExprKind::Borrow { expr: inner, .. } => eval_borrow(inner, gen),
        ExprKind::Index { base, index } => eval_index(base, index, gen),
        ExprKind::Try { expr, .. } => eval_question(expr, gen),
        ExprKind::Await { expr, .. } => eval_future_wait(expr, gen),
        ExprKind::ArrayLiteral { elements } => eval_array_literal(elements, gen),
    }
}

/// Chemin en position valeur : liaison (avec accès aux champs suivants
/// en `extractvalue` chaînés), variante sans payload ou fonction nommée.
fn eval_path_value(
    path: &crate::ast::Path,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let name = &path.segments[0].name;
    let Some((alloca, ty)) = gen.lookup(name) else {
        // variante sans payload : `None`, `Option::None`…
        if let Some((e, v)) = variant_ref(path, gen) {
            return eval_variant_path(&e, &v, gen);
        }
        // fonction nommée comme valeur : son adresse
        if let Some((joined, _)) = function_value(path, gen) {
            let (sig, _, llvm_name) = sig_of(&joined, gen.program)?;
            if sig.type_params.is_empty() {
                return Ok((LTy::Ptr, format!("@{llvm_name}")));
            }
            let inst = function_value_instance(path, sig, gen).ok_or_else(|| {
                CodegenError::new(format!(
                    "fonction générique '{joined}' prise comme valeur : instance inconnue"
                ))
            })?;
            return Ok((LTy::Ptr, format!("@{}", instance_symbol(&llvm_name, &inst))));
        }
        return Err(CodegenError::new(format!("variable '{}' inconnue", name)));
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
                return Err(CodegenError::new(format!(
                    "accès à un champ à travers '{}' non supporté",
                    inner.display()
                )));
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
        let (next_lty, next_val) = extract_field(&cur_val, &cur_lty, &cur_sty, &seg.name, gen)?;
        cur_sty = field_ty_of(&cur_sty, &seg.name, gen);
        cur_lty = next_lty;
        cur_val = next_val;
    }
    Ok((cur_lty, cur_val))
}

/// Emplacement de la fonction courante (`x`, `x.a` même écrit comme un
/// chemin, `t[i]`, `*p`) plutôt que valeur temporaire.
pub(super) fn is_place_in(expr: &Expr, gen: &FnGen) -> bool {
    types::is_place_expr_with(expr, &|name| gen.sem_ty(name).is_some())
}

/// `&expr` / `&mut expr` : adresse d'un emplacement, ou d'un temporaire
/// copiable rangé sur la pile.
fn eval_borrow(inner: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    if !is_place_in(inner, gen) {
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
                return Err(CodegenError::new("'~' exige un entier"));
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
                return Err(CodegenError::new(
                    "déréférencement non supporté pour ce type",
                ));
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
    if matches!(op, BinaryOp::And | BinaryOp::Or) {
        return eval_short_circuit(op, left, right, gen);
    }
    // hors arithmétique attendue (comparaison, opérande d'une condition), un
    // littéral sans suffixe prend le type numérique de l'autre opérande :
    // `n == -9_000_000_000` avec `n: i64` ne doit pas passer par `i32`
    let operand_expected = binary_operand_expected(op, gen);
    let (left_expected, right_expected) = if operand_expected.is_some() {
        (operand_expected.clone(), operand_expected)
    } else {
        (
            partner_expected(op, left, right, gen),
            partner_expected(op, right, left, gen),
        )
    };
    gen.expected = left_expected;
    let left_result = eval_expr(left, gen);
    gen.expected = right_expected;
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
    if is_cmp {
        let lsem = expr_ty(left, gen);
        let rsem = expr_ty(right, gen);
        if types::is_text_ty(&lsem) && types::is_text_ty(&rsem) {
            let l = TextOperand {
                expr: left,
                sem: lsem,
                lty,
                val: lval,
            };
            let r = TextOperand {
                expr: right,
                sem: rsem,
                lty: rty,
                val: rval,
            };
            return emit_text_comparison(op, l, r, gen);
        }
    }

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
    let instr = if is_cmp {
        comparison_instr(op, &common, &lval, &rval)
    } else {
        arith_logic_instr(op, &common, &lval, &rval, gen)?
    };
    let _ = writeln!(gen.out, "  {} = {}", t, instr);
    if is_cmp || is_logic {
        Ok((LTy::Bool, t))
    } else {
        Ok((common, t))
    }
}

/// `a && b` / `a || b` : l'opérande droit n'est évalué que si le gauche ne
/// suffit pas (nova.md §22, ordre d'évaluation). Chaque opérande se termine
/// par un bloc nommé ici, car son évaluation peut ouvrir d'autres blocs
/// (appels vérifiant une exception) : le `phi` cite ces blocs de sortie.
fn eval_short_circuit(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    gen.expected = None;
    let (lty, lval) = eval_expr(left, gen)?;
    let lval = coerce(&lval, &lty, &LTy::Bool, gen)?;
    let left_end = gen.fresh_block("sc_gauche");
    let rhs = gen.fresh_block("sc_droite");
    let right_end = gen.fresh_block("sc_droite_fin");
    let join = gen.fresh_block("sc_fin");
    let _ = writeln!(gen.out, "  br label %{left_end}");
    let _ = writeln!(gen.out, "{left_end}:");
    // `&&` : gauche faux → résultat faux ; `||` : gauche vrai → vrai
    let (on_true, on_false, short) = if op == BinaryOp::And {
        (&rhs, &join, "false")
    } else {
        (&join, &rhs, "true")
    };
    let _ = writeln!(
        gen.out,
        "  br i1 {lval}, label %{on_true}, label %{on_false}"
    );
    let _ = writeln!(gen.out, "{rhs}:");
    let (rty, rval) = eval_expr(right, gen)?;
    let rval = coerce(&rval, &rty, &LTy::Bool, gen)?;
    let _ = writeln!(gen.out, "  br label %{right_end}");
    let _ = writeln!(gen.out, "{right_end}:");
    let _ = writeln!(gen.out, "  br label %{join}");
    let _ = writeln!(gen.out, "{join}:");
    let t = gen.fresh_var("bin");
    let _ = writeln!(
        gen.out,
        "  {t} = phi i1 [ {short}, %{left_end} ], [ {rval}, %{right_end} ]"
    );
    Ok((LTy::Bool, t))
}

/// Opérande déjà évalué d'une comparaison de texte.
struct TextOperand<'a> {
    expr: &'a Expr,
    sem: Ty,
    lty: LTy,
    val: String,
}

/// Paire `{ptr, len}` d'un texte : `string`/`&str` tels quels, `&string`
/// lue à son adresse.
fn text_pair(operand: &TextOperand, gen: &mut FnGen) -> Result<String, CodegenError> {
    if is_str_fat(&operand.lty) {
        return Ok(operand.val.clone());
    }
    if operand.lty == LTy::Ptr {
        let pair = gen.fresh_var("txt");
        let _ = writeln!(
            gen.out,
            "  {pair} = load {{ ptr, i64 }}, ptr {}",
            operand.val
        );
        return Ok(pair);
    }
    Err(CodegenError::new(format!(
        "comparaison de texte sur une représentation inattendue ({})",
        operand.lty.llvm()
    )))
}

/// `a == b`, `a < b`… sur deux textes : ordre des octets (`@nova_str_cmp`),
/// le plus court d'abord à préfixe égal. Une `string` temporaire (`f() ==
/// "x"`) est libérée aussitôt comparée.
fn emit_text_comparison(
    op: BinaryOp,
    left: TextOperand,
    right: TextOperand,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let mut parts = Vec::new();
    for operand in [&left, &right] {
        let pair = text_pair(operand, gen)?;
        let data = gen.fresh_var("txtp");
        let len = gen.fresh_var("txtl");
        let _ = writeln!(gen.out, "  {data} = extractvalue {{ ptr, i64 }} {pair}, 0");
        let _ = writeln!(gen.out, "  {len} = extractvalue {{ ptr, i64 }} {pair}, 1");
        parts.push((data, len));
    }
    let order = gen.fresh_var("txtcmp");
    let _ = writeln!(
        gen.out,
        "  {order} = call i32 @nova_str_cmp(ptr {}, i64 {}, ptr {}, i64 {})",
        parts[0].0, parts[0].1, parts[1].0, parts[1].1
    );
    for operand in [&left, &right] {
        if matches!(operand.sem, Ty::String) && owned_text_temporary(operand.expr, gen) {
            emit_deep_free(&operand.sem, &operand.lty, &operand.val, gen)?;
        }
    }
    let cond = match op {
        BinaryOp::Eq => "eq",
        BinaryOp::NotEq => "ne",
        BinaryOp::Less => "slt",
        BinaryOp::LessEq => "sle",
        BinaryOp::Greater => "sgt",
        _ => "sge",
    };
    let t = gen.fresh_var("bin");
    let _ = writeln!(gen.out, "  {t} = icmp {cond} i32 {order}, 0");
    Ok((LTy::Bool, t))
}

/// Opérande texte possédé par la comparaison, à détruire après elle : ni un
/// emplacement, ni un champ lu à travers une référence (`v.get(i).name`
/// emprunte le texte rangé dans `v`).
fn owned_text_temporary(expr: &Expr, gen: &FnGen) -> bool {
    if is_place_in(expr, gen) {
        return false;
    }
    match &expr.kind {
        ExprKind::Paren(inner) => owned_text_temporary(inner, gen),
        ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => {
            !matches!(expr_ty(base, gen), Ty::Ref { .. } | Ty::RawPtr { .. })
                && owned_text_temporary(base, gen)
        }
        ExprKind::Unary {
            op: UnaryOp::Deref, ..
        } => false,
        _ => true,
    }
}

/// Type attendu pour `side` quand c'est un littéral sans suffixe et que
/// l'autre opérande a un type numérique connu ; sinon rien. Les décalages en
/// sont exclus : leur opérande droit n'a pas le type du gauche.
fn partner_expected(op: BinaryOp, side: &Expr, other: &Expr, gen: &FnGen) -> Option<Ty> {
    if matches!(op, BinaryOp::Shl | BinaryOp::Shr) || !types::is_untyped_literal_arithmetic(side) {
        return None;
    }
    let ty = expr_ty(other, gen);
    matches!(ty, Ty::Int { .. } | Ty::Float { .. }).then_some(ty)
}

/// Opérations dont le résultat a le type des opérandes : le type attendu
/// (`let big: i64 = 3000000000 * 2`) va aux deux opérandes, pour que les
/// littéraux se calculent à la bonne largeur et non en `i32`.
fn binary_operand_expected(op: BinaryOp, gen: &FnGen) -> Option<Ty> {
    if matches!(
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
    }
}

/// Instruction d'une opération arithmétique, bit à bit ou logique sur le
/// type commun ; émet au préalable les contrôles de division et de décalage.
fn arith_logic_instr(
    op: BinaryOp,
    common: &LTy,
    lval: &str,
    rval: &str,
    gen: &mut FnGen,
) -> Result<String, CodegenError> {
    let is_float = matches!(common, LTy::Float { .. });
    let float_or_int = |fop: &str, iop: &str| {
        let op = if is_float { fop } else { iop };
        format!("{} {} {}, {}", op, common.llvm(), lval, rval)
    };
    Ok(match op {
        BinaryOp::Add => float_or_int("fadd", "add"),
        BinaryOp::Sub => float_or_int("fsub", "sub"),
        BinaryOp::Mul => float_or_int("fmul", "mul"),
        BinaryOp::Div => {
            if is_float {
                format!("fdiv {} {}, {}", common.llvm(), lval, rval)
            } else {
                emit_div_check(lval, rval, common, gen)?;
                let op = if int_signed(common) { "sdiv" } else { "udiv" };
                format!("{} {} {}, {}", op, common.llvm(), lval, rval)
            }
        }
        BinaryOp::Rem => {
            if is_float {
                return Err(CodegenError::new("'%' sur flottant non supporté"));
            }
            emit_div_check(lval, rval, common, gen)?;
            let op = if int_signed(common) { "srem" } else { "urem" };
            format!("{} {} {}, {}", op, common.llvm(), lval, rval)
        }
        BinaryOp::BitAnd => format!("and {} {}, {}", common.llvm(), lval, rval),
        BinaryOp::BitOr => format!("or {} {}, {}", common.llvm(), lval, rval),
        BinaryOp::BitXor => format!("xor {} {}, {}", common.llvm(), lval, rval),
        BinaryOp::Shl => {
            emit_shift_check(rval, common, gen)?;
            format!("shl {} {}, {}", common.llvm(), lval, rval)
        }
        BinaryOp::Shr => {
            emit_shift_check(rval, common, gen)?;
            let op = if int_signed(common) { "ashr" } else { "lshr" };
            format!("{} {} {}, {}", op, common.llvm(), lval, rval)
        }
        BinaryOp::Or => format!("or i1 {}, {}", lval, rval),
        BinaryOp::And => format!("and i1 {}, {}", lval, rval),
        _ => unreachable!("comparaison traitée par comparison_instr"),
    })
}

/// Instruction `fcmp`/`icmp` d'une comparaison sur le type commun.
fn comparison_instr(op: BinaryOp, common: &LTy, lval: &str, rval: &str) -> String {
    let (fcond, icond) = match op {
        BinaryOp::Eq => ("oeq", "eq"),
        BinaryOp::NotEq => ("une", "ne"),
        BinaryOp::Less => ("olt", "lt"),
        BinaryOp::LessEq => ("ole", "le"),
        BinaryOp::Greater => ("ogt", "gt"),
        BinaryOp::GreaterEq => ("oge", "ge"),
        _ => unreachable!("opération arithmétique traitée par arith_logic_instr"),
    };
    if matches!(common, LTy::Float { .. }) {
        format!("fcmp {} {} {}, {}", fcond, common.llvm(), lval, rval)
    } else if matches!(op, BinaryOp::Eq | BinaryOp::NotEq) {
        format!("icmp {} {} {}, {}", icond, common.llvm(), lval, rval)
    } else {
        format!(
            "icmp {}{} {} {}, {}",
            int_cmp_prefix(common),
            icond,
            common.llvm(),
            lval,
            rval
        )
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
