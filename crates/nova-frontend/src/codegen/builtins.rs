//! Builtins : `String.from`, `mem.*`, `hash`/`equal` structurels, alignements.

use super::*;

/// `String.from(&str)` : alloue len+1 octets, copie, NUL final.
/// Retourne la paire `{ ptr, i64 }` (buffer, longueur en octets).
pub(super) fn emit_string_from(
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let [arg] = args else {
        return Err(CodegenError {
            message: "String.from attend exactement 1 argument".into(),
        });
    };
    let (t, mut v) = eval_expr(arg, gen)?;
    // `&string` : pointeur vers la paire `{ptr, len}`, lue sur place (avant,
    // ce pointeur était pris pour une chaîne C et mesuré par `strlen`)
    let is_string_ref = matches!(&t, LTy::Ptr)
        && matches!(expr_ty(arg, gen), Ty::Ref { inner, .. } if matches!(*inner, Ty::String));
    let t = if is_string_ref {
        let pair = gen.fresh_var("strref");
        let _ = writeln!(gen.out, "  {pair} = load {{ ptr, i64 }}, ptr {v}");
        v = pair;
        str_fat()
    } else {
        t
    };
    // &str/string = { ptr, i64 len } : longueur exacte, les '\0'
    // intérieurs sont préservés (plus de strlen)
    let (src, len) = if is_str_fat(&t) {
        let p = gen.fresh_var("ssrc");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, v);
        let l = gen.fresh_var("slen");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", l, v);
        (p, l)
    } else if t == LTy::Ptr {
        // repli : pointeur C NUL-terminé
        let l = gen.fresh_var("slen");
        let _ = writeln!(gen.out, "  {} = call i64 @strlen(ptr {})", l, v);
        (v.clone(), l)
    } else {
        return Err(CodegenError {
            message: "String.from attend un &str".into(),
        });
    };
    let size = gen.fresh_var("ssz");
    let _ = writeln!(gen.out, "  {} = add i64 {}, 1", size, len);
    let buf = gen.fresh_var("sbuf");
    let _ = writeln!(gen.out, "  {} = call ptr @nova_rt_alloc(i64 {})", buf, size);
    let _ = writeln!(
        gen.out,
        "  call ptr @memcpy(ptr {}, ptr {}, i64 {})",
        buf, src, len
    );
    // octet NUL final à buf[len]
    let end = gen.fresh_var("send");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr i8, ptr {}, i64 {}",
        end, buf, len
    );
    let _ = writeln!(gen.out, "  store i8 0, ptr {}", end);
    // { ptr, i64 }
    let st = str_fat();
    let p0 = gen.fresh_var("sp0");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
        p0, buf
    );
    let p1 = gen.fresh_var("sp");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
        p1, p0, len
    );
    Ok((st, p1))
}

/// Convertit une valeur entière LLVM vers un autre type entier
/// (sext/zext/trunc) — pour `mem.write<T>` avec littéral.
pub(super) fn coerce_int(
    val: &str,
    from: &LTy,
    to: &LTy,
    gen: &mut FnGen,
) -> Result<String, CodegenError> {
    let (
        LTy::Int {
            bits: fb,
            signed: fs,
        },
        LTy::Int {
            bits: tb,
            signed: _ts,
        },
    ) = (from, to)
    else {
        return Ok(val.to_string());
    };
    if fb == tb {
        return Ok(val.to_string());
    }
    let t = gen.fresh_var("ci");
    if tb > fb {
        let op = if *fs { "sext" } else { "zext" };
        let _ = writeln!(gen.out, "  {} = {} i{} {} to i{}", t, op, fb, val, tb);
    } else {
        let _ = writeln!(gen.out, "  {} = trunc i{} {} to i{}", t, fb, val, tb);
    }
    Ok(t)
}

