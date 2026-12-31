//! Conversions numériques vérifiées `try_as<T>`.

use super::*;

/// État partagé par les branches de `try_as` : types LLVM du résultat
/// (`Result<T, ConversionError>`) et blocs `ok`/`bad`/`join` déjà alloués.
struct TryAs {
    /// `LTy` de `Result<T, ConversionError>`.
    result: LTy,
    /// `LTy` de `ConversionError`.
    err: LTy,
    /// `LTy` de la cible `T`.
    dst: LTy,
    ok_b: String,
    bad_b: String,
    join: String,
    /// valeur source copiée (`ta_src`) et son type LLVM.
    src_v: String,
    src_lty: LTy,
}

const TA_OK_TAG: i64 = 0;
const TA_ERR_TAG: i64 = 1;

pub(super) fn emit_try_as(
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if args.len() != 1 {
        return Err(CodegenError::new("try_as attend exactement 1 argument"));
    }
    let target_ty = match type_args.first() {
        Some(crate::ast::TypeArg::Type(t)) => gen.ty_of(t),
        _ => {
            return Err(CodegenError::new(
                "try_as exige un argument de type explicite",
            ))
        }
    };
    let (src_lty, src_val) = eval_expr(&args[0], gen)?;
    let src_ty = expr_ty(&args[0], gen);
    let dst_lty = ty_llvm(&target_ty, gen.program)?;
    let layout = enum_layout(
        "Result",
        &[
            target_ty.clone(),
            Ty::Adt {
                name: "ConversionError".to_string(),
                args: vec![],
            },
        ],
        gen.program,
    )?;
    let err_layout = enum_layout("ConversionError", &[], gen.program)?;
    let ok_b = gen.fresh_block("ta_ok");
    let bad_b = gen.fresh_block("ta_bad");
    let join = gen.fresh_block("ta_join");
    let src_v = gen.fresh_var("ta_src");
    if matches!(src_lty, LTy::Float { .. }) {
        let _ = writeln!(
            gen.out,
            "  {} = fadd {} 0.0, {}",
            src_v,
            src_lty.llvm(),
            src_val
        );
    } else {
        let _ = writeln!(
            gen.out,
            "  {} = add {} 0, {}",
            src_v,
            src_lty.llvm(),
            src_val
        );
    }
    let ta = TryAs {
        result: layout.lty,
        err: err_layout.lty,
        dst: dst_lty,
        ok_b,
        bad_b,
        join,
        src_v,
        src_lty,
    };

    match (&src_ty, &target_ty) {
        (
            Ty::Int {
                signed: ss,
                bits: sb,
            },
            Ty::Int {
                signed: ds,
                bits: db,
            },
        ) => emit_try_as_int_int(&ta, (*ss, *sb), (*ds, *db), gen),
        (
            Ty::Int {
                signed: ss,
                bits: sb,
            },
            Ty::Float { bits: fb },
        ) => emit_try_as_int_float(&ta, *ss, *sb, *fb, gen),
        (
            Ty::Float { bits: _fb },
            Ty::Int {
                signed: ds,
                bits: db,
            },
        ) => emit_try_as_float_int(&ta, *ds, *db, gen),
        (Ty::Float { bits: sb }, Ty::Float { bits: db }) => {
            emit_try_as_float_float(&ta, *sb, *db, gen)
        }
        (
            Ty::Int {
                signed: ss,
                bits: sb,
            },
            Ty::Char,
        ) => emit_try_as_int_char(&ta, *ss, *sb, gen),
        _ => Err(CodegenError::new(
            "try_as codegen: conversion numérique non supportée",
        )),
    }
}

/// Construit `Ok(cast)` (variables `taok`) et renvoie la valeur.
fn emit_try_as_ok_value(ta: &TryAs, cast: &str, gen: &mut FnGen) -> String {
    let ok0 = gen.fresh_var("taok");
    let ok1 = gen.fresh_var("taok");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
        ok0,
        ta.result.llvm(),
        TA_OK_TAG
    );
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} {}, {} {}, 1",
        ok1,
        ta.result.llvm(),
        ok0,
        ta.dst.llvm(),
        cast
    );
    ok1
}

