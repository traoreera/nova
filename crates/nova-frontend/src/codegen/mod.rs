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
use crate::source::Span;
use crate::types::{self, Ty, TypeEnv};

pub struct CodegenError {
    pub message: String,
    /// instruction MIR en cours d'émission (à défaut, le nom de la fonction) ;
    /// `None` hors de toute fonction
    pub span: Option<Span>,
    /// fonction source (nom HIR, gabarit pour une instance générique) : son
    /// fichier situe `span`
    pub function: Option<String>,
}

impl CodegenError {
    pub(crate) fn new(message: impl Into<String>) -> CodegenError {
        CodegenError {
            message: message.into(),
            span: None,
            function: None,
        }
    }

    /// Situe l'erreur, si elle ne l'est pas déjà (l'instruction la plus
    /// intérieure gagne).
    fn at(mut self, span: Span) -> CodegenError {
        self.span.get_or_insert(span);
        self
    }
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

/// Noms des fonctions déjà déclarées (`declare … @nom(`) dans `ir`.
fn declared_symbols(ir: &str) -> HashSet<String> {
    ir.lines()
        .filter(|line| line.starts_with("declare "))
        .filter_map(|line| {
            let start = line.find('@')? + 1;
            let end = start + line[start..].find('(')?;
            Some(line[start..end].to_string())
        })
        .collect()
}

/// Remonte chaque `alloca` en tête du bloc d'entrée de sa fonction. Un
/// `alloca` placé dans un bloc de boucle réserve de la pile à chaque
/// itération, sans la rendre avant la sortie de la fonction : une boucle
/// longue (des dizaines de milliers de tours) déborde alors la pile. En tête
/// du bloc d'entrée, LLVM les alloue une fois et les promeut en registres.
/// Aucun `alloca` émis n'a de taille dynamique : déplacer la ligne est sûr.
fn hoist_allocas(module: &str) -> String {
    let mut out = String::with_capacity(module.len());
    let mut body: Vec<&str> = Vec::new();
    let mut allocas: Vec<&str> = Vec::new();
    let mut header: Option<&str> = None;
    for line in module.split_inclusive('\n') {
        match header {
            None => {
                if line.starts_with("define ") && line.trim_end().ends_with('{') {
                    header = Some(line);
                } else {
                    out.push_str(line);
                }
            }
            Some(head) => {
                if line.starts_with('}') {
                    out.push_str(head);
                    // une étiquette en tête nomme le bloc d'entrée : les
                    // `alloca` vont juste après elle
                    let mut rest = body.as_slice();
                    if let Some(first) = rest.first() {
                        if first.trim_end().ends_with(':') && !first.starts_with(' ') {
                            out.push_str(first);
                            rest = &rest[1..];
                        }
                    }
                    for alloca in &allocas {
                        out.push_str(alloca);
                    }
                    for kept in rest {
                        out.push_str(kept);
                    }
                    out.push_str(line);
                    body.clear();
                    allocas.clear();
                    header = None;
                } else if line.trim_start().starts_with('%') && line.contains(" = alloca ") {
                    allocas.push(line);
                } else {
                    body.push(line);
                }
            }
        }
    }
    if let Some(head) = header {
        out.push_str(head);
        for line in allocas.iter().chain(body.iter()) {
            out.push_str(line);
        }
    }
    out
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
    abi::emit_runtime_declarations(&mut out);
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
    emit_str_cmp(&mut out);
    emit_print_char(&mut out);
    // monomorphisation : duplique les fonctions génériques pour
    // chaque combinaison d'arguments de type réellement appelée
    let mut functions = module.functions.clone();
    let mut env = env.clone();
    let instances = monomorphize(&mut functions, &mut env, program)?;
    let mut globals: Vec<String> = Vec::new();
    let mut shared = GenShared {
        declared: declared_symbols(&out),
        ..GenShared::default()
    };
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
        )
        .map_err(|e| {
            let mut e = e.at(function.span);
            e.function.get_or_insert_with(|| sig_name.to_string());
            e
        })?;
    }
    if let Some(ret) = main_ret {
        emit_main_wrapper(&ret, &mut out);
    }
    for g in globals {
        out.push_str(&g);
        out.push('\n');
    }
    Ok(hoist_allocas(&out))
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
            Err(CodegenError::new(format!(
                "type '{}' non supporté par le codegen",
                name
            )))
        }
        other => Err(CodegenError::new(format!(
            "type non supporté par le codegen : {}",
            other.display()
        ))),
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
        return Err(CodegenError::new(format!("enum '{}' inconnu", name)));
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

pub mod abi;
// sous-modules : un par famille de constructions, tous voient les
// éléments privés de ce module (`use super::*`).
mod arith;
mod async_fn;
mod builtins;
mod calls;
mod expr;
mod fngen;
mod function;
mod infer;
mod mono;
mod places;
mod runtime;
mod stmt;
mod switch;
mod try_as;
mod variants;

use self::arith::*;
use self::async_fn::*;
use self::builtins::*;
use self::calls::*;
use self::expr::*;
use self::fngen::*;
use self::function::*;
use self::infer::*;
use self::mono::*;
use self::places::*;
use self::runtime::*;
use self::stmt::*;
use self::switch::*;
use self::try_as::*;
use self::variants::*;