/// `sizeof(T)` en i64 via le piège GEP standard : adresse de
/// l'élément 1 depuis `null`.
pub(super) fn emit_sizeof(lty: &LTy, gen: &mut FnGen) -> String {
    let gep = gen.fresh_var("eszp");
    let sz = gen.fresh_var("esz");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr null, i64 1",
        gep,
        lty.llvm()
    );
    let _ = writeln!(gen.out, "  {} = ptrtoint ptr {} to i64", sz, gep);
    sz
}

/// Adresse de l'élément `index` d'un tampon `ptr` : `ptr + index *
/// sizeof(T)`.
pub(super) fn emit_elem_addr(ptr: &str, index_i64: &str, lty: &LTy, gen: &mut FnGen) -> String {
    let sz = emit_sizeof(lty, gen);
    let off = gen.fresh_var("eoff");
    let _ = writeln!(gen.out, "  {} = mul i64 {}, {}", off, index_i64, sz);
    let p = gen.fresh_var("ep");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr i8, ptr {}, i64 {}",
        p, ptr, off
    );
    p
}

/// Type d'élément d'un builtin `mem.*` typé : argument de type
/// explicite, ou (pour `write`) inféré de la valeur.
pub(super) fn mem_elem_ty(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Result<Ty, CodegenError> {
    if let Some(crate::ast::TypeArg::Type(t)) = type_args.first() {
        return Ok(gen.ty_of(t));
    }
    if name == "write" {
        return Ok(types::mem_write_elem(
            &args[2],
            expr_ty(&args[2], gen),
            &expr_ty(&args[0], gen),
        ));
    }
    Err(CodegenError {
        message: format!("mem.{name} exige un argument de type"),
    })
}

/// Builtins `mem.*` (§4.4) : allocation, réallocation, libération et
/// accès typé par index d'élément — tout en `unsafe` côté typage.
pub(super) fn emit_mem_call(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    match name {
        "alloc" | "alloc_aligned" | "realloc" | "free" => emit_mem_alloc(name, args, gen),
        "cast" => emit_mem_cast(args, type_args, gen),
        "size_of" => {
            let elem = mem_elem_ty(name, args, type_args, gen)?;
            let lty = ty_llvm(&elem, gen.program)?;
            let sz = emit_sizeof(&lty, gen);
            Ok((
                LTy::Int {
                    bits: 64,
                    signed: false,
                },
                sz,
            ))
        }
        "align_of" => {
            let elem = mem_elem_ty(name, args, type_args, gen)?;
            let a = ty_align_bytes(&elem, gen.program, 0);
            Ok((
                LTy::Int {
                    bits: 64,
                    signed: false,
                },
                a.to_string(),
            ))
        }
        "hash" | "equal" => emit_mem_hash_equal(name, args, type_args, gen),
        "is_null" => {
            let (t, v) = eval_expr(&args[0], gen)?;
            if !matches!(t, LTy::Ptr) {
                return Err(CodegenError {
                    message: "mem.is_null attend un pointeur brut fin (pas un objet dyn)".into(),
                });
            }
            let r = gen.fresh_var("isnull");
            let _ = writeln!(gen.out, "  {r} = icmp eq ptr {v}, null");
            Ok((LTy::Bool, r))
        }
        "str_ptr" | "str_len" => emit_mem_str_part(name, args, gen),
        "str_from_raw" | "string_from_raw" => emit_mem_str_from_raw(name, args, gen),
        "addr" | "read" | "write" | "drop_in_place" => {
            emit_mem_elem_access(name, args, type_args, gen)
        }
        _ => Err(CodegenError {
            message: format!("mem.{name} inconnu"),
        }),
    }
}

/// Évalue un argument entier et le convertit en `i64`.
fn eval_i64_arg(gen: &mut FnGen, arg: &Expr) -> Result<String, CodegenError> {
    let (t, v) = eval_expr(arg, gen)?;
    to_i64(&v, &t, gen)
}

/// `mem.alloc`, `mem.alloc_aligned`, `mem.realloc` et `mem.free`.
fn emit_mem_alloc(
    name: &str,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    match name {
        "alloc" => {
            let i = eval_i64_arg(gen, &args[0])?;
            let r = gen.fresh_var("memp");
            let _ = writeln!(gen.out, "  {} = call ptr @nova_rt_alloc(i64 {})", r, i);
            Ok((LTy::Ptr, r))
        }
        "alloc_aligned" => {
            let s = eval_i64_arg(gen, &args[0])?;
            let a = eval_i64_arg(gen, &args[1])?;
            let r = gen.fresh_var("memp");
            let _ = writeln!(
                gen.out,
                "  {} = call ptr @nova_rt_alloc_aligned(i64 {}, i64 {})",
                r, s, a
            );
            Ok((LTy::Ptr, r))
        }
        "realloc" => {
            let (_, pv) = eval_expr(&args[0], gen)?;
            let i = eval_i64_arg(gen, &args[1])?;
            let r = gen.fresh_var("memp");
            let _ = writeln!(
                gen.out,
                "  {} = call ptr @nova_rt_realloc(ptr {}, i64 {})",
                r, pv, i
            );
            Ok((LTy::Ptr, r))
        }
        _ => {
            let (_, pv) = eval_expr(&args[0], gen)?;
            let _ = writeln!(gen.out, "  call void @free(ptr {})", pv);
            Ok((LTy::Void, String::new()))
        }
    }
}

/// `mem.cast<T>(p)` : réinterprétation, le pointeur brut est déjà `ptr`.
fn emit_mem_cast(
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (lty, pv) = eval_expr(&args[0], gen)?;
    if lty == dyn_fat() {
        // pointeur gras : vers `*mut dyn J` il reste gras, vers un type
        // concret on ne garde que la donnée
        let to_dyn = matches!(
            type_args.first(),
            Some(crate::ast::TypeArg::Type(t)) if matches!(gen.ty_of(t), Ty::Dyn { .. })
        );
        if to_dyn {
            return Ok((lty, pv));
        }
        let thin = gen.fresh_var("dyn_thin");
        let _ = writeln!(gen.out, "  {thin} = extractvalue {{ ptr, ptr }} {pv}, 0");
        return Ok((LTy::Ptr, thin));
    }
    Ok((LTy::Ptr, pv))
}

/// `mem.hash<K>(&k) -> u64` et `mem.equal<K>(&a, &b) -> bool` :
/// structurels, par référence (la clé n'est ni copiée ni déplacée).
fn emit_mem_hash_equal(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let key = mem_elem_ty(name, args, type_args, gen)?;
    let lty = ty_llvm(&key, gen.program)?;
    let mut loaded = Vec::new();
    for arg in args {
        // `&2` : le type clé attendu donne sa largeur au temporaire
        gen.expected = Some(Ty::Ref {
            mutable: false,
            inner: Box::new(key.clone()),
        });
        let r = eval_expr(arg, gen);
        gen.expected = None;
        let (_, ptr) = r?;
        let v = gen.fresh_var("hkey");
        let _ = writeln!(gen.out, "  {} = load {}, ptr {}", v, lty.llvm(), ptr);
        loaded.push(v);
    }
    if name == "hash" {
        let h = emit_hash_value(&key, &lty, &loaded[0], gen)?;
        Ok((
            LTy::Int {
                bits: 64,
                signed: false,
            },
            h,
        ))
    } else {
        let e = emit_equal_value(&key, &lty, &loaded[0], &loaded[1], gen)?;
        Ok((LTy::Bool, e))
    }
}

/// `mem.str_ptr`/`mem.str_len` : pointeur de données / longueur d'une
/// chaîne `{ ptr, i64 }`.
fn emit_mem_str_part(
    name: &str,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (t, mut v) = eval_expr(&args[0], gen)?;
    // `&string` : pointeur vers la paire `{ptr, len}`, lue sur place
    let is_string_ref = matches!(&t, LTy::Ptr)
        && matches!(expr_ty(&args[0], gen), Ty::Ref { inner, .. } if matches!(*inner, Ty::String));
    if is_string_ref {
        let pair = gen.fresh_var("strref");
        let _ = writeln!(gen.out, "  {pair} = load {{ ptr, i64 }}, ptr {v}");
        v = pair;
    } else if !is_str_fat(&t) {
        return Err(CodegenError {
            message: format!("mem.{name} attend une chaîne (&str, string ou &string)"),
        });
    }
    let field = if name == "str_ptr" { 0 } else { 1 };
    let r = gen.fresh_var("mstr");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {{ ptr, i64 }} {}, {}",
        r, v, field
    );
    if name == "str_ptr" {
        Ok((LTy::Ptr, r))
    } else {
        Ok((
            LTy::Int {
                bits: 64,
                signed: false,
            },
            r,
        ))
    }
}