/// Construit `Err(ConversionError)` (variables `tae`) pour le genre
/// d'erreur `err_kind` (0 = OutOfRange, 1 = Inexact) et renvoie la valeur.
fn emit_try_as_err_value(ta: &TryAs, err_kind: i64, gen: &mut FnGen) -> String {
    let e0 = gen.fresh_var("tae");
    let e1 = gen.fresh_var("tae");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
        e0,
        ta.err.llvm(),
        err_kind
    );
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
        e1,
        ta.result.llvm(),
        TA_ERR_TAG
    );
    let e2 = gen.fresh_var("tae");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {} {}, {} {}, 2",
        e2,
        ta.result.llvm(),
        e1,
        ta.err.llvm(),
        e0
    );
    e2
}

/// Termine une conversion à deux issues : branche sur `cond` vers `Ok(cast)`
/// ou `Err(err_kind)`, puis fusionne par un `phi`.
fn emit_try_as_finish(
    ta: &TryAs,
    cond: String,
    cast: String,
    err_kind: i64,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}",
        cond, ta.ok_b, ta.bad_b
    );
    let _ = writeln!(gen.out, "{}:", ta.ok_b);
    let ok1 = emit_try_as_ok_value(ta, &cast, gen);
    let _ = writeln!(gen.out, "  br label %{}", ta.join);
    let _ = writeln!(gen.out, "{}:", ta.bad_b);
    let e2 = emit_try_as_err_value(ta, err_kind, gen);
    let _ = writeln!(gen.out, "  br label %{}", ta.join);
    let _ = writeln!(gen.out, "{}:", ta.join);
    let phi = gen.fresh_var("tav");
    let _ = writeln!(
        gen.out,
        "  {} = phi {} [ {}, %{} ], [ {}, %{} ]",
        phi,
        ta.result.llvm(),
        ok1,
        ta.ok_b,
        e2,
        ta.bad_b
    );
    Ok((ta.result.clone(), phi))
}

/// `try_as` entier → entier : bornes min/max de la cible vérifiées dans
/// un type entier assez large pour contenir source et cible.
fn emit_try_as_int_int(
    ta: &TryAs,
    (ss, sb): (bool, u32),
    (ds, db): (bool, u32),
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if sb > 128 || db > 128 {
        return Err(CodegenError::new(
            "try_as codegen: entiers > 128 bits non supportés",
        ));
    }
    let wide_bits = sb.max(db).max(8);
    let wide = LTy::Int {
        bits: wide_bits,
        signed: ss,
    };
    let wv = coerce(&ta.src_v, &ta.src_lty, &wide, gen)?;
    let mut cond = "true".to_string();
    let fmt_ival = |v: i128| -> String {
        if wide_bits <= 64 {
            format!("{}", v as i64)
        } else {
            format!("{}", v)
        }
    };
    if ds {
        let min_val: i128 = if db == 128 {
            i128::MIN
        } else {
            -(1i128 << (db - 1))
        };
        if ss {
            let c = gen.fresh_var("tamin");
            let _ = writeln!(
                gen.out,
                "  {} = icmp sge {} {}, {}",
                c,
                wide.llvm(),
                wv,
                fmt_ival(min_val)
            );
            cond = c;
        }
    } else if ss {
        let c = gen.fresh_var("taneg");
        let _ = writeln!(gen.out, "  {} = icmp sge {} {}, 0", c, wide.llvm(), wv);
        cond = c;
    }
    let need_max = if ds {
        if ss {
            sb >= db
        } else {
            (sb as i32) >= (db as i32)
        }
    } else if ss {
        db < 64
    } else {
        sb > db
    };
    if need_max {
        let c = gen.fresh_var("tamax");
        if ds && ss {
            let max_val: i128 = if db == 128 {
                i128::MAX
            } else {
                (1i128 << (db - 1)) - 1
            };
            let _ = writeln!(
                gen.out,
                "  {} = icmp sle {} {}, {}",
                c,
                wide.llvm(),
                wv,
                fmt_ival(max_val)
            );
        } else {
            let max_val: u128 = if ds {
                if db >= 127 {
                    i128::MAX as u128
                } else {
                    (1u128 << (db - 1)) - 1
                }
            } else if db >= 128 {
                u128::MAX
            } else if db == 64 {
                u64::MAX as u128
            } else {
                (1u128 << db) - 1
            };
            // src est ici non négative quand elle est signée (vérifié plus haut).
            emit_try_as_unsigned_max(ta, &c, wide_bits, max_val, gen)?;
        }
        if cond == "true" {
            cond = c;
        } else {
            let c2 = gen.fresh_var("tac");
            let _ = writeln!(gen.out, "  {} = and i1 {}, {}", c2, cond, c);
            cond = c2;
        }
    }
    let cast = coerce(&ta.src_v, &ta.src_lty, &ta.dst, gen)?;
    emit_try_as_finish(ta, cond, cast, 0, gen)
}

