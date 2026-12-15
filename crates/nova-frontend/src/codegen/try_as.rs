//! Conversions numériques vérifiées `try_as<T>`.

use super::*;

pub(super) fn emit_try_as(
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if args.len() != 1 {
        return Err(CodegenError {
            message: "try_as attend exactement 1 argument".into(),
        });
    }
    let target_ty = match type_args.first() {
        Some(crate::ast::TypeArg::Type(t)) => gen.ty_of(t),
        _ => {
            return Err(CodegenError {
                message: "try_as exige un argument de type explicite".into(),
            })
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
    let ok_tag = 0i64;
    let err_tag = 1i64;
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

    // helper to emit phi result. err_kind: 0=OutOfRange, 1=Inexact
    let emit_finish = |gen: &mut FnGen,
                       cond: String,
                       cast: String,
                       err_kind: i64|
     -> Result<(LTy, String), CodegenError> {
        let _ = writeln!(
            gen.out,
            "  br i1 {}, label %{}, label %{}",
            cond, ok_b, bad_b
        );
        let _ = writeln!(gen.out, "{}:", ok_b);
        let ok0 = gen.fresh_var("taok");
        let ok1 = gen.fresh_var("taok");
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
            ok0,
            layout.lty.llvm(),
            ok_tag
        );
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} {}, {} {}, 1",
            ok1,
            layout.lty.llvm(),
            ok0,
            dst_lty.llvm(),
            cast
        );
        let _ = writeln!(gen.out, "  br label %{}", join);
        let _ = writeln!(gen.out, "{}:", bad_b);
        let e0 = gen.fresh_var("tae");
        let e1 = gen.fresh_var("tae");
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
            e0,
            err_layout.lty.llvm(),
            err_kind
        );
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
            e1,
            layout.lty.llvm(),
            err_tag
        );
        let e2 = gen.fresh_var("tae");
        let _ = writeln!(
            gen.out,
            "  {} = insertvalue {} {}, {} {}, 2",
            e2,
            layout.lty.llvm(),
            e1,
            err_layout.lty.llvm(),
            e0
        );
        let _ = writeln!(gen.out, "  br label %{}", join);
        let _ = writeln!(gen.out, "{}:", join);
        let phi = gen.fresh_var("tav");
        let _ = writeln!(
            gen.out,
            "  {} = phi {} [ {}, %{} ], [ {}, %{} ]",
            phi,
            layout.lty.llvm(),
            ok1,
            ok_b,
            e2,
            bad_b
        );
        Ok((layout.lty.clone(), phi))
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
        ) => {
            if *sb > 128 || *db > 128 {
                return Err(CodegenError {
                    message: "try_as codegen: entiers > 128 bits non supportés".into(),
                });
            }
            let wide_bits = (*sb).max(*db).max(8);
            let check_signed = *ss;
            let wide = LTy::Int {
                bits: wide_bits,
                signed: check_signed,
            };
            let wv = coerce(&src_v, &src_lty, &wide, gen)?;
            let mut cond = "true".to_string();
            let fmt_ival = |v: i128| -> String {
                if wide_bits <= 64 {
                    format!("{}", v as i64)
                } else {
                    format!("{}", v)
                }
            };
            let fmt_uval = |v: u128| -> String {
                if wide_bits <= 64 {
                    format!("{}", v as i64)
                } else {
                    format!("{}", v)
                }
            };
            if *ds {
                let min_val: i128 = if *db == 128 {
                    i128::MIN
                } else {
                    -(1i128 << (*db - 1))
                };
                if *ss {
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
            } else if *ss {
                let c = gen.fresh_var("taneg");
                let _ = writeln!(gen.out, "  {} = icmp sge {} {}, 0", c, wide.llvm(), wv);
                cond = c;
            }
            let need_max = if *ds {
                if *ss {
                    *sb >= *db
                } else {
                    (*sb as i32) >= (*db as i32)
                }
            } else if *ss {
                *db < 64
            } else {
                *sb > *db
            };
            if need_max {
                let c = gen.fresh_var("tamax");
                if *ds && *ss {
                    let max_val: i128 = if *db == 128 {
                        i128::MAX
                    } else {
                        (1i128 << (*db - 1)) - 1
                    };
                    let _ = writeln!(
                        gen.out,
                        "  {} = icmp sle {} {}, {}",
                        c,
                        wide.llvm(),
                        wv,
                        fmt_ival(max_val)
                    );
                } else if *ds && !*ss {
                    let max_val: u128 = if *db >= 127 {
                        i128::MAX as u128
                    } else {
                        (1u128 << (*db - 1)) - 1
                    };
                    let wvu = coerce(
                        &src_v,
                        &src_lty,
                        &LTy::Int {
                            bits: wide_bits,
                            signed: false,
                        },
                        gen,
                    )?;
                    let _ = writeln!(
                        gen.out,
                        "  {} = icmp ule {} {}, {}",
                        c,
                        LTy::Int {
                            bits: wide_bits,
                            signed: false
                        }
                        .llvm(),
                        wvu,
                        fmt_uval(max_val)
                    );
                } else {
                    let max_val: u128 = if *db >= 128 {
                        u128::MAX
                    } else if *db == 64 {
                        u64::MAX as u128
                    } else {
                        (1u128 << *db) - 1
                    };
                    // src is non-negative here when signed (checked above).
                    let wvu = coerce(
                        &src_v,
                        &src_lty,
                        &LTy::Int {
                            bits: wide_bits,
                            signed: false,
                        },
                        gen,
                    )?;
                    let _ = writeln!(
                        gen.out,
                        "  {} = icmp ule {} {}, {}",
                        c,
                        LTy::Int {
                            bits: wide_bits,
                            signed: false,
                        }
                        .llvm(),
                        wvu,
                        fmt_uval(max_val)
                    );
                }
                if cond == "true" {
                    cond = c;
                } else {
                    let c2 = gen.fresh_var("tac");
                    let _ = writeln!(gen.out, "  {} = and i1 {}, {}", c2, cond, c);
                    cond = c2;
                }
            }
            let cast = coerce(&src_v, &src_lty, &dst_lty, gen)?;
            emit_finish(gen, cond, cast, 0)
        }
        (
            Ty::Int {
                signed: ss,
                bits: sb,
            },
            Ty::Float { bits: fb },
        ) => {
            if *sb > 128 {
                return Err(CodegenError {
                    message: "try_as codegen: entier->float > 128 bits non supporté".into(),
                });
            }
            let fty = LTy::Float { bits: *fb };
            let wide_bits = if *sb > 64 { 128 } else { 64 };
            let wsrc = coerce(
                &src_v,
                &src_lty,
                &LTy::Int {
                    bits: wide_bits,
                    signed: *ss,
                },
                gen,
            )?;
            let ity = if wide_bits == 64 { "i64" } else { "i128" };
            let cast = gen.fresh_var("tafc");
            let op = if *ss { "sitofp" } else { "uitofp" };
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
            let op2 = if *ss { "fptosi" } else { "fptoui" };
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
            emit_finish(gen, eq, cast, 1)
        }
        (
            Ty::Float { bits: _fb },
            Ty::Int {
                signed: ds,
                bits: db,
            },
        ) => {
            if *db > 128 {
                return Err(CodegenError {
                    message: "try_as codegen: float->entier > 128 bits non supporté".into(),
                });
            }
            let wide_bits = if *db > 64 { 128 } else { 64 };
            let ity = if wide_bits == 64 { "i64" } else { "i128" };
            let f64v = coerce(&src_v, &src_lty, &LTy::Float { bits: 64 }, gen)?;
            let is_finite = gen.fresh_var("tafinite");
            let _ = writeln!(gen.out, "  {} = fcmp ord double {}, 0.0", is_finite, f64v);
            let in_range = gen.fresh_var("tarng");
            if *ds {
                let c1 = gen.fresh_var("tar1");
                let c2 = gen.fresh_var("tar2");
                if *db == 64 {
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
                } else if *db == 128 {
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
                    let min_val: i64 = -(1i64 << (*db - 1));
                    let max_val: i64 = (1i64 << (*db - 1)) - 1;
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
                if *db == 64 {
                    let _ = writeln!(
                        gen.out,
                        "  {} = fcmp olt double {}, 18446744073709551616.0",
                        c1, f64v
                    );
                } else if *db == 128 {
                    let _ = writeln!(
                        gen.out,
                        "  {} = fcmp olt double {}, 340282366920938463463374607431768211456.0",
                        c1, f64v
                    );
                } else {
                    let max_val: u64 = (1u64 << *db) - 1;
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
            // in range: cast then roundtrip
            let _ = writeln!(gen.out, "{}:", inexact_ok_b);
            let castw = gen.fresh_var("taic");
            let op = if *ds { "fptosi" } else { "fptoui" };
            let _ = writeln!(gen.out, "  {} = {} double {} to {}", castw, op, f64v, ity);
            let back = gen.fresh_var("tabackf");
            let op2 = if *ds { "sitofp" } else { "uitofp" };
            let _ = writeln!(gen.out, "  {} = {} {} {} to double", back, op2, ity, castw);
            let eq = gen.fresh_var("tafeq");
            let _ = writeln!(gen.out, "  {} = fcmp oeq double {}, {}", eq, back, f64v);
            let _ = writeln!(
                gen.out,
                "  br i1 {}, label %{}, label %{}",
                eq, ok_b, inexact_b
            );
            // out of range
            let _ = writeln!(gen.out, "{}:", out_b);
            let e0 = gen.fresh_var("tae");
            let e1 = gen.fresh_var("tae");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} zeroinitializer, i64 0, 0",
                e0,
                err_layout.lty.llvm()
            );
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
                e1,
                layout.lty.llvm(),
                err_tag
            );
            let e2 = gen.fresh_var("tae");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} {}, {} {}, 2",
                e2,
                layout.lty.llvm(),
                e1,
                err_layout.lty.llvm(),
                e0
            );
            let _ = writeln!(gen.out, "  br label %{}", join2);
            // inexact
            let _ = writeln!(gen.out, "{}:", inexact_b);
            let ie0 = gen.fresh_var("tae");
            let ie1 = gen.fresh_var("tae");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} zeroinitializer, i64 1, 0",
                ie0,
                err_layout.lty.llvm()
            );
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
                ie1,
                layout.lty.llvm(),
                err_tag
            );
            let ie2 = gen.fresh_var("tae");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} {}, {} {}, 2",
                ie2,
                layout.lty.llvm(),
                ie1,
                err_layout.lty.llvm(),
                ie0
            );
            let _ = writeln!(gen.out, "  br label %{}", join2);
            // ok
            let _ = writeln!(gen.out, "{}:", ok_b);
            let cast = coerce(
                &castw,
                &LTy::Int {
                    bits: wide_bits,
                    signed: *ds,
                },
                &dst_lty,
                gen,
            )?;
            let ok0 = gen.fresh_var("taok");
            let ok1 = gen.fresh_var("taok");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} zeroinitializer, i64 {}, 0",
                ok0,
                layout.lty.llvm(),
                ok_tag
            );
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {} {}, {} {}, 1",
                ok1,
                layout.lty.llvm(),
                ok0,
                dst_lty.llvm(),
                cast
            );
            let _ = writeln!(gen.out, "  br label %{}", join2);
            let _ = writeln!(gen.out, "{}:", join2);
            let phi = gen.fresh_var("tav");
            let _ = writeln!(
                gen.out,
                "  {} = phi {} [ {}, %{} ], [ {}, %{} ], [ {}, %{} ]",
                phi,
                layout.lty.llvm(),
                ok1,
                ok_b,
                e2,
                out_b,
                ie2,
                inexact_b
            );
            Ok((layout.lty, phi))
        }
        (Ty::Float { bits: sb }, Ty::Float { bits: db }) => {
            let srcf = coerce(&src_v, &src_lty, &LTy::Float { bits: *sb }, gen)?;
            let dstf_ty = LTy::Float { bits: *db };
            let cast = gen.fresh_var("taff");
            let op = if db < sb {
                "fptrunc"
            } else if db > sb {
                "fpext"
            } else {
                "fadd"
            };
            if op == "fadd" {
                let _ = writeln!(
                    gen.out,
                    "  {} = fadd {} {}, 0.0",
                    cast,
                    dstf_ty.llvm(),
                    srcf
                );
            } else {
                let _ = writeln!(
                    gen.out,
                    "  {} = {} {} {} to {}",
                    cast,
                    op,
                    LTy::Float { bits: *sb }.llvm(),
                    srcf,
                    dstf_ty.llvm()
                );
            }
            let back = gen.fresh_var("tabackff");
            let op2 = if db < sb {
                "fpext"
            } else if db > sb {
                "fptrunc"
            } else {
                "fadd"
            };
            if op2 == "fadd" {
                let _ = writeln!(
                    gen.out,
                    "  {} = fadd {} {}, 0.0",
                    back,
                    LTy::Float { bits: *sb }.llvm(),
                    cast
                );
            } else {
                let _ = writeln!(
                    gen.out,
                    "  {} = {} {} {} to {}",
                    back,
                    op2,
                    dstf_ty.llvm(),
                    cast,
                    LTy::Float { bits: *sb }.llvm()
                );
            }
            let eq = gen.fresh_var("taffeq");
            let _ = writeln!(
                gen.out,
                "  {} = fcmp oeq {} {}, {}",
                eq,
                LTy::Float { bits: *sb }.llvm(),
                back,
                srcf
            );
            emit_finish(gen, eq, cast, 1)
        }
        _ => Err(CodegenError {
            message: "try_as codegen: conversion numérique non supportée".into(),
        }),
    }
}
