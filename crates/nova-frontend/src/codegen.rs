//! Codegen LLVM IR textuel (étape 5).
//!
//! Supporté : fonctions libres et méthodes (`Type::méthode`, `self`
//! passé en premier argument), `let`/affectation typés via le
//! `TypeEnv` de `types::check_typed`, arithmétique et comparaisons sur
//! les types exacts (i8→i128, uN, f32/f64, bool→i1, char→i64),
//! conversions `as`, littéraux chaîne/C (globaux `c"…"` → `ptr`),
//! `match` sur littéraux scalaux (instruction `switch` ou chaîne de
//! comparaisons pour flottants/&str), propagation synchrone et async de
//! `try`/`except`/`raise` entre fonctions avec destructions
//! (exception = `{ptr tag, i64 payload}`), structs à champs scalaires.
//!
//! Les fonctions async sont paresseuses et exposent une future allouée
//! avec callbacks poll/drop ; leur corps s'exécute dans une fibre qui
//! conserve sa pile entre les polls, et chaque `await` cède la fibre
//! par une continuation sauvegardée avant de reprendre au poll suivant.
//! Les callbacks de poll transportent aussi les exceptions levées, afin
//! que `await` et les handles de `spawn` les propagent avec les destructions.
//! Non supporté (erreur explicite) : appels indirects, instructions
//! `asm`/atomiques. Une exception non rattrapée est diagnostiquée à la
//! frontière du programme.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::ast::{BinaryOp, Expr, ExprKind, Literal, Pattern, UnaryOp};
use crate::mir::{BasicBlock, MirFunction, MirModule, MirStatement, Terminator, UnwindContext};
use crate::resolve::{FnSig, Program};
use crate::types::{self, Ty, TypeEnv};

pub struct CodegenError {
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
enum LTy {
    Void,
    Bool,
    Int {
        bits: u32,
        signed: bool,
    },
    Float {
        bits: u32,
    },
    /// pointeur opaque (str, string, références, raw ptr, C strings)
    Ptr,
    /// structure LLVM littérale `{ t0, t1, … }`
    Struct(Vec<LTy>),
    /// tableau `[N x T]` (taille connue à la compilation)
    Array(u64, Box<LTy>),
    /// exception : `{ ptr tag, i64 payload }`
    ExcPair,
}

impl LTy {
    fn llvm(&self) -> String {
        match self {
            LTy::Void => "void".into(),
            LTy::Bool => "i1".into(),
            LTy::Int { bits, .. } => format!("i{bits}"),
            LTy::Float { bits } => match bits {
                32 => "float".into(),
                _ => "double".into(),
            },
            LTy::Ptr => "ptr".into(),
            LTy::Struct(fields) => {
                let inner = fields
                    .iter()
                    .map(|f| f.llvm())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{{ {inner} }}")
            }
            LTy::Array(n, elem) => format!("[{} x {}]", n, elem.llvm()),
            LTy::ExcPair => "{ ptr, i64 }".into(),
        }
    }

    fn is_int(&self) -> bool {
        matches!(self, LTy::Int { .. } | LTy::Bool)
    }
}

/// Représentation `{ ptr, i64 len }` partagée par `string` et `&str`.
fn str_fat() -> LTy {
    LTy::Struct(vec![
        LTy::Ptr,
        LTy::Int {
            bits: 64,
            signed: true,
        },
    ])
}

/// `true` si `ty` est la paire `{ ptr, i64 }` de string/&str.
fn is_str_fat(ty: &LTy) -> bool {
    *ty == str_fat()
}

/// Extrait le pointeur caractère d'une valeur string/&str
/// ({ptr,i64} → champ 0 ; ptr → tel quel).
fn str_data_ptr(v: &str, ty: &LTy, gen: &mut FnGen) -> String {
    if is_str_fat(ty) {
        let p = gen.fresh_var("sdp");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, v);
        p
    } else {
        v.to_string()
    }
}

/// Affiche une chaîne `{ ptr, i64 len }` en respectant sa longueur
/// (`%.*s`) ; un simple pointeur C reste affiché jusqu'au NUL (`%s`).
fn emit_print_text(v: &str, t: &LTy, gen: &mut FnGen) {
    if !is_str_fat(t) {
        let _ = writeln!(
            gen.out,
            "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_s, ptr {})",
            v
        );
        return;
    }
    let p = str_data_ptr(v, t, gen);
    let len = gen.fresh_var("plen");
    let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", len, v);
    // `printf` prend une précision `int` : borne à i32::MAX
    let big = gen.fresh_var("pbig");
    let _ = writeln!(gen.out, "  {} = icmp ugt i64 {}, 2147483647", big, len);
    let clamped = gen.fresh_var("pclamp");
    let _ = writeln!(
        gen.out,
        "  {} = select i1 {}, i64 2147483647, i64 {}",
        clamped, big, len
    );
    let prec = gen.fresh_var("pprec");
    let _ = writeln!(gen.out, "  {} = trunc i64 {} to i32", prec, clamped);
    let _ = writeln!(
        gen.out,
        "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_ls, i32 {}, ptr {})",
        prec, p
    );
}

/// Type pointeur LLVM vers `ty` : `ptr*` est invalide avec les
/// pointeurs opaques → un pointeur vers `ptr` s'écrit juste `ptr`.
fn ptr_ty(ty: &LTy) -> String {
    if matches!(ty, LTy::Ptr) {
        "ptr".to_string()
    } else {
        format!("{}*", ty.llvm())
    }
}

/// Globals de format pour le builtin `print` : chaque argument est
/// affiché suivi d'un espace, puis un saut de ligne final.
const PRINT_FORMATS: &[(&str, &str)] = &[
    (".nova_fmt_s", "%s "),
    // chaîne `{ptr, len}` : `%.*s` borne l'affichage à `len` octets (une
    // vue `&str` n'est pas forcément NUL-terminée à `len`)
    (".nova_fmt_ls", "%.*s "),
    (".nova_fmt_i", "%lld "),
    (".nova_fmt_u", "%llu "),
    (".nova_fmt_f", "%g "),
    (".nova_fmt_c", "%lc "),
    (".nova_fmt_p", "%p "),
    (".nova_fmt_true", "true"),
    (".nova_fmt_false", "false"),
    (".nova_fmt_nl", "\n"),
];

#[derive(Clone, Debug, Default)]
pub struct CodegenOptions {
    pub target_triple: Option<String>,
    pub data_layout: Option<String>,
}

pub fn generate(
    module: &MirModule,
    program: &Program,
    env: &TypeEnv,
) -> Result<String, CodegenError> {
    generate_with_options(module, program, env, &CodegenOptions::default())
}

pub fn generate_with_options(
    module: &MirModule,
    program: &Program,
    env: &TypeEnv,
    options: &CodegenOptions,
) -> Result<String, CodegenError> {
    let mut out = String::new();
    out.push_str("; NOVA — LLVM IR généré\n");
    if let Some(triple) = &options.target_triple {
        let _ = writeln!(out, "target triple = \"{}\"", triple);
    }
    if let Some(layout) = &options.data_layout {
        let _ = writeln!(out, "target datalayout = \"{}\"", layout);
    }
    out.push('\n');
    out.push_str("declare i32 @strcmp(ptr, ptr)\n");
    out.push_str("declare void @abort()\n");
    out.push_str("declare i32 @printf(ptr, ...)\n");
    out.push_str("declare i32 @fflush(ptr)\n");
    out.push_str("declare ptr @malloc(i64)\n");
    out.push_str("declare ptr @realloc(ptr, i64)\n");
    out.push_str("declare ptr @aligned_alloc(i64, i64)\n");
    out.push_str("declare void @free(ptr)\n");
    out.push_str("declare ptr @nova_rt_fiber_create(ptr, ptr)\n");
    out.push_str("declare void @nova_rt_fiber_resume(ptr)\n");
    out.push_str("declare void @nova_rt_fiber_yield()\n");
    out.push_str("declare void @nova_rt_fiber_destroy(ptr)\n");
    out.push_str("declare ptr @nova_rt_spawn(ptr)\n");
    out.push_str("declare void @nova_rt_shutdown()\n");
    out.push_str("declare i64 @strlen(ptr)\n");
    out.push_str("declare i32 @memcmp(ptr, ptr, i64)\n");
    out.push_str("declare ptr @memcpy(ptr, ptr, i64)\n\n");
    // formats du builtin `print` (args suivis d'un espace, puis '\n')
    for (name, text) in PRINT_FORMATS {
        out.push_str(&format!(
            "@{name} = private unnamed_addr constant [{} x i8] c\"{}\\00\"\n",
            text.len() + 1,
            escape_c(text)
        ));
    }
    out.push('\n');
    emit_runtime(&mut out);
    // monomorphisation : duplique les fonctions génériques pour
    // chaque combinaison d'arguments de type réellement appelée
    let mut functions = module.functions.clone();
    let mut env = env.clone();
    let instances = monomorphize(&mut functions, &mut env, program)?;
    let mut globals: Vec<String> = Vec::new();
    let mut shared = GenShared::default();
    let mut main_ret: Option<LTy> = None;
    for function in &functions {
        let inst = instances.get(&function.name);
        let sig_name = inst.map(|i| i.orig.as_str()).unwrap_or(&function.name);
        let (sig, _, _) = sig_of(sig_name, program)?;
        // les gabarits génériques ne sont jamais émis tels quels
        if inst.is_none() && !sig.type_params.is_empty() {
            continue;
        }
        if function.name == "main" {
            main_ret = Some(ty_llvm(&sig.ret, program)?);
        }
        emit_function(
            function,
            program,
            &env,
            &mut globals,
            &mut shared,
            &mut out,
            inst,
        )?;
    }
    if let Some(ret) = main_ret {
        emit_main_wrapper(&ret, &mut out);
    }
    for g in globals {
        out.push_str(&g);
        out.push('\n');
    }
    Ok(out)
}

// ------------------------------------------------------------------
// types
// ------------------------------------------------------------------

fn ty_llvm(ty: &Ty, program: &Program) -> Result<LTy, CodegenError> {
    match ty {
        Ty::Void => Ok(LTy::Void),
        Ty::Bool => Ok(LTy::Bool),
        Ty::Char => Ok(LTy::Int {
            bits: 64,
            signed: true,
        }),
        Ty::Int { bits, signed } => Ok(LTy::Int {
            bits: *bits,
            signed: *signed,
        }),
        Ty::Float { bits } => Ok(LTy::Float { bits: *bits }),
        // `string` possédée et `&str` : { ptr, i64 len } — le buffer
        // string est NUL-terminé, &str est une vue sur données valides.
        Ty::String | Ty::Str => Ok(str_fat()),
        Ty::Ref {
            inner,
            mutable: false,
            ..
        } if matches!(&**inner, Ty::Str) => Ok(str_fat()),
        // `&dyn I`, `&mut dyn I`, `*mut dyn I` : pointeur gras { donnée, vtable }
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } if matches!(&**inner, Ty::Dyn { .. }) => {
            Ok(dyn_fat())
        }
        Ty::Ref { .. } | Ty::RawPtr { .. } | Ty::Future(_) | Ty::FnPtr { .. } => Ok(LTy::Ptr),
        Ty::Array { elem, len } => Ok(LTy::Array(*len, Box::new(ty_llvm(elem, program)?))),
        Ty::Adt { name, args } => {
            if program.enums.contains_key(name) {
                return Ok(enum_layout(name, args, program)?.lty);
            }
            if let Some(info) = program.structs.get(name) {
                let mut fields = Vec::with_capacity(info.fields.len());
                for (_, fty) in &info.fields {
                    let cty = types::instantiate(fty, &info.type_params, args);
                    fields.push(ty_llvm(&cty, program)?);
                }
                return Ok(LTy::Struct(fields));
            }
            Err(CodegenError {
                message: format!("type '{}' non supporté par le codegen", name),
            })
        }
        other => Err(CodegenError {
            message: format!("type non supporté par le codegen : {}", other.display()),
        }),
    }
}

// ------------------------------------------------------------------
// enums : layout et instanciation des paramètres de type
// ------------------------------------------------------------------

/// Layout LLVM d'un enum : `{ i64 tag, champs de payload à plat }`.
/// Les cases des variantes non actives restent à zéro (la construction
/// part de `zeroinitializer`), ce qui rend la libération profonde
/// sûre : libérer toutes les cases libère `free(null)` pour les
/// inactives.
/// Slots payload d'une variante : `(index struct, LTy, Ty sémantique)`.
type VariantSlots = Vec<(usize, LTy, Ty)>;

struct EnumLayout {
    /// `LTy::Struct` complet : `[i64 tag, slot variante 0…, slot variante 1…]`
    lty: LTy,
    /// par variante : (index de variante = tag, nom, slots payload)
    variants: Vec<(i64, String, VariantSlots)>,
}

/// Calcule le layout LLVM d'un enum instancié (`Option<i64>`…).
fn enum_layout(name: &str, args: &[Ty], program: &Program) -> Result<EnumLayout, CodegenError> {
    let Some(info) = program.enums.get(name) else {
        return Err(CodegenError {
            message: format!("enum '{}' inconnu", name),
        });
    };
    let mut fields: Vec<LTy> = vec![LTy::Int {
        bits: 64,
        signed: true,
    }];
    let mut variants = Vec::with_capacity(info.variants.len());
    for (vi, (vname, payloads)) in info.variants.iter().enumerate() {
        let mut slots = Vec::with_capacity(payloads.len());
        for pty in payloads {
            let cty = types::instantiate(pty, &info.type_params, args);
            let idx = fields.len();
            fields.push(ty_llvm(&cty, program)?);
            slots.push((idx, fields[idx].clone(), cty));
        }
        variants.push((vi as i64, vname.clone(), slots));
    }
    Ok(EnumLayout {
        lty: LTy::Struct(fields),
        variants,
    })
}

/// `Ty::Adt` d'un enum → (nom, args) si c'en est un.
fn as_enum(ty: &Ty, program: &Program) -> Option<(String, Vec<Ty>)> {
    match ty {
        Ty::Adt { name, args } if program.enums.contains_key(name) => {
            Some((name.clone(), args.clone()))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------
// fonctions
// ------------------------------------------------------------------

/// Runtime minimal : `nova_trap` (diagnostic + abort) et les checks
/// de traps déterministes de la spec 22.5 (division, décalages).
fn emit_runtime(out: &mut String) {
    const MSGS: &[(&str, &str)] = &[
        (".nova_msg_divzero", "NOVA trap: division par zéro\n"),
        (".nova_msg_divovf", "NOVA trap: dépassement entier\n"),
        (".nova_msg_shift", "NOVA trap: décalage hors limites\n"),
        (".nova_msg_alloc", "NOVA trap: allocation échouée\n"),
        (
            ".nova_msg_bounds",
            "NOVA trap: index de tableau hors limites\n",
        ),
        (
            ".nova_msg_drop",
            "NOVA trap: exception dans un destructeur\n",
        ),
        (".nova_fmt_msg", "%s"),
        (
            ".nova_fmt_exception",
            "NOVA exception non rattrapée: %s (%lld)\n",
        ),
        (".nova_str_atpanic", "@panic"),
        (".nova_fmt_panic", "NOVA panic\n"),
        (".nova_fmt_panic_msg", "NOVA panic: %s\n"),
    ];
    for (name, text) in MSGS {
        out.push_str(&format!(
            "@{name} = private unnamed_addr constant [{} x i8] c\"{}\\00\"\n",
            text.len() + 1,
            escape_c(text)
        ));
    }
    out.push_str(
        r#"define void @nova_trap(ptr %msg) {
bb0:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_msg, ptr %msg)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
}

define void @nova_rt_unhandled(ptr %tag, i64 %payload) {
bb0:
  %peq = call i32 @strcmp(ptr %tag, ptr @.nova_str_atpanic)
  %isp = icmp eq i32 %peq, 0
  br i1 %isp, label %panic, label %generic
panic:
  %hasmsg = icmp ne i64 %payload, 0
  br i1 %hasmsg, label %pmsg, label %pdef
pmsg:
  %sptr = inttoptr i64 %payload to ptr
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_panic_msg, ptr %sptr)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
pdef:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_panic)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
generic:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_exception, ptr %tag, i64 %payload)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
}

define internal void @nova_rt_sdiv(i64 %a, i64 %b, i64 %min) {
bb0:
  %z = icmp eq i64 %b, 0
  br i1 %z, label %t0, label %c1
c1:
  %ismin = icmp eq i64 %a, %min
  %isn1 = icmp eq i64 %b, -1
  %ovf = and i1 %ismin, %isn1
  br i1 %ovf, label %t1, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_divzero)
  unreachable
t1:
  call void @nova_trap(ptr @.nova_msg_divovf)
  unreachable
}

define internal void @nova_rt_udiv(i64 %a, i64 %b) {
bb0:
  %z = icmp eq i64 %b, 0
  br i1 %z, label %t0, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_divzero)
  unreachable
}

define internal void @nova_rt_shift(i64 %n, i64 %w) {
bb0:
  %bad = icmp uge i64 %n, %w
  br i1 %bad, label %t0, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_shift)
  unreachable
}

define internal void @nova_rt_bounds(i64 %i, i64 %n) {
bb0:
  %bad = icmp uge i64 %i, %n
  br i1 %bad, label %t0, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_bounds)
  unreachable
}

define ptr @nova_rt_alloc(i64 %size) {
bb0:
  %p = call ptr @malloc(i64 %size)
  %z = icmp eq ptr %p, null
  br i1 %z, label %t0, label %ok
ok:
  ret ptr %p
t0:
  call void @nova_trap(ptr @.nova_msg_alloc)
  unreachable
}

define ptr @nova_rt_alloc_aligned(i64 %size, i64 %align) {
bb0:
  ; aligned_alloc exige size multiple de align → arrondi superior
  %r = srem i64 %size, %align
  %nz = icmp ne i64 %r, 0
  %pad = sub i64 %align, %r
  %extra = select i1 %nz, i64 %pad, i64 0
  %rounded = add i64 %size, %extra
  %p = call ptr @aligned_alloc(i64 %align, i64 %rounded)
  %z = icmp eq ptr %p, null
  br i1 %z, label %t0, label %ok
ok:
  ret ptr %p
t0:
  call void @nova_trap(ptr @.nova_msg_alloc)
  unreachable
}

define ptr @nova_rt_realloc(ptr %p, i64 %size) {
bb0:
  %np = call ptr @realloc(ptr %p, i64 %size)
  %z = icmp eq ptr %np, null
  br i1 %z, label %t0, label %ok
ok:
  ret ptr %np
t0:
  call void @nova_trap(ptr @.nova_msg_alloc)
  unreachable
}

; hachage structurel des clés (mem.hash / mem.equal) : mélange 64 bits
; (finalisation de MurmurHash3), combinaison, FNV-1a sur des octets
define internal i64 @nova_rt_mix64(i64 %x) {
bb0:
  %a = lshr i64 %x, 33
  %b = xor i64 %x, %a
  %c = mul i64 %b, -49064778989728563
  %d = lshr i64 %c, 33
  %e = xor i64 %c, %d
  %f = mul i64 %e, -4265267296055464877
  %g = lshr i64 %f, 33
  %h = xor i64 %f, %g
  ret i64 %h
}

define internal i64 @nova_rt_hash_combine(i64 %h, i64 %x) {
bb0:
  %m = call i64 @nova_rt_mix64(i64 %x)
  %t = xor i64 %h, %m
  %u = add i64 %t, -7046029254386353131
  %r = call i64 @nova_rt_mix64(i64 %u)
  ret i64 %r
}

define internal i64 @nova_rt_hash_bytes(ptr %p, i64 %n) {
entry:
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %i2, %body ]
  %h = phi i64 [ -3750763034362895579, %entry ], [ %h2, %body ]
  %done = icmp uge i64 %i, %n
  br i1 %done, label %exit, label %body