/// `(pointeur, longueur)` → `&str` (vue, `str_from_raw`) ou `string`
/// (copie NUL-terminée, `string_from_raw`).
fn emit_mem_str_from_raw(
    name: &str,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (_, pv) = eval_expr(&args[0], gen)?;
    let len = eval_i64_arg(gen, &args[1])?;
    let data = if name == "str_from_raw" {
        pv
    } else {
        let size = gen.fresh_var("ssz");
        let _ = writeln!(gen.out, "  {} = add i64 {}, 1", size, len);
        let buf = gen.fresh_var("sbuf");
        let _ = writeln!(gen.out, "  {} = call ptr @nova_rt_alloc(i64 {})", buf, size);
        let _ = writeln!(
            gen.out,
            "  call ptr @memcpy(ptr {}, ptr {}, i64 {})",
            buf, pv, len
        );
        let end = gen.fresh_var("send");
        let _ = writeln!(
            gen.out,
            "  {} = getelementptr i8, ptr {}, i64 {}",
            end, buf, len
        );
        let _ = writeln!(gen.out, "  store i8 0, ptr {}", end);
        buf
    };
    let p0 = gen.fresh_var("sp0");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
        p0, data
    );
    let p1 = gen.fresh_var("sp");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
        p1, p0, len
    );
    Ok((str_fat(), p1))
}