/// `try_as<char>` depuis un entier : une valeur scalaire Unicode est dans
/// `0..=0x10FFFF` hors des substituts `0xD800..=0xDFFF` (un négatif, vu
/// comme non signé, dépasse la borne haute).
fn emit_try_as_int_char(
    ta: &TryAs,
    ss: bool,
    sb: u32,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if sb > 64 {
        return Err(CodegenError::new(
            "try_as codegen: entiers > 64 bits non supportés vers char",
        ));
    }
    let wide = LTy::Int {
        bits: 64,
        signed: ss,
    };
    let wv = coerce(&ta.src_v, &ta.src_lty, &wide, gen)?;
    let in_range = gen.fresh_var("tamax");
    let _ = writeln!(gen.out, "  {in_range} = icmp ule i64 {wv}, 1114111");
    let shifted = gen.fresh_var("tasub");
    let _ = writeln!(gen.out, "  {shifted} = sub i64 {wv}, 55296");
    let not_surrogate = gen.fresh_var("tasur");
    let _ = writeln!(gen.out, "  {not_surrogate} = icmp uge i64 {shifted}, 2048");
    let cond = gen.fresh_var("tac");
    let _ = writeln!(gen.out, "  {cond} = and i1 {in_range}, {not_surrogate}");
    emit_try_as_finish(ta, cond, wv, 0, gen)
}

/// Émet `c = icmp ule src, max_val` avec la source vue comme non signée
/// sur `wide_bits` bits.
fn emit_try_as_unsigned_max(
    ta: &TryAs,
    c: &str,
    wide_bits: u32,
    max_val: u128,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let wide_u = LTy::Int {
        bits: wide_bits,
        signed: false,
    };
    let wvu = coerce(&ta.src_v, &ta.src_lty, &wide_u, gen)?;
    let max_txt = if wide_bits <= 64 {
        format!("{}", max_val as i64)
    } else {
        format!("{}", max_val)
    };
    let _ = writeln!(
        gen.out,
        "  {} = icmp ule {} {}, {}",
        c,
        wide_u.llvm(),
        wvu,
        max_txt
    );
    Ok(())
}

/// `try_as` entier → flottant : conversion puis aller-retour, inexacte si
/// la valeur relue diffère.
fn emit_try_as_int_float(
    ta: &TryAs,
    ss: bool,
    sb: u32,
    fb: u32,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if sb > 128 {
        return Err(CodegenError::new(
            "try_as codegen: entier->float > 128 bits non supporté",
        ));
    }
    let fty = LTy::Float { bits: fb };
    let wide_bits = if sb > 64 { 128 } else { 64 };
    let wsrc = coerce(
        &ta.src_v,
        &ta.src_lty,
        &LTy::Int {
            bits: wide_bits,
            signed: ss,
        },
        gen,
    )?;
    let ity = if wide_bits == 64 { "i64" } else { "i128" };
    let cast = gen.fresh_var("tafc");
    let op = if ss { "sitofp" } else { "uitofp" };
    let _ = writeln!(
        gen.out,
        "  {} = {} {} {} to {}",
        cast,
        op,
        ity,
        wsrc,
        fty.llvm()
    );
    let back = gen.fresh_var("taback");
    let op2 = if ss { "fptosi" } else { "fptoui" };
    let _ = writeln!(
        gen.out,
        "  {} = {} {} {} to {}",
        back,
        op2,
        fty.llvm(),
        cast,
        ity
    );
    let eq = gen.fresh_var("taeq");
    let _ = writeln!(gen.out, "  {} = icmp eq {} {}, {}", eq, ity, back, wsrc);
    emit_try_as_finish(ta, eq, cast, 1, gen)
}

