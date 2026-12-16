//! Aiguillages `match` (littéraux, chaînes de comparaison, enums) et `except` (`SwitchType`).

use super::*;

pub(super) fn emit_switch(
    subject: &str,
    arms: &[(Pattern, usize)],
    otherwise: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let Some((alloca, ty)) = gen.lookup(subject) else {
        return Err(CodegenError {
            message: format!("sujet de match '{}' inconnu", subject),
        });
    };
    let t = gen.fresh_var("sw");
    let _ = writeln!(
        gen.out,
        "  {} = load {}, {} {}",
        t,
        ty.llvm(),
        ptr_ty(&ty),
        alloca
    );

    // sujet enum → dispatch sur le tag (extractvalue 0)
    if let Some(sty) = gen.sem_ty(subject) {
        if let Some((ename, eargs)) = as_enum(&sty, gen.program) {
            return emit_switch_enum(&t, &ty, &ename, &eargs, arms, otherwise, gen);
        }
        // motif emprunté : sujet `&Enum`, l'enum est lu à travers la référence
        if let Ty::Ref { inner, .. } = &sty {
            if let Some((ename, eargs)) = as_enum(inner, gen.program) {
                let enum_lt = ty_llvm(inner, gen.program)?;
                let whole = gen.fresh_var("swref");
                let _ = writeln!(gen.out, "  {} = load {}, ptr {}", whole, enum_lt.llvm(), t);
                return emit_switch_enum(&whole, &enum_lt, &ename, &eargs, arms, otherwise, gen);
            }
        }
    }

    // une plage (nova.md §23.18) n'est pas un cas de `switch` : chaîne de
    // comparaisons
    if arms
        .iter()
        .any(|(pattern, _)| matches!(pattern, Pattern::Range { .. }))
    {
        return emit_match_chain(subject, &ty, arms, otherwise, gen);
    }

    // sujets entiers/bool/char → instruction `switch`
    if ty.is_int()
        && !matches!(
            ty,
            LTy::Float { .. } | LTy::Ptr | LTy::Struct(_) | LTy::ExcPair
        )
    {
        let mut cases: Vec<(String, usize)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut default = otherwise;
        let mut default_set = false;
        for (pattern, target) in arms {
            match pattern {
                Pattern::Literal { literal, .. } => {
                    let Some(val) = literal_case(literal, &ty) else {
                        return Err(CodegenError {
                            message: "motif de match non supporté".into(),
                        });
                    };
                    if seen.insert(val.clone()) {
                        cases.push((val, *target));
                    }
                }
                Pattern::Wildcard { .. } | Pattern::Binding { .. } => {
                    if !default_set {
                        default = *target;
                        default_set = true;
                    }
                }
                _ => {
                    return Err(CodegenError {
                        message: "motif de match non supporté (variante/chemin)".into(),
                    });
                }
            }
        }
        let _ = writeln!(
            gen.out,
            "  switch {} {}, label %bb{} [",
            ty.llvm(),
            t,
            default
        );
        for (val, target) in cases {
            let _ = writeln!(gen.out, "    {} {}, label %bb{}", ty.llvm(), val, target);
        }
        let _ = writeln!(gen.out, "  ]");
        return Ok(());
    }

    // sujets flottants / pointeurs → chaîne de comparaisons en différé
    emit_match_chain(subject, &ty, arms, otherwise, gen)
}

/// Valeur d'un motif littéral dans le type du sujet.
pub(super) fn literal_case(lit: &Literal, subj: &LTy) -> Option<String> {
    match lit {
        Literal::Bool { value, .. } => Some(if *value { "1".into() } else { "0".into() }),
        Literal::Integer { text, .. } => int_literal_decimal(text).map(|d| d.to_string()),
        Literal::Char { text, .. } => text.chars().next().map(|c| (c as u32).to_string()),
        _ => None,
    }
    .map(|v| coerce_literal_str(&v, subj))
}

pub(super) fn coerce_literal_str(val: &str, subj: &LTy) -> String {
    // la valeur décimale est valide pour tout iN ; bool géré en amont
    let _ = subj;
    val.to_string()
}

