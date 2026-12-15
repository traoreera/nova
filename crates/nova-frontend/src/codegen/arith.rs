//! Littéraux, contrôles de trap (division, décalage) et conversions entre types LLVM.

use super::*;

pub(super) fn literal_val(lit: &Literal, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    match lit {
        Literal::Bool { value, .. } => Ok((
            LTy::Bool,
            if *value {
                "true".into()
            } else {
                "false".into()
            },
        )),
        Literal::Integer { text, .. } => {
            // un littéral sans suffixe prend le type entier attendu
            // (`let big: i64 = 3000000000 * 2`) au lieu de `i32` par défaut
            let (_digits, suffix) = types::split_int_suffix(text);
            let ty = match (suffix, &gen.expected) {
                (None, Some(expected @ Ty::Int { .. })) => expected.clone(),
                _ => literal_ty(lit),
            };
            let lty = ty_llvm(&ty, gen.program)?;
            let digits = int_literal_decimal(text).ok_or_else(|| CodegenError {
                message: format!("littéral entier invalide '{}'", text),
            })?;
            Ok((lty, digits.to_string()))
        }
        Literal::Float { text, .. } => {
            let (_digits, suffix) = types::split_float_suffix(text);
            let ty = match (suffix, &gen.expected) {
                (None, Some(expected @ Ty::Float { .. })) => expected.clone(),
                _ => literal_ty(lit),
            };
            let lty = ty_llvm(&ty, gen.program)?;
            Ok((lty, float_literal(text)))
        }
        Literal::Char { text, .. } => {
            let c = text.chars().next().unwrap_or('\0');
            Ok((
                LTy::Int {
                    bits: 64,
                    signed: true,
                },
                (c as u32).to_string(),
            ))
        }
        Literal::String { text, .. } => {
            // `&'static str` = { ptr, i64 len } (len en octets, sans NUL)
            let (glob, _len) = gen.string_global(text);
            let t = gen.fresh_var("str");
            let arr_len = text.len() + 1;
            let _ = writeln!(
                gen.out,
                "  {} = getelementptr [{} x i8], ptr {}, i64 0, i64 0",
                t, arr_len, glob
            );
            let p0 = gen.fresh_var("strp0");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
                p0, t
            );
            let p1 = gen.fresh_var("strp");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
                p1,
                p0,
                text.len()
            );
            Ok((str_fat(), p1))
        }
        Literal::CString { text, .. } => {
            let (glob, len) = gen.string_global(text);
            let t = gen.fresh_var("cstr");
            let _ = writeln!(
                gen.out,
                "  {} = getelementptr [{} x i8], ptr {}, i64 0, i64 0",
                t, len, glob
            );
            Ok((LTy::Ptr, t))
        }
    }
}

/// Valeur décimale d'un littéral entier (radix, '_' ignorés, suffixe ôté).
pub(super) fn int_literal_decimal(text: &str) -> Option<i128> {
    let (digits, _suffix) = types::split_int_suffix(text);
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    let (radix, rest) = if let Some(h) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        (16, h.to_string())
    } else if let Some(b) = digits
        .strip_prefix("0b")
        .or_else(|| digits.strip_prefix("0B"))
    {
        (2, b.to_string())
    } else if let Some(o) = digits
        .strip_prefix("0o")
        .or_else(|| digits.strip_prefix("0O"))
    {
        (8, o.to_string())
    } else {
        (10, digits.clone())
    };
    i128::from_str_radix(&rest, radix).ok()
}

// ------------------------------------------------------------------
// coercions
// ------------------------------------------------------------------

/// `true` si `ty` est un entier signé (ou bool).
/// Préfixe du prédicat `icmp` d'ordre : `s` (signé) ou `u` (non signé).
/// Sans lui, `200u8 < 7u8` était évalué comme `-56 < 7`.
pub(super) fn int_cmp_prefix(ty: &LTy) -> &'static str {
    if int_signed(ty) {
        "s"
    } else {
        "u"
    }
}

pub(super) fn int_signed(ty: &LTy) -> bool {
    match ty {
        LTy::Int { signed, .. } => *signed,
        LTy::Bool => true,
        _ => false,
    }
}