/// `mem.addr`/`read`/`write`/`drop_in_place` sur l'élément d'indice
/// donné (en éléments, pas en octets).
fn emit_mem_elem_access(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let elem = mem_elem_ty(name, args, type_args, gen)?;
    // `mem.*<dyn I>` : l'objet n'a ni taille ni indice, le pointeur est gras
    if matches!(elem, Ty::Dyn { .. }) {
        return emit_mem_dyn(name, &elem, args, gen);
    }
    let lty = ty_llvm(&elem, gen.program)?;
    let (_, pv) = eval_expr(&args[0], gen)?;
    let idx = eval_i64_arg(gen, &args[1])?;
    let p = emit_elem_addr(&pv, &idx, &lty, gen);
    match name {
        "addr" => Ok((LTy::Ptr, p)),
        "read" => {
            let v = gen.fresh_var("mrd");
            let _ = writeln!(gen.out, "  {} = load {}, ptr {}", v, lty.llvm(), p);
            Ok((lty, v))
        }
        "write" => {
            // un littéral sans suffixe adopte le type écrit (`mem_write_elem`)
            let saved = gen.expected.replace(elem.clone());
            let value = eval_expr(&args[2], gen);
            gen.expected = saved;
            let (vt, vv) = value?;
            let cv = coerce_int(&vv, &vt, &lty, gen)?;
            let _ = writeln!(gen.out, "  store {} {}, ptr {}", lty.llvm(), cv, p);
            Ok((LTy::Void, String::new()))
        }
        _ => {
            // drop_in_place : charge l'élément puis destructeur
            let v = gen.fresh_var("mdr");
            let _ = writeln!(gen.out, "  {} = load {}, ptr {}", v, lty.llvm(), p);
            emit_deep_free(&elem, &lty, &v, gen)?;
            Ok((LTy::Void, String::new()))
        }
    }
}