/// Compare le sujet à chaque motif dans des blocs différés.
/// Compare le sujet à chaque motif littéral dans des blocs
/// différés (flottants et chaînes ; les entiers passent par `switch`).
/// Chaque bloc recharge le sujet depuis son alloca (pas de SSA
/// à travers les blocs).
pub(super) fn emit_match_chain(
    subject: &str,
    ty: &LTy,
    arms: &[(Pattern, usize)],
    otherwise: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let Some((alloca, _)) = gen.lookup(subject) else {
        return Err(CodegenError {
            message: format!("sujet de match '{}' inconnu", subject),
        });
    };
    // chk_i teste le bras i ; à défaut → chk_{i+1} ; fin → otherwise.
    // Wildcard/binding → branche directe et fin de chaîne.
    let n = arms.len();
    let chk_names: Vec<String> = (0..=n).map(|_| gen.fresh_block("mtchk")).collect();
    let _ = writeln!(gen.out, "  br label %{}", chk_names[0]);

    let mut emitted = 0usize; // nombre de blocs chk émis
    for (i, (pattern, target)) in arms.iter().enumerate() {
        let mut d = String::new();
        let _ = writeln!(d, "{}:", chk_names[i]);
        match pattern {
            Pattern::Literal { literal, .. } => {
                let next = if i + 1 < n {
                    chk_names[i + 1].clone()
                } else {
                    chk_names[n].clone()
                };
                let step = ChainStep {
                    index: gen.fresh_id(),
                    ty,
                    target: *target,
                    next: &next,
                };
                emit_chain_literal(&mut d, &step, literal, &alloca, gen)?;
            }
            Pattern::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                let next = if i + 1 < n {
                    chk_names[i + 1].clone()
                } else {
                    chk_names[n].clone()
                };
                let step = ChainStep {
                    index: gen.fresh_id(),
                    ty,
                    target: *target,
                    next: &next,
                };
                let signed = matches!(
                    gen.sem_ty(subject),
                    Some(crate::types::Ty::Int { signed: true, .. })
                );
                let bounds = RangeBounds {
                    start,
                    end,
                    inclusive: *inclusive,
                    signed,
                };
                emit_chain_range(&mut d, &step, &bounds, &alloca, gen)?;
            }
            Pattern::Wildcard { .. } | Pattern::Binding { .. } => {
                let _ = writeln!(d, "  br label %bb{}", target);
                gen.deferred.push(d);
                emitted += 1;
                break; // les bras suivants sont inaccessibles
            }
            _ => {
                return Err(CodegenError {
                    message: "motif de match non supporté (variante/chemin)".into(),
                });
            }
        }
        gen.deferred.push(d);
        emitted += 1;
    }
    // bloc final : aucun motif → otherwise (seulement si tous les
    // bras étaient des littéraux, sinon il est mort)
    if emitted == n {
        let mut d = String::new();
        let _ = writeln!(d, "{}:", chk_names[n]);
        let _ = writeln!(d, "  br label %bb{}", otherwise);
        gen.deferred.push(d);
    }
    Ok(())
}

/// Bras littéral d'une chaîne de comparaisons (`index` : numéro unique qui
/// nomme ses valeurs, deux chaînes pouvant partager une fonction) : type du sujet,
/// bloc MIR cible si égal, bloc de test suivant sinon.
struct ChainStep<'a> {
    index: usize,
    ty: &'a LTy,
    target: usize,
    next: &'a str,
}