/// Émet `in_range` = la valeur `f64v` tient dans l'entier cible
/// (`ds`, `db`), bornes comprises.
fn emit_try_as_float_range(in_range: &str, f64v: &str, ds: bool, db: u32, gen: &mut FnGen) {
    if ds {
        let c1 = gen.fresh_var("tar1");
        let c2 = gen.fresh_var("tar2");
        if db == 64 {
            let _ = writeln!(
                gen.out,
                "  {} = fcmp oge double {}, -9223372036854775808.0",
                c1, f64v
            );
            let _ = writeln!(
                gen.out,
                "  {} = fcmp olt double {}, 9223372036854775808.0",
                c2, f64v
            );
        } else if db == 128 {
            // bornes puissances de deux exactes en f64
            let _ = writeln!(
                gen.out,
                "  {} = fcmp oge double {}, -170141183460469231731687303715884105728.0",
                c1, f64v
            );
            let _ = writeln!(
                gen.out,
                "  {} = fcmp olt double {}, 170141183460469231731687303715884105728.0",
                c2, f64v
            );
        } else {
            let min_val: i64 = -(1i64 << (db - 1));
            let max_val: i64 = (1i64 << (db - 1)) - 1;
            let min_f = gen.fresh_var("taminf");
            let max_f = gen.fresh_var("tamaxf");
            let _ = writeln!(gen.out, "  {} = sitofp i64 {} to double", min_f, min_val);
            let _ = writeln!(gen.out, "  {} = sitofp i64 {} to double", max_f, max_val);
            let _ = writeln!(gen.out, "  {} = fcmp oge double {}, {}", c1, f64v, min_f);
            let _ = writeln!(gen.out, "  {} = fcmp ole double {}, {}", c2, f64v, max_f);
        }
        let _ = writeln!(gen.out, "  {} = and i1 {}, {}", in_range, c1, c2);
    } else {
        let c0 = gen.fresh_var("tar0");
        let c1 = gen.fresh_var("tar1");
        let _ = writeln!(gen.out, "  {} = fcmp oge double {}, 0.0", c0, f64v);
        if db == 64 {
            let _ = writeln!(
                gen.out,
                "  {} = fcmp olt double {}, 18446744073709551616.0",
                c1, f64v
            );
        } else if db == 128 {
            let _ = writeln!(
                gen.out,
                "  {} = fcmp olt double {}, 340282366920938463463374607431768211456.0",
                c1, f64v
            );
        } else {
            let max_val: u64 = (1u64 << db) - 1;
            let max_f = gen.fresh_var("tamaxf");
            let _ = writeln!(
                gen.out,
                "  {} = uitofp i64 {} to double",
                max_f, max_val as i64
            );
            let _ = writeln!(gen.out, "  {} = fcmp ole double {}, {}", c1, f64v, max_f);
        }
        let _ = writeln!(gen.out, "  {} = and i1 {}, {}", in_range, c0, c1);
    }
}