body:
  %addr = getelementptr i8, ptr %p, i64 %i
  %b = load i8, ptr %addr
  %bz = zext i8 %b to i64
  %x = xor i64 %h, %bz
  %h2 = mul i64 %x, 1099511628211
  %i2 = add i64 %i, 1
  br label %loop
exit:
  %r = call i64 @nova_rt_mix64(i64 %h)
  ret i64 %r
}

define internal i1 @nova_rt_eq_bytes(ptr %a, i64 %la, ptr %b, i64 %lb) {
entry:
  %same = icmp eq i64 %la, %lb
  br i1 %same, label %cmp, label %no
cmp:
  %empty = icmp eq i64 %la, 0
  br i1 %empty, label %yes, label %compare
compare:
  %r = call i32 @memcmp(ptr %a, ptr %b, i64 %la)
  %e = icmp eq i32 %r, 0
  ret i1 %e
yes:
  ret i1 true
no:
  ret i1 false
}

define internal void @nova_future_drop(ptr %future) {
entry:
  %isnull = icmp eq ptr %future, null
  br i1 %isnull, label %done, label %drop
drop:
  %drop_slot = getelementptr { ptr, ptr }, ptr %future, i32 0, i32 1
  %drop_fn = load ptr, ptr %drop_slot
  call void %drop_fn(ptr %future)
  br label %done
done:
  ret void
}

"#,
    );
}

/// Wrapper d'entrée C : `i32 @main` appelle `@nova_main` et
/// retourne son code de sortie (void → 0).
fn emit_main_wrapper(ret: &LTy, out: &mut String) {
    out.push_str("define i32 @main() {\nbb0:\n");
    out.push_str(
        "  %main_exc_out = alloca { ptr, i64 }\n  store { ptr, i64 } zeroinitializer, ptr %main_exc_out\n",
    );
    match ret {
        LTy::Void => {
            out.push_str("  call void @nova_main(ptr %main_exc_out)\n");
            emit_boundary_exception_check(out, "main_exc_out", "main");
            out.push_str("main_ok:\n  call void @nova_rt_shutdown()\n  ret i32 0\n}\n\n");
        }
        LTy::Int { bits, signed } => {
            let _ = writeln!(
                out,
                "  %r = call {} @nova_main(ptr %main_exc_out)",
                ret.llvm()
            );
            emit_boundary_exception_check(out, "main_exc_out", "main");
            out.push_str("main_ok:\n  call void @nova_rt_shutdown()\n");
            let cv = if *bits == 32 {
                "%r".to_string()
            } else if *bits < 32 {
                let op = if *signed { "sext" } else { "zext" };
                let _ = writeln!(out, "  %r32 = {} {} %r to i32", op, ret.llvm());
                "%r32".to_string()
            } else {
                let _ = writeln!(out, "  %r32 = trunc {} %r to i32", ret.llvm());
                "%r32".to_string()
            };
            let _ = writeln!(out, "  ret i32 {}", cv);
            out.push_str("}\n\n");
        }
        _ => {
            // type de retour exotique : appel ignoré, code 0
            let _ = writeln!(out, "  call {} @nova_main(ptr %main_exc_out)", ret.llvm());
            emit_boundary_exception_check(out, "main_exc_out", "main");
            out.push_str("main_ok:\n  call void @nova_rt_shutdown()\n  ret i32 0\n}\n\n");
        }
    }
}

fn emit_boundary_exception_check(out: &mut String, slot: &str, prefix: &str) {
    let _ = writeln!(
        out,
        "  %{prefix}_exc_pair = load {{ ptr, i64 }}, ptr %{slot}\n  %{prefix}_exc_tag = extractvalue {{ ptr, i64 }} %{prefix}_exc_pair, 0\n  %{prefix}_has_exc = icmp ne ptr %{prefix}_exc_tag, null\n  br i1 %{prefix}_has_exc, label %{prefix}_unhandled, label %{prefix}_ok\n{prefix}_unhandled:\n  %{prefix}_exc_payload = extractvalue {{ ptr, i64 }} %{prefix}_exc_pair, 1\n  call void @nova_rt_unhandled(ptr %{prefix}_exc_tag, i64 %{prefix}_exc_payload)\n  unreachable"
    );
}

fn emit_export_wrapper(
    llvm_name: &str,
    body_name: &str,
    param_names: &[String],
    param_tys: &[LTy],
    ret_ty: &LTy,
    out: &mut String,
) {
    let args = param_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            format!(
                "{} %{}",
                param_tys.get(index).unwrap_or(&LTy::Ptr).llvm(),
                sanitize(name)
            )
        })
        .collect::<Vec<_>>();
    let signature = args.join(", ");
    let body_args = if signature.is_empty() {
        "ptr %export_exc_out".to_string()
    } else {
        format!("{}, ptr %export_exc_out", signature)
    };
    let _ = writeln!(
        out,
        "define {} @{}({}) {{",
        ret_ty.llvm(),
        llvm_name,
        signature
    );
    out.push_str(
        "entry:\n  %export_exc_out = alloca { ptr, i64 }\n  store { ptr, i64 } zeroinitializer, ptr %export_exc_out\n",
    );
    if *ret_ty == LTy::Void {
        let _ = writeln!(out, "  call void @{}({})", body_name, body_args);
    } else {
        let _ = writeln!(
            out,
            "  %export_result = call {} @{}({})",
            ret_ty.llvm(),
            body_name,
            body_args
        );
    }
    emit_boundary_exception_check(out, "export_exc_out", "export");
    if *ret_ty == LTy::Void {
        out.push_str("export_ok:\n  ret void\n}\n\n");
    } else {
        let _ = writeln!(
            out,
            "export_ok:\n  ret {} %export_result\n}}\n",
            ret_ty.llvm()
        );
    }
}

// ------------------------------------------------------------------
// monomorphisation des fonctions génériques
// ------------------------------------------------------------------