/// Recharge le sujet puis le compare au littéral (flottant ou chaîne) du
/// bras ; écrit le bloc dans `d`.
fn emit_chain_literal(
    d: &mut String,
    step: &ChainStep<'_>,
    literal: &Literal,
    alloca: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let ChainStep {
        index: i,
        ty,
        target,
        next,
    } = *step;
    // recharge le sujet
    let ld = format!("%mld_{}", i);
    let _ = writeln!(
        d,
        "  {} = load {}, {} {}",
        ld,
        ty.llvm(),
        ptr_ty(ty),
        alloca
    );
    match literal {
        Literal::Float { text, .. } if matches!(ty, LTy::Float { .. }) => {
            let eq = format!("%meq_{}", i);
            let _ = writeln!(
                d,
                "  {} = fcmp oeq {} {}, {}",
                eq,
                ty.llvm(),
                ld,
                float_literal(text)
            );
            let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", eq, target, next);
        }
        // entier, char ou bool mêlé à des plages : égalité
        Literal::Integer { .. } | Literal::Char { .. } | Literal::Bool { .. } if ty.is_int() => {
            let Some(value) = literal_case(literal, ty) else {
                return Err(CodegenError {
                    message: "motif de match non supporté".into(),
                });
            };
            let eq = gen.fresh_var("meq");
            let _ = writeln!(d, "  {} = icmp eq {} {}, {}", eq, ty.llvm(), ld, value);
            let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", eq, target, next);
        }
        Literal::String { text, .. } if is_str_fat(ty) || *ty == LTy::Ptr => {
            let (glob, _len) = gen.string_global(text);
            emit_chain_str_test(d, step, &ld, &glob, text.len() as i64);
        }
        _ => {
            return Err(CodegenError {
                message: format!(
                    "motif de match {:?} non supporté sur {}",
                    std::mem::discriminant(literal),
                    ty.llvm()
                ),
            });
        }
    }
    Ok(())
}

/// Bornes d'un motif de plage et signe de la comparaison.
struct RangeBounds<'a> {
    start: &'a Literal,
    end: &'a Literal,
    inclusive: bool,
    signed: bool,
}

/// Recharge le sujet entier (ou `char`) et teste `début <= sujet` et
/// `sujet < fin` (`<=` pour `..=`), signés ou non selon le type du sujet.
fn emit_chain_range(
    d: &mut String,
    step: &ChainStep<'_>,
    bounds: &RangeBounds<'_>,
    alloca: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let ChainStep {
        ty, target, next, ..
    } = *step;
    let (Some(low), Some(high)) = (
        crate::types::literal_bound(bounds.start),
        crate::types::literal_bound(bounds.end),
    ) else {
        return Err(CodegenError {
            message: "bornes de plage non supportées".into(),
        });
    };
    if !ty.is_int() {
        return Err(CodegenError {
            message: format!("motif de plage non supporté sur {}", ty.llvm()),
        });
    }
    let sign = if bounds.signed { "s" } else { "u" };
    let upper = if bounds.inclusive { "le" } else { "lt" };
    let ld = gen.fresh_var("mrld");
    let ge = gen.fresh_var("mrge");
    let lt = gen.fresh_var("mrlt");
    let ok = gen.fresh_var("mrok");
    let llvm = ty.llvm();
    let _ = writeln!(d, "  {ld} = load {llvm}, {} {alloca}", ptr_ty(ty));
    let _ = writeln!(d, "  {ge} = icmp {sign}ge {llvm} {ld}, {low}");
    let _ = writeln!(d, "  {lt} = icmp {sign}{upper} {llvm} {ld}, {high}");
    let _ = writeln!(d, "  {ok} = and i1 {ge}, {lt}");
    let _ = writeln!(d, "  br i1 {ok}, label %bb{target}, label %{next}");
    Ok(())
}