/// Check de trap division/reste (spec 22.5) : division par zéro et
/// `MIN / -1` pour les signés. Émis avant l'instruction `sdiv`/`udiv`.
pub(super) fn emit_div_check(
    lval: &str,
    rval: &str,
    common: &LTy,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let LTy::Int { bits, signed } = common else {
        return Ok(());
    };
    let i64t = LTy::Int {
        bits: 64,
        signed: true,
    };
    let a = coerce(lval, common, &i64t, gen)?;
    let b = coerce(rval, common, &i64t, gen)?;
    if *signed {
        // MIN de la largeur : -2^(bits-1), calculé par décalage
        let min = i64::MIN >> (64 - (*bits).min(64));
        let _ = writeln!(
            gen.out,
            "  call void @nova_rt_sdiv(i64 {}, i64 {}, i64 {})",
            a, b, min
        );
    } else {
        let _ = writeln!(gen.out, "  call void @nova_rt_udiv(i64 {}, i64 {})", a, b);
    }
    Ok(())
}

/// Check de trap décalage (spec 22.5) : compte < largeur de l'opérande.
/// Le compte est étendu à i64 ; un compte négatif devient énorme en
/// non signé et est rejeté par `icmp uge`.
pub(super) fn emit_shift_check(
    rval: &str,
    common: &LTy,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let LTy::Int { bits, .. } = common else {
        return Ok(());
    };
    let i64t = LTy::Int {
        bits: 64,
        signed: true,
    };
    let n = coerce(rval, common, &i64t, gen)?;
    let _ = writeln!(
        gen.out,
        "  call void @nova_rt_shift(i64 {}, i64 {})",
        n, bits
    );
    Ok(())
}

pub(super) fn coerce(
    val: &str,
    from: &LTy,
    to: &LTy,
    gen: &mut FnGen,
) -> Result<String, CodegenError> {
    // même représentation LLVM → rien à faire (couvre aussi
    // i32 signé ↔ i32 non signé, même largeur)
    if from.llvm() == to.llvm() {
        return Ok(val.to_string());
    }
    let t = gen.fresh_var("cv");
    let instr = match (from, to) {
        (
            LTy::Int {
                bits: a,
                signed: sa,
            },
            LTy::Int { bits: b, .. },
        ) => {
            if a < b {
                let op = if *sa { "sext" } else { "zext" };
                format!("{} = {} i{} {} to i{}", t, op, a, val, b)
            } else {
                format!("{} = trunc i{} {} to i{}", t, a, val, b)
            }
        }
        (LTy::Bool, LTy::Int { bits, .. }) => {
            format!("{} = zext i1 {} to i{}", t, val, bits)
        }
        (LTy::Int { .. }, LTy::Bool) => {
            let ity = from.llvm();
            format!("{} = icmp ne {} {}, 0", t, ity, val)
        }
        (LTy::Int { .. }, LTy::Float { .. }) => {
            format!("{} = sitofp {} {} to {}", t, from.llvm(), val, to.llvm())
        }
        (LTy::Float { .. }, LTy::Int { signed, .. }) => {
            let op = if *signed { "fptosi" } else { "fptoui" };
            format!("{} = {} {} {} to {}", t, op, from.llvm(), val, to.llvm())
        }
        (LTy::Float { bits: a }, LTy::Float { bits: b }) => {
            if a < b {
                format!("{} = fpext float {} to double", t, val)
            } else {
                format!("{} = fptrunc double {} to float", t, val)
            }
        }
        (LTy::Bool, LTy::Float { .. }) => {
            format!("{} = sitofp i1 {} to {}", t, val, to.llvm())
        }
        (LTy::Float { .. }, LTy::Bool) => {
            format!("{} = fcmp une {} {}, 0.0", t, from.llvm(), val)
        }
        (LTy::Ptr, LTy::Int { .. }) => {
            format!("{} = ptrtoint ptr {} to i64", t, val)
        }
        (LTy::Int { .. }, LTy::Ptr) => {
            format!("{} = inttoptr i64 {} to ptr", t, val)
        }
        _ => {
            return Err(CodegenError {
                message: format!("conversion {} → {} non supportée", from.llvm(), to.llvm()),
            })
        }
    };
    let _ = writeln!(gen.out, "  {}", instr);
    Ok(t)
}