/// Arguments de type concrets pour un appel à une signature
/// générique, ou `None` si un paramètre reste non lié. `pre_bound`
/// contient les paramètres d'`impl` déjà fixés par le receveur.
fn instance_args(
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
fn recorded_instance_args(sig: &FnSig, gen: &FnGen, site: crate::source::Span) -> Option<Vec<Ty>> {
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

fn instance_args_from_call(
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
fn resolve_method<'p>(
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
fn impl_pre_bound(sig: &FnSig, recv_ty: &Ty) -> HashMap<String, Ty> {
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
fn call_arg_tys(args: &[Expr], gen: &FnGen) -> Vec<Ty> {
    args.iter().map(|a| expr_ty(a, gen)).collect()
}

/// Inspecte un appel et enfile l'instance générique nécessaire.
fn scan_call(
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
fn scan_expr(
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
fn queue_drop_instances(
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

fn scan_function_calls(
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
                    let slot_ty = as_enum(&sty, program)
                        .and_then(|(e, a)| enum_layout(&e, &a, program).ok())
                        .and_then(|layout| {
                            layout
                                .variants
                                .iter()
                                .find(|(_, vn, _)| vn == variant)
                                .and_then(|(_, _, slots)| slots.get(*field))
                                .map(|s| s.2.clone())
                        })
                        .unwrap_or(Ty::Error);
                    gen.sem_vars.insert(name.clone(), slot_ty);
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
    for (name, ty) in env_map.iter().chain(gen.sem_vars.iter()) {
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
                MirStatement::Eval(expr) | MirStatement::LetExc { value: expr, .. } => {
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
fn monomorphize(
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
fn sig_of<'a>(name: &str, program: &'a Program) -> Result<(&'a FnSig, bool, String), CodegenError> {
    if let Some(sig) = program.functions.get(name) {
        let llvm_name = if sig.is_extern || sig.is_export {
            name.rsplit("::").next().unwrap_or(name).to_string()
        } else {
            sanitize(name)
        };
        return Ok((sig, false, llvm_name));
    }
    // méthode : nom MIR « Type::méthode »
    if let Some((type_name, method)) = name.rsplit_once("::") {
        if let Some(sig) = program
            .methods
            .get(&(type_name.to_string(), method.to_string()))
        {
            let llvm_name = format!("{}_{}", sanitize(type_name), sanitize(method));
            return Ok((sig, true, llvm_name));
        }
    }
    Err(CodegenError {
        message: format!("signature introuvable pour '{name}'"),
    })
}

fn sanitize(name: &str) -> String {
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
fn instance_mir_name(orig: &str, args: &[Ty]) -> String {
    format!("{}#{}", orig, instance_argsig(args))
}

fn instance_argsig(args: &[Ty]) -> String {
    args.iter()
        .map(|t| t.display())
        .collect::<Vec<_>>()
        .join(",")
}

/// Symbole LLVM d'une instance : `id_i64`, `Box_get_i64`…
fn instance_symbol(base_llvm: &str, args: &[Ty]) -> String {
    format!("{}_{}", base_llvm, sanitize(&instance_argsig(args)))
}

/// Type `self` concret d'une méthode : `self_form` de l'`impl`
/// instancié par les arguments de l'instance.
fn self_sem_ty(sig: &FnSig, type_name: &str, inst_args: &[Ty]) -> Ty {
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

fn emit_function(
    function: &MirFunction,
    program: &Program,
    env: &TypeEnv,
    globals: &mut Vec<String>,
    shared: &mut GenShared,
    out: &mut String,
    instance: Option<&Instance>,
) -> Result<(), CodegenError> {
    let instance_args = instance.map(|i| i.args.as_slice()).unwrap_or(&[]);
    let sig_name = instance.map(|i| i.orig.as_str()).unwrap_or(&function.name);
    let (sig, is_method, llvm_name0) = sig_of(sig_name, program)?;
    // `main` NOVA devient `nova_main` ; un wrapper C `i32 @main`
    // (code de sortie) est émis par generate().
    let llvm_name = if let Some(inst) = instance {
        instance_symbol(&llvm_name0, &inst.args)
    } else if function.name == "main" {
        "nova_main".to_string()
    } else {
        llvm_name0
    };
    // self est le premier paramètre MIR des méthodes mais absent de sig.params
    let mut param_tys: Vec<LTy> = Vec::new();
    let has_self = is_method && function.params.first().is_some_and(|p| p == "self");
    let type_name = sig_name.rsplit_once("::").map(|(t, _)| t).unwrap_or("");
    if has_self {
        // `&self`/`&mut self` → pointeur ; `self` → valeur ADT
        // (`self_form` de l'impl instancié : `Box<T>` → `Box<i64>`)
        let self_lt = if sig.self_ref.is_some() {
            LTy::Ptr
        } else {
            ty_llvm(&self_sem_ty(sig, type_name, instance_args), program)?
        };
        param_tys.push(self_lt);
    }
    for p in &sig.params {
        let cty = types::instantiate(p, &sig.type_params, instance_args);
        param_tys.push(ty_llvm(&cty, program)?);
    }
    if sig.is_async && function.name == "main" {
        return Err(CodegenError {
            message: "la fonction d'entrée main ne peut pas être async".into(),
        });
    }
    if sig.is_async && (sig.is_extern || sig.is_export) {
        return Err(CodegenError {
            message: "une fonction async ne peut pas franchir l'ABI C".into(),
        });
    }
    let body_sem = if sig.is_async {
        sig.ret.as_future().cloned().ok_or_else(|| CodegenError {
            message: format!(
                "la signature async '{}' ne retourne pas Future<T>",
                sig_name
            ),
        })?
    } else {
        sig.ret.clone()
    };
    let body_sem = types::instantiate(&body_sem, &sig.type_params, instance_args);
    let ret_ty = ty_llvm(&body_sem, program)?;
    let callable_ret_ty = if sig.is_async {
        LTy::Ptr
    } else {
        ret_ty.clone()
    };
    let needs_exception_out = !sig.is_extern;
    let body_name = if sig.is_async {
        format!("nova_async_body_{}", sanitize(&llvm_name))
    } else if sig.is_export {
        format!("nova_body_{}", sanitize(&llvm_name))
    } else {
        llvm_name.clone()
    };

    let mut param_sem_tys = Vec::new();
    if has_self {
        let self_sem = self_sem_ty(sig, type_name, instance_args);
        let self_sem = match sig.self_ref {
            Some(mutable) => Ty::Ref {
                mutable,
                inner: Box::new(self_sem),
            },
            None => self_sem,
        };
        param_sem_tys.push(self_sem);
    }
    param_sem_tys.extend(
        sig.params
            .iter()
            .map(|p| types::instantiate(p, &sig.type_params, instance_args)),
    );

    // @extern : import C sans corps — déclaration seule, le symbole
    // est résolu à l'édition de liens (jamais de stub local).
    if sig.is_extern {
        let _ = write!(out, "declare {} @{}(", callable_ret_ty.llvm(), llvm_name);
        for (i, ty) in param_tys.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{}", ty.llvm());
        }
        out.push_str(")\n\n");
        return Ok(());
    }

    // Pour async, cette définition est le corps paresseux ; le symbole
    // public construit ensuite une Future sans exécuter ce corps.
    let _ = write!(out, "define {} @{}(", ret_ty.llvm(), body_name);
    let mut first = true;
    for (i, pname) in function.params.iter().enumerate() {
        let ty = param_tys.get(i).cloned().unwrap_or(LTy::Int {
            bits: 64,
            signed: true,
        });
        if !first {
            out.push_str(", ");
        }
        first = false;
        let _ = write!(out, "{} %{}", ty.llvm(), sanitize(pname));
    }
    if needs_exception_out {
        if !first {
            out.push_str(", ");
        }
        out.push_str("ptr %nova_exc_out");
    }
    let _ = writeln!(out, ") {{");

    let mut gen = FnGen {
        program,
        fn_env: env.get(&function.name),
        out: String::new(),
        deferred: Vec::new(),
        deferred_n: 0,
        vars: HashMap::new(),
        sem_vars: HashMap::new(),
        ret_ty: ret_ty.clone(),
        ret_sem: body_sem.clone(),
        expected: None,
        subst_params: sig.type_params.clone(),
        subst_args: instance_args.to_vec(),
        unwind: UnwindContext::default(),
        drop_flags: HashMap::new(),
        exception_out: needs_exception_out.then(|| "%nova_exc_out".to_string()),
        globals: Vec::new(),
        shared,
    };

    // paramètres → alloca, prologue injecté dans bb0
    let mut prologue: Vec<String> = function
        .params
        .iter()
        .enumerate()
        .map(|(i, pname)| {
            let ty = param_tys.get(i).cloned().unwrap_or(LTy::Int {
                bits: 64,
                signed: true,
            });
            let alignment = param_sem_tys
                .get(i)
                .and_then(|semantic_ty| explicit_alignment(semantic_ty, program))
                .map(|value| format!(", align {value}"))
                .unwrap_or_default();
            let alloca = gen.fresh_var(pname);
            gen.vars.insert(pname.clone(), (alloca.clone(), ty.clone()));
            format!(
                "  {} = alloca {}{}\n  store {} %{}, {} {}\n",
                alloca,
                ty.llvm(),
                alignment,
                ty.llvm(),
                sanitize(pname),
                ptr_ty(&ty),
                alloca
            )
        })
        .collect();

    // pré-allocation des paires d'exception dans bb0 : le bloc dispatch
    // SwitchType et les sites de raise sont dans des blocs qui ne se
    // dominent pas mutuellement — l'alloca doit être dans l'entrée.
    let mut exc_names: Vec<String> = Vec::new();
    for b in &function.blocks {
        for st in &b.statements {
            if let MirStatement::LetExc { name, .. } = st {
                if !exc_names.contains(name) {
                    exc_names.push(name.clone());
                }
            }
        }
        if let Terminator::SwitchType { subject, .. } = &b.terminator {
            if !exc_names.contains(subject) {
                exc_names.push(subject.clone());
            }
        }
    }
    for name in exc_names {
        let alloca = gen.fresh_var(&name);
        prologue.push(format!("  {} = alloca {}\n", alloca, LTy::ExcPair.llvm()));
        gen.vars.insert(name, (alloca, LTy::ExcPair));
    }

    // drop flags : vrai pour un paramètre (possédé dès l'entrée), faux
    // sinon jusqu'à l'initialisation de la liaison
    for name in &function.drop_flags {
        let alloca = gen.fresh_var(&format!("dflag_{name}"));
        let initial = function.params.contains(name);
        prologue.push(format!(
            "  {alloca} = alloca i1\n  store i1 {initial}, ptr {alloca}\n"
        ));
        gen.drop_flags.insert(name.clone(), alloca);
    }

    for (i, block) in function.blocks.iter().enumerate() {
        let _ = writeln!(gen.out, "bb{}:", i);
        if i == 0 {
            for line in &prologue {
                gen.out.push_str(line);
            }
        }
        emit_block(block, &mut gen)?;
    }
    // blocs différés (chaînes de comparaisons match/except)
    for d in std::mem::take(&mut gen.deferred) {
        gen.out.push_str(&d);
    }
    // littéraux et tags d'exception de la fonction
    globals.extend(std::mem::take(&mut gen.globals));
    out.push_str(&gen.out);
    let _ = writeln!(out, "}}\n");
    if sig.is_export && !sig.is_async {
        emit_export_wrapper(
            &llvm_name,
            &body_name,
            &function.params,
            &param_tys,
            &ret_ty,
            out,
        );
    }
    if sig.is_async {
        emit_async_future(
            AsyncFnInfo {
                llvm_name: &llvm_name,
                body_name: &body_name,
                param_names: &function.params,
                param_tys: &param_tys,
                param_sem_tys: &param_sem_tys,
                result_sem: &body_sem,
                result_ty: &ret_ty,
            },
            program,
            shared,
            out,
        )?;
    }
    Ok(())
}

fn explicit_alignment(ty: &Ty, program: &Program) -> Option<u64> {
    match ty {
        Ty::Adt { name, .. } => program.structs.get(name).and_then(|info| info.align),
        _ => None,
    }
}

struct AsyncFnInfo<'a> {
    llvm_name: &'a str,
    body_name: &'a str,
    param_names: &'a [String],
    param_tys: &'a [LTy],
    param_sem_tys: &'a [Ty],
    result_sem: &'a Ty,
    result_ty: &'a LTy,
}

fn emit_async_future(
    function: AsyncFnInfo<'_>,
    program: &Program,
    shared: &mut GenShared,
    out: &mut String,
) -> Result<(), CodegenError> {
    let suffix = sanitize(function.llvm_name);
    let state_ty = format!("%nova_future_state_{suffix}");
    let poll_name = format!("nova_async_poll_{suffix}");
    let drop_name = format!("nova_async_drop_{suffix}");
    let entry_name = format!("nova_async_entry_{suffix}");
    let has_result = *function.result_ty != LTy::Void;
    let args_start = if has_result { 6 } else { 5 };
    let result_field = has_result.then_some(5);
    let mut fields = vec![
        "ptr".to_string(),
        "ptr".to_string(),
        "ptr".to_string(),
        "i1".to_string(),
    ];
    fields.push("{ ptr, i64 }".to_string());
    if has_result {
        fields.push(function.result_ty.llvm());
    }
    fields.extend(function.param_tys.iter().map(LTy::llvm));
    let _ = writeln!(out, "{} = type {{ {} }}", state_ty, fields.join(", "));

    let _ = write!(out, "define ptr @{}(", function.llvm_name);
    for (index, name) in function.param_names.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        let ty = function.param_tys.get(index).unwrap_or(&LTy::Ptr);
        let _ = write!(out, "{} %{}", ty.llvm(), sanitize(name));
    }
    out.push_str(") {\nbb0:\n");
    let _ = writeln!(
        out,
        "  %future_size_ptr = getelementptr {}, ptr null, i32 1",
        state_ty
    );
    out.push_str("  %future_size = ptrtoint ptr %future_size_ptr to i64\n");
    out.push_str("  %future = call ptr @nova_rt_alloc(i64 %future_size)\n");
    let _ = writeln!(out, "  store {} zeroinitializer, ptr %future", state_ty);
    let _ = writeln!(
        out,
        "  %future_poll_slot = getelementptr {}, ptr %future, i32 0, i32 0",
        state_ty
    );
    let _ = writeln!(out, "  store ptr @{}, ptr %future_poll_slot", poll_name);
    let _ = writeln!(
        out,
        "  %future_drop_slot = getelementptr {}, ptr %future, i32 0, i32 1",
        state_ty
    );
    let _ = writeln!(out, "  store ptr @{}, ptr %future_drop_slot", drop_name);
    let _ = writeln!(
        out,
        "  %future_fiber_slot = getelementptr {}, ptr %future, i32 0, i32 2",
        state_ty
    );
    out.push_str("  store ptr null, ptr %future_fiber_slot\n");
    let _ = writeln!(
        out,
        "  %future_done_slot = getelementptr {}, ptr %future, i32 0, i32 3",
        state_ty
    );
    out.push_str("  store i1 false, ptr %future_done_slot\n");
    let _ = writeln!(
        out,
        "  %future_exception_slot = getelementptr {}, ptr %future, i32 0, i32 4",
        state_ty
    );
    out.push_str("  store { ptr, i64 } zeroinitializer, ptr %future_exception_slot\n");
    for (index, name) in function.param_names.iter().enumerate() {
        let ty = function.param_tys.get(index).unwrap_or(&LTy::Ptr);
        let field = index + args_start;
        let _ = writeln!(
            out,
            "  %future_arg_slot_{index} = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, field
        );
        let _ = writeln!(
            out,
            "  store {} %{}, ptr %future_arg_slot_{index}",
            ty.llvm(),
            sanitize(name)
        );
    }
    out.push_str("  ret ptr %future\n}\n\n");

    let _ = writeln!(
        out,
        "define internal i1 @{}(ptr %future, ptr %out, ptr %exc_out) {{",
        poll_name
    );
    out.push_str("bb0:\n");
    out.push_str(&format!(
        "  %poll_done_slot = getelementptr {}, ptr %future, i32 0, i32 3\n  %poll_done = load i1, ptr %poll_done_slot\n  br i1 %poll_done, label %ready, label %start\nstart:\n",
        state_ty
    ));
    let _ = writeln!(
        out,
        "  %poll_fiber_slot = getelementptr {}, ptr %future, i32 0, i32 2",
        state_ty
    );
    out.push_str("  %poll_fiber = load ptr, ptr %poll_fiber_slot\n");
    out.push_str("  %poll_fiber_null = icmp eq ptr %poll_fiber, null\n");
    out.push_str(
        "  br i1 %poll_fiber_null, label %create_fiber, label %resume_existing\ncreate_fiber:\n",
    );
    let _ = writeln!(
        out,
        "  %new_fiber = call ptr @nova_rt_fiber_create(ptr @{}, ptr %future)",
        entry_name
    );
    out.push_str("  store ptr %new_fiber, ptr %poll_fiber_slot\n");
    out.push_str("  call void @nova_rt_fiber_resume(ptr %new_fiber)\n");
    out.push_str("  br label %check_done\nresume_existing:\n");
    out.push_str("  call void @nova_rt_fiber_resume(ptr %poll_fiber)\n");
    out.push_str("  br label %check_done\ncheck_done:\n");
    out.push_str("  %poll_completed = load i1, ptr %poll_done_slot\n");
    out.push_str("  br i1 %poll_completed, label %ready, label %pending\npending:\n");
    out.push_str("  ret i1 false\nready:\n");
    out.push_str(
        "  %poll_exc_out_is_null = icmp eq ptr %exc_out, null\n  br i1 %poll_exc_out_is_null, label %ready_result, label %ready_copy_exception\nready_copy_exception:\n",
    );
    let _ = writeln!(
        out,
        "  %poll_exception_slot = getelementptr {}, ptr %future, i32 0, i32 4",
        state_ty
    );
    out.push_str(
        "  %poll_exception = load { ptr, i64 }, ptr %poll_exception_slot\n  store { ptr, i64 } %poll_exception, ptr %exc_out\n  br label %ready_result\nready_result:\n",
    );
    if let Some(result_field) = result_field {
        out.push_str(
            "  %out_is_null = icmp eq ptr %out, null\n  br i1 %out_is_null, label %ready_unread, label %ready_take\nready_take:\n",
        );
        let _ = writeln!(
            out,
            "  %poll_result_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, result_field
        );
        let _ = writeln!(
            out,
            "  %poll_result = load {}, ptr %poll_result_slot",
            function.result_ty.llvm()
        );
        let _ = writeln!(
            out,
            "  store {} %poll_result, ptr %out",
            function.result_ty.llvm()
        );
        let _ = writeln!(
            out,
            "  store {} zeroinitializer, ptr %poll_result_slot",
            function.result_ty.llvm()
        );
        out.push_str("  ret i1 true\nready_unread:\n  ret i1 true\n}\n\n");
    } else {
        out.push_str("  ret i1 true\n}\n\n");
    }

    let _ = writeln!(out, "define internal void @{}(ptr %future) {{", entry_name);
    out.push_str("bb0:\n");
    let mut args = Vec::new();
    for (index, ty) in function.param_tys.iter().enumerate() {
        let field = index + args_start;
        let _ = writeln!(
            out,
            "  %entry_arg_slot_{index} = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, field
        );
        let _ = writeln!(
            out,
            "  %entry_arg_{index} = load {}, ptr %entry_arg_slot_{index}",
            ty.llvm()
        );
        if function
            .param_sem_tys
            .get(index)
            .is_some_and(|sem_ty| !sem_ty.is_copyable())
        {
            let _ = writeln!(
                out,
                "  store {} zeroinitializer, ptr %entry_arg_slot_{index}",
                ty.llvm()
            );
        }
        args.push(format!("{} %entry_arg_{index}", ty.llvm()));
    }
    let _ = writeln!(
        out,
        "  %entry_exception_slot = getelementptr {}, ptr %future, i32 0, i32 4",
        state_ty
    );
    args.push("ptr %entry_exception_slot".to_string());
    if *function.result_ty == LTy::Void {
        let _ = writeln!(
            out,
            "  call void @{}({})",
            function.body_name,
            args.join(", ")
        );
    } else {
        let _ = writeln!(
            out,
            "  %entry_result = call {} @{}({})",
            function.result_ty.llvm(),
            function.body_name,
            args.join(", ")
        );
        let _ = writeln!(
            out,
            "  %entry_result_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty,
            result_field.expect("non-void futures have a result slot")
        );
        let _ = writeln!(
            out,
            "  store {} %entry_result, ptr %entry_result_slot",
            function.result_ty.llvm()
        );
    }
    let _ = writeln!(
        out,
        "  %entry_done_slot = getelementptr {}, ptr %future, i32 0, i32 3",
        state_ty
    );
    out.push_str("  store i1 true, ptr %entry_done_slot\n  ret void\n}\n\n");

    let _ = writeln!(out, "define internal void @{}(ptr %future) {{", drop_name);
    out.push_str("bb0:\n");
    let _ = writeln!(
        out,
        "  %drop_fiber_slot = getelementptr {}, ptr %future, i32 0, i32 2",
        state_ty
    );
    out.push_str("  %drop_fiber = load ptr, ptr %drop_fiber_slot\n");
    out.push_str("  call void @nova_rt_fiber_destroy(ptr %drop_fiber)\n");
    let mut drop_gen = FnGen {
        program,
        fn_env: None,
        out: String::new(),
        deferred: Vec::new(),
        deferred_n: 0,
        vars: HashMap::new(),
        sem_vars: HashMap::new(),
        ret_ty: LTy::Void,
        ret_sem: Ty::Void,
        expected: None,
        subst_params: Vec::new(),
        subst_args: Vec::new(),
        unwind: UnwindContext::default(),
        drop_flags: HashMap::new(),
        exception_out: None,
        globals: Vec::new(),
        shared,
    };
    if let Some(result_field) = result_field {
        let _ = writeln!(
            out,
            "  %drop_result_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, result_field
        );
        let _ = writeln!(
            out,
            "  %drop_result = load {}, ptr %drop_result_slot",
            function.result_ty.llvm()
        );
        emit_deep_free(
            function.result_sem,
            function.result_ty,
            "%drop_result",
            &mut drop_gen,
        )?;
    }
    for (index, ty) in function.param_tys.iter().enumerate() {
        if function
            .param_sem_tys
            .get(index)
            .is_none_or(|sem_ty| sem_ty.is_copyable())
        {
            continue;
        }
        let field = index + args_start;
        let _ = writeln!(
            out,
            "  %drop_arg_slot_{index} = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, field
        );
        let _ = writeln!(
            out,
            "  %drop_arg_{index} = load {}, ptr %drop_arg_slot_{index}",
            ty.llvm()
        );
        emit_deep_free(
            &function.param_sem_tys[index],
            ty,
            &format!("%drop_arg_{index}"),
            &mut drop_gen,
        )?;
    }
    out.push_str(&drop_gen.out);
    out.push_str("  call void @free(ptr %future)\n  ret void\n}\n\n");
    Ok(())
}

struct FnGen<'a> {
    program: &'a Program,
    fn_env: Option<&'a HashMap<String, Ty>>,
    out: String,
    /// blocs LLVM supplémentaires (comparaisons en chaîne)
    deferred: Vec<String>,
    deferred_n: usize,
    vars: HashMap<String, (String, LTy)>, // nom → (alloca, type)
    /// type sémantique des liaisons, y compris les temporaires MIR
    /// (`match_N`…) absents du TypeEnv
    sem_vars: HashMap<String, Ty>,
    ret_ty: LTy,
    /// type de retour sémantique (pour `?` : construire le Ret enrichi)
    ret_sem: Ty,
    /// type attendu par le contexte (let annoté, return, argument…) :
    /// permet d-instancier les enums génériques (`None`, `Ok(5)`…)
    expected: Option<Ty>,
    /// substitution de la monomorphisation en cours : les types AST
    /// (`as T`, arguments de type `f<T>(…)`) référencent les paramètres
    /// par leur nom — instanciés ici pour l'instance émise.
    subst_params: Vec<String>,
    subst_args: Vec<Ty>,
    unwind: UnwindContext,
    /// drop flags de la fonction (`MirFunction::drop_flags`) : liaison →
    /// alloca `i1` « la valeur est encore possédée »
    drop_flags: HashMap<String, String>,
    exception_out: Option<String>,
    globals: Vec<String>,
    /// compteur et tables de globals partagés entre fonctions
    /// (évite les collisions de noms `@.nova_str_N`/`@.nova_exc_N`)
    shared: &'a mut GenShared,
}

/// État de génération partagé par tout le module.
#[derive(Default)]
struct GenShared {
    label: usize,
    str_lits: HashMap<String, String>,          // contenu → @glob
    exc_tags: HashMap<String, (String, usize)>, // display(Ty) → (@glob, len)
    /// vtables d'objets-interface : `type|interface` → @glob
    vtables: HashMap<String, String>,
}

impl FnGen<'_> {
    fn fresh_var(&mut self, base: &str) -> String {
        self.shared.label += 1;
        format!("%{}_{}", sanitize(base), self.shared.label)
    }

    fn fresh_block(&mut self, prefix: &str) -> String {
        self.deferred_n += 1;
        format!("{}_{}", prefix, self.deferred_n)
    }

    fn lookup(&self, name: &str) -> Option<(String, LTy)> {
        self.vars.get(name).cloned()
    }

    /// Type statique d'une liaison (TypeEnv) ou inférence locale.
    fn binding_ty(&self, name: &str) -> Option<Ty> {
        self.fn_env.and_then(|e| e.get(name)).cloned()
    }

    /// Type sémantique d'une liaison : temporaires MIR puis TypeEnv.
    fn sem_ty(&self, name: &str) -> Option<Ty> {
        self.sem_vars
            .get(name)
            .cloned()
            .or_else(|| self.binding_ty(name))
    }

    /// Type AST (`as T`, argument de type) vu depuis l'instance
    /// monomorphisée : les paramètres de la fonction générique sont
    /// remplacés par les arguments concrets de l'instance.
    fn ty_of(&self, ast_ty: &crate::ast::Type) -> Ty {
        let ty = types::ty_of(ast_ty);
        if self.subst_params.is_empty() {
            ty
        } else {
            types::instantiate(&ty, &self.subst_params, &self.subst_args)
        }
    }

    fn env_ty(&self, expr: &Expr) -> Ty {
        expr_ty(expr, self)
    }

    /// Alloue un global `c"…"` pour un littéral chaîne ; retourne (@nom, len).
    fn string_global(&mut self, text: &str) -> (String, usize) {
        if let Some(name) = self.shared.str_lits.get(text) {
            return (name.clone(), text.len() + 1);
        }
        self.shared.label += 1;
        let name = format!("@.nova_str_{}", self.shared.label);
        let escaped = escape_c(text);
        self.globals.push(format!(
            "{} = private unnamed_addr constant [{} x i8] c\"{}\\00\"",
            name,
            text.len() + 1,
            escaped
        ));
        self.shared.str_lits.insert(text.to_string(), name.clone());
        (name, text.len() + 1)
    }

    /// Fonction `void (ptr)` qui détruit une valeur de type `source` rangée à
    /// l'adresse reçue (destructeur utilisateur, puis champs) — l'entrée 0 d'une
    /// vtable, appelée par `Box<dyn I>`. `None` si le type n'a rien à détruire.
    fn drop_glue(&mut self, source: &Ty) -> Result<Option<String>, CodegenError> {
        if !needs_drop(source, self.program, &mut Vec::new()) {
            return Ok(None);
        }
        let lty = ty_llvm(source, self.program)?;
        self.shared.label += 1;
        let name = format!(".nova_dropglue_{}", self.shared.label);
        // le corps s'émet comme celui d'un `drop_in_place`, dans un tampon à part
        let saved = std::mem::take(&mut self.out);
        let _ = writeln!(self.out, "define internal void @{name}(ptr %obj) {{");
        let value = self.fresh_var("glue_val");
        let _ = writeln!(self.out, "  {value} = load {}, ptr %obj", lty.llvm());
        let freed = emit_deep_free(source, &lty, &value, self);
        let _ = writeln!(self.out, "  ret void\n}}");
        let body = std::mem::replace(&mut self.out, saved);
        freed?;
        self.globals.push(body);
        Ok(Some(name))
    }

    /// Vtable de `source` pour l'objet-interface `dyn_ty` : constante
    /// `[N x ptr]` — destructeur (null), taille, puis les méthodes de
    /// l'interface (voir `dyn_slot_index`). Émise une seule fois.
    fn vtable_global(&mut self, source: &Ty, dyn_ty: &Ty) -> Result<String, CodegenError> {
        let Ty::Dyn { interface, args } = dyn_ty else {
            return Err(CodegenError {
                message: format!(
                    "vtable : '{}' n'est pas un objet-interface",
                    dyn_ty.display()
                ),
            });
        };
        let key = format!("{}|{}", source.display(), dyn_ty.display());
        if let Some(name) = self.shared.vtables.get(&key) {
            return Ok(name.clone());
        }
        let methods = vtable_methods(self.program, source, interface, args)?;
        let source_llvm = ty_llvm(source, self.program)?.llvm();
        let glue = self.drop_glue(source)?;
        let mut entries = vec![
            glue.map_or_else(|| "ptr null".to_string(), |name| format!("ptr @{name}")),
            format!(
                "ptr inttoptr (i64 ptrtoint (ptr getelementptr ({source_llvm}, ptr null, i32 1) to i64) to ptr)"
            ),
        ];
        for (_, _, symbol) in &methods {
            entries.push(format!("ptr @{symbol}"));
        }
        self.shared.label += 1;
        let name = format!("@.nova_vtable_{}", self.shared.label);
        self.globals.push(format!(
            "{name} = private unnamed_addr constant [{} x ptr] [{}]",
            entries.len(),
            entries.join(", ")
        ));
        self.shared.vtables.insert(key, name.clone());
        Ok(name)
    }

    /// Global pour le tag d'exception (display du Ty, NUL-terminé).
    /// Retourne (nom, taille du tableau).
    fn exc_tag_global(&mut self, ty_display: &str) -> (String, usize) {
        if let Some((name, len)) = self.shared.exc_tags.get(ty_display) {
            return (name.clone(), *len);
        }
        self.shared.label += 1;
        let name = format!("@.nova_exc_{}", self.shared.label);
        let len = ty_display.len() + 1;
        self.globals.push(format!(
            "{} = private unnamed_addr constant [{} x i8] c\"{}\\00\"",
            name,
            len,
            escape_c(ty_display)
        ));
        self.shared
            .exc_tags
            .insert(ty_display.to_string(), (name.clone(), len));
        (name, len)
    }
}

/// `true` si détruire une valeur de ce type fait quelque chose : destructeur
/// utilisateur, chaîne ou future possédées, ou champ qui en a besoin.
fn needs_drop(ty: &Ty, program: &Program, seen: &mut Vec<String>) -> bool {
    match ty {
        Ty::String | Ty::Future(_) => true,
        Ty::Array { elem, .. } => needs_drop(elem, program, seen),
        Ty::Adt { name, args } => {
            if program
                .methods
                .contains_key(&(name.clone(), "drop".to_string()))
            {
                return true;
            }
            let key = format!("{name}<{}>", instance_argsig(args));
            if seen.contains(&key) {
                return false;
            }
            seen.push(key);
            if let Some(info) = program.enums.get(name) {
                return info.variants.iter().any(|(_, payloads)| {
                    payloads.iter().any(|p| {
                        needs_drop(
                            &types::instantiate(p, &info.type_params, args),
                            program,
                            seen,
                        )
                    })
                });
            }
            if let Some(info) = program.structs.get(name) {
                return info.fields.iter().any(|(_, f)| {
                    needs_drop(
                        &types::instantiate(f, &info.type_params, args),
                        program,
                        seen,
                    )
                });
            }
            false
        }
        _ => false,
    }
}

/// Pointeur gras d'un objet-interface : `{ ptr donnée, ptr vtable }`.
fn dyn_fat() -> LTy {
    LTy::Struct(vec![LTy::Ptr, LTy::Ptr])
}

/// Entrées de vtable avant les méthodes : destructeur (ou null) et taille.
const VTABLE_HEADER: usize = 2;

/// Indice, dans la vtable de `interface`, de la méthode `method` (les
/// entrées d'en-tête comprises) — seules les méthodes appelables à travers un
/// objet-interface (`types::dyn_dispatchable`) y figurent, dans l'ordre de
/// déclaration de l'interface.
fn dyn_slot_index(program: &Program, interface: &str, method: &str) -> Option<usize> {
    let info = program.interfaces.get(interface)?;
    let mut index = VTABLE_HEADER;
    for (name, sig, _) in &info.methods {
        if !types::dyn_dispatchable(sig) {
            continue;
        }
        if name == method {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// Méthodes de l'impl de `interface` pour `source` que la vtable référence :
/// `(nom MIR « Type::slot », arguments d'instance, symbole LLVM)`.
fn vtable_methods(
    program: &Program,
    source: &Ty,
    interface: &str,
    args: &[Ty],
) -> Result<Vec<(String, Vec<Ty>, String)>, CodegenError> {
    let info = program
        .interfaces
        .get(interface)
        .ok_or_else(|| CodegenError {
            message: format!("interface '{interface}' inconnue"),
        })?;
    let imp = program
        .find_impl(source, interface, args)
        .ok_or_else(|| CodegenError {
            message: format!(
                "'{}' n'implémente pas '{interface}' : vtable impossible",
                source.display()
            ),
        })?;
    let type_key = types::method_owner_key(source);
    let mut out = Vec::new();
    for (name, sig, _) in &info.methods {
        if !types::dyn_dispatchable(sig) {
            continue;
        }
        let slot = imp.slot(name);
        let msig = program
            .methods
            .get(&(type_key.clone(), slot.clone()))
            .ok_or_else(|| CodegenError {
                message: format!(
                    "méthode '{name}' de '{interface}' introuvable pour '{}'",
                    source.display()
                ),
            })?;
        let llvm_name = format!("{}_{}", sanitize(&type_key), sanitize(&slot));
        let (inst_args, symbol) = if msig.type_params.is_empty() {
            (Vec::new(), internal_call_name(&llvm_name, msig))
        } else {
            let pre = impl_pre_bound(msig, source);
            let inst: Vec<Ty> = msig
                .type_params
                .iter()
                .map(|p| pre.get(p).cloned())
                .collect::<Option<Vec<_>>>()
                .filter(|v| {
                    v.iter()
                        .all(|t| !t.is_error() && !types::contains_type_param(t))
                })
                .ok_or_else(|| CodegenError {
                    message: format!(
                        "arguments de type de '{name}' non inférés pour la vtable de '{}'",
                        source.display()
                    ),
                })?;
            let symbol = instance_symbol(&llvm_name, &inst);
            (inst, symbol)
        };
        out.push((format!("{type_key}::{slot}"), inst_args, symbol));
    }
    Ok(out)
}

fn escape_c(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(b as char),
            _ => {
                let _ = write!(out, "\\{:02X}", b);
            }
        }
    }
    out
}

// ------------------------------------------------------------------
// blocs et instructions
// ------------------------------------------------------------------

fn emit_block(block: &BasicBlock, gen: &mut FnGen) -> Result<(), CodegenError> {
    if !block.alive {
        let _ = writeln!(gen.out, "  unreachable");
        return Ok(());
    }
    for stmt in &block.statements {
        match stmt {
            MirStatement::Let { name, value } => {
                emit_let(name, value, gen)?;
                store_drop_flag(name, true, gen);
            }
            MirStatement::SetDropFlag { name, value } => {
                store_drop_flag(name, *value, gen);
            }
            MirStatement::UnwindContext(context) => {
                gen.unwind = context.clone();
            }
            MirStatement::LetExc { name, value } => {
                emit_let_exc(name, value, gen)?;
            }
            MirStatement::Assign { target, value } => {
                emit_assign(target, value, gen)?;
            }
            MirStatement::Eval(expr) => {
                let _ = eval_expr(expr, gen)?;
            }
            MirStatement::LetVariant {
                name,
                subject,
                variant,
                field,
            } => {
                emit_let_variant(name, subject, variant, *field, gen)?;
                store_drop_flag(name, true, gen);
            }
            MirStatement::Drop { name } => {
                emit_drop_local(name, gen)?;
            }
            MirStatement::ForgetVariant { subject } => {
                emit_forget_variant(subject, gen)?;
            }
        }
    }
    gen.unwind = block.terminator_unwind.clone();
    emit_terminator(&block.terminator, gen)
}

/// Le sujet d'un `match` a remis tous ses champs non copiables à des
/// liaisons : son étiquette devient `-1`, qui ne désigne aucune variante.
/// Sa destruction (`emit_deep_free` aiguille sur l'étiquette) n'exécute alors
/// aucun destructeur sur ses champs désormais à zéro.
fn emit_forget_variant(subject: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    let Some((alloca, lty)) = gen.lookup(subject) else {
        return Err(CodegenError {
            message: format!("sujet de match '{}' inconnu", subject),
        });
    };
    let tag_ptr = gen.fresh_var("forgettag");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i32 0, i32 0",
        tag_ptr,
        lty.llvm(),
        alloca
    );
    let _ = writeln!(gen.out, "  store i64 -1, ptr {}", tag_ptr);
    Ok(())
}

/// Met à jour le drop flag de `name`, s'il en a un.
fn store_drop_flag(name: &str, value: bool, gen: &mut FnGen) {
    if let Some(flag) = gen.drop_flags.get(name) {
        let _ = writeln!(gen.out, "  store i1 {value}, ptr {flag}");
    }
}

/// Si `name` a un drop flag, ouvre un branchement « encore possédée ? » et
/// rend le label de sortie, à refermer par `close_drop_flag_guard`.
fn open_drop_flag_guard(name: &str, gen: &mut FnGen) -> Option<String> {
    let flag = gen.drop_flags.get(name)?.clone();
    let owned = gen.fresh_var("dflag");
    let doit = gen.fresh_block("dflag_drop");
    let skip = gen.fresh_block("dflag_skip");
    let _ = writeln!(
        gen.out,
        "  {owned} = load i1, ptr {flag}\n  br i1 {owned}, label %{doit}, label %{skip}\n{doit}:"
    );
    Some(skip)
}

fn close_drop_flag_guard(skip: Option<String>, gen: &mut FnGen) {
    if let Some(skip) = skip {
        let _ = writeln!(gen.out, "  br label %{skip}\n{skip}:");
    }
}

/// Destruction d'une liaison en fin de portée (ou sur un chemin de sortie) :
/// conditionnelle si la liaison porte un drop flag, qui repasse alors à faux.
fn emit_drop_local(name: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    let guard = open_drop_flag_guard(name, gen);
    emit_drop_local_value(name, gen)?;
    store_drop_flag(name, false, gen);
    close_drop_flag_guard(guard, gen);
    Ok(())
}

fn emit_drop_local_value(name: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    if let Some(ty) = gen.sem_ty(name) {
        if !ty.is_copyable() {
            if let Some((alloca, lty)) = gen.lookup(name) {
                let val = gen.fresh_var("dropv");
                let _ = writeln!(
                    gen.out,
                    "  {} = load {}, {} {}",
                    val,
                    lty.llvm(),
                    ptr_ty(&lty),
                    alloca
                );
                emit_deep_free(&ty, &lty, &val, gen)?;
            }
        }
    }
    Ok(())
}

/// Si `expr` est un `Path` vers une valeur non copiable, met son alloca
/// à zéro : la valeur a été déplacée, une réaffectation ultérieure ne
/// doit pas libérer une seconde fois les mêmes buffers.
fn null_moved_string(expr: &Expr, gen: &mut FnGen) {
    let ExprKind::Path(path) = &expr.kind else {
        return;
    };
    if path.segments.len() != 1 {
        return;
    }
    let name = &path.segments[0].name;
    let Some(ty) = gen.binding_ty(name) else {
        return;
    };
    if ty.is_copyable() {
        return;
    }
    if let Some((alloca, lty)) = gen.lookup(name) {
        let _ = writeln!(
            gen.out,
            "  store {} zeroinitializer, {} {}",
            lty.llvm(),
            ptr_ty(&lty),
            alloca
        );
    }
}

/// Appelle le destructeur utilisateur `drop(&mut self)` d'un type ADT
/// avant la destruction de ses champs (spec 22.6). `val` est la valeur
/// SSA ; elle est copiée dans un alloca temporaire pour obtenir le
/// `&mut self`, puis rechargée après l'appel (le destructeur peut
/// muter les champs). Retourne le nom SSA de la valeur à détruire.
fn emit_user_drop(
    name: &str,
    args: &[Ty],
    lty: &LTy,
    val: &str,
    gen: &mut FnGen,
) -> Result<Option<String>, CodegenError> {
    let key = (name.to_string(), "drop".to_string());
    let Some(msig) = gen.program.methods.get(&key).cloned() else {
        return Ok(None);
    };
    let adt_ty = Ty::Adt {
        name: name.to_string(),
        args: args.to_vec(),
    };
    let inst_args = if msig.type_params.is_empty() {
        Vec::new()
    } else {
        let bound = impl_pre_bound(&msig, &adt_ty);
        msig.type_params
            .iter()
            .map(|p| bound.get(p).cloned())
            .collect::<Option<Vec<_>>>()
            .filter(|v| {
                v.iter()
                    .all(|t| !t.is_error() && !types::contains_type_param(t))
            })
            .ok_or_else(|| CodegenError {
                message: format!("drop de '{name}' : arguments de type non inférés"),
            })?
    };
    let llvm_name = format!("{}_{}", sanitize(name), "drop");
    let call_name = if msig.type_params.is_empty() {
        internal_call_name(&llvm_name, &msig)
    } else {
        instance_symbol(&llvm_name, &inst_args)
    };
    let slot = gen.fresh_var("dropslot");
    let _ = writeln!(gen.out, "  {} = alloca {}", slot, lty.llvm());
    let _ = writeln!(gen.out, "  store {} {}, ptr {}", lty.llvm(), val, slot);
    let exc = begin_exception_out_call(&msig, gen);
    let call_args = match &exc {
        Some(slot_exc) => format!("ptr {}, ptr {}", slot, slot_exc),
        None => format!("ptr {}", slot),
    };
    let _ = writeln!(gen.out, "  call void @{}({})", call_name, call_args);
    if let Some(slot_exc) = exc {
        // un destructeur ne peut pas lever : une exception ici est un
        // trap immédiat sans destruction (spec 22.6) — pas de
        // finish_exception_out_call qui déroulerait les drops en cours
        let pair = gen.fresh_var("dropexcpair");
        let tag = gen.fresh_var("dropexctag");
        let raised = gen.fresh_var("dropexcr");
        let trap_label = gen.fresh_block("drop_exc_trap");
        let cont_label = gen.fresh_block("drop_exc_cont");
        let _ = writeln!(
            gen.out,
            "  {} = load {{ ptr, i64 }}, ptr {}",
            pair, slot_exc
        );
        let _ = writeln!(
            gen.out,
            "  {} = extractvalue {{ ptr, i64 }} {}, 0",
            tag, pair
        );
        let _ = writeln!(gen.out, "  {} = icmp ne ptr {}, null", raised, tag);
        let _ = writeln!(
            gen.out,
            "  br i1 {}, label %{}, label %{}\n{}:",
            raised, trap_label, cont_label, trap_label
        );
        let _ = writeln!(
            gen.out,
            "  call void @nova_trap(ptr @.nova_msg_drop)\n  unreachable\n{}:",
            cont_label
        );
    }
    let reloaded = gen.fresh_var("dropval");
    let _ = writeln!(
        gen.out,
        "  {} = load {}, ptr {}",
        reloaded,
        lty.llvm(),
        slot
    );
    Ok(Some(reloaded))
}

/// Libération profonde d'une valeur SSA `val` de type sémantique `ty` :
/// `string` → free du buffer ; tableaux et structs → récursion sur les
/// éléments/champs non copiables. Les vues (`&str`, `&T`) ne libèrent rien.
/// Un `drop(&mut self)` utilisateur est appelé avant la destruction des
/// champs de chaque type qui en définit un.
fn emit_deep_free(ty: &Ty, lty: &LTy, val: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    match ty {
        Ty::String => {
            let p = gen.fresh_var("dropp");
            let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, val);
            let _ = writeln!(gen.out, "  call void @free(ptr {})", p);
        }
        Ty::Future(_) => {
            let _ = writeln!(gen.out, "  call void @nova_future_drop(ptr {})", val);
        }
        Ty::Array { elem, .. } => {
            if let LTy::Array(n, el) = lty {
                for i in 0..*n {
                    let sub = gen.fresh_var("dsub");
                    let _ = writeln!(
                        gen.out,
                        "  {} = extractvalue {} {}, {}",
                        sub,
                        lty.llvm(),
                        val,
                        i
                    );
                    emit_deep_free(elem, el, &sub, gen)?;
                }
            }
        }
        Ty::Adt { name, args } => {
            // destructeur utilisateur avant destruction des champs
            let owned;
            let val = match emit_user_drop(name, args, lty, val, gen)? {
                Some(v) => {
                    owned = v;
                    owned.as_str()
                }
                None => val,
            };
            // enum : seuls les payloads de la variante ACTIVE sont détruits.
            // Les cases des variantes inactives sont à zéro : `free(null)`
            // l'ignore, mais un destructeur utilisateur s'exécuterait sur
            // une valeur zéro (`Option<Res>::None` appellerait `Res::drop`).
            if gen.program.enums.contains_key(name) {
                if let Ok(layout) = enum_layout(name, args, gen.program) {
                    let tag = gen.fresh_var("dtag");
                    let _ = writeln!(
                        gen.out,
                        "  {} = extractvalue {} {}, 0",
                        tag,
                        layout.lty.llvm(),
                        val
                    );
                    for (variant_tag, _, slots) in &layout.variants {
                        let to_drop: Vec<_> = slots
                            .iter()
                            .rev() // ordre inverse de déclaration
                            .filter(|(_, _, fty)| !fty.is_copyable())
                            .collect();
                        if to_drop.is_empty() {
                            continue;
                        }
                        let active = gen.fresh_var("dactive");
                        let _ = writeln!(
                            gen.out,
                            "  {} = icmp eq i64 {}, {}",
                            active, tag, variant_tag
                        );
                        let drop_label = gen.fresh_block("drop_variant");
                        let after_label = gen.fresh_block("drop_variant_end");
                        let _ = writeln!(
                            gen.out,
                            "  br i1 {}, label %{}, label %{}\n{}:",
                            active, drop_label, after_label, drop_label
                        );
                        for (idx, flt, fty) in to_drop {
                            let sub = gen.fresh_var("dsub");
                            let _ = writeln!(
                                gen.out,
                                "  {} = extractvalue {} {}, {}",
                                sub,
                                layout.lty.llvm(),
                                val,
                                idx
                            );
                            emit_deep_free(fty, flt, &sub, gen)?;
                        }
                        let _ = writeln!(gen.out, "  br label %{}\n{}:", after_label, after_label);
                    }
                }
                return Ok(());
            }
            if let (Some(info), LTy::Struct(flts)) = (gen.program.structs.get(name), lty) {
                // champs détruits dans l'ordre inverse de déclaration ;
                // les types de champs sont instanciés pour les génériques
                for (idx, (_, fty)) in info.fields.iter().enumerate().rev() {
                    let fty = types::instantiate(fty, &info.type_params, args);
                    if fty.is_copyable() {
                        continue;
                    }
                    let Some(flt) = flts.get(idx) else { continue };
                    let sub = gen.fresh_var("dsub");
                    let _ = writeln!(
                        gen.out,
                        "  {} = extractvalue {} {}, {}",
                        sub,
                        lty.llvm(),
                        val,
                        idx
                    );
                    emit_deep_free(&fty, flt, &sub, gen)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// `let name = value` avec type cible = TypeEnv ou type inféré.
fn emit_let(name: &str, value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    // type attendu : nécessaire pour instancier les enums (`None`…)
    let hint = gen.binding_ty(name).filter(|t| !t.is_error()).or_else(|| {
        let t = gen.env_ty(value);
        (!t.is_error()).then_some(t)
    });
    let sem = hint.clone().unwrap_or_else(|| gen.env_ty(value));
    gen.expected = hint;
    let r = eval_expr(value, gen);
    gen.expected = None;
    let (vty, val) = r?;
    let target_lt = target_lt(name, value, gen, &vty)?;
    // liaison depuis une paire d'exception vers un scalaire : extraire le payload
    let (vty, val) = if vty == LTy::ExcPair && target_lt != LTy::ExcPair {
        let t = gen.fresh_var("excpl");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", t, val);
        (
            LTy::Int {
                bits: 64,
                signed: true,
            },
            t,
        )
    } else {
        (vty, val)
    };
    let val = coerce(&val, &vty, &target_lt, gen).map_err(|e| CodegenError {
        message: format!("let {} : {}", name, e.message),
    })?;
    let alloca = gen.fresh_var(name);
    let alignment = explicit_alignment(&sem, gen.program)
        .map(|value| format!(", align {value}"))
        .unwrap_or_default();
    let _ = writeln!(
        gen.out,
        "  {} = alloca {}{}",
        alloca,
        target_lt.llvm(),
        alignment
    );
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        target_lt.llvm(),
        val,
        ptr_ty(&target_lt),
        alloca
    );
    gen.vars.insert(name.to_string(), (alloca, target_lt));
    gen.sem_vars.insert(name.to_string(), sem);
    // `let b = a` déplace la string : neutralise la source
    null_moved_string(value, gen);
    Ok(())
}

/// `name = sujet.variante[field]` : extraction d'un champ payload
/// d'enum dans un bras de `match` (le tag a déjà été vérifié).
fn emit_let_variant(
    name: &str,
    subject: &str,
    variant: &str,
    field: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let sty = gen.sem_ty(subject).unwrap_or(Ty::Error);
    let Some((ename, args)) = as_enum(&sty, gen.program) else {
        return Err(CodegenError {
            message: format!("motif de variante sur '{}' qui n'est pas un enum", subject),
        });
    };
    let layout = enum_layout(&ename, &args, gen.program)?;
    let Some((_, _, slots)) = layout.variants.iter().find(|(_, vn, _)| vn == variant) else {
        return Err(CodegenError {
            message: format!("variante '{}.{}' inconnue", ename, variant),
        });
    };
    let Some((slot_idx, slot_lt, slot_ty)) = slots.get(field) else {
        return Err(CodegenError {
            message: format!(
                "variante '{}.{}' : champ {} inexistant",
                ename, variant, field
            ),
        });
    };
    let (slot_idx, slot_lt, slot_ty) = (*slot_idx, slot_lt.clone(), slot_ty.clone());
    let Some((salloca, slty)) = gen.lookup(subject) else {
        return Err(CodegenError {
            message: format!("sujet de match '{}' inconnu", subject),
        });
    };
    let whole = gen.fresh_var("mval");
    let _ = writeln!(
        gen.out,
        "  {} = load {}, {} {}",
        whole,
        slty.llvm(),
        ptr_ty(&slty),
        salloca
    );
    let v = gen.fresh_var("mfld");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        v,
        slty.llvm(),
        whole,
        slot_idx
    );
    let alloca = gen.fresh_var(name);
    let alignment = explicit_alignment(&slot_ty, gen.program)
        .map(|value| format!(", align {value}"))
        .unwrap_or_default();
    let _ = writeln!(
        gen.out,
        "  {} = alloca {}{}",
        alloca,
        slot_lt.llvm(),
        alignment
    );
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        slot_lt.llvm(),
        v,
        ptr_ty(&slot_lt),
        alloca
    );
    gen.vars.insert(name.to_string(), (alloca, slot_lt.clone()));
    gen.sem_vars.insert(name.to_string(), slot_ty);
    // déplacement : le payload appartient désormais à `name` — on
    // neutralise son slot dans le sujet pour qu'un Drop ultérieur du
    // sujet (fin de scope) ne libère pas deux fois le même buffer
    let slot_ptr = gen.fresh_var("mslot");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i32 0, i32 {}",
        slot_ptr,
        slty.llvm(),
        salloca,
        slot_idx
    );
    let _ = writeln!(
        gen.out,
        "  store {} zeroinitializer, {} {}",
        slot_lt.llvm(),
        ptr_ty(&slot_lt),
        slot_ptr
    );
    Ok(())
}

/// Type cible d'une liaison : TypeEnv prioritaire, sinon type de l'expr.
fn target_lt(name: &str, value: &Expr, gen: &FnGen, fallback: &LTy) -> Result<LTy, CodegenError> {
    if let Some(ty) = gen.binding_ty(name) {
        if !ty.is_error() {
            return ty_llvm(&ty, gen.program);
        }
    }
    let ty = gen.env_ty(value);
    if ty.is_error() {
        Ok(fallback.clone())
    } else {
        ty_llvm(&ty, gen.program)
    }
}

/// `let __exc = value` dans un `try` : enveloppe {tag, payload}.
fn emit_let_exc(name: &str, value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    let pair = eval_exception(value, gen)?;
    // réutilise l'alloca si le dispatch SwitchType l'a déjà créée
    // (le bloc dispatch peut être émis avant le raise)
    let alloca = match gen.lookup(name) {
        Some((a, LTy::ExcPair)) => a,
        _ => {
            let a = gen.fresh_var(name);
            let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", a);
            gen.vars.insert(name.to_string(), (a.clone(), LTy::ExcPair));
            a
        }
    };
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} {}, {{ ptr, i64 }}* {}",
        pair, alloca
    );
    Ok(())
}

fn eval_exception(value: &Expr, gen: &mut FnGen) -> Result<String, CodegenError> {
    let (vty, val) = eval_expr(value, gen)?;
    if vty == LTy::ExcPair {
        return Ok(val);
    }
    let ty = gen.env_ty(value);
    let tag_ty = if ty.is_error() {
        vty.llvm()
    } else {
        ty.display()
    };
    let (tag_name, tag_len) = gen.exc_tag_global(&tag_ty);
    let payload = to_i64(&val, &vty, gen)?;
    let tag_ptr = gen.fresh_var("tagp");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr [{} x i8], ptr {}, i64 0, i64 0",
        tag_ptr, tag_len, tag_name
    );
    let p0 = gen.fresh_var("exc0");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
        p0, tag_ptr
    );
    let pair = gen.fresh_var("exc");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
        pair, p0, payload
    );
    Ok(pair)
}

/// Message de `panic` : copie les octets dans un buffer alloué qui
/// n'est jamais libéré (le programme s'arrête de toute façon après
/// l'affichage) — la source `string`/`&str` peut être détruite
/// pendant le déroulement. Retourne le payload i64 (ptrtoint).
fn emit_panic_message(expr: &Expr, gen: &mut FnGen) -> Result<String, CodegenError> {
    let (t, v) = eval_expr(expr, gen)?;
    let (src, len) = if is_str_fat(&t) {
        let p = gen.fresh_var("psrc");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, v);
        let l = gen.fresh_var("plen");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", l, v);
        (p, l)
    } else if t == LTy::Ptr {
        // repli : pointeur C NUL-terminé
        let l = gen.fresh_var("plen");
        let _ = writeln!(gen.out, "  {} = call i64 @strlen(ptr {})", l, v);
        (v.clone(), l)
    } else {
        return Err(CodegenError {
            message: "panic attend un message &str ou string".into(),
        });
    };
    let size = gen.fresh_var("psz");
    let _ = writeln!(gen.out, "  {} = add i64 {}, 1", size, len);
    let buf = gen.fresh_var("pbuf");
    let _ = writeln!(gen.out, "  {} = call ptr @nova_rt_alloc(i64 {})", buf, size);
    let _ = writeln!(
        gen.out,
        "  call ptr @memcpy(ptr {}, ptr {}, i64 {})",
        buf, src, len
    );
    let end = gen.fresh_var("pend");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr i8, ptr {}, i64 {}",
        end, buf, len
    );
    let _ = writeln!(gen.out, "  store i8 0, ptr {}", end);
    let pi = gen.fresh_var("pptr");
    let _ = writeln!(gen.out, "  {} = ptrtoint ptr {} to i64", pi, buf);
    Ok(pi)
}