/// Égalité du sujet chargé `ld` avec le littéral chaîne global `glob` :
/// `&str` = `{ptr, len}` (longueur égale ET `memcmp == 0`, pas de
/// sur-lecture) ; pointeur C NUL-terminé : `strcmp`.
fn emit_chain_str_test(d: &mut String, step: &ChainStep<'_>, ld: &str, glob: &str, pat_len: i64) {
    let ChainStep {
        index: i,
        ty,
        target,
        next,
    } = *step;
    if is_str_fat(ty) {
        let sp = format!("%msp_{}", i);
        let sl = format!("%msl_{}", i);
        let _ = writeln!(d, "  {} = extractvalue {{ ptr, i64 }} {}, 0", sp, ld);
        let _ = writeln!(d, "  {} = extractvalue {{ ptr, i64 }} {}, 1", sl, ld);
        let le = format!("%mle_{}", i);
        let _ = writeln!(d, "  {} = icmp eq i64 {}, {}", le, sl, pat_len);
        let mc = format!("%mmc_{}", i);
        let _ = writeln!(
            d,
            "  {} = call i32 @memcmp(ptr {}, ptr {}, i64 {})",
            mc, sp, glob, pat_len
        );
        let me = format!("%mme_{}", i);
        let _ = writeln!(d, "  {} = icmp eq i32 {}, 0", me, mc);
        let ok = format!("%mok_{}", i);
        let _ = writeln!(d, "  {} = and i1 {}, {}", ok, le, me);
        let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", ok, target, next);
    } else {
        let sc = format!("%msc_{}", i);
        let eq = format!("%meq_{}", i);
        let _ = writeln!(d, "  {} = call i32 @strcmp(ptr {}, ptr {})", sc, ld, glob);
        let _ = writeln!(d, "  {} = icmp eq i32 {}, 0", eq, sc);
        let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", eq, target, next);
    }
}

/// `match` sur un enum : compare le tag (i64, slot 0) à chaque variante.
/// Les liaisons de payload sont extraites par `LetVariant` dans les
/// blocs cibles ; seuls les motifs `Var(a, b)` à champs `Binding`/
/// `Wildcard` sont supportés.
pub(super) fn emit_switch_enum(
    whole: &str,
    ty: &LTy,
    ename: &str,
    eargs: &[Ty],
    arms: &[(Pattern, usize)],
    otherwise: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let layout = enum_layout(ename, eargs, gen.program)?;
    let tag = gen.fresh_var("etag");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, 0",
        tag,
        ty.llvm(),
        whole
    );
    let n = arms.len();
    let chk_names: Vec<String> = (0..=n).map(|_| gen.fresh_block("mvchk")).collect();
    let _ = writeln!(gen.out, "  br label %{}", chk_names[0]);
    let mut emitted = 0usize;
    for (i, (pattern, target)) in arms.iter().enumerate() {
        let mut d = String::new();
        let _ = writeln!(d, "{}:", chk_names[i]);
        match pattern {
            Pattern::TupleVariant { path, args, .. } => {
                for a in args {
                    if !matches!(a, Pattern::Binding { .. } | Pattern::Wildcard { .. }) {
                        return Err(CodegenError {
                            message: "motif imbriqué dans une variante non supporté (v0.1)".into(),
                        });
                    }
                }
                let vname = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
                let Some((tagval, _, _)) = layout
                    .variants
                    .iter()
                    .find(|(_, vn, _)| vn == vname)
                    .map(|(t, vn, s)| (*t, vn.clone(), s.clone()))
                else {
                    return Err(CodegenError {
                        message: format!("variante '{}.{}' inconnue", ename, vname),
                    });
                };
                let cmp = gen.fresh_var("mvcmp");
                let next = if i + 1 < n {
                    chk_names[i + 1].clone()
                } else {
                    chk_names[n].clone()
                };
                let _ = writeln!(d, "  {} = icmp eq i64 {}, {}", cmp, tag, tagval);
                let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", cmp, target, next);
            }
            Pattern::Wildcard { .. } | Pattern::Binding { .. } => {
                let _ = writeln!(d, "  br label %bb{}", target);
                gen.deferred.push(d);
                break; // les bras suivants sont inaccessibles
            }
            _ => {
                return Err(CodegenError {
                    message: "motif de match non supporté sur un enum".into(),
                });
            }
        }
        gen.deferred.push(d);
        emitted += 1;
    }
    if emitted == n {
        let mut d = String::new();
        let _ = writeln!(d, "{}:", chk_names[n]);
        let _ = writeln!(d, "  br label %bb{}", otherwise);
        gen.deferred.push(d);
    }
    Ok(())
}