/// `mem.addr<dyn I>(p, 0)` rend le pointeur gras ; `mem.drop_in_place<dyn I>(p, 0)`
/// appelle le destructeur rangé dans la vtable (entrée 0, null si rien à détruire).
/// `read`/`write` exigeraient la taille de l'objet : refusés.
pub(super) fn emit_mem_dyn(
    name: &str,
    elem: &Ty,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    if !matches!(name, "addr" | "drop_in_place") {
        return Err(CodegenError {
            message: format!(
                "mem.{name}<{}> : un objet-interface n'a pas de taille connue",
                elem.display()
            ),
        });
    }
    let (_, fat) = eval_expr(&args[0], gen)?;
    // l'indice ne peut être que 0 : on l'évalue pour ses effets
    let _ = eval_expr(&args[1], gen)?;
    if name == "addr" {
        return Ok((dyn_fat(), fat));
    }
    let data = gen.fresh_var("dyn_obj");
    let vtable = gen.fresh_var("dyn_vtable");
    let glue = gen.fresh_var("dyn_glue");
    let has_glue = gen.fresh_var("dyn_has_glue");
    let call_label = gen.fresh_block("dyn_drop");
    let end_label = gen.fresh_block("dyn_drop_end");
    let _ = writeln!(gen.out, "  {data} = extractvalue {{ ptr, ptr }} {fat}, 0");
    let _ = writeln!(gen.out, "  {vtable} = extractvalue {{ ptr, ptr }} {fat}, 1");
    let _ = writeln!(gen.out, "  {glue} = load ptr, ptr {vtable}");
    let _ = writeln!(gen.out, "  {has_glue} = icmp ne ptr {glue}, null");
    let _ = writeln!(
        gen.out,
        "  br i1 {has_glue}, label %{call_label}, label %{end_label}\n{call_label}:"
    );
    let _ = writeln!(gen.out, "  call void {glue}(ptr {data})");
    let _ = writeln!(gen.out, "  br label %{end_label}\n{end_label}:");
    Ok((LTy::Void, String::new()))
}

/// Message d'un type clé non hachable (instanciation d'un `mem.hash<K>` /
/// `mem.equal<K>` générique : le vérificateur n'a pu juger que les types
/// concrets).
pub(super) fn unhashable_error(ty: &Ty) -> CodegenError {
    CodegenError {
        message: format!(
            "le type '{}' n'est pas hachable : clés admises = entiers, bool, char, chaînes \
             et agrégats de ces types (pas de flottants, références ni pointeurs)",
            ty.display()
        ),
    }
}

/// `LTy` d'un champ d'agrégat avec ses arguments de type instanciés.
pub(super) fn aggregate_fields(
    ty: &Ty,
    program: &Program,
) -> Result<Vec<(usize, LTy, Ty)>, CodegenError> {
    let Ty::Adt { name, args } = ty else {
        return Err(unhashable_error(ty));
    };
    if program.enums.contains_key(name) {
        let layout = enum_layout(name, args, program)?;
        // tag (champ 0) puis tous les slots de payload : les slots des
        // variantes inactives sont à zéro, donc égaux entre deux valeurs
        let mut out = vec![(
            0,
            LTy::Int {
                bits: 64,
                signed: true,
            },
            Ty::Int {
                signed: true,
                bits: 64,
            },
        )];
        for (_, _, slots) in &layout.variants {
            for (idx, flt, fty) in slots {
                out.push((*idx, flt.clone(), fty.clone()));
            }
        }
        return Ok(out);
    }
    let Some(info) = program.structs.get(name) else {
        return Err(unhashable_error(ty));
    };
    let mut out = Vec::new();
    for (idx, (_, fty)) in info.fields.iter().enumerate() {
        let fty = types::instantiate(fty, &info.type_params, args);
        let flt = ty_llvm(&fty, program)?;
        out.push((idx, flt, fty));
    }
    Ok(out)
}