/// Convertit une valeur scalaire en i64 (payload d'exception).
fn to_i64(val: &str, ty: &LTy, gen: &mut FnGen) -> Result<String, CodegenError> {
    match ty {
        LTy::Bool => {
            let t = gen.fresh_var("zext");
            let _ = writeln!(gen.out, "  {} = zext i1 {} to i64", t, val);
            Ok(t)
        }
        LTy::Int { bits, signed } => {
            if *bits == 64 {
                return Ok(val.to_string());
            }
            let t = gen.fresh_var("ext");
            let op = if *signed { "sext" } else { "zext" };
            let _ = writeln!(gen.out, "  {} = {} i{} {} to i64", t, op, bits, val);
            Ok(t)
        }
        LTy::Float { bits } => {
            if *bits == 64 {
                let t = gen.fresh_var("bc");
                let _ = writeln!(gen.out, "  {} = bitcast double {} to i64", t, val);
                return Ok(t);
            }
            let t = gen.fresh_var("ext");
            let _ = writeln!(gen.out, "  {} = fpext float {} to double", t, val);
            let b = gen.fresh_var("bc");
            let _ = writeln!(gen.out, "  {} = bitcast double {} to i64", b, t);
            Ok(b)
        }
        other => Err(CodegenError {
            message: format!(
                "raise d'un type non scalaire non supporté ({})",
                other.llvm()
            ),
        }),
    }
}