pub(super) fn float_literal(text: &str) -> String {
    let cleaned: String = text
        .trim_end_matches("f32")
        .trim_end_matches("f64")
        .replace('_', "");
    if cleaned.contains('.') || cleaned.contains('e') || cleaned.contains('E') {
        cleaned
    } else {
        format!("{}.0", cleaned)
    }
}

// ------------------------------------------------------------------
// try/except : SwitchType
// ------------------------------------------------------------------

pub(super) fn emit_switch_type(
    subject: &str,
    arms: &[(Option<crate::ast::Type>, usize)],
    otherwise: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    // Le bloc dispatch est émis avant les blocs du corps du `try`
    // où `LetExc` crée l'alloca de `__exc` : on l'alloue à la volée
    // si nécessaire (le `store` du raise la retrouvera via `vars`).
    let (alloca, ty) = match gen.lookup(subject) {
        Some(found) => found,
        None => {
            let alloca = gen.fresh_var(subject);
            let _ = writeln!(gen.out, "  {} = alloca {}", alloca, LTy::ExcPair.llvm());
            gen.vars
                .insert(subject.to_string(), (alloca.clone(), LTy::ExcPair));
            (alloca, LTy::ExcPair)
        }
    };
    if ty != LTy::ExcPair {
        return Err(CodegenError {
            message: "SwitchType sur une valeur non exception".into(),
        });
    }
    // charge la paire, extrait le tag, le stocke dans un alloca
    // (les blocs différés ne peuvent pas réutiliser les valeurs SSA)
    let pair = gen.fresh_var("exc");
    let _ = writeln!(
        gen.out,
        "  {} = load {{ ptr, i64 }}, {{ ptr, i64 }}* {}",
        pair, alloca
    );
    let tag = gen.fresh_var("tag");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {{ ptr, i64 }} {}, 0",
        tag, pair
    );
    let tag_alloca = gen.fresh_var("taga");
    let _ = writeln!(gen.out, "  {} = alloca ptr", tag_alloca);
    let _ = writeln!(gen.out, "  store ptr {}, ptr {}", tag, tag_alloca);

    // chk_i teste le bras i ; à défaut → chk_{i+1} ; fin → otherwise.
    // Un `except` sans type matche tout et termine la chaîne.
    let n = arms.len();
    let chk_names: Vec<String> = (0..=n).map(|_| gen.fresh_block("excchk")).collect();
    let _ = writeln!(gen.out, "  br label %{}", chk_names[0]);

    let mut emitted = 0usize;
    for (i, (arm_ty, target)) in arms.iter().enumerate() {
        let mut d = String::new();
        let _ = writeln!(d, "{}:", chk_names[i]);
        match arm_ty {
            Some(ast_ty) => {
                let ty = gen.ty_of(ast_ty);
                let tag_str = ty.display();
                let (glob, _len) = gen.exc_tag_global(&tag_str);
                let tagld = gen.fresh_var("tagld");
                let sc = gen.fresh_var("sc");
                let eq = gen.fresh_var("eq");
                let next = &chk_names[i + 1];
                let _ = writeln!(d, "  {} = load ptr, ptr {}", tagld, tag_alloca);
                let _ = writeln!(
                    d,
                    "  {} = call i32 @strcmp(ptr {}, ptr {})",
                    sc, tagld, glob
                );
                let _ = writeln!(d, "  {} = icmp eq i32 {}, 0", eq, sc);
                let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", eq, target, next);
            }
            None => {
                let _ = writeln!(d, "  br label %bb{}", target);
                gen.deferred.push(d);
                emitted += 1;
                break; // les bras suivants sont inaccessibles
            }
        }
        gen.deferred.push(d);
        emitted += 1;
    }
    // bloc final : aucun except ne correspond → propagation
    // (émis seulement si la chaîne n'a pas été coupée par un fourre-tout)
    if emitted == n {
        let mut d = String::new();
        let _ = writeln!(d, "{}:", chk_names[n]);
        let _ = writeln!(d, "  br label %bb{}", otherwise);
        gen.deferred.push(d);
    }
    Ok(())
}

// ------------------------------------------------------------------
// expressions
// ------------------------------------------------------------------