/// Hachage structurel (i64) d'une valeur SSA : entiers/bool/char mélangés,
/// chaînes par contenu (FNV-1a), agrégats par combinaison de leurs champs.
pub(super) fn emit_hash_value(
    ty: &Ty,
    lty: &LTy,
    val: &str,
    gen: &mut FnGen,
) -> Result<String, CodegenError> {
    match ty {
        Ty::Bool | Ty::Char | Ty::Int { .. } => {
            if matches!(ty, Ty::Int { bits, .. } if *bits > 64) {
                return Err(unhashable_error(ty));
            }
            let x = to_i64(val, lty, gen)?;
            let r = gen.fresh_var("hmix");
            let _ = writeln!(gen.out, "  {} = call i64 @nova_rt_mix64(i64 {})", r, x);
            Ok(r)
        }
        Ty::String | Ty::Str => emit_hash_text(val, gen),
        Ty::Ref {
            inner,
            mutable: false,
        } if matches!(&**inner, Ty::Str) => emit_hash_text(val, gen),
        Ty::Array { elem, len } => {
            let LTy::Array(_, elem_lty) = lty else {
                return Err(unhashable_error(ty));
            };
            let mut acc = "1469598103934665603".to_string();
            for i in 0..*len {
                let sub = gen.fresh_var("hsub");
                let _ = writeln!(
                    gen.out,
                    "  {} = extractvalue {} {}, {}",
                    sub,
                    lty.llvm(),
                    val,
                    i
                );
                let h = emit_hash_value(elem, elem_lty, &sub, gen)?;
                acc = emit_hash_combine(&acc, &h, gen);
            }
            Ok(acc)
        }
        Ty::Adt { .. } => {
            let mut acc = "1469598103934665603".to_string();
            for (idx, flt, fty) in aggregate_fields(ty, gen.program)? {
                let sub = gen.fresh_var("hsub");
                let _ = writeln!(
                    gen.out,
                    "  {} = extractvalue {} {}, {}",
                    sub,
                    lty.llvm(),
                    val,
                    idx
                );
                let h = emit_hash_value(&fty, &flt, &sub, gen)?;
                acc = emit_hash_combine(&acc, &h, gen);
            }
            Ok(acc)
        }
        other => Err(unhashable_error(other)),
    }
}

pub(super) fn emit_hash_combine(acc: &str, h: &str, gen: &mut FnGen) -> String {
    let r = gen.fresh_var("hcomb");
    let _ = writeln!(
        gen.out,
        "  {} = call i64 @nova_rt_hash_combine(i64 {}, i64 {})",
        r, acc, h
    );
    r
}

pub(super) fn emit_hash_text(val: &str, gen: &mut FnGen) -> Result<String, CodegenError> {
    let p = gen.fresh_var("htp");
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, val);
    let n = gen.fresh_var("htn");
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", n, val);
    let r = gen.fresh_var("hbytes");
    let _ = writeln!(
        gen.out,
        "  {} = call i64 @nova_rt_hash_bytes(ptr {}, i64 {})",
        r, p, n
    );
    Ok(r)
}