/// `try_as` flottant → entier : trois issues (hors bornes, inexact, ok).
fn emit_try_as_float_int(
    ta: &TryAs,
    ds: bool,
    db: u32,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if db > 128 {
        return Err(CodegenError::new(
            "try_as codegen: float->entier > 128 bits non supporté",
        ));
    }
    let wide_bits = if db > 64 { 128 } else { 64 };
    let ity = if wide_bits == 64 { "i64" } else { "i128" };
    let f64v = coerce(&ta.src_v, &ta.src_lty, &LTy::Float { bits: 64 }, gen)?;
    let is_finite = gen.fresh_var("tafinite");
    let _ = writeln!(gen.out, "  {} = fcmp ord double {}, 0.0", is_finite, f64v);
    let in_range = gen.fresh_var("tarng");
    emit_try_as_float_range(&in_range, &f64v, ds, db, gen);
    let finite_and_range = gen.fresh_var("tafr");
    let _ = writeln!(
        gen.out,
        "  {} = and i1 {}, {}",
        finite_and_range, is_finite, in_range
    );
    let inexact_ok_b = gen.fresh_block("tainexact_ok");
    let out_b = gen.fresh_block("ta_out");
    let inexact_b = gen.fresh_block("ta_inexact");
    let join2 = gen.fresh_block("ta_join2");
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}",
        finite_and_range, inexact_ok_b, out_b
    );
    // dans les bornes : conversion puis aller-retour
    let _ = writeln!(gen.out, "{}:", inexact_ok_b);
    let castw = gen.fresh_var("taic");
    let op = if ds { "fptosi" } else { "fptoui" };
    let _ = writeln!(gen.out, "  {} = {} double {} to {}", castw, op, f64v, ity);
    let back = gen.fresh_var("tabackf");
    let op2 = if ds { "sitofp" } else { "uitofp" };
    let _ = writeln!(gen.out, "  {} = {} {} {} to double", back, op2, ity, castw);
    let eq = gen.fresh_var("tafeq");
    let _ = writeln!(gen.out, "  {} = fcmp oeq double {}, {}", eq, back, f64v);
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}",
        eq, ta.ok_b, inexact_b
    );
    // hors bornes
    let _ = writeln!(gen.out, "{}:", out_b);
    let e2 = emit_try_as_err_value(ta, 0, gen);
    let _ = writeln!(gen.out, "  br label %{}", join2);
    // inexact
    let _ = writeln!(gen.out, "{}:", inexact_b);
    let ie2 = emit_try_as_err_value(ta, 1, gen);
    let _ = writeln!(gen.out, "  br label %{}", join2);
    // ok
    let _ = writeln!(gen.out, "{}:", ta.ok_b);
    let cast = coerce(
        &castw,
        &LTy::Int {
            bits: wide_bits,
            signed: ds,
        },
        &ta.dst,
        gen,
    )?;
    let ok1 = emit_try_as_ok_value(ta, &cast, gen);
    let _ = writeln!(gen.out, "  br label %{}", join2);
    let _ = writeln!(gen.out, "{}:", join2);
    let phi = gen.fresh_var("tav");
    let _ = writeln!(
        gen.out,
        "  {} = phi {} [ {}, %{} ], [ {}, %{} ], [ {}, %{} ]",
        phi,
        ta.result.llvm(),
        ok1,
        ta.ok_b,
        e2,
        out_b,
        ie2,
        inexact_b
    );
    Ok((ta.result.clone(), phi))
}

/// Émet `dst = op from_ty val to to_ty`, ou `fadd val, 0.0` quand les deux
/// largeurs sont égales (`op` vaut alors `"fadd"`).
fn emit_float_resize(dst: &str, op: &str, val: &str, from: &LTy, to: &LTy, gen: &mut FnGen) {
    if op == "fadd" {
        let _ = writeln!(gen.out, "  {} = fadd {} {}, 0.0", dst, to.llvm(), val);
    } else {
        let _ = writeln!(
            gen.out,
            "  {} = {} {} {} to {}",
            dst,
            op,
            from.llvm(),
            val,
            to.llvm()
        );
    }
}

/// `try_as` flottant → flottant : conversion puis aller-retour.
fn emit_try_as_float_float(
    ta: &TryAs,
    sb: u32,
    db: u32,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let src_f = LTy::Float { bits: sb };
    let srcf = coerce(&ta.src_v, &ta.src_lty, &src_f, gen)?;
    let dstf_ty = LTy::Float { bits: db };
    let cast = gen.fresh_var("taff");
    let op = if db < sb {
        "fptrunc"
    } else if db > sb {
        "fpext"
    } else {
        "fadd"
    };
    emit_float_resize(&cast, op, &srcf, &src_f, &dstf_ty, gen);
    let back = gen.fresh_var("tabackff");
    let op2 = if db < sb {
        "fpext"
    } else if db > sb {
        "fptrunc"
    } else {
        "fadd"
    };
    emit_float_resize(&back, op2, &cast, &dstf_ty, &src_f, gen);
    let eq = gen.fresh_var("taffeq");
    let _ = writeln!(
        gen.out,
        "  {} = fcmp oeq {} {}, {}",
        eq,
        src_f.llvm(),
        back,
        srcf
    );
    emit_try_as_finish(ta, eq, cast, 1, gen)
}