fn emit_assign(target: &Expr, value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    // type attendu : type de la cible (réaffectation d'enum…)
    let hint = match &target.kind {
        ExprKind::Path(path) if path.segments.len() == 1 => gen
            .binding_ty(&path.segments[0].name)
            .filter(|t| !t.is_error()),
        _ => {
            let t = expr_ty(target, gen);
            (!t.is_error()).then_some(t)
        }
    };
    gen.expected = hint;
    let r = eval_expr(value, gen);
    gen.expected = None;
    let (vty, val) = r?;
    if let ExprKind::Path(path) = &target.kind {
        if path.segments.len() == 1 {
            let name = &path.segments[0].name;
            if let Some((alloca, ty)) = gen.lookup(name) {
                let val = coerce(&val, &vty, &ty, gen)?;
                null_moved_string(value, gen);
                // réaffectation d'une valeur possédée : détruire
                // l'ancienne valeur en profondeur (la nouvelle est
                // déjà évaluée) — seulement si elle est encore possédée
                // quand la liaison porte un drop flag
                if let Some(bty) = gen.binding_ty(name) {
                    if !bty.is_copyable() {
                        let guard = open_drop_flag_guard(name, gen);
                        let old = gen.fresh_var("aold");
                        let _ = writeln!(
                            gen.out,
                            "  {} = load {}, {} {}",
                            old,
                            ty.llvm(),
                            ptr_ty(&ty),
                            alloca
                        );
                        emit_deep_free(&bty, &ty, &old, gen)?;
                        close_drop_flag_guard(guard, gen);
                    }
                }
                let _ = writeln!(
                    gen.out,
                    "  store {} {}, {} {}",
                    ty.llvm(),
                    val,
                    ptr_ty(&ty),
                    alloca
                );
                store_drop_flag(name, true, gen);
                return Ok(());
            }
        }
    }
    // `p.f = v`, `a[i] = v`, `(*p).f = v`, `*p = v` : adresse de
    // l'emplacement puis store (libère l'ancienne valeur si possédée)
    let (tlty, tptr, tsem) = place_ptr(target, gen)?;
    null_moved_string(value, gen);
    let val = coerce(&val, &vty, &tlty, gen)?;
    if !tsem.is_copyable() {
        let old = gen.fresh_var("aold");
        let _ = writeln!(
            gen.out,
            "  {} = load {}, {} {}",
            old,
            tlty.llvm(),
            ptr_ty(&tlty),
            tptr
        );
        emit_deep_free(&tsem, &tlty, &old, gen)?;
    }
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        tlty.llvm(),
        val,
        ptr_ty(&tlty),
        tptr
    );
    Ok(())
}