/// Égalité structurelle (i1) de deux valeurs SSA de même type.
pub(super) fn emit_equal_value(
    ty: &Ty,
    lty: &LTy,
    a: &str,
    b: &str,
    gen: &mut FnGen,
) -> Result<String, CodegenError> {
    match ty {
        Ty::Bool | Ty::Char | Ty::Int { .. } => {
            if matches!(ty, Ty::Int { bits, .. } if *bits > 64) {
                return Err(unhashable_error(ty));
            }
            let r = gen.fresh_var("eq");
            let _ = writeln!(gen.out, "  {} = icmp eq {} {}, {}", r, lty.llvm(), a, b);
            Ok(r)
        }
        Ty::String | Ty::Str => emit_equal_text(a, b, gen),
        Ty::Ref {
            inner,
            mutable: false,
        } if matches!(&**inner, Ty::Str) => emit_equal_text(a, b, gen),
        Ty::Array { elem, len } => {
            let LTy::Array(_, elem_lty) = lty else {
                return Err(unhashable_error(ty));
            };
            let mut acc = "true".to_string();
            for i in 0..*len {
                let (sa, sb) = (gen.fresh_var("easub"), gen.fresh_var("ebsub"));
                let _ = writeln!(
                    gen.out,
                    "  {} = extractvalue {} {}, {}",
                    sa,
                    lty.llvm(),
                    a,
                    i
                );
                let _ = writeln!(
                    gen.out,
                    "  {} = extractvalue {} {}, {}",
                    sb,
                    lty.llvm(),
                    b,
                    i
                );
                let e = emit_equal_value(elem, elem_lty, &sa, &sb, gen)?;
                acc = emit_and(&acc, &e, gen);
            }
            Ok(acc)
        }
        Ty::Adt { .. } => {
            let mut acc = "true".to_string();
            for (idx, flt, fty) in aggregate_fields(ty, gen.program)? {
                let (sa, sb) = (gen.fresh_var("easub"), gen.fresh_var("ebsub"));
                let _ = writeln!(
                    gen.out,
                    "  {} = extractvalue {} {}, {}",
                    sa,
                    lty.llvm(),
                    a,
                    idx
                );
                let _ = writeln!(
                    gen.out,
                    "  {} = extractvalue {} {}, {}",
                    sb,
                    lty.llvm(),
                    b,
                    idx
                );
                let e = emit_equal_value(&fty, &flt, &sa, &sb, gen)?;
                acc = emit_and(&acc, &e, gen);
            }
            Ok(acc)
        }
        other => Err(unhashable_error(other)),
    }
}

pub(super) fn emit_and(acc: &str, e: &str, gen: &mut FnGen) -> String {
    let r = gen.fresh_var("eand");
    let _ = writeln!(gen.out, "  {} = and i1 {}, {}", r, acc, e);
    r
}

pub(super) fn emit_equal_text(a: &str, b: &str, gen: &mut FnGen) -> Result<String, CodegenError> {
    let (pa, la) = (gen.fresh_var("epa"), gen.fresh_var("ela"));
    let (pb, lb) = (gen.fresh_var("epb"), gen.fresh_var("elb"));
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", pa, a);
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", la, a);
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", pb, b);
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", lb, b);
    let r = gen.fresh_var("eqbytes");
    let _ = writeln!(
        gen.out,
        "  {} = call i1 @nova_rt_eq_bytes(ptr {}, i64 {}, ptr {}, i64 {})",
        r, pa, la, pb, lb
    );
    Ok(r)
}

/// Alignement en octets d'un type NOVA (pour `mem.align_of`).
pub(super) fn ty_align_bytes(ty: &Ty, program: &Program, depth: u32) -> u64 {
    if depth > 16 {
        return 8;
    }
    let inner = |t: &Ty| ty_align_bytes(t, program, depth + 1);
    match ty {
        Ty::Bool | Ty::Char => 1,
        Ty::Int { bits, .. } | Ty::Float { bits } => ((*bits as u64) / 8).clamp(1, 16),
        Ty::Array { elem, .. } => inner(elem),
        Ty::Adt { name, args } => {
            let mut a = 1u64;
            if let Some(info) = program.structs.get(name) {
                for (_, fty) in &info.fields {
                    let ft = types::instantiate(&fty.clone(), &info.type_params, args);
                    a = a.max(inner(&ft));
                }
            }
            if let Some(info) = program.enums.get(name) {
                for (_, fields) in &info.variants {
                    for fty in fields {
                        let ft = types::instantiate(&fty.clone(), &info.type_params, args);
                        a = a.max(inner(&ft));
                    }
                }
            }
            a.clamp(1, 16)
        }
        _ => 8,
    }
}