fn emit_terminator(term: &Terminator, gen: &mut FnGen) -> Result<(), CodegenError> {
    match term {
        Terminator::Goto(target) => {
            let _ = writeln!(gen.out, "  br label %bb{}", target);
        }
        Terminator::Branch {
            condition,
            then_block,
            else_block,
        } => {
            let (ty, val) = eval_expr(condition, gen)?;
            let (bval, needs_phi_block) = if ty == LTy::Bool {
                (val, false)
            } else {
                let t = gen.fresh_var("cond");
                let _ = writeln!(gen.out, "  {} = icmp ne {} {}, 0", t, ty.llvm(), val);
                (t, false)
            };
            let _ = needs_phi_block;
            let _ = writeln!(
                gen.out,
                "  br i1 {}, label %bb{}, label %bb{}",
                bval, then_block, else_block
            );
        }
        Terminator::Return { value } => match value {
            Some(expr) => {
                gen.expected = Some(gen.ret_sem.clone());
                let r = eval_expr(expr, gen);
                gen.expected = None;
                let (vty, val) = r?;
                let val =
                    coerce(&val, &vty, &gen.ret_ty.clone(), gen).map_err(|e| CodegenError {
                        message: format!("return : {}", e.message),
                    })?;
                let _ = writeln!(gen.out, "  ret {} {}", gen.ret_ty.llvm(), val);
            }
            None => {
                if gen.ret_ty == LTy::Void {
                    let _ = writeln!(gen.out, "  ret void");
                } else {
                    let _ = writeln!(gen.out, "  unreachable");
                }
            }
        },
        Terminator::Raise { value } => {
            let pair = eval_exception(value, gen)?;
            let Some(exception_out) = gen.exception_out.clone() else {
                return Err(CodegenError {
                    message: "la propagation d'exception async exige un stockage de Future".into(),
                });
            };
            let _ = writeln!(
                gen.out,
                "  store {{ ptr, i64 }} {}, ptr {}",
                pair, exception_out
            );
            if gen.ret_ty == LTy::Void {
                gen.out.push_str("  ret void\n");
            } else {
                let _ = writeln!(gen.out, "  ret {} zeroinitializer", gen.ret_ty.llvm());
            }
        }
        Terminator::Panic { msg } => {
            // panic : paire { tag "@panic", payload = copie du message }
            // injectée dans le canal d'exception — aucun `except` ne peut
            // la capturer (tag hors de tout Ty::display), les destructeurs
            // ont déjà été émis par exit_scopes_to dans le MIR.
            let payload = match msg {
                Some(e) => emit_panic_message(e, gen)?,
                None => "0".to_string(),
            };
            let (tag_name, tag_len) = gen.exc_tag_global("@panic");
            let tag_ptr = gen.fresh_var("tagp");
            let _ = writeln!(
                gen.out,
                "  {} = getelementptr [{} x i8], ptr {}, i64 0, i64 0",
                tag_ptr, tag_len, tag_name
            );
            let p0 = gen.fresh_var("exc0");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
                p0, tag_ptr
            );
            let pair = gen.fresh_var("exc");
            let _ = writeln!(
                gen.out,
                "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
                pair, p0, payload
            );
            let Some(exception_out) = gen.exception_out.clone() else {
                return Err(CodegenError {
                    message: "panic exige un stockage d'exception".into(),
                });
            };
            let _ = writeln!(
                gen.out,
                "  store {{ ptr, i64 }} {}, ptr {}",
                pair, exception_out
            );
            if gen.ret_ty == LTy::Void {
                gen.out.push_str("  ret void\n");
            } else {
                let _ = writeln!(gen.out, "  ret {} zeroinitializer", gen.ret_ty.llvm());
            }
        }
        Terminator::Switch {
            subject,
            arms,
            otherwise,
        } => emit_switch(subject, arms, *otherwise, gen)?,
        Terminator::SwitchType {
            subject,
            arms,
            otherwise,
        } => emit_switch_type(subject, arms, *otherwise, gen)?,
        Terminator::Unreachable => {
            let _ = writeln!(gen.out, "  unreachable");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------
// match : Switch
// ------------------------------------------------------------------

fn emit_switch(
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
fn literal_case(lit: &Literal, subj: &LTy) -> Option<String> {
    match lit {
        Literal::Bool { value, .. } => Some(if *value { "1".into() } else { "0".into() }),
        Literal::Integer { text, .. } => int_literal_decimal(text).map(|d| d.to_string()),
        Literal::Char { text, .. } => text.chars().next().map(|c| (c as u32).to_string()),
        _ => None,
    }
    .map(|v| coerce_literal_str(&v, subj))
}

fn coerce_literal_str(val: &str, subj: &LTy) -> String {
    // la valeur décimale est valide pour tout iN ; bool géré en amont
    let _ = subj;
    val.to_string()
}

/// Compare le sujet à chaque motif dans des blocs différés.
/// Compare le sujet à chaque motif littéral dans des blocs
/// différés (flottants et chaînes ; les entiers passent par `switch`).
/// Chaque bloc recharge le sujet depuis son alloca (pas de SSA
/// à travers les blocs).
fn emit_match_chain(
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
                        let next = if i + 1 < n {
                            chk_names[i + 1].clone()
                        } else {
                            chk_names[n].clone()
                        };
                        let _ = writeln!(d, "  br i1 {}, label %bb{}, label %{}", eq, target, next);
                    }
                    Literal::String { text, .. } if is_str_fat(ty) || *ty == LTy::Ptr => {
                        let (glob, _len) = gen.string_global(text);
                        let pat_len = text.len() as i64;
                        let next = if i + 1 < n {
                            chk_names[i + 1].clone()
                        } else {
                            chk_names[n].clone()
                        };
                        if is_str_fat(ty) {
                            // &str = {ptr,len} : égalité = len égale
                            // ET memcmp == 0 (pas de sur-lecture)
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
                            let _ =
                                writeln!(d, "  br i1 {}, label %bb{}, label %{}", ok, target, next);
                        } else {
                            // pointeur C NUL-terminé : strcmp
                            let sc = format!("%msc_{}", i);
                            let eq = format!("%meq_{}", i);
                            let _ = writeln!(
                                d,
                                "  {} = call i32 @strcmp(ptr {}, ptr {})",
                                sc, ld, glob
                            );
                            let _ = writeln!(d, "  {} = icmp eq i32 {}, 0", eq, sc);
                            let _ =
                                writeln!(d, "  br i1 {}, label %bb{}, label %{}", eq, target, next);
                        }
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

/// `match` sur un enum : compare le tag (i64, slot 0) à chaque variante.
/// Les liaisons de payload sont extraites par `LetVariant` dans les
/// blocs cibles ; seuls les motifs `Var(a, b)` à champs `Binding`/
/// `Wildcard` sont supportés.
fn emit_switch_enum(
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

fn float_literal(text: &str) -> String {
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

fn emit_switch_type(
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
                let tagld = format!("%tagld_{}", i);
                let sc = format!("%sc_{}", i);
                let eq = format!("%eq_{}", i);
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

/// Type statique approximatif d'une expression (pour coercions et tags).
fn expr_ty(expr: &Expr, gen: &FnGen) -> Ty {
    match &expr.kind {
        ExprKind::Literal(lit) => literal_ty(lit),
        ExprKind::Path(path) => {
            if path.segments.len() == 1 {
                if let Some(ty) = gen.binding_ty(&path.segments[0].name) {
                    return ty;
                }
                // variante sans payload : `None`, `Option::None`…
                if let Some((e, _)) = variant_ref(path, gen) {
                    let nparams = gen
                        .program
                        .enums
                        .get(&e)
                        .map(|i| i.type_params.len())
                        .unwrap_or(0);
                    return Ty::Adt {
                        name: e,
                        args: vec![Ty::Error; nparams],
                    };
                }
                if let Some((_, fn_ty)) = function_value(path, gen) {
                    return fn_ty;
                }
                return Ty::Error;
            }
            if let Some((_, fn_ty)) = function_value(path, gen) {
                return fn_ty;
            }
            // chaîne d'accès aux champs : p.a.b
            let mut ty = gen.binding_ty(&path.segments[0].name).unwrap_or(Ty::Error);
            for seg in path.segments.iter().skip(1) {
                ty = field_ty_of(&ty, &seg.name, gen);
            }
            ty
        }
        ExprKind::Paren(inner) => expr_ty(inner, gen),
        ExprKind::Unary {
            op, expr: inner, ..
        } => match op {
            UnaryOp::Not => Ty::Bool,
            UnaryOp::Deref => match expr_ty(inner, gen) {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
                _ => Ty::Error,
            },
            _ => expr_ty(inner, gen),
        },
        ExprKind::Binary { op, left, .. } => match op {
            BinaryOp::Eq
            | BinaryOp::NotEq
            | BinaryOp::Less
            | BinaryOp::LessEq
            | BinaryOp::Greater
            | BinaryOp::GreaterEq
            | BinaryOp::Or
            | BinaryOp::And => Ty::Bool,
            _ => expr_ty(left, gen),
        },
        ExprKind::Cast { ty, .. } => gen.ty_of(ty),
        ExprKind::Borrow {
            mutable,
            expr: inner,
            ..
        } => Ty::Ref {
            mutable: *mutable,
            inner: Box::new(expr_ty(inner, gen)),
        },
        ExprKind::Call {
            callee,
            args,
            type_args,
        } => call_ret_ty(callee, args, type_args, gen),
        ExprKind::Await { expr, .. } => match expr_ty(expr, gen) {
            Ty::Future(inner) => *inner,
            _ => Ty::Error,
        },
        ExprKind::FieldAccess { base, field } => field_ty(base, &field.name, gen),
        ExprKind::Index { base, .. } => match expr_ty(base, gen) {
            Ty::Array { elem, .. } => *elem,
            _ => Ty::Error,
        },
        ExprKind::Try { expr: inner, .. } => match expr_ty(inner, gen) {
            Ty::Adt { name, args }
                if (name == "Option" || name == "Result")
                    && gen.program.enums.contains_key(&name) =>
            {
                args.first().cloned().unwrap_or(Ty::Error)
            }
            _ => Ty::Error,
        },
        ExprKind::ArrayLiteral { elements } => {
            let elem = elements
                .first()
                .map(|e| expr_ty(e, gen))
                .unwrap_or(Ty::Error);
            Ty::Array {
                elem: Box::new(elem),
                len: elements.len() as u64,
            }
        }
        ExprKind::StructLiteral { path, fields } => {
            let name = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
            Ty::Adt {
                name: name.to_string(),
                args: struct_literal_args(name, fields, gen),
            }
        }
    }
}

/// Fonction NOVA nommée (`double`, `std::math::abs`) utilisée comme valeur
/// quand son premier segment n'est pas une liaison locale : `(nom de la
/// fonction, type `fn(..) -> R`)`. Le vérificateur n'admet que les fonctions
/// ordinaires (ni génériques, ni extern/export/async/unsafe).
fn function_value(path: &crate::ast::Path, gen: &FnGen) -> Option<(String, Ty)> {
    let first = &path.segments.first()?.name;
    if gen.lookup(first).is_some() || gen.binding_ty(first).is_some() {
        return None;
    }
    let joined = path
        .segments
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join("::");
    let sig = gen.program.functions.get(&joined)?;
    Some((
        joined,
        Ty::FnPtr {
            params: sig.params.clone(),
            ret: Box::new(sig.ret.clone()),
        },
    ))
}

fn literal_ty(lit: &Literal) -> Ty {
    match lit {
        Literal::Bool { .. } => Ty::Bool,
        Literal::Char { .. } => Ty::Char,
        Literal::Integer { text, .. } => {
            let (_d, suffix) = types::split_int_suffix(text);
            suffix.and_then(types::int_ty_named).unwrap_or(Ty::Int {
                signed: true,
                bits: 32,
            })
        }
        Literal::Float { text, .. } => {
            let (_d, suffix) = types::split_float_suffix(text);
            match suffix {
                Some("f32") => Ty::Float { bits: 32 },
                _ => Ty::Float { bits: 64 },
            }
        }
        Literal::String { .. } => Ty::Ref {
            mutable: false,
            inner: Box::new(Ty::Str),
        },
        Literal::CString { .. } => Ty::RawPtr {
            mutable: false,
            inner: Box::new(Ty::Int {
                signed: false,
                bits: 8,
            }),
        },
    }
}

fn call_ret_ty(callee: &Expr, args: &[Expr], type_args: &[crate::ast::TypeArg], gen: &FnGen) -> Ty {
    // appel à travers un pointeur de fonction : `f(x)` ou `(s.op)(x)`
    let indirect = match &callee.kind {
        ExprKind::Path(path) if path.segments.len() == 1 => gen
            .lookup(&path.segments[0].name)
            .is_some_and(|_| matches!(expr_ty(callee, gen), Ty::FnPtr { .. })),
        // un chemin à plusieurs segments (`m.f(..)`) ou une méthode
        // (`FieldAccess`) n'est jamais un appel indirect
        ExprKind::Path(_) | ExprKind::FieldAccess { .. } => false,
        // `(s.op)(x)`, `table[i](x)`, `pick(c)(x)` : valeur de type `fn(..)`
        _ => true,
    };
    if indirect {
        if let Ty::FnPtr { ret, .. } = expr_ty(callee, gen) {
            return *ret;
        }
        return Ty::Error;
    }
    // `base.méthode(...)` : type de retour de la méthode du receveur
    if let ExprKind::FieldAccess { base, field } = &callee.kind {
        let mut recv_ty = expr_ty(base, gen);
        if box_autoderef(gen, callee.span) {
            recv_ty = box_receiver_ty(&recv_ty);
        }
        if let Some((interface, iface_args, _)) = dyn_target(&recv_ty) {
            return dyn_method_sig(
                gen.program,
                &interface,
                &iface_args,
                types::split_forced(&field.name).0,
            )
            .map(|(_, sig)| sig.ret)
            .unwrap_or(Ty::Error);
        }
        return match resolve_method(gen, callee.span, &recv_ty, &field.name) {
            Some((_, _, sig)) => generic_ret_ty(
                sig,
                type_args,
                args,
                &impl_pre_bound(sig, &recv_ty),
                gen,
                callee.span,
            ),
            None => Ty::Error,
        };
    }
    let ExprKind::Path(path) = &callee.kind else {
        return Ty::Error;
    };
    if path.segments.len() == 1
        && path.segments[0].name == "try_as"
        && !gen.program.functions.contains_key("try_as")
    {
        let target = match type_args.first() {
            Some(crate::ast::TypeArg::Type(t)) => gen.ty_of(t),
            _ => Ty::Error,
        };
        return Ty::Adt {
            name: "Result".to_string(),
            args: vec![
                target,
                Ty::Adt {
                    name: "ConversionError".to_string(),
                    args: vec![],
                },
            ],
        };
    }
    if path.segments.len() == 1
        && path.segments[0].name == "spawn"
        && !gen.program.functions.contains_key("spawn")
    {
        return args
            .first()
            .map(|arg| expr_ty(arg, gen))
            .and_then(|ty| ty.as_future().cloned())
            .map(|ty| Ty::Future(Box::new(ty)))
            .unwrap_or(Ty::Error);
    }
    if path.segments.len() == 1
        && path.segments[0].name == "block_on"
        && !gen.program.functions.contains_key("block_on")
    {
        return args
            .first()
            .map(|arg| expr_ty(arg, gen))
            .and_then(|ty| ty.as_future().cloned())
            .unwrap_or(Ty::Error);
    }
    if path.segments.len() == 2
        && path.segments[0].name == "String"
        && path.segments[1].name == "from"
    {
        return Ty::String;
    }
    // builtins `mem.*` (§4.4)
    if path.segments.len() == 2
        && path.segments[0].name == "mem"
        && !gen.program.functions.contains_key("mem::alloc")
    {
        let u8_ptr = || Ty::RawPtr {
            mutable: true,
            inner: Box::new(Ty::Int {
                signed: false,
                bits: 8,
            }),
        };
        let usize_ty = || Ty::Int {
            signed: false,
            bits: 64,
        };
        return match path.segments[1].name.as_str() {
            "alloc" | "alloc_aligned" | "realloc" => u8_ptr(),
            "cast" => type_args
                .first()
                .and_then(|a| match a {
                    crate::ast::TypeArg::Type(t) => Some(Ty::RawPtr {
                        mutable: true,
                        inner: Box::new(gen.ty_of(t)),
                    }),
                    _ => None,
                })
                .unwrap_or(Ty::Error),
            "read" | "addr" => type_args
                .first()
                .and_then(|a| match a {
                    crate::ast::TypeArg::Type(t) => {
                        let ty = gen.ty_of(t);
                        if path.segments[1].name == "addr" {
                            Some(Ty::RawPtr {
                                mutable: true,
                                inner: Box::new(ty),
                            })
                        } else {
                            Some(ty)
                        }
                    }
                    _ => None,
                })
                .unwrap_or(Ty::Error),
            "size_of" | "align_of" | "str_len" | "hash" => usize_ty(),
            "equal" => Ty::Bool,
            "str_ptr" => Ty::RawPtr {
                mutable: false,
                inner: Box::new(Ty::Int {
                    signed: false,
                    bits: 8,
                }),
            },
            "str_from_raw" => Ty::Ref {
                mutable: false,
                inner: Box::new(Ty::Str),
            },
            "string_from_raw" => Ty::String,
            _ => Ty::Void,
        };
    }
    if path.segments.len() == 1 {
        let name = &path.segments[0].name;
        if name == "print" && !gen.program.functions.contains_key(name) {
            return Ty::Void;
        }
        if let Some(sig) = gen.program.functions.get(name) {
            return generic_ret_ty(sig, type_args, args, &HashMap::new(), gen, callee.span);
        }
        // variante d'enum : Some(x) → Option<T de x>…
        if let Some((e, v)) = variant_ref(path, gen) {
            let arg_tys: Vec<Ty> = args.iter().map(|a| expr_ty(a, gen)).collect();
            if let Ok(eargs) = infer_variant_args(&e, &v, &arg_tys, gen) {
                return Ty::Adt {
                    name: e,
                    args: eargs,
                };
            }
            return Ty::Error;
        }
        return Ty::Error;
    }
    if path.segments.len() == 2 {
        // méthode : x.m(...) — type du receveur via env
        let recv = &path.segments[0].name;
        let method = &path.segments[1].name;
        if let Some(mut recv_ty) = gen.binding_ty(recv) {
            if box_autoderef(gen, callee.span) {
                recv_ty = box_receiver_ty(&recv_ty);
            }
            if let Some((interface, iface_args, _)) = dyn_target(&recv_ty) {
                return dyn_method_sig(
                    gen.program,
                    &interface,
                    &iface_args,
                    types::split_forced(method).0,
                )
                .map(|(_, sig)| sig.ret)
                .unwrap_or(Ty::Error);
            }
            if let Some((_, _, sig)) = resolve_method(gen, callee.span, &recv_ty, method) {
                return generic_ret_ty(
                    sig,
                    type_args,
                    args,
                    &impl_pre_bound(sig, &recv_ty),
                    gen,
                    callee.span,
                );
            }
        }
        // fonction associée d'une interface : `Type::f()` ou `T::f()`
        if let Some((name, concrete)) = static_call_target(gen, callee.span, recv, method) {
            if let Ok((sig, _, _)) = sig_of(&name, gen.program) {
                let pre = concrete
                    .as_ref()
                    .map(|c| impl_pre_bound(sig, c))
                    .unwrap_or_default();
                return generic_ret_ty(sig, type_args, args, &pre, gen, callee.span);
            }
        }
        // fonction qualifiée A::f ou méthode statique Type::m
        let joined = path
            .segments
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join("::");
        if let Ok((sig, _, _)) = sig_of(&joined, gen.program) {
            return generic_ret_ty(sig, type_args, args, &HashMap::new(), gen, callee.span);
        }
    }
    let _ = args;
    Ty::Error
}

/// Arguments de type d'un littéral `Box { v: 5 }` → `[i64]` :
/// inférés en associant les paramètres de la struct aux types des
/// champs fournis (miroir du typage).
fn struct_literal_args(
    name: &str,
    fields: &[crate::ast::StructLiteralField],
    gen: &FnGen,
) -> Vec<Ty> {
    let Some(info) = gen.program.structs.get(name) else {
        return Vec::new();
    };
    if info.type_params.is_empty() {
        return Vec::new();
    }
    let mut bound: HashMap<String, Ty> = HashMap::new();
    for f in fields {
        let Some((_, decl)) = info.fields.iter().find(|(n, _)| n == &f.name.name) else {
            continue;
        };
        let param_form = types::substitute_params(decl.clone(), &info.type_params);
        let val_ty = expr_ty(&f.value, gen);
        types::collect_type_params(&param_form, &val_ty, &mut bound);
    }
    info.type_params
        .iter()
        .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
        .collect()
}

/// Type de retour d'un appel : instancié pour les signatures
/// génériques, identique sinon.
fn generic_ret_ty(
    sig: &FnSig,
    type_args: &[crate::ast::TypeArg],
    args: &[Expr],
    pre_bound: &HashMap<String, Ty>,
    gen: &FnGen,
    site: crate::source::Span,
) -> Ty {
    if sig.type_params.is_empty() {
        return sig.ret.clone();
    }
    let arg_tys = call_arg_tys(args, gen);
    match instance_args(sig, type_args, &arg_tys, pre_bound, gen, site) {
        Some(iargs) => types::instantiate(&sig.ret, &sig.type_params, &iargs),
        None => sig.ret.clone(),
    }
}

/// Type d'un champ dans un Ty ADT (structs).
fn field_ty_of(bty: &Ty, field: &str, gen: &FnGen) -> Ty {
    // les accès `p.f` traversent les références (`p: &S`)
    let bty = match bty {
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => &**inner,
        other => other,
    };
    if let Ty::Adt { name, args } = bty {
        if let Some(info) = gen.program.structs.get(name) {
            if let Some((_, ty)) = info.fields.iter().find(|(n, _)| n == field) {
                return types::instantiate(ty, &info.type_params, args);
            }
        }
    }
    Ty::Error
}

/// Extrait un champ d'une valeur struct LLVM.
/// `sty` = type sémantique de la struct (pour le nom et l'index).
fn extract_field(
    val: &str,
    lty: &LTy,
    sty: &Ty,
    field: &str,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let adt_name = match sty {
        Ty::Adt { name, .. } => name.clone(),
        _ => String::new(),
    };
    let info = gen
        .program
        .structs
        .get(&adt_name)
        .ok_or_else(|| CodegenError {
            message: format!("champ '{}' sur un non-struct", field),
        })?;
    let idx = info
        .fields
        .iter()
        .position(|(n, _)| n == field)
        .ok_or_else(|| CodegenError {
            message: format!("champ '{}' inconnu sur '{}'", field, adt_name),
        })?;
    let field_ty = info.fields[idx].1.clone();
    let field_lt = ty_llvm(&field_ty, gen.program)?;
    let LTy::Struct(fields) = lty else {
        return Err(CodegenError {
            message: "extractvalue sur un non-struct".into(),
        });
    };
    let _ = fields;
    let t = gen.fresh_var("fld");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        t,
        lty.llvm(),
        val,
        idx
    );
    Ok((field_lt, t))
}

fn field_ty(base: &Expr, field: &str, gen: &FnGen) -> Ty {
    field_ty_of(&expr_ty(base, gen), field, gen)
}

/// Évalue une expression → (type LLVM, valeur SSA).
fn eval_expr(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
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
fn coerce_box_to_dyn(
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
fn coerce_to_dyn(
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

fn eval_expr_inner(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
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

fn eval_unary(op: UnaryOp, inner: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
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

fn eval_binary(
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
fn numeric_common(l: &LTy, r: &LTy) -> LTy {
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

/// `String.from(&str)` : alloue len+1 octets, copie, NUL final.
/// Retourne la paire `{ ptr, i64 }` (buffer, longueur en octets).
fn emit_string_from(args: &[Expr], gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let [arg] = args else {
        return Err(CodegenError {
            message: "String.from attend exactement 1 argument".into(),
        });
    };
    let (t, v) = eval_expr(arg, gen)?;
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
fn coerce_int(val: &str, from: &LTy, to: &LTy, gen: &mut FnGen) -> Result<String, CodegenError> {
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
fn emit_sizeof(lty: &LTy, gen: &mut FnGen) -> String {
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
fn emit_elem_addr(ptr: &str, index_i64: &str, lty: &LTy, gen: &mut FnGen) -> String {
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
fn mem_elem_ty(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &FnGen,
) -> Result<Ty, CodegenError> {
    if let Some(crate::ast::TypeArg::Type(t)) = type_args.first() {
        return Ok(gen.ty_of(t));
    }
    if name == "write" {
        return Ok(expr_ty(&args[2], gen));
    }
    Err(CodegenError {
        message: format!("mem.{name} exige un argument de type"),
    })
}

/// Builtins `mem.*` (§4.4) : allocation, réallocation, libération et
/// accès typé par index d'élément — tout en `unsafe` côté typage.
fn emit_mem_call(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let eval_int = |gen: &mut FnGen, arg: &Expr| -> Result<String, CodegenError> {
        let (t, v) = eval_expr(arg, gen)?;
        to_i64(&v, &t, gen)
    };
    match name {
        "alloc" => {
            let i = eval_int(gen, &args[0])?;
            let r = gen.fresh_var("memp");
            let _ = writeln!(gen.out, "  {} = call ptr @nova_rt_alloc(i64 {})", r, i);
            Ok((LTy::Ptr, r))
        }
        "alloc_aligned" => {
            let s = eval_int(gen, &args[0])?;
            let a = eval_int(gen, &args[1])?;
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
            let i = eval_int(gen, &args[1])?;
            let r = gen.fresh_var("memp");
            let _ = writeln!(
                gen.out,
                "  {} = call ptr @nova_rt_realloc(ptr {}, i64 {})",
                r, pv, i
            );
            Ok((LTy::Ptr, r))
        }
        "free" => {
            let (_, pv) = eval_expr(&args[0], gen)?;
            let _ = writeln!(gen.out, "  call void @free(ptr {})", pv);
            Ok((LTy::Void, String::new()))
        }
        "cast" => {
            // réinterprétation : le pointeur brut est déjà `ptr`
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
        // `mem.hash<K>(&k) -> u64` et `mem.equal<K>(&a, &b) -> bool` :
        // structurels, par référence (la clé n'est ni copiée ni déplacée)
        "hash" | "equal" => {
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
        // pointeur de données / longueur d'une chaîne `{ ptr, i64 }`
        "str_ptr" | "str_len" => {
            let (t, v) = eval_expr(&args[0], gen)?;
            if !is_str_fat(&t) {
                return Err(CodegenError {
                    message: format!("mem.{name} attend une chaîne (&str ou string)"),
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
        // `(pointeur, longueur)` → `&str` (vue) ou `string` (copie NUL-terminée)
        "str_from_raw" | "string_from_raw" => {
            let (_, pv) = eval_expr(&args[0], gen)?;
            let len = eval_int(gen, &args[1])?;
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
        "addr" | "read" | "write" | "drop_in_place" => {
            let elem = mem_elem_ty(name, args, type_args, gen)?;
            // `mem.*<dyn I>` : l'objet n'a ni taille ni indice, le pointeur est gras
            if matches!(elem, Ty::Dyn { .. }) {
                return emit_mem_dyn(name, &elem, args, gen);
            }
            let lty = ty_llvm(&elem, gen.program)?;
            let (_, pv) = eval_expr(&args[0], gen)?;
            let idx = eval_int(gen, &args[1])?;
            let p = emit_elem_addr(&pv, &idx, &lty, gen);
            match name {
                "addr" => Ok((LTy::Ptr, p)),
                "read" => {
                    let v = gen.fresh_var("mrd");
                    let _ = writeln!(gen.out, "  {} = load {}, ptr {}", v, lty.llvm(), p);
                    Ok((lty, v))
                }
                "write" => {
                    let (vt, vv) = eval_expr(&args[2], gen)?;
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
        _ => Err(CodegenError {
            message: format!("mem.{name} inconnu"),
        }),
    }
}

/// `mem.addr<dyn I>(p, 0)` rend le pointeur gras ; `mem.drop_in_place<dyn I>(p, 0)`
/// appelle le destructeur rangé dans la vtable (entrée 0, null si rien à détruire).
/// `read`/`write` exigeraient la taille de l'objet : refusés.
fn emit_mem_dyn(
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
fn unhashable_error(ty: &Ty) -> CodegenError {
    CodegenError {
        message: format!(
            "le type '{}' n'est pas hachable : clés admises = entiers, bool, char, chaînes \
             et agrégats de ces types (pas de flottants, références ni pointeurs)",
            ty.display()
        ),
    }
}

/// `LTy` d'un champ d'agrégat avec ses arguments de type instanciés.
fn aggregate_fields(ty: &Ty, program: &Program) -> Result<Vec<(usize, LTy, Ty)>, CodegenError> {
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
fn emit_hash_value(ty: &Ty, lty: &LTy, val: &str, gen: &mut FnGen) -> Result<String, CodegenError> {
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

fn emit_hash_combine(acc: &str, h: &str, gen: &mut FnGen) -> String {
    let r = gen.fresh_var("hcomb");
    let _ = writeln!(
        gen.out,
        "  {} = call i64 @nova_rt_hash_combine(i64 {}, i64 {})",
        r, acc, h
    );
    r
}

fn emit_hash_text(val: &str, gen: &mut FnGen) -> Result<String, CodegenError> {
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
fn emit_equal_value(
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

fn emit_and(acc: &str, e: &str, gen: &mut FnGen) -> String {
    let r = gen.fresh_var("eand");
    let _ = writeln!(gen.out, "  {} = and i1 {}, {}", r, acc, e);
    r
}

fn emit_equal_text(a: &str, b: &str, gen: &mut FnGen) -> Result<String, CodegenError> {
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
fn ty_align_bytes(ty: &Ty, program: &Program, depth: u32) -> u64 {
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

/// Builtin `print(...)` : chaque argument suivi d'un espace, puis '\n'.
/// Dispatch sur le type statique (TypeEnv) ; les flottants f32 sont
/// promus en double pour `%g`, char en `wint_t` pour `%lc`.
fn emit_print(args: &[Expr], gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    for arg in args {
        let (t, v) = eval_expr(arg, gen)?;
        let ty = expr_ty(arg, gen);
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
                let _ = writeln!(
                    gen.out,
                    "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_c, i32 {})",
                    c32
                );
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
                // &str → texte borné ; autres références → %p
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
            Ty::Void => {
                return Err(CodegenError {
                    message: "print ne peut pas afficher void".into(),
                })
            }
            other => {
                return Err(CodegenError {
                    message: format!("print ne supporte pas le type '{}'", other.display()),
                })
            }
        }
    }
    let _ = writeln!(gen.out, "  call i32 (ptr, ...) @printf(ptr @.nova_fmt_nl)");
    Ok((LTy::Void, String::new()))
}

/// Résout un chemin vers une variante d'enum : `Some`, `Option::Some`,
/// `None`, `Result::Ok`… Renvoie `(enum, variante)` ou `None`.
fn variant_ref(path: &crate::ast::Path, gen: &FnGen) -> Option<(String, String)> {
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
fn infer_variant_args(
    enum_name: &str,
    vname: &str,
    arg_tys: &[Ty],
    gen: &FnGen,
) -> Result<Vec<Ty>, CodegenError> {
    let info = gen
        .program
        .enums
        .get(enum_name)
        .ok_or_else(|| CodegenError {
            message: format!("enum '{}' inconnu", enum_name),
        })?;
    let (_, payloads) = info
        .variants
        .iter()
        .find(|(v, _)| v == vname)
        .ok_or_else(|| CodegenError {
            message: format!("variante '{}.{}' inconnue", enum_name, vname),
        })?;
    if payloads.len() != arg_tys.len() {
        return Err(CodegenError {
            message: format!(
                "la variante '{}.{}' attend {} argument(s), {} fourni(s)",
                enum_name,
                vname,
                payloads.len(),
                arg_tys.len()
            ),
        });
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
fn build_variant(
    enum_name: &str,
    vname: &str,
    args: &[Ty],
    vals: &[(LTy, String)],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let layout = enum_layout(enum_name, args, gen.program)?;
    let Some((tag, _, slots)) = layout.variants.iter().find(|(_, n, _)| n == vname) else {
        return Err(CodegenError {
            message: format!("variante '{}.{}' inconnue", enum_name, vname),
        });
    };
    if slots.len() != vals.len() {
        return Err(CodegenError {
            message: format!(
                "variante '{}.{}' : nombre de champs incorrect",
                enum_name, vname
            ),
        });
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
fn eval_variant_call(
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
        .ok_or_else(|| CodegenError {
            message: format!("enum '{}' inconnu", enum_name),
        })?;
    let payloads = info
        .variants
        .iter()
        .find(|(v, _)| v == vname)
        .map(|(_, p)| p.clone())
        .ok_or_else(|| CodegenError {
            message: format!("variante '{}.{}' inconnue", enum_name, vname),
        })?;
    if payloads.len() != args.len() {
        return Err(CodegenError {
            message: format!(
                "la variante '{}.{}' attend {} argument(s), {} fourni(s)",
                enum_name,
                vname,
                payloads.len(),
                args.len()
            ),
        });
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
fn eval_variant_path(
    enum_name: &str,
    vname: &str,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let info = gen
        .program
        .enums
        .get(enum_name)
        .cloned()
        .ok_or_else(|| CodegenError {
            message: format!("enum '{}' inconnu", enum_name),
        })?;
    let payloads = info
        .variants
        .iter()
        .find(|(v, _)| v == vname)
        .map(|(_, p)| p.clone())
        .ok_or_else(|| CodegenError {
            message: format!("variante '{}.{}' inconnue", enum_name, vname),
        })?;
    if !payloads.is_empty() {
        return Err(CodegenError {
            message: format!("la variante '{}.{}' attend des arguments", enum_name, vname),
        });
    }
    let args_ty: Vec<Ty> = match gen.expected.take() {
        Some(Ty::Adt { name, args }) if name == *enum_name => args,
        _ => info.type_params.iter().map(|_| Ty::Error).collect(),
    };
    build_variant(enum_name, vname, &args_ty, &[], gen)
}

/// `expr?` : sur `Some`/`Ok` produit le payload ; sur `None`/`Err`
/// retourne immédiatement l'enum du type de retour enrichi.
fn eval_question(inner: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let (vty, val) = eval_expr(inner, gen)?;
    let _ = vty;
    let sty = expr_ty(inner, gen);
    let Some((ename, args)) = as_enum(&sty, gen.program) else {
        return Err(CodegenError {
            message: "'?' sur une valeur qui n'est pas un enum".into(),
        });
    };
    let (ok_name, err_name) = match ename.as_str() {
        "Option" => ("Some", "None"),
        "Result" => ("Ok", "Err"),
        _ => {
            return Err(CodegenError {
                message: format!("'?' non défini pour '{}'", ename),
            })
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
        return Err(CodegenError {
            message: format!("variante '{}.{}' manquante", ename, ok_name),
        });
    };
    let Some((err_tag, _)) = find(err_name) else {
        return Err(CodegenError {
            message: format!("variante '{}.{}' manquante", ename, err_name),
        });
    };
    if ok_slots.len() != 1 {
        return Err(CodegenError {
            message: "'?' exige une variante de succès à un seul champ".into(),
        });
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
    let Some((rename, rargs)) = as_enum(&gen.ret_sem, gen.program) else {
        return Err(CodegenError {
            message: "'?' exige un type de retour Option/Result".into(),
        });
    };
    if rename != ename {
        return Err(CodegenError {
            message: format!("'?' : retour '{}' incompatible avec '{}'", rename, ename),
        });
    }
    let rlayout = enum_layout(&rename, &rargs, gen.program)?;
    let Some((ret_err_tag, ret_err_slots)) = rlayout
        .variants
        .iter()
        .find(|(_, vn, _)| vn == err_name)
        .map(|(t, _, s)| (*t, s.clone()))
    else {
        return Err(CodegenError {
            message: format!("variante retour '{}.{}' manquante", rename, err_name),
        });
    };
    let inner_err_slots = layout
        .variants
        .iter()
        .find(|(_, vn, _)| vn == err_name)
        .map(|(_, _, s)| s.clone())
        .unwrap_or_default();
    if inner_err_slots.len() != ret_err_slots.len() {
        return Err(CodegenError {
            message: "'?' : payload d'erreur incompatible avec le retour".into(),
        });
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
    let _ = writeln!(gen.out, "  ret {} {}", rlayout.lty.llvm(), rresult);

    // bloc de jointure : le payload est la valeur de l'expression
    let _ = writeln!(gen.out, "{}:", join_b);
    let _ = err_tag;
    Ok((ok_slot_lt, payload))
}

fn emit_try_as(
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

fn eval_call(
    callee: &Expr,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let path = match &callee.kind {
        ExprKind::Path(path) => path,
        // `base.méthode(...)` : champ, indice ou résultat d'appel comme
        // receveur (le parseur ne fusionne en chemin que `ident.méthode`)
        ExprKind::FieldAccess { base, field } => {
            let mut recv_ty = expr_ty(base, gen);
            let derefed;
            let base: &Expr = if box_autoderef(gen, callee.span) {
                recv_ty = box_receiver_ty(&recv_ty);
                derefed = box_receiver(base);
                &derefed
            } else {
                base
            };
            if dyn_target(&recv_ty).is_some() {
                return emit_dyn_method_call(base, &recv_ty, &field.name, args, gen);
            }
            let Some((type_name, slot, msig)) =
                resolve_method(gen, callee.span, &recv_ty, &field.name)
            else {
                return Err(CodegenError {
                    message: format!(
                        "méthode '{}' introuvable sur '{}'",
                        field.name,
                        recv_ty.display()
                    ),
                });
            };
            return emit_method_call(
                base,
                &recv_ty,
                msig,
                &type_name,
                &slot,
                args,
                type_args,
                callee.span,
                gen,
            );
        }
        // `(s.op)(3)`, `(pick(1))(2)` : le callee est une valeur `fn(..)`
        _ => return emit_indirect_call(callee, args, gen),
    };
    // `f(3)` avec `f` liaison locale de type `fn(..)` : appel par pointeur
    if path.segments.len() == 1
        && gen.lookup(&path.segments[0].name).is_some()
        && matches!(expr_ty(callee, gen), Ty::FnPtr { .. })
    {
        return emit_indirect_call(callee, args, gen);
    }
    if path.segments.len() == 1
        && path.segments[0].name == "try_as"
        && !gen.program.functions.contains_key("try_as")
    {
        return emit_try_as(args, type_args, gen);
    }

    if path.segments.len() == 1
        && path.segments[0].name == "spawn"
        && !gen.program.functions.contains_key("spawn")
    {
        let Some(future) = args.first() else {
            return Err(CodegenError {
                message: "spawn exige une Future<T>".into(),
            });
        };
        if args.len() != 1 {
            return Err(CodegenError {
                message: "spawn attend exactement 1 argument".into(),
            });
        }
        let (future_ty, future_value) = eval_expr(future, gen)?;
        if future_ty != LTy::Ptr {
            return Err(CodegenError {
                message: "la représentation d'une future doit être un pointeur".into(),
            });
        }
        let handle = gen.fresh_var("spawned_future");
        let _ = writeln!(
            gen.out,
            "  {} = call ptr @nova_rt_spawn(ptr {})",
            handle, future_value
        );
        null_moved_string(future, gen);
        return Ok((LTy::Ptr, handle));
    }

    if path.segments.len() == 1
        && path.segments[0].name == "block_on"
        && !gen.program.functions.contains_key("block_on")
    {
        let Some(future) = args.first() else {
            return Err(CodegenError {
                message: "block_on exige une Future<T>".into(),
            });
        };
        if args.len() != 1 {
            return Err(CodegenError {
                message: "block_on attend exactement 1 argument".into(),
            });
        }
        return eval_future_wait(future, gen);
    }

    // builtin `String.from(&str) -> string` : copie dans un buffer
    // alloué ({ ptr, i64 len }, NUL-terminé)
    if path.segments.len() == 2
        && path.segments[0].name == "String"
        && path.segments[1].name == "from"
    {
        return emit_string_from(args, gen);
    }

    // builtins `mem.*` (§4.4) : allocation et accès mémoire bruts
    if path.segments.len() == 2 && path.segments[0].name == "mem" {
        return emit_mem_call(&path.segments[1].name, args, type_args, gen);
    }

    // builtin `print` : affichage runtime via printf
    if path.segments.len() == 1
        && path.segments[0].name == "print"
        && !gen.program.functions.contains_key("print")
    {
        return emit_print(args, gen);
    }

    // variante d'enum : `Some(x)`, `Ok(v)`, `Enum::Var(x)`…
    // (une fonction utilisateur du même nom reste prioritaire,
    // comme dans le typage)
    let shadowed_by_fn =
        path.segments.len() == 1 && gen.program.functions.contains_key(&path.segments[0].name);
    if !shadowed_by_fn {
        if let Some((e, v)) = variant_ref(path, gen) {
            return eval_variant_call(&e, &v, args, gen);
        }
    }

    // méthode : x.m(args) — le receveur devient le 1er argument (self)
    if path.segments.len() == 2 {
        let recv_name = &path.segments[0].name;
        let method = &path.segments[1].name;
        let is_var = gen.lookup(recv_name).is_some() || gen.binding_ty(recv_name).is_some();
        if is_var {
            let mut recv_ty = gen.binding_ty(recv_name).unwrap_or(Ty::Error);
            // expression du receveur : Path simple (ou `b.ptr` pour une boîte
            // déréférencée automatiquement)
            let mut recv_expr = Expr {
                span: callee.span,
                kind: ExprKind::Path(crate::ast::Path {
                    segments: vec![crate::ast::PathSegment {
                        name: recv_name.clone(),
                        span: callee.span,
                    }],
                    span: callee.span,
                }),
            };
            if box_autoderef(gen, callee.span) {
                recv_ty = box_receiver_ty(&recv_ty);
                recv_expr = box_receiver(&recv_expr);
            }
            if dyn_target(&recv_ty).is_some() {
                return emit_dyn_method_call(&recv_expr, &recv_ty, method, args, gen);
            }
            if let Some((type_name, slot, msig)) =
                resolve_method(gen, callee.span, &recv_ty, method)
            {
                return emit_method_call(
                    &recv_expr,
                    &recv_ty,
                    msig,
                    &type_name,
                    &slot,
                    args,
                    type_args,
                    callee.span,
                    gen,
                );
            }
        }
        // fonction associée d'une interface : `Type::f()` ou `T::f()`
        if let Some((name, concrete)) = static_call_target(gen, callee.span, recv_name, method) {
            let pre = match (&concrete, sig_of(&name, gen.program)) {
                (Some(c), Ok((sig, _, _))) => impl_pre_bound(sig, c),
                _ => HashMap::new(),
            };
            return emit_free_call_bound(&name, args, type_args, gen, callee.span, &pre);
        }
        // sinon : fonction qualifiée A::f
        let joined = path
            .segments
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join("::");
        return emit_free_call(&joined, args, type_args, gen, callee.span);
    }

    let name = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
    emit_free_call(name, args, type_args, gen, callee.span)
}

/// Appel à travers un pointeur de fonction (`f(x)`, `(s.op)(x)`). Toute
/// fonction NOVA ordinaire reçoit un slot d'exception en dernier argument ;
/// l'adresse d'une telle fonction est donc appelable avec cette convention
/// quel que soit le site d'appel (le vérificateur écarte les `extern`,
/// `export`, `async`, génériques et `unsafe`).
fn emit_indirect_call(
    callee: &Expr,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let Ty::FnPtr { params, ret } = expr_ty(callee, gen) else {
        return Err(CodegenError {
            message: "appel indirect : le callee n'est pas un pointeur de fonction".into(),
        });
    };
    let (_, target) = eval_expr(callee, gen)?;
    let mut arg_strs = Vec::new();
    for (arg, param) in args.iter().zip(params.iter()) {
        gen.expected = Some(param.clone());
        let r = eval_expr(arg, gen);
        gen.expected = None;
        let (t, v) = r?;
        let expected = ty_llvm(param, gen.program)?;
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        null_moved_string(arg, gen);
    }
    let ret_lty = ty_llvm(&ret, gen.program)?;
    let slot = gen.fresh_var("call_exc_out");
    let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", slot);
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} zeroinitializer, ptr {}",
        slot
    );
    arg_strs.push(format!("ptr {}", slot));
    let call_args = arg_strs.join(", ");
    if ret_lty == LTy::Void {
        let _ = writeln!(gen.out, "  call void {}({})", target, call_args);
        finish_exception_out_call(&slot, gen)?;
        return Ok((LTy::Void, String::new()));
    }
    let result = gen.fresh_var("icall");
    let _ = writeln!(
        gen.out,
        "  {} = call {} {}({})",
        result,
        ret_lty.llvm(),
        target,
        call_args
    );
    finish_exception_out_call(&slot, gen)?;
    Ok((ret_lty, result))
}

/// Fonction associée appelée en chemin `A::f(..)` (sans receveur) et choisie par
/// le vérificateur : `(nom MIR « Type::slot », type concret)`. `A` est soit un
/// type dont l'interface fournit `f` (`@slot`), soit un paramètre de type borné
/// (`@bound`), alors remplacé par son argument d'instance.
fn static_call_target(
    gen: &FnGen,
    callee_span: crate::source::Span,
    first: &str,
    method: &str,
) -> Option<(String, Option<Ty>)> {
    let Ty::Adt { name, args } = gen.binding_ty(&types::call_slot_key(callee_span))? else {
        return None;
    };
    match (name.as_str(), args.first()) {
        ("@slot", Some(Ty::Adt { name: slot, .. })) => Some((format!("{first}::{slot}"), None)),
        (
            "@bound",
            Some(Ty::Adt {
                name: iface,
                args: iargs,
            }),
        ) => {
            let index = gen.subst_params.iter().position(|p| p == first)?;
            let concrete = gen.subst_args.get(index)?.clone();
            let imp = gen.program.find_impl(&concrete, iface, iargs)?;
            let key = types::method_owner_key(&concrete);
            Some((
                format!("{key}::{}", imp.slot(types::split_forced(method).0)),
                Some(concrete),
            ))
        }
        _ => None,
    }
}

/// `b.m(..)` où `b: Box<X>` et `Box` n'a pas de méthode `m` : le vérificateur a
/// enregistré un déréférencement automatique de la boîte.
fn box_autoderef(gen: &FnGen, callee_span: crate::source::Span) -> bool {
    gen.binding_ty(&types::autoderef_key(callee_span)).is_some()
}

/// Receveur d'un appel déréférencé : le pointeur contenu `b.ptr` (de type `*mut X`).
fn box_receiver(base: &Expr) -> Expr {
    Expr {
        span: base.span,
        kind: ExprKind::FieldAccess {
            base: Box::new(base.clone()),
            field: crate::ast::Identifier {
                name: "ptr".to_string(),
                span: base.span,
            },
        },
    }
}

/// Type du receveur `b.ptr` : `*mut X` pour `b: Box<X>` (à travers des références).
fn box_receiver_ty(recv_ty: &Ty) -> Ty {
    match types::box_inner(recv_ty) {
        Some(inner) => Ty::RawPtr {
            mutable: true,
            inner: Box::new(inner.clone()),
        },
        None => recv_ty.clone(),
    }
}

/// `&dyn I`, `&mut dyn I`, `&&dyn I`… → (interface, arguments, nombre de
/// niveaux de référence). `Vec<&dyn I>::get(i)` rend un `&&dyn I`.
fn dyn_target(recv_ty: &Ty) -> Option<(String, Vec<Ty>, usize)> {
    let mut depth = 0;
    let mut ty = recv_ty;
    while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = ty {
        depth += 1;
        ty = inner;
    }
    match ty {
        Ty::Dyn { interface, args } if depth >= 1 => Some((interface.clone(), args.clone(), depth)),
        _ => None,
    }
}

/// Signature (instanciée par les arguments de l'interface) de la méthode
/// `method` de `dyn interface`, et son indice dans la vtable.
fn dyn_method_sig(
    program: &Program,
    interface: &str,
    iface_args: &[Ty],
    method: &str,
) -> Option<(usize, FnSig)> {
    let info = program.interfaces.get(interface)?;
    let index = dyn_slot_index(program, interface, method)?;
    let (_, sig, _) = info.methods.iter().find(|(name, _, _)| name == method)?;
    let mut sig = sig.clone();
    sig.params = sig
        .params
        .iter()
        .map(|p| types::instantiate(p, &info.type_params, iface_args))
        .collect();
    sig.ret = types::instantiate(&sig.ret, &info.type_params, iface_args);
    // les méthodes d'`impl` ont toujours un corps et un slot d'exception
    sig.has_body = true;
    sig.is_async = false;
    sig.is_extern = false;
    Some((index, sig))
}

/// `x.m(args)` où `x: &dyn I` : charge le pointeur de fonction dans la vtable
/// et l'appelle avec la donnée, comme `emit_method_call` appelle `Type::m`.
fn emit_dyn_method_call(
    recv_expr: &Expr,
    recv_ty: &Ty,
    method: &str,
    args: &[Expr],
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let Some((interface, iface_args, depth)) = dyn_target(recv_ty) else {
        return Err(CodegenError {
            message: format!(
                "appel de '{method}' : receveur '{}' non supporté pour un objet-interface",
                recv_ty.display()
            ),
        });
    };
    let method = types::split_forced(method).0;
    let Some((index, sig)) = dyn_method_sig(gen.program, &interface, &iface_args, method) else {
        return Err(CodegenError {
            message: format!("méthode '{method}' introuvable sur 'dyn {interface}'"),
        });
    };
    let (_, mut fat) = eval_expr(recv_expr, gen)?;
    // `&&dyn I` : la valeur est l'adresse du pointeur gras, que l'on charge
    // (un niveau de plus à chaque `&` supplémentaire)
    for level in (1..depth).rev() {
        let loaded = gen.fresh_var("dyn_deref");
        let ty = if level == 1 { "{ ptr, ptr }" } else { "ptr" };
        let _ = writeln!(gen.out, "  {loaded} = load {ty}, ptr {fat}");
        fat = loaded;
    }
    let data = gen.fresh_var("dyn_self");
    let vtable = gen.fresh_var("dyn_vtable");
    let _ = writeln!(gen.out, "  {data} = extractvalue {{ ptr, ptr }} {fat}, 0");
    let _ = writeln!(gen.out, "  {vtable} = extractvalue {{ ptr, ptr }} {fat}, 1");
    let mut arg_strs = vec![format!("ptr {data}")];
    for (arg, param) in args.iter().zip(sig.params.iter()) {
        gen.expected = Some(param.clone());
        let r = eval_expr(arg, gen);
        gen.expected = None;
        let (t, v) = r?;
        let expected = ty_llvm(param, gen.program)?;
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        null_moved_string(arg, gen);
    }
    let entry = gen.fresh_var("dyn_entry");
    let target = gen.fresh_var("dyn_fn");
    let _ = writeln!(
        gen.out,
        "  {entry} = getelementptr ptr, ptr {vtable}, i64 {index}"
    );
    let _ = writeln!(gen.out, "  {target} = load ptr, ptr {entry}");
    let ret = ty_llvm(&sig.ret, gen.program)?;
    let exception_out = begin_exception_out_call(&sig, gen);
    let mut call_args = arg_strs.join(", ");
    if let Some(slot) = &exception_out {
        call_args = format!("{call_args}, ptr {slot}");
    }
    if ret == LTy::Void {
        let _ = writeln!(gen.out, "  call void {target}({call_args})");
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        return Ok((LTy::Void, String::new()));
    }
    let result = gen.fresh_var("call");
    let _ = writeln!(
        gen.out,
        "  {result} = call {} {target}({call_args})",
        ret.llvm()
    );
    if let Some(slot) = exception_out {
        finish_exception_out_call(&slot, gen)?;
    }
    Ok((ret, result))
}

/// Appel de méthode `recv.méthode(args)` : le receveur devient le 1er
/// argument (`self`). `recv_expr` est le receveur (liaison, champ, indice,
/// résultat d'appel…) et `recv_ty` son type sémantique ; `site` est l'étendue
/// du `callee`, clé de l'instanciation enregistrée par le vérificateur.
#[allow(clippy::too_many_arguments)]
fn emit_method_call(
    recv_expr: &Expr,
    recv_ty: &Ty,
    msig: &FnSig,
    type_name: &str,
    method: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    site: crate::source::Span,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let llvm_name = format!("{}_{}", sanitize(type_name), sanitize(method));
    // méthode générique : params d'impl liés par le
    // receveur, params propres inférés des arguments
    let inst_args = if msig.type_params.is_empty() {
        Vec::new()
    } else {
        let pre = impl_pre_bound(msig, recv_ty);
        let arg_tys = call_arg_tys(args, gen);
        instance_args(msig, type_args, &arg_tys, &pre, gen, site).ok_or_else(|| CodegenError {
            message: format!(
                "arguments de type non inférés pour '{}.{}'",
                type_name, method
            ),
        })?
    };
    let self_sem = self_sem_ty(msig, type_name, &inst_args);
    // `&self`/`&mut self` → self passé par pointeur ;
    // `self` → par valeur (auto-déréférencement si le
    // receveur est une référence)
    let self_by_ref = msig.self_ref.is_some();
    let self_lt = if self_by_ref {
        LTy::Ptr
    } else {
        ty_llvm(&self_sem, gen.program)?
    };
    let mut arg_strs = Vec::new();
    let all: Vec<&Expr> = std::iter::once(recv_expr).chain(args.iter()).collect();
    for (i, a) in all.iter().enumerate() {
        gen.expected = if i == 0 {
            None
        } else {
            msig.params
                .get(i - 1)
                .map(|p| types::instantiate(p, &msig.type_params, &inst_args))
        };
        // self : `&self` reçoit l'adresse du receveur
        // (ou la référence elle-même) ; `self` par valeur
        // déréférence une éventuelle référence
        let r = if i == 0 {
            if self_by_ref {
                if matches!(recv_ty, Ty::Ref { .. } | Ty::RawPtr { .. }) {
                    eval_expr(a, gen)
                } else {
                    // adresse du receveur : `ptr` direct
                    place_ptr(a, gen).map(|(_, p, _)| (LTy::Ptr, p))
                }
            } else if matches!(recv_ty, Ty::Ref { .. } | Ty::RawPtr { .. }) {
                // auto-déréférencement : charge la valeur
                let v = eval_expr(a, gen)?.1;
                let pointee_sem = match expr_ty(a, gen) {
                    Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
                    _ => Ty::Error,
                };
                let pointee = ty_llvm(&pointee_sem, gen.program)?;
                let d = gen.fresh_var("drecv");
                let _ = writeln!(gen.out, "  {} = load {}, ptr {}", d, pointee.llvm(), v);
                Ok((pointee, d))
            } else {
                eval_expr(a, gen)
            }
        } else {
            eval_expr(a, gen)
        };
        gen.expected = None;
        let (t, v) = r?;
        let expected = if i == 0 {
            self_lt.clone()
        } else {
            msig.params
                .get(i - 1)
                .map(|pt| types::instantiate(pt, &msig.type_params, &inst_args))
                .and_then(|pt| ty_llvm(&pt, gen.program).ok())
                .unwrap_or_else(|| t.clone())
        };
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        // le receveur `&self` est emprunté, pas déplacé ;
        // `self` par valeur déplace (sauf auto-déréférencement)
        if i != 0 || (!self_by_ref && !matches!(recv_ty, Ty::Ref { .. } | Ty::RawPtr { .. })) {
            null_moved_string(a, gen);
        }
    }
    let ret_sem = types::instantiate(&msig.ret, &msig.type_params, &inst_args);
    let ret = ty_llvm(&ret_sem, gen.program)?;
    let arg_str = arg_strs.join(", ");
    let exception_out = begin_exception_out_call(msig, gen);
    let call_name = if msig.type_params.is_empty() {
        internal_call_name(&llvm_name, msig)
    } else {
        instance_symbol(&llvm_name, &inst_args)
    };
    let call_args = if let Some(slot) = &exception_out {
        format!("{}, ptr {}", arg_str, slot)
    } else {
        arg_str
    };
    let tname = gen.fresh_var("call");
    if ret == LTy::Void {
        let _ = writeln!(gen.out, "  call void @{}({})", call_name, call_args);
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        return Ok((LTy::Void, String::new()));
    }
    let _ = writeln!(
        gen.out,
        "  {} = call {} @{}({})",
        tname,
        ret.llvm(),
        call_name,
        call_args
    );
    if let Some(slot) = exception_out {
        finish_exception_out_call(&slot, gen)?;
    }
    Ok((ret, tname))
}

fn eval_future_wait(future: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let future_sem = expr_ty(future, gen);
    let result_sem = future_sem
        .as_future()
        .cloned()
        .ok_or_else(|| CodegenError {
            message: format!("poll attend Future<T>, reçu '{}'", future_sem.display()),
        })?;
    let result_ty = ty_llvm(&result_sem, gen.program)?;
    let (future_ty, future_val) = eval_expr(future, gen)?;
    if future_ty != LTy::Ptr {
        return Err(CodegenError {
            message: "la représentation d'une future doit être un pointeur".into(),
        });
    }
    null_moved_string(future, gen);

    let poll_label = gen.fresh_block("future_poll");
    let pending_label = gen.fresh_block("future_pending");
    let ready_label = gen.fresh_block("future_ready");
    let output_ptr = if result_ty == LTy::Void {
        "null".to_string()
    } else {
        let slot = gen.fresh_var("future_result");
        let _ = writeln!(gen.out, "  {} = alloca {}", slot, result_ty.llvm());
        slot
    };
    let exception_slot = gen.fresh_var("future_exception");
    let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", exception_slot);
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} zeroinitializer, ptr {}",
        exception_slot
    );
    let _ = writeln!(gen.out, "  br label %{}", poll_label);
    let _ = writeln!(gen.out, "{}:", poll_label);
    let poll_slot = gen.fresh_var("future_poll_slot");
    let poll_fn = gen.fresh_var("future_poll_fn");
    let ready = gen.fresh_var("future_is_ready");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {{ ptr, ptr }}, ptr {}, i32 0, i32 0",
        poll_slot, future_val
    );
    let _ = writeln!(gen.out, "  {} = load ptr, ptr {}", poll_fn, poll_slot);
    let _ = writeln!(
        gen.out,
        "  {} = call i1 {}(ptr {}, ptr {}, ptr {})",
        ready, poll_fn, future_val, output_ptr, exception_slot
    );
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}",
        ready, ready_label, pending_label
    );
    let _ = writeln!(gen.out, "{}:", pending_label);
    gen.out.push_str("  call void @nova_rt_fiber_yield()\n");
    let _ = writeln!(gen.out, "  br label %{}", poll_label);
    let _ = writeln!(gen.out, "{}:", ready_label);
    let _ = writeln!(gen.out, "  call void @nova_future_drop(ptr {})", future_val);
    gen.out.push_str("  call void @nova_rt_fiber_yield()\n");
    finish_exception_out_call(&exception_slot, gen)?;

    if result_ty == LTy::Void {
        Ok((LTy::Void, String::new()))
    } else {
        let result = gen.fresh_var("future_value");
        let _ = writeln!(
            gen.out,
            "  {} = load {}, ptr {}",
            result,
            result_ty.llvm(),
            output_ptr
        );
        Ok((result_ty, result))
    }
}

fn internal_call_name(llvm_name: &str, sig: &FnSig) -> String {
    if sig.is_export && !sig.is_async {
        format!("nova_body_{}", sanitize(llvm_name))
    } else {
        llvm_name.to_string()
    }
}

fn begin_exception_out_call(sig: &FnSig, gen: &mut FnGen) -> Option<String> {
    if !sig.has_body || sig.is_async || sig.is_extern {
        return None;
    }
    let slot = gen.fresh_var("call_exc_out");
    let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", slot);
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} zeroinitializer, ptr {}",
        slot
    );
    Some(slot)
}

fn finish_exception_out_call(slot: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    let pair = gen.fresh_var("call_exc_pair");
    let tag = gen.fresh_var("call_exc_tag");
    let raised = gen.fresh_var("call_raised");
    let fail_label = gen.fresh_block("call_fail");
    let continue_label = gen.fresh_block("call_continue");
    let _ = writeln!(gen.out, "  {} = load {{ ptr, i64 }}, ptr {}", pair, slot);
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {{ ptr, i64 }} {}, 0",
        tag, pair
    );
    let _ = writeln!(gen.out, "  {} = icmp ne ptr {}, null", raised, tag);
    let _ = writeln!(
        gen.out,
        "  br i1 {}, label %{}, label %{}\n{}:",
        raised, fail_label, continue_label, fail_label
    );

    let target = gen.unwind.target.clone();
    let drops = gen.unwind.drops.clone();
    if let Some((name, block)) = target {
        let Some((alloca, LTy::ExcPair)) = gen.lookup(&name) else {
            return Err(CodegenError {
                message: format!("slot d'exception '{}' introuvable", name),
            });
        };
        let _ = writeln!(gen.out, "  store {{ ptr, i64 }} {}, ptr {}", pair, alloca);
        for drop in &drops {
            emit_drop_local(drop, gen)?;
        }
        let _ = writeln!(gen.out, "  br label %bb{}\n{}:", block, continue_label);
    } else {
        for drop in &drops {
            emit_drop_local(drop, gen)?;
        }
        let Some(exception_out) = gen.exception_out.clone() else {
            return Err(CodegenError {
                message: "aucune sortie d'exception pour une fonction NOVA".into(),
            });
        };
        let _ = writeln!(
            gen.out,
            "  store {{ ptr, i64 }} {}, ptr {}",
            pair, exception_out
        );
        if gen.ret_ty == LTy::Void {
            gen.out.push_str("  ret void\n");
        } else {
            let _ = writeln!(gen.out, "  ret {} zeroinitializer", gen.ret_ty.llvm());
        }
        let _ = writeln!(gen.out, "{}:", continue_label);
    }
    Ok(())
}

fn emit_free_call(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
    site: crate::source::Span,
) -> Result<(LTy, String), CodegenError> {
    emit_free_call_bound(name, args, type_args, gen, site, &HashMap::new())
}

/// Comme `emit_free_call`, avec des paramètres d'`impl` déjà liés (fonction
/// associée `T::f()` d'un `impl` générique : le type concret de `T` les fixe).
fn emit_free_call_bound(
    name: &str,
    args: &[Expr],
    type_args: &[crate::ast::TypeArg],
    gen: &mut FnGen,
    site: crate::source::Span,
    pre_bound: &HashMap<String, Ty>,
) -> Result<(LTy, String), CodegenError> {
    let (sig, _is_method, llvm_name) = sig_of(name, gen.program)?;
    // fonction générique : calcul des arguments de type concrets,
    // l'appel vise l'instance monomorphisée
    let inst_args = if sig.type_params.is_empty() {
        Vec::new()
    } else {
        let arg_tys = call_arg_tys(args, gen);
        instance_args(sig, type_args, &arg_tys, pre_bound, gen, site).ok_or_else(|| {
            CodegenError {
                message: format!("arguments de type non inférés pour '{name}'"),
            }
        })?
    };
    let call_name = if sig.type_params.is_empty() {
        internal_call_name(&llvm_name, sig)
    } else {
        instance_symbol(&llvm_name, &inst_args)
    };
    let mut arg_strs = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let param = sig
            .params
            .get(i)
            .map(|p| types::instantiate(p, &sig.type_params, &inst_args));
        gen.expected = param.clone();
        let r = eval_expr(a, gen);
        gen.expected = None;
        let (t, v) = r?;
        let expected = param
            .and_then(|pt| ty_llvm(&pt, gen.program).ok())
            .unwrap_or(t.clone());
        let v = coerce(&v, &t, &expected, gen)?;
        arg_strs.push(format!("{} {}", expected.llvm(), v));
        null_moved_string(a, gen);
    }
    let ret_sem = types::instantiate(&sig.ret, &sig.type_params, &inst_args);
    let ret = ty_llvm(&ret_sem, gen.program)?;
    let arg_str = arg_strs.join(", ");
    let exception_out = begin_exception_out_call(sig, gen);
    let call_args = if let Some(slot) = &exception_out {
        if arg_str.is_empty() {
            format!("ptr {}", slot)
        } else {
            format!("{}, ptr {}", arg_str, slot)
        }
    } else {
        arg_str
    };
    let t = gen.fresh_var("call");
    if ret == LTy::Void {
        let _ = writeln!(gen.out, "  call void @{}({})", call_name, call_args);
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        Ok((LTy::Void, String::new()))
    } else {
        let _ = writeln!(
            gen.out,
            "  {} = call {} @{}({})",
            t,
            ret.llvm(),
            call_name,
            call_args
        );
        if let Some(slot) = exception_out {
            finish_exception_out_call(&slot, gen)?;
        }
        Ok((ret, t))
    }
}

// ------------------------------------------------------------------
// structs
// ------------------------------------------------------------------

fn struct_info<'a>(
    name: &str,
    program: &'a Program,
) -> Result<&'a crate::resolve::StructInfo, CodegenError> {
    program.structs.get(name).ok_or_else(|| CodegenError {
        message: format!("struct '{}' introuvable", name),
    })
}

/// Littéral `[e0, e1, …]` : `[N x T]` construit par insertvalue.
fn eval_array_literal(elements: &[Expr], gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    if elements.is_empty() {
        return Err(CodegenError {
            message: "tableau vide : annotation de type requise".into(),
        });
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
fn eval_index(base: &Expr, index: &Expr, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
    let (ptr, arr) = array_place(base, gen)?;
    let LTy::Array(n, ref elem) = arr else {
        return Err(CodegenError {
            message: "indexation sur un non-tableau".into(),
        });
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
fn array_place(base: &Expr, gen: &mut FnGen) -> Result<(String, LTy), CodegenError> {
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
        return Err(CodegenError {
            message: "indexation sur un non-tableau".into(),
        });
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
fn place_field_step(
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
            return Err(CodegenError {
                message: format!(
                    "accès à un champ à travers '{}' non supporté",
                    inner.display()
                ),
            });
        }
        // charger la référence : la valeur stockée EST l'adresse
        // de l'objet — c'est elle qu'on veut pour le GEP suivant
        let dl = gen.fresh_var("pderef");
        let _ = writeln!(gen.out, "  {} = load ptr, ptr {}", dl, *ptr);
        *ptr = dl;
        *lty = pointee;
        *sem = inner;
    }
    let adt = match sem {
        Ty::Adt { name, .. } => name.clone(),
        _ => {
            return Err(CodegenError {
                message: format!("champ '{}' sur un non-struct", field),
            })
        }
    };
    let info = gen.program.structs.get(&adt).ok_or_else(|| CodegenError {
        message: format!("type '{}' inconnu", adt),
    })?;
    let idx = info
        .fields
        .iter()
        .position(|(n, _)| n == field)
        .ok_or_else(|| CodegenError {
            message: format!("champ '{}' inconnu sur '{}'", field, adt),
        })?;
    let container = lty.llvm();
    let LTy::Struct(fields) = &*lty else {
        return Err(CodegenError {
            message: "accès à un champ sur un non-struct".into(),
        });
    };
    let next_lty = fields.get(idx).cloned().ok_or_else(|| CodegenError {
        message: "index de champ hors limites".into(),
    })?;
    let next_sem = info.fields[idx].1.clone();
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

/// Pointeur vers l'emplacement désigné par `expr` :
/// `(LTy du contenu, pointeur SSA, Ty sémantique du contenu)`.
/// Utilisé pour `&`/`&mut`, les cibles d'affectation et `*p`.
fn place_ptr(expr: &Expr, gen: &mut FnGen) -> Result<(LTy, String, Ty), CodegenError> {
    match &expr.kind {
        ExprKind::Paren(inner) => place_ptr(inner, gen),
        ExprKind::Path(path) => {
            let name = &path.segments[0].name;
            let Some((alloca, lty)) = gen.lookup(name) else {
                return Err(CodegenError {
                    message: format!("emplacement '{}' inconnu", name),
                });
            };
            let mut sem = gen.binding_ty(name).unwrap_or(Ty::Error);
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
                return Err(CodegenError {
                    message: "indexation sur un non-tableau".into(),
                });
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
                return Err(CodegenError {
                    message: "déréférencement d'une valeur non pointeur".into(),
                });
            }
            let pointee_sem = match expr_ty(inner, gen) {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => *inner,
                _ => Ty::Error,
            };
            let pointee = ty_llvm(&pointee_sem, gen.program)?;
            Ok((pointee, val, pointee_sem))
        }
        _ => Err(CodegenError {
            message: "emplacement invalide pour une référence".into(),
        }),
    }
}

fn eval_struct_literal(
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
            .ok_or_else(|| CodegenError {
                message: format!("champ '{}' inconnu sur '{}'", f.name.name, name),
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
            return Err(CodegenError {
                message: format!("champ manquant dans le littéral '{}'", name),
            });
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
fn load_through_refs(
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

fn eval_field_access(
    base: &Expr,
    field: &str,
    gen: &mut FnGen,
) -> Result<(LTy, String), CodegenError> {
    let (bty, bval) = eval_expr(base, gen)?;
    // `(*p).f` / `self.f` avec `self: &Self` : la base peut être une
    // référence — charger la valeur pointée avant extractvalue
    let base_sem = expr_ty(base, gen);
    let (bty, bval) = load_through_refs(bty, bval, base_sem, gen)?;
    let LTy::Struct(fields) = &bty else {
        return Err(CodegenError {
            message: "accès à un champ sur un non-struct".into(),
        });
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
        .ok_or_else(|| CodegenError {
            message: format!("champ '{}' inconnu", field),
        })?;
    let field_ty = fields.get(idx).cloned().ok_or_else(|| CodegenError {
        message: "index de champ hors limites".into(),
    })?;
    let t = gen.fresh_var("fld");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        t,
        bty.llvm(),
        bval,
        idx
    );
    Ok((field_ty, t))
}

// ------------------------------------------------------------------
// littéraux
// ------------------------------------------------------------------

fn literal_val(lit: &Literal, gen: &mut FnGen) -> Result<(LTy, String), CodegenError> {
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
fn int_literal_decimal(text: &str) -> Option<i128> {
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
fn int_cmp_prefix(ty: &LTy) -> &'static str {
    if int_signed(ty) {
        "s"
    } else {
        "u"
    }
}

fn int_signed(ty: &LTy) -> bool {
    match ty {
        LTy::Int { signed, .. } => *signed,
        LTy::Bool => true,
        _ => false,
    }
}

/// Check de trap division/reste (spec 22.5) : division par zéro et
/// `MIN / -1` pour les signés. Émis avant l'instruction `sdiv`/`udiv`.
fn emit_div_check(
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
fn emit_shift_check(rval: &str, common: &LTy, gen: &mut FnGen) -> Result<(), CodegenError> {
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

fn coerce(val: &str, from: &LTy, to: &LTy, gen: &mut FnGen) -> Result<String, CodegenError> {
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
