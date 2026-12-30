//! Types sémantiques et vérification (étape 3, seconde moitié).
//!
//! `Ty` est la représentation des types v0.1 ; `check` parcourt les
//! corps de fonctions avec des portées typées et produit les
//! diagnostics sémantiques 22.4–22.5. Limites assumées : inférence de
//! génériques partielle (au-delà des littéraux), durées de vie vérifiées
//! de façon conservatrice (pas de NLL).

use std::collections::{HashMap, HashSet};

use crate::ast::{
    AstFile, BinaryOp, Expr, ExprKind, FunctionDecl, Literal, MatchArmBody, ParamKind, Pattern,
    StatementKind, TopLevelItem, Type, TypeArg, UnaryOp,
};
use crate::diagnostic::{Diagnostic, DiagnosticPhase};
use crate::resolve::Program;
use crate::source::Span;

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Void,
    Bool,
    Char,
    /// `signed`=true → iN, false → uN ; isize/usize → 64 bits
    Int {
        signed: bool,
        bits: u32,
    },
    Float {
        bits: u32,
    },
    String,
    Str,
    Ref {
        mutable: bool,
        inner: Box<Ty>,
    },
    RawPtr {
        mutable: bool,
        inner: Box<Ty>,
    },
    Array {
        elem: Box<Ty>,
        len: u64,
    },
    /// structure ou enum nommé (structs et enums partagent l'espace ADT)
    Adt {
        name: String,
        args: Vec<Ty>,
    },
    Future(Box<Ty>),
    /// pointeur de fonction `fn(A, B) -> R` : adresse d'une fonction NOVA,
    /// sans environnement capturé (donc copiable)
    FnPtr {
        params: Vec<Ty>,
        ret: Box<Ty>,
        /// `extern fn(..)` : adresse d'une fonction d'ABI C (sans slot
        /// d'exception) ; distinct d'un pointeur NOVA (nova.md §23.15)
        c_abi: bool,
    },
    /// objet-interface `dyn I<A>` : valeur de type inconnu qui implémente
    /// l'interface ; sans taille, donc toujours derrière une référence ou un
    /// pointeur (`&dyn I`, `&mut dyn I`, `Box<dyn I>`), qui devient alors un
    /// pointeur gras `{donnée, vtable}`
    Dyn {
        interface: String,
        args: Vec<Ty>,
    },
    /// `Self` dans une signature d'impl : remplacé à la vérification
    SelfT,
    /// paramètre de type générique (opaque dans le corps)
    TypeParam(String),
    Error,
}

impl Ty {
    pub fn is_error(&self) -> bool {
        matches!(self, Ty::Error)
    }
    pub fn is_void(&self) -> bool {
        matches!(self, Ty::Void)
    }
    pub fn is_numeric(&self) -> bool {
        matches!(self, Ty::Int { .. } | Ty::Float { .. })
    }
    pub fn is_int(&self) -> bool {
        matches!(self, Ty::Int { .. })
    }
    pub fn is_scalar(&self) -> bool {
        matches!(
            self,
            Ty::Bool | Ty::Char | Ty::Int { .. } | Ty::Float { .. }
        )
    }
    pub fn is_copyable(&self) -> bool {
        match self {
            Ty::Bool
            | Ty::Char
            | Ty::Int { .. }
            | Ty::Float { .. }
            | Ty::RawPtr { .. }
            | Ty::FnPtr { .. } => true,
            Ty::Ref { mutable, .. } => !mutable,
            Ty::Array { elem, .. } => elem.is_copyable(),
            Ty::String
            | Ty::Str
            | Ty::Adt { .. }
            | Ty::Dyn { .. }
            | Ty::Future(_)
            | Ty::TypeParam(_) => false,
            Ty::Void | Ty::SelfT | Ty::Error => true,
        }
    }
    pub fn display(&self) -> String {
        match self {
            Ty::Void => "void".into(),
            Ty::Bool => "bool".into(),
            Ty::Char => "char".into(),
            Ty::Int { signed: true, bits } => format!("i{bits}"),
            Ty::Int {
                signed: false,
                bits,
            } => format!("u{bits}"),
            Ty::Float { bits } => format!("f{bits}"),
            Ty::String => "string".into(),
            Ty::Str => "str".into(),
            Ty::Ref { mutable, inner } => {
                format!("&{}{}", if *mutable { "mut " } else { "" }, inner.display())
            }
            Ty::RawPtr { mutable, inner } => {
                format!(
                    "*{}{}",
                    if *mutable { "mut " } else { "const " },
                    inner.display()
                )
            }
            Ty::Array { elem, len } => format!("[{}; {}]", elem.display(), len),
            Ty::Adt { name, args } => {
                if args.is_empty() {
                    name.clone()
                } else {
                    format!(
                        "{}<{}>",
                        name,
                        args.iter()
                            .map(|a| a.display())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Ty::Future(inner) => format!("Future<{}>", inner.display()),
            Ty::FnPtr { params, ret, c_abi } => {
                let list = params
                    .iter()
                    .map(|p| p.display())
                    .collect::<Vec<_>>()
                    .join(", ");
                let head = if *c_abi { "extern fn" } else { "fn" };
                if ret.is_void() {
                    format!("{head}({list})")
                } else {
                    format!("{head}({list}) -> {}", ret.display())
                }
            }
            Ty::Dyn { interface, args } => {
                if args.is_empty() {
                    format!("dyn {interface}")
                } else {
                    format!(
                        "dyn {interface}<{}>",
                        args.iter()
                            .map(|a| a.display())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Ty::SelfT => "Self".into(),
            Ty::TypeParam(name) => name.clone(),
            Ty::Error => "<erreur>".into(),
        }
    }
    /// `Option`/`Result`/`Future` intégrés
    pub fn as_option(&self) -> Option<&Ty> {
        if let Ty::Adt { name, args } = self {
            if name == "Option" && args.len() == 1 {
                return Some(&args[0]);
            }
        }
        None
    }
    pub fn as_result(&self) -> Option<(&Ty, &Ty)> {
        if let Ty::Adt { name, args } = self {
            if name == "Result" && args.len() == 2 {
                return Some((&args[0], &args[1]));
            }
        }
        None
    }
    pub fn as_future(&self) -> Option<&Ty> {
        if let Ty::Future(inner) = self {
            Some(inner)
        } else {
            None
        }
    }
}

/// Conversion type syntaxique → type sémantique (premier niveau ;
/// `Self` reste `SelfT` jusqu'à la vérification de la méthode).
pub fn ty_of(ty: &Type) -> Ty {
    match ty {
        Type::Void { .. } => Ty::Void,
        Type::Bool { .. } => Ty::Bool,
        Type::Char { .. } => Ty::Char,
        Type::Int { name, .. } => int_ty_named(name).unwrap_or(Ty::Error),
        Type::Float { name, .. } => match name.as_str() {
            "f32" => Ty::Float { bits: 32 },
            "f64" => Ty::Float { bits: 64 },
            _ => Ty::Error,
        },
        Type::String { .. } => Ty::String,
        Type::Str { .. } => Ty::Str,
        Type::SelfType { .. } => Ty::SelfT,
        Type::Ref { mutable, inner, .. } => Ty::Ref {
            mutable: *mutable,
            inner: Box::new(ty_of(inner)),
        },
        Type::RawPtr { mutable, inner, .. } => Ty::RawPtr {
            mutable: *mutable,
            inner: Box::new(ty_of(inner)),
        },
        Type::Array { elem, len, .. } => Ty::Array {
            elem: Box::new(ty_of(elem)),
            len: len.parse().unwrap_or(0),
        },
        Type::FnPtr {
            params, ret, c_abi, ..
        } => Ty::FnPtr {
            params: params.iter().map(ty_of).collect(),
            ret: Box::new(ret.as_deref().map(ty_of).unwrap_or(Ty::Void)),
            c_abi: *c_abi,
        },
        Type::Dyn { interface, .. } => match ty_of(interface) {
            Ty::Adt { name, args } => Ty::Dyn {
                interface: name,
                args,
            },
            _ => Ty::Error,
        },
        Type::Path { path, type_args } => path_ty_of(path, type_args),
    }
}

/// Type désigné par un chemin : alias C (`c_int`…), noms intégrés
/// (`Future`, `Option`…) ou type utilisateur générique.
fn path_ty_of(path: &crate::ast::Path, type_args: &[TypeArg]) -> Ty {
    let name = path
        .segments
        .last()
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let args: Vec<Ty> = type_args
        .iter()
        .map(|a| match a {
            TypeArg::Type(t) => ty_of(t),
            _ => Ty::Error,
        })
        .collect();
    match name.as_str() {
        "c_void" => Ty::Void,
        "c_schar" | "c_char" => Ty::Int {
            bits: 8,
            signed: true,
        },
        "c_uchar" | "c_u8" => Ty::Int {
            bits: 8,
            signed: false,
        },
        "c_short" => Ty::Int {
            bits: 16,
            signed: true,
        },
        "c_ushort" => Ty::Int {
            bits: 16,
            signed: false,
        },
        "c_int" => Ty::Int {
            bits: 32,
            signed: true,
        },
        "c_uint" => Ty::Int {
            bits: 32,
            signed: false,
        },
        "c_long" | "c_longlong" => Ty::Int {
            bits: 64,
            signed: true,
        },
        "c_ulong" | "c_ulonglong" | "c_size" => Ty::Int {
            bits: 64,
            signed: false,
        },
        "c_float" => Ty::Float { bits: 32 },
        "c_double" => Ty::Float { bits: 64 },
        "Option" | "Result" | "Future" | "String" | "List" => {
            // noms intégrés : on garde Adt pour Option/Result,
            // Future a sa propre variante
            if name == "Future" {
                Ty::Future(Box::new(args.into_iter().next().unwrap_or(Ty::Error)))
            } else {
                Ty::Adt { name, args }
            }
        }
        _ => Ty::Adt { name, args },
    }
}

#[derive(Clone)]
struct Binding {
    ty: Ty,
    is_param: bool,
}

struct FnChecker<'a> {
    program: &'a Program,
    diagnostics: Vec<Diagnostic>,
    scopes: Vec<HashMap<String, Binding>>,
    /// toutes les liaisons vues (nom → type, dernière déclaration gagne)
    recorded: HashMap<String, Ty>,
    ret_ty: Ty,
    is_async: bool,
    in_unsafe: usize,
    /// Paramètres de type de la fonction courante (impl + méthode) :
    /// les types déclarés `T` deviennent `Ty::TypeParam` opaque.
    type_params: Vec<String>,
    /// Étendue du `callee` de l'appel en cours d'analyse : clé sous
    /// laquelle `generic_sig_call` enregistre l'instanciation résolue
    /// (voir `call_inst_key`).
    callee_span: Option<Span>,
    /// bornes des paramètres de type de la fonction courante (`T: Interface`),
    /// arguments exprimés en `Ty::TypeParam`
    bounds: HashMap<String, Vec<crate::resolve::BoundRef>>,
    /// interfaces visibles dans le fichier (`None` : toutes)
    visible: Option<&'a HashSet<String>>,
    /// liaisons `let x = 1` sans annotation dont le type vient du défaut d'un
    /// littéral (`i32`/`f64`, §22.6) : nom → type par défaut
    literal_defaulted: HashMap<String, Ty>,
    /// utilisations de ces liaisons (étendue, nom), pour expliquer une
    /// incompatibilité numérique qui en découle
    defaulted_uses: Vec<(Span, String)>,
    /// accès `base.champ` dont la base est un appel qui rend une référence
    /// (`v.get_mut(i).champ`) : emplacement atteint à travers la référence,
    /// non une valeur temporaire. Étendues des accès.
    ref_rooted: HashSet<(usize, usize)>,
}

/// Clé, dans `TypeEnv`, d'une coercion `&T → &dyn I` acceptée sur l'expression
/// qui occupe `span`. La valeur est `Ty::Adt { name: "@dyn", args: [T, dyn I] }` ;
/// codegen fabrique alors le pointeur gras `{donnée, vtable}`.
pub(crate) fn coerce_key(span: Span) -> String {
    format!("@coerce:{}:{}", span.start, span.end)
}

/// Clé, dans `TypeEnv`, du type (une référence) que rend l'appel qui occupe
/// `span` quand cet appel est la base d'un accès `appel().champ` : le
/// receveur d'une méthode (`v.get_mut(i).items.push(x)`) est alors un
/// emplacement atteint à travers cette référence. Les étapes suivantes lisent
/// ce type exact, que leurs propres approximations ne savent pas instancier.
pub(crate) fn call_ref_key(span: Span) -> String {
    format!("@refcall:{}:{}", span.start, span.end)
}

/// Clé, dans `TypeEnv`, d'un appel `b.m(..)` dont le receveur `b: Box<X>` a
/// été déréférencé automatiquement (`Box` n'a pas de méthode `m` : on appelle
/// celle de `X` sur le pointeur contenu). Codegen remplace alors le receveur par
/// `b.ptr`.
pub(crate) fn autoderef_key(callee_span: Span) -> String {
    format!("@autoderef:{}:{}", callee_span.start, callee_span.end)
}

/// `Box<X>` (à travers des références) → `X`.
pub(crate) fn box_inner(ty: &Ty) -> Option<&Ty> {
    let mut ty = ty;
    while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = ty {
        ty = inner;
    }
    match ty {
        Ty::Adt { name, args } if name == BOX_NAME && args.len() == 1 => Some(&args[0]),
        _ => None,
    }
}

/// La méthode `sig` d'une interface peut-elle être appelée à travers un
/// `dyn I` ? Il faut un receveur par référence (`&self`/`&mut self`), aucun
/// paramètre de type propre, ni `async`, ni `Self` dans les paramètres ou le
/// retour : le type concret est inconnu de l'appelant.
pub(crate) fn dyn_dispatchable(sig: &crate::resolve::FnSig) -> bool {
    fn mentions_self(ty: &Ty) -> bool {
        match ty {
            Ty::SelfT => true,
            Ty::Adt { args, .. } | Ty::Dyn { args, .. } => args.iter().any(mentions_self),
            Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => mentions_self(inner),
            Ty::Array { elem, .. } => mentions_self(elem),
            Ty::Future(inner) => mentions_self(inner),
            Ty::FnPtr { params, ret, .. } => params.iter().any(mentions_self) || mentions_self(ret),
            _ => false,
        }
    }
    sig.self_ref.is_some()
        && sig.type_params.is_empty()
        && !sig.is_async
        && !sig.params.iter().any(mentions_self)
        && !mentions_self(&sig.ret)
}

/// Le type contient-il un `dyn I` PAR VALEUR (hors référence ou pointeur) ?
/// Un objet-interface n'a pas de taille : seul `&dyn I`, `&mut dyn I`,
/// `*mut dyn I` (ou `Box<dyn I>`, voir `is_boxed_dyn`) est un type de valeur.
pub(crate) fn unsized_by_value(ty: &Ty) -> bool {
    match ty {
        Ty::Dyn { .. } => true,
        Ty::Adt { args, .. } => {
            // `Box<dyn I>` : le seul conteneur qui possède un `dyn` derrière un pointeur
            if is_boxed_dyn(ty) {
                return false;
            }
            args.iter().any(unsized_by_value)
        }
        Ty::Array { elem, .. } => unsized_by_value(elem),
        Ty::Future(inner) => unsized_by_value(inner),
        Ty::FnPtr { params, ret, .. } => {
            params.iter().any(unsized_by_value) || unsized_by_value(ret)
        }
        _ => false,
    }
}

/// `Box<dyn I>` (le `Box` de la std) ?
pub(crate) fn is_boxed_dyn(ty: &Ty) -> bool {
    matches!(
        ty,
        Ty::Adt { name, args }
            if name == BOX_NAME && matches!(args.as_slice(), [Ty::Dyn { .. }])
    )
}

/// Premier nom de type inconnu dans `ty` : ni structure, ni enum du
/// programme, ni paramètre de type de `params` (un paramètre déjà substitué
/// est un `Ty::TypeParam`). Les interfaces de `dyn` relèvent de `dyn_problem`.
pub(crate) fn unknown_type_name(ty: &Ty, program: &Program, params: &[String]) -> Option<String> {
    match ty {
        Ty::Adt { name, args } => {
            if args.is_empty() && params.iter().any(|p| p == name) {
                return None;
            }
            if !program.structs.contains_key(name) && !program.enums.contains_key(name) {
                return Some(name.clone());
            }
            args.iter()
                .find_map(|a| unknown_type_name(a, program, params))
        }
        Ty::Dyn { args, .. } => args
            .iter()
            .find_map(|a| unknown_type_name(a, program, params)),
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } | Ty::Future(inner) => {
            unknown_type_name(inner, program, params)
        }
        Ty::Array { elem, .. } => unknown_type_name(elem, program, params),
        Ty::FnPtr {
            params: ps, ret, ..
        } => ps
            .iter()
            .find_map(|p| unknown_type_name(p, program, params))
            .or_else(|| unknown_type_name(ret, program, params)),
        _ => None,
    }
}

/// Diagnostic d'un nom de type inconnu.
fn unknown_type_diagnostic(name: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        DiagnosticPhase::Semantic,
        span,
        format!("type inconnu '{name}'"),
    )
    .with_help("déclarer la structure ou l'enum, ou l'importer avec `use`")
}

/// Champs de structure et charges d'enum dont un type est inconnu.
fn check_unknown_field_types(file: &AstFile, program: &Program, diagnostics: &mut Vec<Diagnostic>) {
    for item in &file.items {
        let (params, types): (Vec<String>, Vec<&Type>) = match item {
            TopLevelItem::Struct(decl) => (
                crate::resolve::type_param_names(&decl.type_params),
                decl.fields.iter().map(|f| &f.ty).collect(),
            ),
            TopLevelItem::Enum(decl) => (
                crate::resolve::type_param_names(&decl.type_params),
                decl.variants
                    .iter()
                    .flat_map(|v| v.fields.iter().flatten())
                    .collect(),
            ),
            _ => continue,
        };
        for ty in types {
            if let Some(name) = unknown_type_name(&ty_of(ty), program, &params) {
                diagnostics.push(unknown_type_diagnostic(&name, ty.span()));
            }
        }
    }
}

/// Bornes `T: Interface` dont l'interface est inconnue : déclarée nulle part,
/// ou non importée (`S: Send` sans `use std::threading::Send;`). Sans cette
/// vérification la borne ne serait jamais satisfaite, et l'erreur n'apparaîtrait
/// qu'aux appels, loin de la cause.
fn check_unknown_bound_interfaces(
    file: &AstFile,
    program: &Program,
    diagnostics: &mut Vec<Diagnostic>,
) {
    fn check_params(
        params: &[crate::ast::TypeParam],
        program: &Program,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        for param in params {
            let crate::ast::TypeParam::Ident(_, bounds) = param else {
                continue;
            };
            for bound in bounds {
                let Some(reference) = crate::resolve::bound_ref_of(bound) else {
                    continue;
                };
                if !program.interfaces.contains_key(&reference.interface) {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticPhase::Semantic,
                            bound.span(),
                            format!("interface '{}' inconnue", reference.interface),
                        )
                        .with_help("déclarer `interface Nom { … }` ou l'importer avec `use`"),
                    );
                }
            }
        }
    }
    for item in &file.items {
        match item {
            TopLevelItem::Function(decl) => check_params(&decl.type_params, program, diagnostics),
            TopLevelItem::Struct(decl) => check_params(&decl.type_params, program, diagnostics),
            TopLevelItem::Enum(decl) => check_params(&decl.type_params, program, diagnostics),
            TopLevelItem::Impl(imp) => {
                check_params(&imp.type_params, program, diagnostics);
                for method in &imp.methods {
                    check_params(&method.type_params, program, diagnostics);
                }
            }
            _ => {}
        }
    }
}

/// Nom qualifié de `Box` dans la std.
pub(crate) const BOX_NAME: &str = "std::boxed::Box";

/// Premier problème d'un `dyn I` dans `ty` : interface inconnue ou mauvais
/// nombre d'arguments de type.
pub(crate) fn dyn_problem(ty: &Ty, program: &Program) -> Option<String> {
    match ty {
        Ty::Dyn { interface, args } => match program.interfaces.get(interface) {
            None => Some(format!("interface '{interface}' inconnue")),
            Some(info) if info.type_params.len() != args.len() => Some(format!(
                "l'interface '{interface}' attend {} argument(s) de type, {} fourni(s)",
                info.type_params.len(),
                args.len()
            )),
            Some(_) => args.iter().find_map(|a| dyn_problem(a, program)),
        },
        Ty::Adt { args, .. } => args.iter().find_map(|a| dyn_problem(a, program)),
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => dyn_problem(inner, program),
        Ty::Array { elem, .. } => dyn_problem(elem, program),
        Ty::Future(inner) => dyn_problem(inner, program),
        Ty::FnPtr { params, ret, .. } => params
            .iter()
            .find_map(|p| dyn_problem(p, program))
            .or_else(|| dyn_problem(ret, program)),
        _ => None,
    }
}

/// Résultat de `FnChecker::pick_method_slot`.
enum PickedSlot {
    Picked(String),
    /// aucune méthode de ce nom pour ce type
    NotFound,
    /// un diagnostic a déjà été émis (ambiguïté, interface non importée…)
    Reported,
}

/// Résultat de `FnChecker::bound_method_sig`.
enum BoundLookup {
    Found(Box<crate::resolve::FnSig>, crate::resolve::BoundRef),
    Missing,
    Ambiguous,
}

/// Clé, dans `TypeEnv`, de la méthode d'interface choisie pour l'appel dont
/// le `callee` occupe `callee_span` (voir `FnChecker::record_method_choice`).
pub(crate) fn call_slot_key(callee_span: Span) -> String {
    format!("@slot:{}:{}", callee_span.start, callee_span.end)
}

/// `less@std.cmp.Ord` → (`less`, Some(`std.cmp.Ord`)) : le suffixe `@Interface`
/// d'un nom de méthode force l'interface (`Interface::méthode(x)`).
pub(crate) fn split_forced(method: &str) -> (&str, Option<&str>) {
    match method.split_once('@') {
        Some((plain, id)) => (plain, Some(id)),
        None => (method, None),
    }
}

/// Nom d'interface depuis un identifiant de slot : `std.cmp.Ord` → `std::cmp::Ord`,
/// `Convert<i64>` → `Convert`.
pub(crate) fn interface_of_slot_id(id: &str) -> String {
    id.split('<').next().unwrap_or(id).replace('.', "::")
}

/// Clé, dans `TypeEnv`, de l'instanciation générique d'un appel : les
/// arguments de type résolus par le vérificateur (y compris ceux déduits
/// du type attendu, comme `let v: Vec<i64> = Vec::new()`) que le codegen
/// ne peut pas redécouvrir depuis les seuls arguments. La valeur est un
/// `Ty::Adt { name: "@inst", args }`. Le `@` interdit toute collision
/// avec un identifiant utilisateur.
pub(crate) fn call_inst_key(callee_span: Span) -> String {
    format!("@inst:{}:{}", callee_span.start, callee_span.end)
}

/// Clé de l'instanciation d'une fonction générique prise comme valeur
/// (`let f: fn(i64) -> i64 = ident`), sur l'étendue des segments du chemin :
/// même forme que [`call_inst_key`], lue par `codegen::function_value`.
pub(crate) fn fn_value_inst_key(path: &crate::ast::Path) -> String {
    let start = path.segments.first().map_or(0, |s| s.span.start);
    let end = path.segments.last().map_or(0, |s| s.span.end);
    format!("@inst:{start}:{end}")
}

/// Nom du type cible d'un `impl` (dernier segment du chemin).
pub(crate) fn impl_type_name(ty: &Type) -> String {
    match ty {
        Type::Path { path, .. } => path
            .segments
            .last()
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        Type::SelfType { .. } => "Self".to_string(),
        // `impl Interface for i64` : les méthodes d'un type primitif sont
        // rangées sous son nom (`i64`, `f64`, `bool`, `char`, `string`, `str`)
        Type::Int { .. }
        | Type::Float { .. }
        | Type::Bool { .. }
        | Type::Char { .. }
        | Type::String { .. }
        | Type::Str { .. } => method_owner_key(&ty_of(ty)),
        _ => String::new(),
    }
}

/// Clé sous laquelle sont rangées les méthodes du type d'un receveur
/// (références et pointeurs traversés) : nom d'un struct/enum, ou nom d'un
/// type primitif. Vide si le type n'a pas de méthodes (tableau, `fn`…).
pub(crate) fn method_owner_key(ty: &Ty) -> String {
    match ty {
        Ty::Adt { name, .. } => name.clone(),
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => method_owner_key(inner),
        Ty::Int { signed, bits } => format!("{}{bits}", if *signed { "i" } else { "u" }),
        Ty::Float { bits } => format!("f{bits}"),
        Ty::Bool => "bool".to_string(),
        Ty::Char => "char".to_string(),
        Ty::String => "string".to_string(),
        // une vue `&str` appelle les méthodes de `string` (même disposition)
        Ty::Str => "string".to_string(),
        _ => String::new(),
    }
}

/// Environnement de types inférés : fonction → liaison → type.
/// Produit par `check_typed` pour être consommé par l'ownership et
/// le codegen ( MIR « léger » complété par les types statiques ).
pub type TypeEnv = HashMap<String, HashMap<String, Ty>>;

pub fn check(file: &AstFile, program: &Program) -> Vec<Diagnostic> {
    check_typed(file, program).0
}

/// `true` si `ty` contient `target` dans une position par valeur
/// (champ, payload, argument de générique, élément de tableau) sans
/// indirection `&`/`*const`/`Future` — un tel cycle donnerait un type
/// de taille infinie et ferait diverger le calcul de layout.
fn value_reaches(
    ty: &Ty,
    target: &Ty,
    program: &Program,
    visiting: &mut Vec<(String, Vec<Ty>)>,
) -> bool {
    match ty {
        Ty::Adt { name, args } => {
            if ty == target {
                return true;
            }
            if visiting.iter().any(|(n, a)| n == name && a == args) {
                return false;
            }
            visiting.push((name.clone(), args.clone()));
            let children: Vec<Ty> = if let Some(info) = program.structs.get(name) {
                info.fields
                    .iter()
                    .map(|(_, fty)| instantiate(fty, &info.type_params, args))
                    .collect()
            } else if let Some(info) = program.enums.get(name) {
                info.variants
                    .iter()
                    .flat_map(|(_, payloads)| payloads.iter())
                    .map(|pty| instantiate(pty, &info.type_params, args))
                    .collect()
            } else {
                Vec::new()
            };
            let found = children
                .iter()
                .any(|child| value_reaches(child, target, program, visiting));
            visiting.pop();
            found
        }
        Ty::Array { elem, .. } => value_reaches(elem, target, program, visiting),
        _ => false,
    }
}

/// Refuse les déclarations de struct/enum récursives par valeur :
/// `struct A { a: A }`, `enum E { N(E) }`, `struct W<T> { v: T }`
/// instancié en `W<W<…>>`… La récursion doit passer par une
/// indirection (`&`, `*const`, `Future`).
fn check_value_recursion(file: &AstFile, program: &Program, diagnostics: &mut Vec<Diagnostic>) {
    for item in &file.items {
        let (name, span, params, fields): (String, Span, Vec<String>, Vec<Ty>) = match item {
            TopLevelItem::Struct(decl) => {
                let params = crate::resolve::type_param_names(&decl.type_params);
                let fields = decl
                    .fields
                    .iter()
                    .map(|f| substitute_params(ty_of(&f.ty), &params))
                    .collect();
                (decl.name.name.clone(), decl.name.span, params, fields)
            }
            TopLevelItem::Enum(decl) => {
                let params = crate::resolve::type_param_names(&decl.type_params);
                let fields = decl
                    .variants
                    .iter()
                    .flat_map(|v| {
                        v.fields
                            .as_ref()
                            .map(|fs| {
                                fs.iter()
                                    .map(|t| substitute_params(ty_of(t), &params))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    })
                    .collect();
                (decl.name.name.clone(), decl.name.span, params, fields)
            }
            _ => continue,
        };
        let target = Ty::Adt {
            name: name.clone(),
            args: params.iter().map(|p| Ty::TypeParam(p.clone())).collect(),
        };
        let mut visiting = Vec::new();
        if fields
            .iter()
            .any(|f| value_reaches(f, &target, program, &mut visiting))
        {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    span,
                    format!(
                        "le type '{}' est récursif par valeur : taille infinie",
                        name
                    ),
                )
                .with_help(
                    "rendre la récursion indirecte via une référence, un pointeur brut ou un Future",
                ),
            );
        }
    }
}

/// Comme `check`, mais retourne aussi l'environnement de types des
/// liaisons locales et des paramètres de chaque fonction.
pub fn check_typed(file: &AstFile, program: &Program) -> (Vec<Diagnostic>, TypeEnv) {
    check_file(file, program, true)
}

/// Vérifications des seules déclarations (types récursifs, layout C,
/// `dyn` dans les champs, ABI C, conformité des `impl` d'interface,
/// signature de `drop`), sans les corps de fonctions : référence de
/// `selfhost/types.nx` (`nova decls`).
pub fn check_declarations(file: &AstFile, program: &Program) -> Vec<Diagnostic> {
    check_file(file, program, false).0
}

fn check_file(file: &AstFile, program: &Program, bodies: bool) -> (Vec<Diagnostic>, TypeEnv) {
    let mut diagnostics = Vec::new();
    check_value_recursion(file, program, &mut diagnostics);
    check_unknown_field_types(file, program, &mut diagnostics);
    check_unknown_bound_interfaces(file, program, &mut diagnostics);
    let mut env = TypeEnv::new();
    for item in &file.items {
        match item {
            TopLevelItem::Struct(structure)
                if structure.attributes.iter().any(|attribute| {
                    attribute.name.name == "repr"
                        && matches!(
                            attribute.args.as_slice(),
                            [crate::ast::AttributeArg::Identifier(identifier)]
                                if identifier.name == "C"
                        )
                }) =>
            {
                for field in &structure.fields {
                    let ty = ty_of(&field.ty);
                    if !abi_c_type_ok(&ty, false, false, program, &mut HashSet::new()) {
                        diagnostics.push(Diagnostic::new(
                            DiagnosticPhase::Semantic,
                            field.ty.span(),
                            format!(
                                "le type '{}' du champ n'est pas compatible avec le layout C",
                                ty.display()
                            ),
                        ));
                    }
                }
            }
            TopLevelItem::Struct(structure) => {
                for field in &structure.fields {
                    let fty = ty_of(&field.ty);
                    if let Some(problem) = dyn_problem(&fty, program) {
                        diagnostics.push(Diagnostic::new(
                            DiagnosticPhase::Semantic,
                            field.ty.span(),
                            problem,
                        ));
                    } else if unsized_by_value(&fty) {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticPhase::Semantic,
                                field.ty.span(),
                                format!("le type '{}' n'a pas de taille connue", fty.display()),
                            )
                            .with_help("un objet-interface se manipule derrière une référence : `&dyn I`, `&mut dyn I`"),
                        );
                    }
                }
            }
            TopLevelItem::Function(function) => {
                check_c_abi(function, None, program, &mut diagnostics);
                if let Some(body) = function.body.as_ref().filter(|_| bodies) {
                    let type_params = crate::resolve::type_param_names(&function.type_params);
                    check_function(
                        function,
                        None,
                        body,
                        program,
                        &mut diagnostics,
                        &mut env,
                        &function.name.name,
                        &type_params,
                        &crate::resolve::bounds_of(&function.type_params),
                        file.visible_interfaces.as_ref(),
                    );
                }
            }
            TopLevelItem::Impl(imp) => {
                let type_name = impl_type_name(&imp.ty);
                let impl_params = crate::resolve::type_param_names(&imp.type_params);
                // `impl<T> Box<T>` : self = Adt{Box, [TypeParam T]}
                let self_ty = substitute_params(ty_of(&imp.ty), &impl_params);
                if imp.interface.is_some() {
                    check_interface_impl(imp, program, &mut diagnostics);
                }
                let impl_bounds = crate::resolve::bounds_of(&imp.type_params);
                for method in &imp.methods {
                    check_c_abi(method, Some(&self_ty), program, &mut diagnostics);
                    if method.name.name == "drop" {
                        check_drop_signature(method, &mut diagnostics);
                    }
                    if let Some(body) = method.body.as_ref().filter(|_| bodies) {
                        let mut type_params = impl_params.clone();
                        type_params.extend(crate::resolve::type_param_names(&method.type_params));
                        check_function(
                            method,
                            Some(&self_ty),
                            body,
                            program,
                            &mut diagnostics,
                            &mut env,
                            &format!(
                                "{type_name}::{}",
                                crate::resolve::impl_method_slot(imp, &method.name.name)
                            ),
                            &type_params,
                            &impl_bounds
                                .iter()
                                .cloned()
                                .chain(crate::resolve::bounds_of(&method.type_params))
                                .collect::<Vec<_>>(),
                            file.visible_interfaces.as_ref(),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    (diagnostics, env)
}

/// Bornes de la fonction courante, indexées par paramètre ; les paramètres
/// de type cités dans les arguments de bornes deviennent `Ty::TypeParam`.
fn local_bounds(
    bounds: &[(String, Vec<crate::resolve::BoundRef>)],
    type_params: &[String],
) -> HashMap<String, Vec<crate::resolve::BoundRef>> {
    let mut out: HashMap<String, Vec<crate::resolve::BoundRef>> = HashMap::new();
    for (param, list) in bounds {
        for bound in list {
            out.entry(param.clone())
                .or_default()
                .push(crate::resolve::BoundRef {
                    interface: bound.interface.clone(),
                    args: bound
                        .args
                        .iter()
                        .map(|a| substitute_params(a.clone(), type_params))
                        .collect(),
                });
        }
    }
    out
}

/// Le type `ty` implémente-t-il `interface<args>` ? Un paramètre de type
/// opaque (`T` dans un corps générique) le fait si une de ses bornes le dit ;
/// un type concret, si une `impl` correspond et que ses propres bornes sont
/// elles-mêmes satisfaites (`impl<T: Show> Show for Vec<T>`).
/// Interface marqueur des types transférables entre threads.
pub(crate) const SEND_INTERFACE: &str = "std::threading::Send";

/// Aide du diagnostic « n'implémente pas l'interface » : `Send` se vérifie
/// sur la structure du type, il n'y a pas d'`impl` à écrire.
fn implements_help(interface: &str) -> &'static str {
    if interface == SEND_INTERFACE {
        "Send est vérifié sur la structure du type : aucune référence ne doit y apparaître (passer une valeur possédée, ou partager par `Shared<T>`)"
    } else {
        "écrire `impl Interface for Type { … }`"
    }
}

/// Type sans référence à aucun niveau (champs, payloads, arguments de type,
/// pointés des pointeurs bruts) ni objet-interface : il peut passer d'un
/// thread à un autre sans qu'un emprunt survive à son référent. Un paramètre
/// de type, à n'importe quel niveau (`Job<S>`), l'est s'il porte la borne
/// `Send` dans `local`.
pub(crate) fn sendable(
    ty: &Ty,
    program: &Program,
    local: &HashMap<String, Vec<crate::resolve::BoundRef>>,
    visiting: &mut HashSet<String>,
) -> bool {
    match ty {
        Ty::Ref { .. } | Ty::Dyn { .. } | Ty::Error | Ty::SelfT => false,
        Ty::TypeParam(name) => local
            .get(name)
            .is_some_and(|bounds| bounds.iter().any(|b| b.interface == SEND_INTERFACE)),
        Ty::RawPtr { inner, .. } | Ty::Array { elem: inner, .. } | Ty::Future(inner) => {
            sendable(inner, program, local, visiting)
        }
        Ty::Adt { name, args } => {
            if !args.iter().all(|a| sendable(a, program, local, visiting)) {
                return false;
            }
            if !visiting.insert(name.clone()) {
                return true;
            }
            let at = |field: &Ty, params: &[String]| {
                instantiate(&substitute_params(field.clone(), params), params, args)
            };
            let ok = match (program.structs.get(name), program.enums.get(name)) {
                (Some(info), _) => info
                    .fields
                    .iter()
                    .all(|(_, f)| sendable(&at(f, &info.type_params), program, local, visiting)),
                (None, Some(info)) => info.variants.iter().all(|(_, fields)| {
                    fields
                        .iter()
                        .all(|f| sendable(&at(f, &info.type_params), program, local, visiting))
                }),
                (None, None) => true,
            };
            visiting.remove(name);
            ok
        }
        _ => true,
    }
}

pub(crate) fn type_implements(
    program: &Program,
    local: &HashMap<String, Vec<crate::resolve::BoundRef>>,
    ty: &Ty,
    interface: &str,
    args: &[Ty],
    depth: usize,
) -> bool {
    if depth > 8 || ty_has_error(ty) {
        return depth <= 8;
    }
    if let Ty::TypeParam(name) = ty {
        return local.get(name).is_some_and(|bounds| {
            bounds
                .iter()
                .any(|b| b.interface == interface && (args.is_empty() || b.args == args))
        });
    }
    // marqueur structurel : aucun `impl`, satisfait par tout type sans
    // référence (nova.md §23.16)
    if interface == SEND_INTERFACE {
        return sendable(ty, program, local, &mut HashSet::new());
    }
    for imp in &program.impls {
        if imp.interface != interface {
            continue;
        }
        let target = substitute_params(imp.target.clone(), &imp.impl_params);
        let mut bound: HashMap<String, Ty> = HashMap::new();
        collect_type_params(&target, ty, &mut bound);
        let fixed: Vec<Ty> = imp
            .impl_params
            .iter()
            .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
            .collect();
        if instantiate(&target, &imp.impl_params, &fixed) != *ty {
            continue;
        }
        let interface_args: Vec<Ty> = imp
            .interface_args
            .iter()
            .map(|a| {
                instantiate(
                    &substitute_params(a.clone(), &imp.impl_params),
                    &imp.impl_params,
                    &fixed,
                )
            })
            .collect();
        if !args.is_empty() && interface_args != args {
            continue;
        }
        let bounds_hold = imp.bounds.iter().all(|(param, list)| {
            let Some(index) = imp.impl_params.iter().position(|p| p == param) else {
                return true;
            };
            list.iter().all(|b| {
                let bargs: Vec<Ty> = b
                    .args
                    .iter()
                    .map(|a| {
                        instantiate(
                            &substitute_params(a.clone(), &imp.impl_params),
                            &imp.impl_params,
                            &fixed,
                        )
                    })
                    .collect();
                type_implements(
                    program,
                    local,
                    &fixed[index],
                    &b.interface,
                    &bargs,
                    depth + 1,
                )
            })
        });
        if bounds_hold {
            return true;
        }
    }
    false
}

/// Arguments d'interface sous lesquels `ty` implémente `interface`, quand ils
/// sont univoques : un seul `impl` convient (ou une seule borne pour un
/// paramètre de type). Sert à inférer `A` dans `fn f<I: Iterator<A>, A>(it: I)`
/// à partir de l'argument `it` (nova.md §23.47).
pub(crate) fn implemented_interface_args(
    program: &Program,
    local: &HashMap<String, Vec<crate::resolve::BoundRef>>,
    ty: &Ty,
    interface: &str,
    depth: usize,
) -> Option<Vec<Ty>> {
    if depth > 8 || ty_has_error(ty) {
        return None;
    }
    let mut found: Vec<Vec<Ty>> = Vec::new();
    if let Ty::TypeParam(name) = ty {
        for bound in local.get(name)?.iter().filter(|b| b.interface == interface) {
            if !found.contains(&bound.args) {
                found.push(bound.args.clone());
            }
        }
    } else {
        for imp in &program.impls {
            if imp.interface != interface {
                continue;
            }
            let target = substitute_params(imp.target.clone(), &imp.impl_params);
            let mut bound: HashMap<String, Ty> = HashMap::new();
            collect_type_params(&target, ty, &mut bound);
            let fixed: Vec<Ty> = imp
                .impl_params
                .iter()
                .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
                .collect();
            if instantiate(&target, &imp.impl_params, &fixed) != *ty {
                continue;
            }
            let interface_args: Vec<Ty> = imp
                .interface_args
                .iter()
                .map(|a| {
                    instantiate(
                        &substitute_params(a.clone(), &imp.impl_params),
                        &imp.impl_params,
                        &fixed,
                    )
                })
                .collect();
            let bounds_hold = imp.bounds.iter().all(|(param, list)| {
                let Some(index) = imp.impl_params.iter().position(|p| p == param) else {
                    return true;
                };
                list.iter().all(|b| {
                    let bargs: Vec<Ty> = b
                        .args
                        .iter()
                        .map(|a| {
                            instantiate(
                                &substitute_params(a.clone(), &imp.impl_params),
                                &imp.impl_params,
                                &fixed,
                            )
                        })
                        .collect();
                    type_implements(
                        program,
                        local,
                        &fixed[index],
                        &b.interface,
                        &bargs,
                        depth + 1,
                    )
                })
            });
            if bounds_hold && !found.contains(&interface_args) {
                found.push(interface_args);
            }
        }
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// `impl Interface<A> for Type { … }` : l'interface existe, chaque méthode
/// requise est là avec la signature attendue (`Self` = le type implémenté),
/// et aucune méthode étrangère n'est ajoutée.
fn check_interface_impl(
    imp: &crate::ast::ImplDecl,
    program: &Program,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(interface_ty) = &imp.interface else {
        return;
    };
    let Some(bound) = crate::resolve::bound_ref_of(interface_ty) else {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            interface_ty.span(),
            "une interface attendue après `impl`",
        ));
        return;
    };
    let Some(info) = program.interfaces.get(&bound.interface) else {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticPhase::Semantic,
                interface_ty.span(),
                format!("interface '{}' inconnue", bound.interface),
            )
            .with_help("déclarer `interface Nom { … }` ou l'importer avec `use`"),
        );
        return;
    };
    if bound.args.len() != info.type_params.len() {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            interface_ty.span(),
            format!(
                "l'interface '{}' attend {} argument(s) de type, {} fourni(s)",
                info.name,
                info.type_params.len(),
                bound.args.len()
            ),
        ));
        return;
    }
    let target = ty_of(&imp.ty);
    let target_display = target.display();
    for (name, isig, has_default) in &info.methods {
        let Some(method) = imp.methods.iter().find(|m| &m.name.name == name) else {
            if !*has_default {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticPhase::Semantic,
                        imp.ty.span(),
                        format!(
                            "l'impl de '{}' pour '{target_display}' n'a pas la méthode requise '{name}'",
                            info.name
                        ),
                    )
                    .with_help(format!("ajouter `fn {name}(…)` à cet `impl`")),
                );
            }
            continue;
        };
        check_interface_method(info, &bound.args, &target, isig, method, diagnostics);
    }
    for method in &imp.methods {
        if !info
            .methods
            .iter()
            .any(|(name, _, _)| name == &method.name.name)
        {
            diagnostics.push(Diagnostic::new(
                DiagnosticPhase::Semantic,
                method.name.span,
                format!(
                    "la méthode '{}' n'appartient pas à l'interface '{}'",
                    method.name.name, info.name
                ),
            ));
        }
    }
}

/// Compare la méthode de l'`impl` à celle de l'interface, `Self` remplacé par
/// le type implémenté et les paramètres de l'interface par les arguments de
/// l'`impl`.
fn check_interface_method(
    info: &crate::resolve::InterfaceInfo,
    interface_args: &[Ty],
    target: &Ty,
    isig: &crate::resolve::FnSig,
    method: &FunctionDecl,
    diagnostics: &mut Vec<Diagnostic>,
) {
    // paramètres de type PROPRES à la méthode : renommés position par position
    let own: Vec<String> = crate::resolve::type_param_names(&method.type_params);
    let own_tys: Vec<Ty> = own
        .iter()
        .map(|name| Ty::Adt {
            name: name.clone(),
            args: Vec::new(),
        })
        .collect();
    // Les paramètres de l'interface et ceux de la méthode sont remplacés d'un
    // seul passage, puis `Self` : substituer `Self` d'abord (ou en deux passes)
    // ferait capturer par l'argument de l'interface un paramètre de même nom
    // de l'`impl` (`impl<T> Iterator<&T> for VecIter<T>` : `Self` = `VecIter<T>`
    // ne doit pas devenir `VecIter<&T>`).
    let all_params: Vec<String> = info
        .type_params
        .iter()
        .chain(isig.type_params.iter())
        .cloned()
        .collect();
    let all_args: Vec<Ty> = interface_args
        .iter()
        .chain(own_tys.iter())
        .cloned()
        .collect();
    let expect = |ty: &Ty| -> Ty {
        let ty = instantiate(ty, &all_params, &all_args);
        substitute_self(ty, Some(target))
    };
    let mut problems: Vec<String> = Vec::new();
    if own.len() != isig.type_params.len() {
        problems.push(format!(
            "{} paramètre(s) de type propre(s) attendu(s), {} déclaré(s)",
            isig.type_params.len(),
            own.len()
        ));
    }
    let receiver = method.params.iter().find_map(|p| match &p.kind {
        ParamKind::Receiver(r) => Some(match r.kind {
            crate::ast::ReceiverKind::Value => None,
            crate::ast::ReceiverKind::Ref { mutable } => Some(mutable),
        }),
        ParamKind::Named { .. } => None,
    });
    let has_receiver = receiver.is_some();
    let expects_receiver = !isig.is_static;
    if has_receiver != expects_receiver || receiver.flatten() != isig.self_ref {
        let show = |r: Option<Option<bool>>| match r {
            None => "sans receveur".to_string(),
            Some(None) => "`self`".to_string(),
            Some(Some(false)) => "`&self`".to_string(),
            Some(Some(true)) => "`&mut self`".to_string(),
        };
        problems.push(format!(
            "receveur {} attendu, {} déclaré",
            show(Some(isig.self_ref)),
            show(if has_receiver {
                Some(receiver.flatten())
            } else {
                None
            })
        ));
    }
    let actual_params: Vec<Ty> = method
        .params
        .iter()
        .filter_map(|p| match &p.kind {
            ParamKind::Named { ty, .. } => Some(substitute_self(ty_of(ty), Some(target))),
            ParamKind::Receiver(_) => None,
        })
        .collect();
    if actual_params.len() != isig.params.len() {
        problems.push(format!(
            "{} paramètre(s) attendu(s), {} déclaré(s)",
            isig.params.len(),
            actual_params.len()
        ));
    } else {
        for (index, (actual, expected)) in actual_params.iter().zip(isig.params.iter()).enumerate()
        {
            let expected = expect(expected);
            if *actual != expected {
                problems.push(format!(
                    "paramètre {} : '{}' attendu, '{}' déclaré",
                    index + 1,
                    expected.display(),
                    actual.display()
                ));
            }
        }
    }
    let actual_ret = method
        .return_type
        .as_ref()
        .map(|t| substitute_self(ty_of(t), Some(target)))
        .unwrap_or(Ty::Void);
    let expected_ret = expect(&isig.ret);
    if actual_ret != expected_ret {
        problems.push(format!(
            "retour '{}' attendu, '{}' déclaré",
            expected_ret.display(),
            actual_ret.display()
        ));
    }
    if method.is_async != isig.is_async {
        problems.push("`async` ne correspond pas à l'interface".to_string());
    }
    if !problems.is_empty() {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticPhase::Semantic,
                method.name.span,
                format!(
                    "la méthode '{}' ne respecte pas l'interface '{}' : {}",
                    method.name.name,
                    info.name,
                    problems.join(" ; ")
                ),
            )
            .with_help("reprendre la signature de l'interface (`Self` = le type implémenté)"),
        );
    }
}

/// Le destructeur automatique `drop` doit avoir la signature
/// `fn drop(&mut self) -> void`, sans paramètre supplémentaire ni
/// paramètre de type propre (spec 22.6).
fn check_drop_signature(method: &FunctionDecl, diagnostics: &mut Vec<Diagnostic>) {
    let ok_receiver = matches!(
        method.params.first(),
        Some(crate::ast::Param {
            kind: ParamKind::Receiver(receiver),
            ..
        }) if receiver.kind == crate::ast::ReceiverKind::Ref { mutable: true }
    );
    let ok_ret = method
        .return_type
        .as_ref()
        .map(|t| ty_of(t) == Ty::Void)
        .unwrap_or(true);
    let ok_shape = method.params.len() == 1 && method.type_params.is_empty();
    if !(ok_receiver && ok_ret && ok_shape) {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticPhase::Semantic,
                method.name.span,
                "signature de 'drop' invalide",
            )
            .with_help("déclarer 'fn drop(&mut self) -> void' sans paramètre supplémentaire"),
        );
    }
}

/// @extern/@export : la signature doit être compatible ABI C — scalaires,
/// pointeurs et structures non génériques explicitement marquées @repr(C).
/// Appelée pour toutes les fonctions C même sans corps.
fn abi_c_type_ok(
    ty: &Ty,
    allow_void: bool,
    indirect: bool,
    program: &Program,
    visiting: &mut HashSet<String>,
) -> bool {
    match ty {
        Ty::Void => allow_void,
        Ty::Bool | Ty::Float { .. } => true,
        Ty::Int { bits, .. } => matches!(bits, 8 | 16 | 32 | 64),
        Ty::RawPtr { inner, .. } => abi_c_type_ok(inner, true, true, program, visiting),
        Ty::Adt { name, args } => {
            if visiting.contains(name) {
                return indirect;
            }
            let Some(info) = program.structs.get(name) else {
                return false;
            };
            if !info.repr_c || !info.type_params.is_empty() || !args.is_empty() {
                return false;
            }
            visiting.insert(name.clone());
            let fields_compatible = info
                .fields
                .iter()
                .all(|(_, field_ty)| abi_c_type_ok(field_ty, false, false, program, visiting));
            visiting.remove(name);
            fields_compatible
        }
        // rappel C : `extern fn(A) -> R` à composantes compatibles ; un
        // `fn(..)` NOVA (slot d'exception caché) reste refusé
        Ty::FnPtr {
            params,
            ret,
            c_abi: true,
        } => {
            params
                .iter()
                .all(|p| abi_c_type_ok(p, false, false, program, visiting))
                && abi_c_type_ok(ret, true, false, program, visiting)
        }
        _ => false,
    }
}

fn check_c_abi(
    function: &crate::ast::FunctionDecl,
    self_ty: Option<&Ty>,
    program: &Program,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let is_c = function
        .attributes
        .iter()
        .any(|a| a.name.name == "extern" || a.name.name == "export");
    if !is_c {
        return;
    }
    fn abi_param_ok(t: &Ty, program: &Program) -> bool {
        match t {
            Ty::Void => false,
            _ => abi_c_type_ok(t, false, false, program, &mut HashSet::new()),
        }
    }
    for param in &function.params {
        if let ParamKind::Named { ty, .. } = &param.kind {
            let pty = substitute_self(ty_of(ty), self_ty);
            if !abi_param_ok(&pty, program) {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticPhase::Semantic,
                        param.span,
                        "type de paramètre non compatible ABI C",
                    )
                    .with_help(
                        "utiliser des scalaires C, des pointeurs ou des structures @repr(C)",
                    ),
                );
            }
        }
    }
    if let Some(rt) = &function.return_type {
        let return_ty = substitute_self(ty_of(rt), self_ty);
        if !abi_c_type_ok(&return_ty, true, false, program, &mut HashSet::new()) {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    rt.span(),
                    "type de retour non compatible ABI C",
                )
                .with_help("@extern/@export n'acceptent que scalaires, pointeurs et void"),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_function(
    function: &FunctionDecl,
    self_ty: Option<&Ty>,
    body: &crate::ast::Block,
    program: &Program,
    diagnostics: &mut Vec<Diagnostic>,
    env: &mut TypeEnv,
    env_key: &str,
    type_params: &[String],
    bounds: &[(String, Vec<crate::resolve::BoundRef>)],
    visible: Option<&HashSet<String>>,
) {
    let mut checker = FnChecker {
        program,
        diagnostics: Vec::new(),
        scopes: vec![HashMap::new()],
        recorded: HashMap::new(),
        ret_ty: function
            .return_type
            .as_ref()
            .map(|t| substitute_params(substitute_self(ty_of(t), self_ty), type_params))
            .unwrap_or(Ty::Void),
        is_async: function.is_async,
        in_unsafe: if function.is_unsafe { 1 } else { 0 },
        type_params: type_params.to_vec(),
        callee_span: None,
        bounds: local_bounds(bounds, type_params),
        visible,
        literal_defaulted: HashMap::new(),
        defaulted_uses: Vec::new(),
        ref_rooted: HashSet::new(),
    };
    if let Some(return_type) = &function.return_type {
        let rty = checker.ret_ty.clone();
        if !checker.check_sized(&rty, return_type.span()) {
            checker.ret_ty = Ty::Error;
        }
    }
    // paramètres
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(receiver) => {
                let inner = self_ty.cloned().unwrap_or(Ty::Error);
                let ty = match receiver.kind {
                    crate::ast::ReceiverKind::Value => inner,
                    crate::ast::ReceiverKind::Ref { mutable } => Ty::Ref {
                        mutable,
                        inner: Box::new(inner),
                    },
                };
                checker.scopes[0].insert(
                    "self".to_string(),
                    Binding {
                        ty: ty.clone(),
                        is_param: true,
                    },
                );
                checker.recorded.insert("self".to_string(), ty);
            }
            ParamKind::Named { name, ty } => {
                let mut pty = substitute_params(substitute_self(ty_of(ty), self_ty), type_params);
                if !checker.check_sized(&pty, ty.span()) {
                    pty = Ty::Error;
                }
                checker.scopes[0].insert(
                    name.name.clone(),
                    Binding {
                        ty: pty.clone(),
                        is_param: true,
                    },
                );
                checker.recorded.insert(name.name.clone(), pty);
            }
        }
    }
    let has_nontransferable_capture = function.params.iter().any(|param| {
        let ty = match &param.kind {
            ParamKind::Receiver(receiver) => {
                let inner = self_ty.cloned().unwrap_or(Ty::Error);
                match receiver.kind {
                    crate::ast::ReceiverKind::Value => inner,
                    crate::ast::ReceiverKind::Ref { mutable } => Ty::Ref {
                        mutable,
                        inner: Box::new(inner),
                    },
                }
            }
            ParamKind::Named { ty, .. } => substitute_self(ty_of(ty), self_ty),
        };
        contains_async_borrow(&ty, program, &mut HashSet::new())
    });
    if function.is_async
        && (has_nontransferable_capture
            || contains_async_borrow(&checker.ret_ty, program, &mut HashSet::new()))
    {
        checker.diagnostic(
            function.name.span,
            "les fonctions async ne peuvent pas capturer ou retourner des valeurs non transférables",
            Some("utiliser des valeurs propriétaires sans références ni pointeurs bruts"),
        );
    }
    checker.block(body);
    // Le corps retourne directement T, même si l'appel async expose Future<T>.
    let expected_ret = checker.ret_ty.clone();
    if !expected_ret.is_void() && !block_guarantees_return(body, program) {
        checker.diagnostic(
            function.name.span,
            format!(
                "la fonction '{}' peut se terminer sans retourner de valeur",
                function.name.name
            ),
            Some("retourner une valeur sur tous les chemins"),
        );
    }
    diagnostics.extend(checker.diagnostics);
    env.insert(env_key.to_string(), checker.recorded);
    let _ = expected_ret;
}

fn contains_async_borrow(ty: &Ty, program: &Program, visiting: &mut HashSet<String>) -> bool {
    match ty {
        Ty::Ref { .. } | Ty::RawPtr { .. } | Ty::Str | Ty::TypeParam(_) | Ty::Future(_) => true,
        Ty::Array { elem, .. } => contains_async_borrow(elem, program, visiting),
        Ty::Adt { name, args } => {
            if args
                .iter()
                .any(|arg| contains_async_borrow(arg, program, visiting))
            {
                return true;
            }
            if !visiting.insert(name.clone()) {
                return false;
            }
            let parameters = program
                .structs
                .get(name)
                .map(|info| info.type_params.as_slice())
                .or_else(|| {
                    program
                        .enums
                        .get(name)
                        .map(|info| info.type_params.as_slice())
                })
                .unwrap_or_default();
            let substitutions = parameters
                .iter()
                .cloned()
                .zip(args.iter().cloned())
                .collect::<HashMap<_, _>>();
            let fields = if let Some(info) = program.structs.get(name) {
                info.fields
                    .iter()
                    .map(|(_, ty)| substitute_type_params(ty, &substitutions))
                    .collect::<Vec<_>>()
            } else if let Some(info) = program.enums.get(name) {
                info.variants
                    .iter()
                    .flat_map(|(_, types)| types)
                    .map(|ty| substitute_type_params(ty, &substitutions))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let contains = fields
                .iter()
                .any(|field| contains_async_borrow(field, program, visiting));
            visiting.remove(name);
            contains
        }
        _ => false,
    }
}

fn substitute_type_params(ty: &Ty, substitutions: &HashMap<String, Ty>) -> Ty {
    match ty {
        Ty::TypeParam(name) => substitutions
            .get(name)
            .cloned()
            .unwrap_or_else(|| ty.clone()),
        Ty::Ref { mutable, inner } => Ty::Ref {
            mutable: *mutable,
            inner: Box::new(substitute_type_params(inner, substitutions)),
        },
        Ty::RawPtr { mutable, inner } => Ty::RawPtr {
            mutable: *mutable,
            inner: Box::new(substitute_type_params(inner, substitutions)),
        },
        Ty::Array { elem, len } => Ty::Array {
            elem: Box::new(substitute_type_params(elem, substitutions)),
            len: *len,
        },
        Ty::Adt { name, args } => Ty::Adt {
            name: name.clone(),
            args: args
                .iter()
                .map(|arg| substitute_type_params(arg, substitutions))
                .collect(),
        },
        Ty::Future(inner) => Ty::Future(Box::new(substitute_type_params(inner, substitutions))),
        _ => ty.clone(),
    }
}

pub(crate) fn substitute_self(ty: Ty, self_ty: Option<&Ty>) -> Ty {
    match (ty, self_ty) {
        (Ty::SelfT, Some(t)) => t.clone(),
        (Ty::Ref { mutable, inner }, Some(_)) => Ty::Ref {
            mutable,
            inner: Box::new(substitute_self(*inner, self_ty)),
        },
        (Ty::Array { elem, len }, Some(_)) => Ty::Array {
            elem: Box::new(substitute_self(*elem, self_ty)),
            len,
        },
        (Ty::Adt { name, args }, Some(_)) => Ty::Adt {
            name,
            args: args
                .into_iter()
                .map(|a| substitute_self(a, self_ty))
                .collect(),
        },
        (Ty::Future(inner), Some(_)) => Ty::Future(Box::new(substitute_self(*inner, self_ty))),
        (Ty::RawPtr { mutable, inner }, Some(_)) => Ty::RawPtr {
            mutable,
            inner: Box::new(substitute_self(*inner, self_ty)),
        },
        (Ty::FnPtr { params, ret, c_abi }, Some(_)) => Ty::FnPtr {
            params: params
                .into_iter()
                .map(|p| substitute_self(p, self_ty))
                .collect(),
            ret: Box::new(substitute_self(*ret, self_ty)),
            c_abi,
        },
        (other, _) => other,
    }
}

impl<'a> FnChecker<'a> {
    fn diagnostic(&mut self, span: Span, cause: impl Into<String>, help: Option<&str>) {
        let mut d = Diagnostic::new(DiagnosticPhase::Semantic, span, cause);
        if let Some(h) = help {
            d = d.with_help(h);
        }
        self.diagnostics.push(d);
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    /// Emplacement (liaison, champ, indice, déréférencement) plutôt que
    /// valeur temporaire.
    fn is_place(&self, expr: &Expr) -> bool {
        is_place_expr_with(expr, &|name| self.lookup(name).is_some())
    }

    /// `f().a.b` où `f()` rend une référence : emplacement `(*f()).a.b`, que
    /// l'appel de méthode emprunte sur place (sans copie ni destruction).
    fn is_ref_rooted_place(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => {
                self.ref_rooted.contains(&(expr.span.start, expr.span.end))
                    || self.is_ref_rooted_place(base)
            }
            ExprKind::Paren(inner) => self.is_ref_rooted_place(inner),
            _ => false,
        }
    }

    fn declare(&mut self, name: &str, span: Span, ty: Ty) {
        // un paramètre ou une déclaration du même bloc ne peut être masqué
        if self
            .scopes
            .iter()
            .any(|s| s.get(name).is_some_and(|b| b.is_param))
        {
            self.diagnostic(
                span,
                format!("la déclaration '{name}' masque un paramètre"),
                None,
            );
            return;
        }
        if let Some(scope) = self.scopes.last_mut() {
            if scope.contains_key(name) {
                self.diagnostic(
                    span,
                    format!("déclaration en double de '{name}' dans ce bloc"),
                    None,
                );
                return;
            }
            scope.insert(
                name.to_string(),
                Binding {
                    ty: ty.clone(),
                    is_param: false,
                },
            );
            self.recorded.insert(name.to_string(), ty);
        }
    }

    fn with_scope(&mut self, f: impl FnOnce(&mut Self)) {
        self.scopes.push(HashMap::new());
        f(self);
        self.scopes.pop();
    }

    fn try_as_ty(&mut self, args: &[Expr], type_args: &[TypeArg], span: Span) -> Ty {
        if args.len() != 1 {
            self.diagnostic(span, "try_as attend exactement 1 argument", None);
            return Ty::Error;
        }
        let Some(TypeArg::Type(target_ty)) = type_args.first() else {
            self.diagnostic(
                span,
                "try_as exige un argument de type explicite",
                Some("exemple : try_as<u8>(value)"),
            );
            return Ty::Error;
        };
        let target = substitute_params(ty_of(target_ty), &self.type_params);
        let vty = self.infer(&args[0], Some(&target));
        // entier → `char` : valide si c'est une valeur scalaire Unicode
        if matches!(target, Ty::Char) && matches!(vty, Ty::Int { bits, .. } if bits <= 64) {
            return Ty::Adt {
                name: "Result".to_string(),
                args: vec![
                    target,
                    Ty::Adt {
                        name: "ConversionError".to_string(),
                        args: Vec::new(),
                    },
                ],
            };
        }
        if !(vty.is_numeric() && target.is_numeric()) {
            self.diagnostic(
                span,
                format!(
                    "try_as exige une conversion numérique, reçu '{}' -> '{}'",
                    vty.display(),
                    target.display()
                ),
                None,
            );
            return Ty::Error;
        }
        let supported = match (&vty, &target) {
            (Ty::Int { bits: sb, .. }, Ty::Int { bits: db, .. }) => *sb <= 128 && *db <= 128,
            (Ty::Int { bits: sb, .. }, Ty::Float { .. }) => *sb <= 128,
            (Ty::Float { .. }, Ty::Int { bits: db, .. }) => *db <= 128,
            (Ty::Float { .. }, Ty::Float { .. }) => true,
            _ => false,
        };
        if !supported {
            self.diagnostic(
                span,
                format!(
                    "try_as conversion numérique non supportée pour l'instant : '{}' -> '{}'",
                    vty.display(),
                    target.display()
                ),
                None,
            );
            return Ty::Error;
        }
        Ty::Adt {
            name: "Result".to_string(),
            args: vec![
                target,
                Ty::Adt {
                    name: "ConversionError".to_string(),
                    args: Vec::new(),
                },
            ],
        }
    }

    // ----- blocs et instructions -----

    fn block(&mut self, block: &crate::ast::Block) {
        self.with_scope(|this| {
            for stmt in &block.statements {
                this.stmt(stmt);
            }
        });
    }

    fn stmt(&mut self, stmt: &crate::ast::Statement) {
        match &stmt.kind {
            StatementKind::Let {
                mutable: _,
                name,
                ty,
                value,
            } => {
                self.let_stmt(name, ty.as_ref(), value);
            }
            StatementKind::Assignment { target, value, .. } => {
                let target_ty = self.infer_place(target);
                self.check_deref_assign(target);
                let value_ty = self.infer(value, Some(&target_ty));
                self.unify(value.span, &value_ty, &target_ty, "affectation");
            }
            StatementKind::Expr(expr) => {
                self.infer(expr, None);
            }
            StatementKind::Return { value } => {
                self.return_stmt(value.as_ref(), stmt.span);
            }
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let cty = self.infer(condition, Some(&Ty::Bool));
                self.unify(condition.span, &cty, &Ty::Bool, "condition");
                self.block(then_branch);
                match else_branch {
                    Some(crate::ast::ElseBranch::Block(b)) => self.block(b),
                    Some(crate::ast::ElseBranch::If(nested)) => self.stmt(nested),
                    None => {}
                }
            }
            StatementKind::While { condition, body } => {
                let cty = self.infer(condition, Some(&Ty::Bool));
                self.unify(condition.span, &cty, &Ty::Bool, "condition");
                self.block(body);
            }
            StatementKind::For {
                name,
                iterable,
                end,
                body,
            } => {
                // `0..n` avec `n: i64` : un début littéral sans suffixe prend le
                // type de la fin, et non `i32` par défaut
                let (ity, ety) =
                    if is_untyped_numeric_literal(iterable) && !is_untyped_numeric_literal(end) {
                        let ety = self.infer(end, None);
                        let ity = self.infer(iterable, Some(&ety));
                        (ity, ety)
                    } else {
                        let ity = self.infer(iterable, None);
                        let ety = self.infer(end, Some(&ity));
                        (ity, ety)
                    };
                if !ity.is_int() || ity != ety {
                    self.diagnostic(
                        stmt.span,
                        "une boucle for exige deux bornes du même type entier",
                        None,
                    );
                }
                self.with_scope(|this| {
                    this.declare(&name.name, name.span, ity);
                    this.block(body);
                });
            }
            StatementKind::Match { scrutinee, arms } => {
                let sty = self.infer(scrutinee, None);
                self.check_match(&sty, arms, stmt.span);
            }
            StatementKind::Try { body, handlers } => {
                self.try_stmt(body, handlers);
            }
            StatementKind::Raise { value } => {
                self.raise_stmt(value);
            }
            StatementKind::Break | StatementKind::Continue => {}
            StatementKind::UnsafeBlock(block) => {
                self.in_unsafe += 1;
                self.block(block);
                self.in_unsafe -= 1;
            }
        }
    }

    /// Instruction `let` : type annoncé (ou inféré), adoption des littéraux,
    /// coercion `dyn` enregistrée, puis déclaration de la liaison.
    fn let_stmt(&mut self, name: &crate::ast::Identifier, ty: Option<&Type>, value: &Expr) {
        let mut expected = ty.map(|t| substitute_params(ty_of(t), &self.type_params));
        if let (Some(e), Some(t)) = (&expected, ty) {
            if !self.check_sized(e, t.span()) {
                expected = Some(Ty::Error);
            }
        }
        let value_ty = self.infer(value, expected.as_ref());
        let final_ty = match (&expected, value_ty) {
            (Some(e), _) if numeric_literal_adopts(value, e) => e.clone(),
            (Some(e), v) if *e == v || v.is_error() || e.is_error() => e.clone(),
            (Some(e), v) => {
                this_type_mismatch(self, value.span, &v, e);
                // coercion `&T → &dyn I` acceptée : la liaison a le type attendu
                if self.recorded.contains_key(&coerce_key(value.span)) {
                    e.clone()
                } else {
                    v
                }
            }
            (None, v) => {
                if is_unsuffixed_numeric_literal(value) {
                    self.literal_defaulted.insert(name.name.clone(), v.clone());
                } else {
                    self.literal_defaulted.remove(&name.name);
                }
                v
            }
        };
        self.declare(&name.name, name.span, final_ty);
    }

    /// Instruction `return` : valeur confrontée au type de retour, ou absence
    /// de valeur dans une fonction void.
    fn return_stmt(&mut self, value: Option<&Expr>, span: Span) {
        let inner_ret = self.ret_ty.clone();
        match value {
            Some(v) => {
                if inner_ret.is_void() {
                    self.diagnostic(v.span, "valeur retournée dans une fonction void", None);
                } else {
                    let vty = self.infer(v, Some(&inner_ret));
                    self.unify(v.span, &vty, &inner_ret, "retour");
                }
            }
            None => {
                if !inner_ret.is_void() {
                    self.diagnostic(span, "return sans valeur dans une fonction non void", None);
                }
            }
        }
    }

    /// Instruction `try` : corps puis chaque gestionnaire `except` dans sa portée,
    /// avec la liaison de l'exception déclarée au type du gestionnaire.
    fn try_stmt(&mut self, body: &crate::ast::Block, handlers: &[crate::ast::ExceptClause]) {
        self.block(body);
        for handler in handlers {
            self.with_scope(|this| {
                if let Some(ty) = &handler.ty {
                    let hty =
                        substitute_params(substitute_self(ty_of(ty), None), &this.type_params);
                    if let Some(name) = unknown_type_name(&hty, this.program, &[]) {
                        this.diagnostics
                            .push(unknown_type_diagnostic(&name, ty.span()));
                    } else if hty.is_void() || hty.is_error() {
                        this.diagnostic(handler.span, "type d'exception invalide", None);
                    }
                    if let Some(binding) = &handler.binding {
                        this.declare(&binding.name, binding.span, hty);
                    }
                }
                this.block(&handler.body);
            });
        }
    }

    /// Instruction `raise` : charge utile scalaire non void, transférable en async.
    fn raise_stmt(&mut self, value: &Expr) {
        let vty = self.infer(value, None);
        if vty.is_void() || vty.is_error() {
            self.diagnostic(value.span, "raise exige une valeur non void", None);
        } else if !vty.is_scalar() {
            self.diagnostic(
                value.span,
                format!("raise exige un type scalaire, reçu '{}'", vty.display()),
                Some("les exceptions sont transportées par une charge utile i64"),
            );
        }
        if self.is_async && contains_async_borrow(&vty, self.program, &mut HashSet::new()) {
            self.diagnostic(
                value.span,
                "une exception levée par une fonction async doit être transférable",
                Some("lever une valeur possédée sans référence ni pointeur brut"),
            );
        }
    }

    // ----- expressions -----

    fn infer(&mut self, expr: &Expr, expected: Option<&Ty>) -> Ty {
        match &expr.kind {
            ExprKind::Literal(lit) => self.literal_ty(lit, expected),
            ExprKind::Path(path) => self.path_ty(path, expr.span, expected),
            ExprKind::Call {
                callee,
                args,
                type_args,
            } => {
                if let ExprKind::Path(path) = &callee.kind {
                    if path.segments.len() == 1
                        && path.segments[0].name == "try_as"
                        && !self.program.functions.contains_key("try_as")
                    {
                        return self.try_as_ty(args, type_args, expr.span);
                    }
                }
                // `generic_sig_call` lit `callee_span` avant d'analyser les
                // arguments : les appels imbriqués restaurent la valeur.
                let outer = self.callee_span.replace(callee.span);
                let ty = self.call_ty(callee, args, type_args, expr.span, expected);
                self.callee_span = outer;
                ty
            }
            ExprKind::FieldAccess { base, field } => {
                let bty = self.infer(base, None);
                if matches!(bty, Ty::Ref { .. } | Ty::RawPtr { .. })
                    && matches!(base.kind, ExprKind::Call { .. })
                {
                    self.ref_rooted.insert((expr.span.start, expr.span.end));
                    self.recorded.insert(call_ref_key(base.span), bty.clone());
                }
                self.field_ty(&bty, &field.name, field.span)
            }
            ExprKind::Index { base, index } => self.index_ty(base, index),
            ExprKind::Try { expr: inner, .. } => self.try_operator_ty(inner, expr.span),
            ExprKind::Await { expr: inner, .. } => {
                if !self.is_async {
                    self.diagnostic(expr.span, "await hors fonction async", None);
                }
                let ity = self.infer(inner, None);
                ity.as_future().cloned().unwrap_or_else(|| {
                    self.diagnostic(
                        inner.span,
                        format!("await exige Future<T>, trouvé '{}'", ity.display()),
                        None,
                    );
                    Ty::Error
                })
            }
            ExprKind::Unary {
                op, expr: inner, ..
            } => self.unary_ty(*op, inner, expected),
            ExprKind::Borrow {
                mutable,
                expr: inner,
                ..
            } => self.borrow_ty(*mutable, inner, expr.span, expected),
            ExprKind::Binary {
                op, left, right, ..
            } => self.binary_ty(*op, left, right, expr.span, expected),
            ExprKind::Cast {
                expr: inner, ty, ..
            } => self.cast_ty(inner, ty, expr.span),
            ExprKind::StructLiteral { path, fields } => {
                self.struct_literal_ty(path, fields, expr.span, expected)
            }
            ExprKind::ArrayLiteral { elements } => {
                self.array_literal_ty(elements, expr.span, expected)
            }
            ExprKind::Paren(inner) => self.infer(inner, expected),
        }
    }

    /// Indexation `a[i]` : indice entier et base tableau ; une base ADT ou
    /// chaîne donne `Ty::Error` sans diagnostic.
    fn index_ty(&mut self, base: &Expr, index: &Expr) -> Ty {
        let bty = self.infer(base, None);
        let ity = self.infer(
            index,
            Some(&Ty::Int {
                signed: true,
                bits: 32,
            }),
        );
        if !ity.is_int() {
            self.diagnostic(index.span, "indice de tableau doit être entier", None);
        }
        match bty {
            Ty::Array { elem, .. } => *elem,
            Ty::Adt { .. } | Ty::String | Ty::Str => Ty::Error,
            other => {
                self.diagnostic(
                    base.span,
                    format!("indexation impossible sur '{}'", other.display()),
                    None,
                );
                Ty::Error
            }
        }
    }

    /// Opérateur `?` : sur `Result` (même type d'erreur que le retour) ou sur
    /// `Option` (retour `Option`).
    fn try_operator_ty(&mut self, inner: &Expr, span: Span) -> Ty {
        let ity = self.infer(inner, None);
        let inner_ret = self.ret_ty.clone();
        if let Some((ok, err)) = ity.as_result() {
            if let Some((_ret_ok, ret_err)) = inner_ret.as_result() {
                if ret_err != err {
                    self.diagnostic(
                        span,
                        "le type d'erreur de '?' ne correspond pas au retour",
                        None,
                    );
                }
                return ok.clone();
            }
            self.diagnostic(span, "'?' sur Result exige un retour Result<T, E>", None);
            return Ty::Error;
        }
        if let Some(inner_t) = ity.as_option() {
            if inner_ret.as_option().is_some() {
                return inner_t.clone();
            }
            self.diagnostic(span, "'?' sur Option exige un retour Option<T>", None);
            return Ty::Error;
        }
        self.diagnostic(span, "'?' n'est défini que pour Result et Option", None);
        Ty::Error
    }

    /// Opérateurs unaires `!`, `-`, `~` et déréférencement `*` (pointeur brut :
    /// seulement dans un bloc unsafe).
    fn unary_ty(&mut self, op: UnaryOp, inner: &Expr, expected: Option<&Ty>) -> Ty {
        let ity = self.infer(inner, expected);
        match op {
            UnaryOp::Not => {
                if ity != Ty::Bool && !ity.is_error() {
                    self.diagnostic(inner.span, "'!' exige un booléen", None);
                }
                Ty::Bool
            }
            UnaryOp::Neg => match ity {
                Ty::Int { signed: true, .. } => ity,
                Ty::Int { signed: false, .. } => {
                    self.diagnostic(inner.span, "'-' exige un type numérique signé", None);
                    Ty::Error
                }
                Ty::Float { .. } => ity,
                _ if ity.is_error() => ity,
                _ => {
                    self.diagnostic(inner.span, "'-' exige un nombre", None);
                    Ty::Error
                }
            },
            UnaryOp::BitNot => {
                if ity.is_int() {
                    ity
                } else {
                    self.diagnostic(inner.span, "'~' exige un entier", None);
                    Ty::Error
                }
            }
            UnaryOp::Deref => match ity {
                Ty::Ref { inner, .. } => *inner,
                Ty::RawPtr { inner: pointee, .. } => {
                    // pointeur brut : déréférencement = unsafe
                    if self.in_unsafe == 0 {
                        self.diagnostic(
                            inner.span,
                            "déréférencement de pointeur brut hors bloc unsafe",
                            Some("encadrer dans unsafe { }"),
                        );
                    }
                    *pointee
                }
                _ => {
                    self.diagnostic(inner.span, "déréférencement non pointeur", None);
                    Ty::Error
                }
            },
        }
    }

    /// Emprunt `&e` / `&mut e` : le référent reçoit le type attendu, et un
    /// temporaire non copiable ne peut pas être emprunté.
    fn borrow_ty(&mut self, mutable: bool, inner: &Expr, span: Span, expected: Option<&Ty>) -> Ty {
        // `&5` attendu `&i64` : le référent reçoit le type attendu
        let inner_expected = match expected {
            Some(Ty::Ref { inner, .. }) => Some(&**inner),
            _ => None,
        };
        let ity = self.infer(inner, inner_expected);
        // emprunter une valeur temporaire (`&5`, `&make()`) : seul un
        // temporaire copiable peut vivre dans un emplacement de pile
        // anonyme ; un non copiable devrait être détruit à la fin du
        // statement, ce que l'emprunt ne sait pas garantir
        if !self.is_place(inner) && !ity.is_error() && !ity.is_copyable() {
            self.diagnostic(
                span,
                "emprunt d'une valeur temporaire non copiable",
                Some("lier d'abord la valeur avec `let`, puis emprunter la liaison"),
            );
        }
        Ty::Ref {
            mutable,
            inner: Box::new(ity),
        }
    }

    /// Conversion `as` : pointeurs refusés (§1659), conversions avec perte
    /// renvoyées vers `try_as<T>()`.
    fn cast_ty(&mut self, inner: &Expr, ty: &Type, span: Span) -> Ty {
        let ity = self.infer(inner, None);
        let tty = substitute_params(ty_of(ty), &self.type_params);
        // §1659 : les conversions de pointeurs avec `as` ne sont
        // pas définies en v0.1 — ni référence ↔ pointeur brut,
        // ni pointeur ↔ entier.
        let ptr_cast = matches!(
            (&ity, &tty),
            (Ty::Ref { .. } | Ty::RawPtr { .. }, Ty::RawPtr { .. })
                | (Ty::Ref { .. } | Ty::RawPtr { .. }, Ty::Int { .. })
                | (Ty::Int { .. }, Ty::Ref { .. } | Ty::RawPtr { .. })
        );
        if ptr_cast {
            self.diagnostic(
                span,
                "conversion de pointeur avec 'as' non définie en v0.1",
                None,
            );
            return Ty::Error;
        }
        if cast_ok(&ity, &tty) {
            tty
        } else {
            self.diagnostic(
                span,
                format!(
                    "conversion '{}' → '{}' interdite : utiliser try_as<T>()",
                    ity.display(),
                    tty.display()
                ),
                None,
            );
            Ty::Error
        }
    }

    /// Littéral tableau : le premier élément (ou le type attendu) fixe le type
    /// des suivants ; un tableau vide exige une annotation.
    fn array_literal_ty(&mut self, elements: &[Expr], span: Span, expected: Option<&Ty>) -> Ty {
        let mut elem_ty = expected
            .and_then(|t| match t {
                Ty::Array { elem, .. } => Some((**elem).clone()),
                _ => None,
            })
            .unwrap_or(Ty::Error);
        let mut first = true;
        for el in elements {
            let ety = if first {
                self.infer(
                    el,
                    if elem_ty.is_error() {
                        None
                    } else {
                        Some(&elem_ty)
                    },
                )
            } else {
                self.infer(el, Some(&elem_ty))
            };
            if first {
                elem_ty = ety;
                first = false;
            } else {
                self.unify(el.span, &ety, &elem_ty, "tableau");
            }
        }
        if elements.is_empty() && elem_ty.is_error() {
            self.diagnostic(
                span,
                "tableau vide : type et taille indéterminés",
                Some("annoter le type de la variable"),
            );
        }
        Ty::Array {
            elem: Box::new(elem_ty),
            len: elements.len() as u64,
        }
    }

    /// Type d'un emplacement (cible d'affectation, `&`/`&mut`).
    fn infer_place(&mut self, expr: &Expr) -> Ty {
        match &expr.kind {
            ExprKind::Path(path) => {
                let name = &path.segments[0].name;
                let mut ty = self.lookup(name).map(|b| b.ty.clone()).unwrap_or_else(|| {
                    self.diagnostic(path.span, format!("nom inconnu '{name}'"), None);
                    Ty::Error
                });
                // `p.f.g` : le parseur produit un Path multi-segments
                for seg in path.segments.iter().skip(1) {
                    if ty.is_error() {
                        break;
                    }
                    ty = self.field_ty(&ty, &seg.name, seg.span);
                }
                ty
            }
            ExprKind::FieldAccess { base, field } => {
                let bty = self.infer_place(base);
                self.field_ty(&bty, &field.name, field.span)
            }
            ExprKind::Index { base, index } => {
                self.infer(
                    index,
                    Some(&Ty::Int {
                        signed: true,
                        bits: 32,
                    }),
                );
                match self.infer_place(base) {
                    Ty::Array { elem, .. } => *elem,
                    other => {
                        self.diagnostic(
                            base.span,
                            format!("indexation sur '{}'", other.display()),
                            None,
                        );
                        Ty::Error
                    }
                }
            }
            ExprKind::Unary {
                op: UnaryOp::Deref,
                expr: inner,
                ..
            } => match self.infer_place(inner) {
                Ty::Ref { inner, .. } => *inner,
                Ty::RawPtr { inner: pointee, .. } => {
                    if self.in_unsafe == 0 {
                        self.diagnostic(
                            expr.span,
                            "déréférencement de pointeur brut hors bloc unsafe",
                            Some("encadrer dans unsafe { }"),
                        );
                    }
                    *pointee
                }
                _ => Ty::Error,
            },
            ExprKind::Paren(inner) => self.infer_place(inner),
            _ => {
                self.diagnostic(expr.span, "emplacement invalide", None);
                Ty::Error
            }
        }
    }

    /// `*p = v` / `p.f = v` / `a[i].f = v` : l'écriture à travers un
    /// emplacement qui traverse des références (déréférencement
    /// explicite `*p` ou implicite `p.f` avec `p: &T`) exige que la
    /// *dernière* référence traversée soit mutable.
    fn check_deref_assign(&mut self, target: &Expr) {
        /// Étape de la chaîne d'emplacement, de l'extérieur vers la
        /// racine pendant la marche (retournée avant usage).
        enum Step {
            Field(String),
            Index,
            Deref,
        }
        let mut steps: Vec<Step> = Vec::new();
        let mut current = target;
        let root = loop {
            current = match &current.kind {
                ExprKind::Paren(inner) => inner,
                ExprKind::FieldAccess { base, field } => {
                    steps.push(Step::Field(field.name.clone()));
                    base
                }
                ExprKind::Index { base, .. } => {
                    steps.push(Step::Index);
                    base
                }
                ExprKind::Unary {
                    op: UnaryOp::Deref,
                    expr: inner,
                    ..
                } => {
                    steps.push(Step::Deref);
                    inner
                }
                ExprKind::Path(path) => break path,
                _ => return,
            };
        };
        let Some(binding) = self.lookup(&root.segments[0].name) else {
            return;
        };
        let mut ty = binding.ty.clone();
        let mut last_ref_mutable: Option<bool> = None;
        // les segments du Path sont les plus internes, puis les étapes
        // collectées (déjà dans l'ordre interne → externe)
        let mut chain: Vec<Step> = root
            .segments
            .iter()
            .skip(1)
            .map(|s| Step::Field(s.name.clone()))
            .collect();
        chain.extend(steps.into_iter().rev());
        for step in chain {
            match step {
                // déréférencement explicite : l'opérande (ty courant)
                // doit être une référence ; une seule traversée
                Step::Deref => match &ty {
                    Ty::Ref { mutable, inner } | Ty::RawPtr { mutable, inner } => {
                        last_ref_mutable = Some(*mutable);
                        ty = (**inner).clone();
                    }
                    _ => return, // typage déjà diagnostiqué
                },
                Step::Field(..) | Step::Index => {
                    // auto-déréférencement avant l'accès
                    while let Ty::Ref { mutable, inner } | Ty::RawPtr { mutable, inner } = &ty {
                        last_ref_mutable = Some(*mutable);
                        ty = (**inner).clone();
                    }
                    if ty.is_error() {
                        return;
                    }
                    if let Step::Field(name) = step {
                        let Ty::Adt { name: adt, .. } = &ty else {
                            return; // typage déjà diagnostiqué
                        };
                        let Some(info) = self.program.structs.get(adt) else {
                            return;
                        };
                        let Some((_, fty)) = info.fields.iter().find(|(n, _)| *n == name) else {
                            return;
                        };
                        ty = fty.clone();
                    } else if let Ty::Array { elem, .. } = ty {
                        ty = (*elem).clone();
                    } else {
                        return;
                    }
                }
            }
        }
        if last_ref_mutable == Some(false) {
            self.diagnostic(
                target.span,
                "affectation à travers une référence non mutable",
                Some("emprunter avec '&mut'"),
            );
        }
    }

    fn literal_ty(&mut self, lit: &Literal, expected: Option<&Ty>) -> Ty {
        match lit {
            Literal::Bool { .. } => Ty::Bool,
            Literal::Char { .. } => Ty::Char,
            Literal::Integer { text, .. } => {
                let (_text, suffix) = split_int_suffix(text);
                if let Some(s) = suffix {
                    return int_ty_named(s).unwrap_or(Ty::Error);
                }
                // littéral sans suffixe : type attendu sinon i32
                match expected {
                    Some(Ty::Int { .. }) => expected.cloned().unwrap(),
                    _ => Ty::Int {
                        signed: true,
                        bits: 32,
                    },
                }
            }
            Literal::Float { text, .. } => {
                let (_text, suffix) = split_float_suffix(text);
                if let Some(s) = suffix {
                    return match s {
                        "f32" => Ty::Float { bits: 32 },
                        "f64" => Ty::Float { bits: 64 },
                        _ => Ty::Error,
                    };
                }
                match expected {
                    Some(Ty::Float { .. }) => expected.cloned().unwrap(),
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

    fn path_ty(&mut self, path: &crate::ast::Path, span: Span, expected: Option<&Ty>) -> Ty {
        let segments: Vec<&str> = path.segments.iter().map(|s| s.name.as_str()).collect();
        if segments.len() == 1 {
            let name = segments[0];
            if let Some(binding) = self.lookup(name) {
                let ty = binding.ty.clone();
                if self.literal_defaulted.contains_key(name) {
                    self.defaulted_uses.push((span, name.to_string()));
                }
                return ty;
            }
            // variante non qualifiée (Option/Result intégrés ou enum local)
            if let Some(ty) = self.unqualified_variant(name, span, expected) {
                return ty;
            }
            // fonction nommée utilisée comme valeur : pointeur de fonction
            if let Some(sig) = self.program.functions.get(name).cloned() {
                return self.fn_value_ty(&sig, name, path, span, expected);
            }
            self.diagnostic(span, format!("nom inconnu '{name}'"), None);
            return Ty::Error;
        }
        // accès à un champ : premier segment = liaison locale
        let head = segments[0];
        if let Some(binding) = self.lookup(head) {
            let mut ty = binding.ty.clone();
            for (i, seg) in segments.iter().enumerate().skip(1) {
                let span = path.segments[i].span;
                ty = self.field_ty(&ty, seg, span);
                if ty.is_error() {
                    return Ty::Error;
                }
            }
            return ty;
        }
        // chemin qualifié : Type::Variante ou module::nom
        let last = segments[segments.len() - 1];
        // variante d'enum : premier segment = nom de l'enum
        if self.program.enums.contains_key(head) {
            if let Some(ty) =
                self.variant_ty(head, last, path.segments.last().unwrap().span, expected)
            {
                return ty;
            }
        }
        // sinon :Possible fonction qualifiée module::f
        let joined = segments.join("::");
        if let Some(sig) = self.program.functions.get(&joined).cloned() {
            return self.fn_value_ty(&sig, &joined, path, span, expected);
        }
        self.diagnostic(
            span,
            format!("chemin non résolu '{}'", segments.join(".")),
            None,
        );
        Ty::Error
    }

    /// Type d'une fonction nommée utilisée comme valeur : `fn(A, B) -> R`.
    /// Seules les fonctions NOVA ordinaires ont une adresse interchangeable :
    /// une fonction générique n'a pas d'instance unique, une `async` rend une
    /// future et une `unsafe` exigerait un type de pointeur `unsafe fn`. Une
    /// fonction `@extern`/`@export` suit l'ABI C (pas de slot d'exception) :
    /// sa valeur est un `extern fn(A) -> R` (rappel C, nova.md §23.15).
    fn fn_value_ty(
        &mut self,
        sig: &crate::resolve::FnSig,
        name: &str,
        path: &crate::ast::Path,
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        let c_abi = sig.is_extern || sig.is_export;
        // générique : instanciée par le type `fn(..)` attendu, qui doit lier
        // tous ses paramètres (`let f: fn(i64) -> i64 = ident`)
        let generic_inst = if sig.type_params.is_empty() || sig.is_async || sig.is_unsafe {
            None
        } else {
            expected.and_then(|exp| generic_fn_value_inst(sig, exp))
        };
        let reason = if !sig.type_params.is_empty() && generic_inst.is_none() {
            Some("fonction générique : son instance doit venir du type attendu (`let f: fn(i64) -> i64 = ident`)")
        } else if sig.is_async {
            Some("fonction async : elle rend une future")
        } else if sig.is_unsafe && !c_abi {
            Some("fonction unsafe")
        } else if !sig.has_body && !c_abi {
            Some("fonction sans corps")
        } else {
            None
        };
        if let Some(reason) = reason {
            self.diagnostic(
                span,
                format!("la fonction '{name}' ne peut pas être utilisée comme valeur : {reason}"),
                Some("envelopper l'appel dans une fonction NOVA ordinaire"),
            );
            return Ty::Error;
        }
        if let Some(inst) = generic_inst {
            self.check_bounds(sig, &inst, span);
            self.recorded.insert(
                fn_value_inst_key(path),
                Ty::Adt {
                    name: "@inst".to_string(),
                    args: inst.clone(),
                },
            );
            return Ty::FnPtr {
                params: sig
                    .params
                    .iter()
                    .map(|p| {
                        instantiate(
                            &substitute_params(p.clone(), &sig.type_params),
                            &sig.type_params,
                            &inst,
                        )
                    })
                    .collect(),
                ret: Box::new(instantiate(
                    &substitute_params(sig.ret.clone(), &sig.type_params),
                    &sig.type_params,
                    &inst,
                )),
                c_abi,
            };
        }
        Ty::FnPtr {
            params: sig.params.clone(),
            ret: Box::new(sig.ret.clone()),
            c_abi,
        }
    }

    /// Appel à travers un pointeur de fonction : `f(x)` avec `f: fn(A) -> R`.
    /// Un `extern fn` peut désigner n'importe quelle fonction C : son appel
    /// exige `unsafe`, comme celui d'une fonction `@extern`.
    fn indirect_call_ty(&mut self, callee_ty: &Ty, args: &[Expr], span: Span) -> Ty {
        let Ty::FnPtr { params, ret, c_abi } = callee_ty else {
            return Ty::Error;
        };
        if *c_abi && self.in_unsafe == 0 {
            self.diagnostic(
                span,
                "appel d'un pointeur de fonction C hors bloc unsafe",
                Some("encadrer l'appel dans unsafe { }"),
            );
        }
        if params.len() != args.len() {
            self.diagnostic(
                span,
                format!(
                    "le pointeur de fonction '{}' attend {} argument(s), {} fourni(s)",
                    callee_ty.display(),
                    params.len(),
                    args.len()
                ),
                None,
            );
            for arg in args {
                self.infer(arg, None);
            }
            return (**ret).clone();
        }
        for (arg, param) in args.iter().zip(params.iter()) {
            let aty = self.infer(arg, Some(param));
            self.unify(arg.span, &aty, param, "argument");
        }
        (**ret).clone()
    }

    fn unqualified_variant(&self, name: &str, span: Span, expected: Option<&Ty>) -> Option<Ty> {
        for (enum_name, info) in &self.program.enums {
            if info.variants.iter().any(|(v, _)| v == name) {
                let _ = span;
                // `None` dans `-> Option<i64>` : les arguments viennent
                // du type attendu quand il s'agit du même enum
                let args = match expected {
                    Some(Ty::Adt { name: en, args }) if en.as_str() == enum_name => args.clone(),
                    _ => vec![Ty::Error; info.type_params.len()],
                };
                return Some(Ty::Adt {
                    name: enum_name.clone(),
                    args,
                });
            }
        }
        None
    }

    fn variant_ty(
        &mut self,
        enum_name: &str,
        variant: &str,
        span: Span,
        expected: Option<&Ty>,
    ) -> Option<Ty> {
        let info = self.program.enums.get(enum_name)?;
        let (payloads, _) = info
            .variants
            .iter()
            .find(|(v, _)| v == variant)
            .map(|(v, p)| (p.clone(), v.clone()))?;
        let args = |info: &crate::resolve::EnumInfo| -> Vec<Ty> {
            match expected {
                Some(Ty::Adt { name: en, args }) if en.as_str() == enum_name => args.clone(),
                _ => vec![Ty::Error; info.type_params.len()],
            }
        };
        if payloads.is_empty() {
            return Some(Ty::Adt {
                name: enum_name.to_string(),
                args: args(info),
            });
        }
        // variante avec payload utilisée comme valeur sans appel : erreur
        // (l'appel est traité dans call_ty)
        self.diagnostic(
            span,
            format!(
                "la variante '{}.{}' attend des arguments",
                enum_name, variant
            ),
            None,
        );
        Some(Ty::Adt {
            name: enum_name.to_string(),
            args: args(info),
        })
    }

    fn call_ty(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        if let ExprKind::Path(path) = &callee.kind {
            if let Some(ty) = self.builtin_call_ty(path, args, type_args, span) {
                return ty;
            }
            // méthode : callee = Path [récepteur, méthode]
            if path.segments.len() >= 2 {
                return self.qualified_call_ty(path, args, type_args, span, expected);
            }
            return self.simple_call_ty(path, args, type_args, span, expected);
        }
        // `base.méthode(...)` où `base` n'est pas une simple liaison : un
        // champ (`bag.items.push(x)`), un indice (`rows[i].len()`) ou un
        // résultat d'appel (`v.pop().unwrap_or(0)`). Le parseur ne fusionne
        // en chemin `[recv, méthode]` que les receveurs d'un seul segment.
        if let ExprKind::FieldAccess { base, field } = &callee.kind {
            return self.receiver_call_ty(base, &field.name, args, type_args, span, expected);
        }
        // callee quelconque : `(s.op)(3)`, `(pick(1))(2)` — doit être un
        // pointeur de fonction
        let cty = self.infer(callee, None);
        if matches!(cty, Ty::FnPtr { .. }) {
            return self.indirect_call_ty(&cty, args, span);
        }
        self.diagnostic(
            callee.span,
            format!(
                "appel d'une valeur de type '{}' non supporté",
                cty.display()
            ),
            None,
        );
        Ty::Error
    }

    /// Builtins du prélude reconnus au nom de l'appelé : `String.from`,
    /// `mem.*`, `spawn` et `block_on` ; `None` si l'appel n'en est pas un.
    fn builtin_call_ty(
        &mut self,
        path: &crate::ast::Path,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
    ) -> Option<Ty> {
        // builtin `String.from(&str) -> string` (prélude)
        if path.segments.len() == 2
            && path.segments[0].name == "String"
            && path.segments[1].name == "from"
        {
            return Some(self.string_from_ty(args, span));
        }
        // builtins `mem.*` : allocateur brut sur pointeurs (§4.4) —
        // accès mémoire réservé à `unsafe` (sauf size_of/align_of)
        if path.segments.len() == 2
            && path.segments[0].name == "mem"
            && !self.program.functions.contains_key("mem::alloc")
        {
            return Some(self.mem_call_ty(&path.segments[1].name, args, type_args, span));
        }
        // builtin `spawn(Future<T>) -> Future<T>` (ordonnanceur)
        if path.segments.len() == 1
            && path.segments[0].name == "spawn"
            && !self.program.functions.contains_key("spawn")
        {
            return Some(self.spawn_ty(args, span));
        }
        // builtin `block_on(Future<T>) -> T` (prélude)
        if path.segments.len() == 1
            && path.segments[0].name == "block_on"
            && !self.program.functions.contains_key("block_on")
        {
            return Some(self.block_on_ty(args, span));
        }
        None
    }

    /// `String.from(&str) -> string` : un seul argument `&str`/`string`.
    fn string_from_ty(&mut self, args: &[Expr], span: Span) -> Ty {
        if args.len() != 1 {
            self.diagnostic(span, "String.from attend exactement 1 argument", None);
            return Ty::Error;
        }
        let aty = self.infer(&args[0], None);
        let ok = match &aty {
            Ty::Str | Ty::String => true,
            Ty::Ref { inner, .. } => {
                matches!(&**inner, Ty::Str | Ty::String)
            }
            _ => false,
        };
        if !ok {
            self.diagnostic(
                args[0].span,
                format!("String.from attend &str, reçu '{}'", aty.display()),
                None,
            );
            return Ty::Error;
        }
        Ty::String
    }

    /// `spawn(Future<T>) -> Future<T>` : un seul argument future.
    fn spawn_ty(&mut self, args: &[Expr], span: Span) -> Ty {
        if args.len() != 1 {
            self.diagnostic(span, "spawn attend exactement 1 argument", None);
            return Ty::Error;
        }
        let future_ty = self.infer(&args[0], None);
        future_ty
            .as_future()
            .cloned()
            .map(|ty| Ty::Future(Box::new(ty)))
            .unwrap_or_else(|| {
                self.diagnostic(
                    args[0].span,
                    format!("spawn exige Future<T>, reçu '{}'", future_ty.display()),
                    None,
                );
                Ty::Error
            })
    }

    /// `block_on(Future<T>) -> T` : un seul argument future.
    fn block_on_ty(&mut self, args: &[Expr], span: Span) -> Ty {
        if args.len() != 1 {
            self.diagnostic(span, "block_on attend exactement 1 argument", None);
            return Ty::Error;
        }
        let future_ty = self.infer(&args[0], None);
        future_ty.as_future().cloned().unwrap_or_else(|| {
            self.diagnostic(
                args[0].span,
                format!("block_on exige Future<T>, reçu '{}'", future_ty.display()),
                None,
            );
            Ty::Error
        })
    }

    /// Appel d'un chemin à plusieurs segments : méthode sur une liaison,
    /// fonction associée, fonction qualifiée `module::f` ou variante `Enum.V(..)`.
    fn qualified_call_ty(
        &mut self,
        path: &crate::ast::Path,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        let recv_name = &path.segments[0].name;
        let method = &path.segments[1].name;
        if let Some(binding) = self.lookup(recv_name) {
            let recv_ty = binding.ty.clone();
            return self.method_call_ty(&recv_ty, method, args, type_args, span, expected);
        }
        // fonction associée : `T::f(..)` (paramètre borné) ou `Type::f(..)`
        if path.segments.len() == 2 {
            if let Some(ty) = self.associated_call_ty(path, args, type_args, span, expected) {
                return ty;
            }
        }
        // sinon chemin qualifié module::f
        let joined = path
            .segments
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join("::");
        if let Some(sig) = self.program.functions.get(&joined) {
            return self.sig_call_ty(sig, args, type_args, span, &joined, expected);
        }
        // variante d'enum qualifiée : `Shape.Circle(r)`
        if path.segments.len() == 2 && self.program.enums.contains_key(&path.segments[0].name) {
            if let Some(ty) = self.variant_call_ty(path, args, span, expected) {
                return ty;
            }
        }
        self.diagnostic(
            span,
            format!("fonction ou méthode '{}' introuvable", joined),
            None,
        );
        Ty::Error
    }

    /// Fonction associée `T::f(..)` (paramètre borné) ou `Type::f(..)` :
    /// choix de l'emplacement enregistré ; `None` si aucune méthode ne convient.
    fn associated_call_ty(
        &mut self,
        path: &crate::ast::Path,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Option<Ty> {
        let key = (path.segments[0].name.clone(), path.segments[1].name.clone());
        if self.type_params.contains(&key.0) {
            return Some(
                self.bound_static_call_ty(&key.0, &key.1, args, type_args, span, expected),
            );
        }
        let owner = Ty::Adt {
            name: key.0.clone(),
            args: Vec::new(),
        };
        match self.pick_method_slot(&key.0, &key.1, &owner, span) {
            PickedSlot::Picked(slot) => {
                if key.1 == "drop" {
                    self.diagnostic(
                        span,
                        "appel explicite à 'drop' interdit",
                        Some("le destructeur est invoqué automatiquement"),
                    );
                    return Some(Ty::Error);
                }
                if slot.contains('@') {
                    self.record_method_choice(Ty::Adt {
                        name: "@slot".to_string(),
                        args: vec![Ty::Adt {
                            name: slot.clone(),
                            args: Vec::new(),
                        }],
                    });
                }
                if let Some(msig) = self.program.methods.get(&(key.0.clone(), slot)).cloned() {
                    self.check_unsafe_call(&msig, span);
                    return Some(self.sig_call_ty(&msig, args, type_args, span, &key.1, expected));
                }
            }
            PickedSlot::Reported => {
                for arg in args {
                    self.infer(arg, None);
                }
                return Some(Ty::Error);
            }
            PickedSlot::NotFound => {}
        }
        None
    }

    /// Appel d'un nom simple : pointeur de fonction local, fonction libre,
    /// builtins `print`/`panic`, ou variante d'enum avec payload.
    fn simple_call_ty(
        &mut self,
        path: &crate::ast::Path,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        // fonction libre ou variante d'enum avec payload
        let name = &path.segments[0].name;
        // une liaison locale de type `fn(..)` masque une fonction de même
        // nom : l'appel passe par le pointeur
        if let Some(binding) = self.lookup(name) {
            if matches!(binding.ty, Ty::FnPtr { .. }) {
                let callee_ty = binding.ty.clone();
                return self.indirect_call_ty(&callee_ty, args, span);
            }
        }
        if let Some(sig) = self.program.functions.get(name) {
            self.check_unsafe_call(sig, span);
            return self.sig_call_ty(sig, args, type_args, span, name, expected);
        }
        // builtin `print` : variadique, affiche args + espace + '\n', void
        if path.segments.len() == 1 && name == "print" {
            for a in args {
                let aty = self.infer(a, None);
                if aty == Ty::Void {
                    self.diagnostic(a.span, "print ne peut pas afficher void", None);
                }
            }
            return Ty::Void;
        }
        // builtin `panic` : abandon du programme, jamais intercepté
        // par `except` ; `panic()` ou `panic(msg)` avec msg `&str`/`string`
        if path.segments.len() == 1
            && name == "panic"
            && !self.program.functions.contains_key("panic")
        {
            return self.panic_call_ty(args, span);
        }
        // variante : Path simple nom de variante ou enum::Variante
        if let Some(ty) = self.variant_call_ty(path, args, span, expected) {
            return ty;
        }
        self.diagnostic(span, format!("'{name}' n'est pas appelable"), None);
        Ty::Error
    }

    /// Builtin `panic()` / `panic(msg)` : au plus un message `&str`/`string`.
    fn panic_call_ty(&mut self, args: &[Expr], span: Span) -> Ty {
        if args.len() > 1 {
            self.diagnostic(span, "panic attend au plus 1 argument", None);
        }
        if let Some(arg) = args.first() {
            let aty = self.infer(arg, None);
            let ok = matches!(aty, Ty::Str | Ty::String)
                || matches!(&aty, Ty::Ref { inner, .. } if matches!(&**inner, Ty::Str | Ty::String));
            if !ok {
                self.diagnostic(
                    arg.span,
                    format!(
                        "panic attend un message &str ou string, reçu '{}'",
                        aty.display()
                    ),
                    None,
                );
            }
        }
        Ty::Void
    }

    /// Builtins `mem.*` (§4.4) : allocation et accès mémoire par
    /// pointeurs bruts. `size_of`/`align_of` sont purs ; les autres
    /// exigent un bloc `unsafe`.
    fn mem_call_ty(
        &mut self,
        name: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
    ) -> Ty {
        if !self.mem_call_shape_ok(name, args, span) {
            return Ty::Error;
        }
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
        let is_int = |ty: &Ty| matches!(ty, Ty::Int { .. });
        match name {
            "alloc" | "alloc_aligned" => {
                for (i, a) in args.iter().enumerate() {
                    let aty = self.infer(a, None);
                    if !is_int(&aty) {
                        self.diagnostic(
                            a.span,
                            format!("mem.{name} attend un entier à l'argument {i}"),
                            None,
                        );
                    }
                }
                u8_ptr()
            }
            "realloc" => {
                self.mem_raw_ptr_arg(name, &args[0]);
                let aty = self.infer(&args[1], None);
                if !is_int(&aty) {
                    self.diagnostic(args[1].span, "mem.realloc attend un entier (taille)", None);
                }
                u8_ptr()
            }
            "free" | "cast" => {
                self.mem_raw_ptr_arg(name, &args[0]);
                if name == "cast" {
                    // `mem.cast<T>(ptr)` : réinterprétation du pointeur
                    match type_args.first() {
                        Some(crate::ast::TypeArg::Type(t)) => Ty::RawPtr {
                            mutable: true,
                            inner: Box::new(substitute_params(ty_of(t), &self.type_params)),
                        },
                        _ => {
                            self.diagnostic(
                                span,
                                "mem.cast exige un argument de type : mem.cast<T>(ptr)",
                                None,
                            );
                            Ty::Error
                        }
                    }
                } else {
                    Ty::Void
                }
            }
            "read" | "write" | "drop_in_place" | "addr" => {
                self.mem_access_ty(name, args, type_args, span)
            }
            // hachage / égalité structurels d'une clé, pris par référence :
            // `mem.hash<K>(&k) -> u64`, `mem.equal<K>(&a, &b) -> bool`
            "hash" | "equal" => self.mem_key_ty(name, args, type_args, span),
            // lecture d'une chaîne : pointeur de données et longueur en octets
            "str_ptr" | "str_len" => self.mem_str_view_ty(name, args),
            // chaîne reconstruite depuis `(pointeur, longueur)` : `&str` =
            // vue sans copie, `string` = copie possédée NUL-terminée
            "str_from_raw" | "string_from_raw" => self.mem_str_from_raw_ty(name, args),
            // `mem.is_null(p)` : vrai si le pointeur brut (fin) est nul — une
            // simple comparaison, sans accès mémoire, donc hors `unsafe`
            "is_null" => {
                self.mem_raw_ptr_arg(name, &args[0]);
                Ty::Bool
            }
            "size_of" | "align_of" => {
                match type_args.first() {
                    Some(crate::ast::TypeArg::Type(t)) => {
                        let _ = substitute_params(ty_of(t), &self.type_params);
                    }
                    _ => {
                        self.diagnostic(
                            span,
                            format!("mem.{name} exige un argument de type : mem.{name}<T>()"),
                            None,
                        );
                    }
                }
                usize_ty()
            }
            _ => Ty::Error,
        }
    }

    /// Contrôles communs aux builtins `mem.*` : nom connu, bloc `unsafe`
    /// pour les accès mémoire, nombre d'arguments ; `false` si l'appel est rejeté.
    fn mem_call_shape_ok(&mut self, name: &str, args: &[Expr], span: Span) -> bool {
        let mem_ty = matches!(
            name,
            "alloc"
                | "alloc_aligned"
                | "realloc"
                | "cast"
                | "read"
                | "write"
                | "drop_in_place"
                | "size_of"
                | "align_of"
                | "free"
                | "addr"
                | "str_ptr"
                | "str_len"
                | "str_from_raw"
                | "string_from_raw"
                | "hash"
                | "equal"
                | "is_null"
        );
        if !mem_ty {
            self.diagnostic(
                span,
                format!("'mem.{name}' n'est pas un builtin connu"),
                Some("alloc, alloc_aligned, realloc, free, cast, read, write, addr, drop_in_place, size_of, align_of, str_ptr, str_len, str_from_raw, string_from_raw, hash, equal, is_null"),
            );
            return false;
        }
        // les accès mémoire exigent unsafe ; size_of/align_of et la simple
        // lecture d'une chaîne (str_ptr/str_len) non
        if !matches!(
            name,
            "size_of" | "align_of" | "str_ptr" | "str_len" | "hash" | "equal" | "is_null"
        ) && self.in_unsafe == 0
        {
            self.diagnostic(
                span,
                format!("'mem.{name}' accède à la mémoire brute"),
                Some("encadrer dans unsafe { }"),
            );
        }
        let expect_arity = match name {
            "alloc" | "free" | "cast" | "size_of" | "align_of" | "str_ptr" | "str_len" | "hash"
            | "is_null" => 1,
            "alloc_aligned" | "realloc" | "read" | "drop_in_place" | "addr" | "str_from_raw"
            | "string_from_raw" | "equal" => 2,
            "write" => 3,
            _ => 0,
        };
        // size_of/align_of n'ont pas d'argument runtime
        let runtime_args = if matches!(name, "size_of" | "align_of") {
            0
        } else {
            expect_arity
        };
        if args.len() != runtime_args {
            self.diagnostic(
                span,
                format!(
                    "mem.{name} attend {runtime_args} argument(s), reçu {}",
                    args.len()
                ),
                None,
            );
            return false;
        }
        true
    }

    /// Infère l'argument pointeur d'un builtin `mem.*` et signale s'il n'est
    /// pas un pointeur brut.
    fn mem_raw_ptr_arg(&mut self, name: &str, arg: &Expr) -> Ty {
        let pty = self.infer(arg, None);
        if !matches!(pty, Ty::RawPtr { .. }) {
            self.diagnostic(
                arg.span,
                format!(
                    "mem.{name} attend un pointeur brut, reçu '{}'",
                    pty.display()
                ),
                None,
            );
        }
        pty
    }

    /// `mem.read/write/drop_in_place/addr` : pointeur brut, indices entiers,
    /// type d'élément explicite (`<T>`) ou inféré de la valeur écrite.
    fn mem_access_ty(
        &mut self,
        name: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
    ) -> Ty {
        let pointer_ty = self.mem_raw_ptr_arg(name, &args[0]);
        for (i, a) in args.iter().enumerate().skip(1) {
            let aty = self.infer(a, None);
            if name == "write" && i == 2 {
                continue; // la valeur peut être de tout type
            }
            if !matches!(aty, Ty::Int { .. }) {
                self.diagnostic(
                    a.span,
                    format!("mem.{name} attend un entier à l'argument {i}"),
                    None,
                );
            }
        }
        // le type d'élément : explicite `mem.read<T>` ou
        // inféré de la valeur pour `mem.write`
        let elem_ty = match type_args.first() {
            Some(crate::ast::TypeArg::Type(t)) => substitute_params(ty_of(t), &self.type_params),
            _ if name == "write" => {
                let value_ty = self.infer(&args[2], None);
                mem_write_elem(&args[2], value_ty, &pointer_ty)
            }
            _ => {
                self.diagnostic(
                    span,
                    format!("mem.{name} exige un argument de type : mem.{name}<T>(...)"),
                    None,
                );
                Ty::Error
            }
        };
        match name {
            "read" => elem_ty,
            "addr" => Ty::RawPtr {
                mutable: true,
                inner: Box::new(elem_ty),
            },
            _ => Ty::Void,
        }
    }

    /// `mem.hash<K>(&k)` / `mem.equal<K>(&a, &b)` : arguments `&K`, et `K`
    /// concret doit être hachable.
    fn mem_key_ty(
        &mut self,
        name: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
    ) -> Ty {
        let key_ty = match type_args.first() {
            Some(crate::ast::TypeArg::Type(t)) => substitute_params(ty_of(t), &self.type_params),
            _ => {
                self.diagnostic(
                    span,
                    format!("mem.{name} exige un argument de type : mem.{name}<K>(...)"),
                    None,
                );
                Ty::Error
            }
        };
        let expected = Ty::Ref {
            mutable: false,
            inner: Box::new(key_ty.clone()),
        };
        for a in args {
            let aty = self.infer(a, Some(&expected));
            if !key_ty.is_error() {
                self.unify(a.span, &aty, &expected, "argument");
            }
        }
        // type concret : refusé tout de suite s'il n'est pas hachable ;
        // un paramètre de type (corps générique) est vérifié par le
        // codegen à l'instanciation
        if !key_ty.is_error() && !contains_type_param(&key_ty) {
            if let Some(bad) = unhashable_part(&key_ty, self.program, &mut HashSet::new()) {
                self.diagnostic(
                    span,
                    format!("le type '{}' n'est pas hachable", bad.display()),
                    Some("clés admises : entiers, bool, char, chaînes et agrégats de ces types (pas de flottants, références ni pointeurs)"),
                );
            }
        }
        if name == "hash" {
            Ty::Int {
                signed: false,
                bits: 64,
            }
        } else {
            Ty::Bool
        }
    }

    /// `mem.str_ptr` / `mem.str_len` : pointeur de données ou longueur en
    /// octets d'une chaîne (`&str` ou `string`).
    fn mem_str_view_ty(&mut self, name: &str, args: &[Expr]) -> Ty {
        let aty = self.infer(&args[0], None);
        let is_text = matches!(&aty, Ty::Str | Ty::String)
            || matches!(&aty, Ty::Ref { inner, .. } if matches!(&**inner, Ty::Str | Ty::String));
        if !is_text {
            self.diagnostic(
                args[0].span,
                format!(
                    "mem.{name} attend une chaîne (&str, string ou &string), reçu '{}'",
                    aty.display()
                ),
                None,
            );
        }
        if name == "str_ptr" {
            Ty::RawPtr {
                mutable: false,
                inner: Box::new(Ty::Int {
                    signed: false,
                    bits: 8,
                }),
            }
        } else {
            Ty::Int {
                signed: false,
                bits: 64,
            }
        }
    }

    /// `mem.str_from_raw` / `mem.string_from_raw` : chaîne reconstruite depuis
    /// un pointeur brut et une longueur en octets.
    fn mem_str_from_raw_ty(&mut self, name: &str, args: &[Expr]) -> Ty {
        self.mem_raw_ptr_arg(name, &args[0]);
        let lty = self.infer(&args[1], None);
        if !matches!(lty, Ty::Int { .. }) {
            self.diagnostic(
                args[1].span,
                format!("mem.{name} attend un entier (longueur en octets)"),
                None,
            );
        }
        if name == "str_from_raw" {
            Ty::Ref {
                mutable: false,
                inner: Box::new(Ty::Str),
            }
        } else {
            Ty::String
        }
    }

    /// Appel de méthode dont le receveur est une expression quelconque.
    /// Un emplacement (champ, indice, déréférencement) est emprunté sur
    /// place. Une valeur temporaire (résultat d'appel) peut être empruntée
    /// par `&self`/`&mut self` le temps de l'appel, puis est détruite : seul
    /// un résultat qui pourrait contenir une référence est refusé, puisqu'il
    /// pendrait vers la temporaire (nova.md §23.4).
    fn receiver_call_ty(
        &mut self,
        base: &Expr,
        method: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        let recv_ty = self.infer(base, None);
        if recv_ty.is_error() {
            // l'erreur du receveur est déjà signalée ; on type tout de
            // même les arguments pour ne pas masquer leurs erreurs
            for arg in args {
                self.infer(arg, None);
            }
            return Ty::Error;
        }
        if !self.is_place(base)
            && !self.is_ref_rooted_place(base)
            && !matches!(recv_ty, Ty::Ref { .. } | Ty::RawPtr { .. })
        {
            let type_name = match &recv_ty {
                Ty::Adt { name, .. } => name.clone(),
                _ => String::new(),
            };
            let by_ref = self
                .program
                .methods
                .get(&(type_name, method.to_string()))
                .is_some_and(|sig| sig.self_ref.is_some());
            if by_ref {
                let result = self.method_call_ty(&recv_ty, method, args, type_args, span, expected);
                let dangling = result.is_error()
                    || crate::ownership::semantic_ty_contains_reference(
                        &result,
                        Some(self.program),
                        &mut HashSet::new(),
                    );
                if dangling && !result.is_error() {
                    self.diagnostic(
                        span,
                        format!(
                            "méthode '{method}' (&self/&mut self) appelée sur une valeur temporaire rend '{}', qui pourrait la référencer",
                            result.display()
                        ),
                        Some(
                            "lier d'abord la valeur avec `let`, puis appeler la méthode sur la liaison",
                        ),
                    );
                    return Ty::Error;
                }
                return result;
            }
        }
        self.method_call_ty(&recv_ty, method, args, type_args, span, expected)
    }

    /// Signature de la méthode `method` d'une interface qui borne le
    /// paramètre `param`, `Self` devenant ce paramètre et les paramètres de
    /// l'interface les arguments de la borne.
    fn bound_method_sig(&mut self, param: &str, method: &str, span: Span) -> BoundLookup {
        let (plain, forced) = split_forced(method);
        let forced_interface = forced.map(interface_of_slot_id);
        let Some(bounds) = self.bounds.get(param).cloned() else {
            return BoundLookup::Missing;
        };
        let mut found: Vec<(crate::resolve::FnSig, crate::resolve::BoundRef)> = Vec::new();
        for bound in &bounds {
            if forced_interface
                .as_ref()
                .is_some_and(|wanted| wanted != &bound.interface)
            {
                continue;
            }
            let Some(info) = self.program.interfaces.get(&bound.interface) else {
                continue;
            };
            let Some((_, sig, _)) = info.methods.iter().find(|(name, _, _)| name == plain) else {
                continue;
            };
            let this = Ty::TypeParam(param.to_string());
            let subst = |ty: &Ty| -> Ty {
                instantiate(
                    &substitute_self(ty.clone(), Some(&this)),
                    &info.type_params,
                    &bound.args,
                )
            };
            let mut sig = sig.clone();
            sig.params = sig.params.iter().map(subst).collect();
            sig.ret = subst(&sig.ret);
            found.push((sig, bound.clone()));
        }
        match found.len() {
            0 => BoundLookup::Missing,
            1 => {
                let (sig, bound) = found.remove(0);
                BoundLookup::Found(Box::new(sig), bound)
            }
            _ => {
                let names: Vec<String> = found.iter().map(|(_, b)| b.interface.clone()).collect();
                self.diagnostic(
                    span,
                    format!(
                        "méthode '{plain}' ambiguë sur le paramètre de type '{param}' : fournie par {}",
                        names.join(", ")
                    ),
                    Some(&format!(
                        "préciser l'interface : `{}::{plain}(x, …)`",
                        names[0]
                    )),
                );
                BoundLookup::Ambiguous
            }
        }
    }

    /// `T::f(args)` : fonction associée (sans receveur) de l'interface qui borne
    /// le paramètre de type `T`. Le type concret de `T` n'est connu qu'à la
    /// monomorphisation, qui choisit alors l'`impl`.
    fn bound_static_call_ty(
        &mut self,
        param: &str,
        method: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        let (sig, bound) = match self.bound_method_sig(param, method, span) {
            BoundLookup::Found(sig, bound) => (*sig, bound),
            BoundLookup::Ambiguous => {
                for arg in args {
                    self.infer(arg, None);
                }
                return Ty::Error;
            }
            BoundLookup::Missing => {
                self.diagnostic(
                    span,
                    format!("fonction associée '{method}' introuvable sur le paramètre de type '{param}'"),
                    Some("ajouter la borne qui la fournit : `T: Interface`"),
                );
                for arg in args {
                    self.infer(arg, None);
                }
                return Ty::Error;
            }
        };
        if !sig.is_static {
            self.diagnostic(
                span,
                format!(
                    "'{method}' prend un receveur : l'appeler sur une valeur (`x.{method}(…)`)"
                ),
                None,
            );
            for arg in args {
                self.infer(arg, None);
            }
            return Ty::Error;
        }
        self.record_method_choice(Ty::Adt {
            name: "@bound".to_string(),
            args: vec![Ty::Adt {
                name: bound.interface.clone(),
                args: bound.args.clone(),
            }],
        });
        if sig.type_params.is_empty() {
            return self.sig_call_ty_inner(&sig, args, span, method);
        }
        self.generic_sig_call(
            &sig,
            args,
            type_args,
            span,
            method,
            HashMap::new(),
            expected,
        )
    }

    /// Mémorise, pour l'appel en cours, la méthode d'interface choisie
    /// (`@slot` : slot direct, `@bound` : via une borne, à résoudre une fois
    /// le type concret connu). Codegen, ownership et MIR le relisent au lieu
    /// de refaire le choix, qui dépend de la portée et des bornes.
    fn record_method_choice(&mut self, choice: Ty) {
        if let Some(site) = self.callee_span {
            self.recorded.insert(call_slot_key(site), choice);
        }
    }

    /// Choisit, parmi les méthodes de nom `method` du type `type_key`, celle
    /// que `x.method(..)` appelle : l'inhérente d'abord, sinon l'unique
    /// interface visible qui en fournit une. Une interface forcée
    /// (`Interface::méthode(x)`, suffixe `@Interface`) court-circuite la portée.
    fn pick_method_slot(
        &mut self,
        type_key: &str,
        method: &str,
        recv_ty: &Ty,
        span: Span,
    ) -> PickedSlot {
        let (plain, forced) = split_forced(method);
        let slots: Vec<String> = self.program.method_slots(type_key, plain).to_vec();
        let interface_of = |checker: &Self, slot: &String| -> Option<String> {
            checker
                .program
                .methods
                .get(&(type_key.to_string(), slot.clone()))
                .and_then(|sig| sig.interface.clone())
        };
        if let Some(id) = forced {
            let wanted = interface_of_slot_id(id);
            let matching: Vec<&String> = slots
                .iter()
                .filter(|slot| interface_of(self, slot).as_deref() == Some(wanted.as_str()))
                .collect();
            return match matching.len() {
                1 => PickedSlot::Picked(matching[0].clone()),
                0 => {
                    self.diagnostic(
                        span,
                        format!(
                            "le type '{}' n'implémente pas l'interface '{wanted}' (méthode '{plain}')",
                            recv_ty.display()
                        ),
                        Some("écrire `impl Interface for Type { … }`"),
                    );
                    PickedSlot::Reported
                }
                _ => {
                    self.diagnostic(
                        span,
                        format!(
                            "'{wanted}' est implémentée plusieurs fois pour '{}' (méthode '{plain}')",
                            recv_ty.display()
                        ),
                        Some("passer par une borne qui précise les arguments : `T: Interface<A>`"),
                    );
                    PickedSlot::Reported
                }
            };
        }
        if let Some(inherent) = slots.iter().find(|slot| !slot.contains('@')) {
            return PickedSlot::Picked(inherent.clone());
        }
        if slots.is_empty() {
            return PickedSlot::NotFound;
        }
        let visible: Vec<(String, String)> = slots
            .iter()
            .filter_map(|slot| interface_of(self, slot).map(|iface| (slot.clone(), iface)))
            .filter(|(_, iface)| self.visible.is_none_or(|set| set.contains(iface)))
            .collect();
        match visible.len() {
            1 => PickedSlot::Picked(visible[0].0.clone()),
            0 => {
                let provider = interface_of(self, &slots[0]).unwrap_or_default();
                self.diagnostic(
                    span,
                    format!(
                        "la méthode '{plain}' de '{}' vient de l'interface '{provider}', qui n'est pas importée ici",
                        recv_ty.display()
                    ),
                    Some(&format!("ajouter `use {provider};`")),
                );
                PickedSlot::Reported
            }
            _ => {
                let names: Vec<String> = visible.iter().map(|(_, i)| i.clone()).collect();
                self.diagnostic(
                    span,
                    format!(
                        "méthode '{plain}' ambiguë sur '{}' : fournie par {}",
                        recv_ty.display(),
                        names.join(", ")
                    ),
                    Some(&format!(
                        "préciser l'interface : `{}::{plain}(x, …)`",
                        names[0]
                    )),
                );
                PickedSlot::Reported
            }
        }
    }

    /// Appel d'une méthode d'interface sur un receveur dont le type est un
    /// paramètre `T: Interface` : typé contre la signature de l'interface ;
    /// c'est la monomorphisation qui choisira la méthode du type concret.
    #[allow(clippy::too_many_arguments)]
    fn bound_method_call_ty(
        &mut self,
        recv_ty: &Ty,
        param: &str,
        method: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        let (sig, bound) = match self.bound_method_sig(param, method, span) {
            BoundLookup::Found(sig, bound) => (*sig, bound),
            BoundLookup::Ambiguous => {
                for arg in args {
                    self.infer(arg, None);
                }
                return Ty::Error;
            }
            BoundLookup::Missing => {
                let method = split_forced(method).0;
                let help = if self.bounds.contains_key(param) {
                    "ajouter la borne qui fournit cette méthode : `T: Interface`"
                } else {
                    "un paramètre de type n'a de méthodes que par ses bornes : `T: Interface`"
                };
                self.diagnostic(
                    span,
                    format!("méthode '{method}' introuvable sur le paramètre de type '{param}'"),
                    Some(help),
                );
                for arg in args {
                    self.infer(arg, None);
                }
                return Ty::Error;
            }
        };
        let method = split_forced(method).0;
        self.record_method_choice(Ty::Adt {
            name: "@bound".to_string(),
            args: vec![Ty::Adt {
                name: bound.interface.clone(),
                args: bound.args.clone(),
            }],
        });
        match (sig.self_ref, recv_ty) {
            (Some(true), Ty::Ref { mutable: false, .. }) => {
                self.diagnostic(
                    span,
                    format!("méthode '{method}' (&mut self) sur une référence partagée"),
                    Some("emprunter le receveur avec '&mut'"),
                );
                return Ty::Error;
            }
            (None, Ty::Ref { .. } | Ty::RawPtr { .. }) => {
                self.diagnostic(
                    span,
                    format!("méthode '{method}' (self par valeur) sur une référence"),
                    Some("déclarer le receveur avec 'self', '&self' ou '&mut self'"),
                );
                return Ty::Error;
            }
            _ => {}
        }
        if sig.type_params.is_empty() {
            return self.sig_call_ty_inner(&sig, args, span, method);
        }
        self.generic_sig_call(
            &sig,
            args,
            type_args,
            span,
            method,
            HashMap::new(),
            expected,
        )
    }

    /// Les paramètres de type liés à un appel satisfont-ils les bornes de la
    /// signature (`fn f<T: Interface>`, `impl<T: Interface> …`) ?
    fn check_bounds(&mut self, sig: &crate::resolve::FnSig, final_args: &[Ty], span: Span) {
        for (param, bounds) in &sig.bounds {
            let Some(index) = sig.type_params.iter().position(|p| p == param) else {
                continue;
            };
            let Some(ty) = final_args.get(index) else {
                continue;
            };
            for bound in bounds {
                let args: Vec<Ty> = bound
                    .args
                    .iter()
                    .map(|a| {
                        instantiate(
                            &substitute_params(a.clone(), &sig.type_params),
                            &sig.type_params,
                            final_args,
                        )
                    })
                    .collect();
                if !type_implements(self.program, &self.bounds, ty, &bound.interface, &args, 0) {
                    self.diagnostic(
                        span,
                        format!(
                            "le type '{}' n'implémente pas l'interface '{}' exigée par le paramètre '{}'",
                            ty.display(),
                            bound.interface,
                            param
                        ),
                        Some(implements_help(&bound.interface)),
                    );
                }
            }
        }
    }

    fn method_call_ty(
        &mut self,
        recv_ty: &Ty,
        method: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        // receveur de type `T` (paramètre borné) : méthodes de ses interfaces
        let mut stripped = recv_ty;
        while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = stripped {
            stripped = inner;
        }
        if let Ty::TypeParam(param) = stripped {
            let param = param.clone();
            return self
                .bound_method_call_ty(recv_ty, &param, method, args, type_args, span, expected);
        }
        if let Ty::Dyn {
            interface,
            args: iface_args,
        } = stripped
        {
            let (interface, iface_args) = (interface.clone(), iface_args.clone());
            return self.dyn_method_call_ty(recv_ty, &interface, &iface_args, method, args, span);
        }
        let type_name = method_owner_key(recv_ty);
        // `b.m(..)` avec `b: Box<X>` : si `Box` n'a pas de méthode `m`, on appelle
        // celle de `X` sur le contenu (déréférencement automatique de la boîte)
        if let Some(ty) =
            self.box_autoderef_call_ty(recv_ty, method, args, type_args, span, expected)
        {
            return ty;
        }
        let method = match self.pick_method_slot(&type_name, method, recv_ty, span) {
            PickedSlot::Picked(slot) => {
                if slot.contains('@') {
                    self.record_method_choice(Ty::Adt {
                        name: "@slot".to_string(),
                        args: vec![Ty::Adt {
                            name: slot.clone(),
                            args: Vec::new(),
                        }],
                    });
                }
                slot
            }
            PickedSlot::Reported => {
                for arg in args {
                    self.infer(arg, None);
                }
                return Ty::Error;
            }
            PickedSlot::NotFound => split_forced(method).0.to_string(),
        };
        let key = (type_name.clone(), method.clone());
        let method = crate::resolve::plain_method_name(&method);
        let Some(sig) = self.program.methods.get(&key).cloned() else {
            // `b.op(3)` où `op` est un CHAMP de type `fn(..)` : la syntaxe
            // d'appel de méthode ne l'atteint pas, il faut parenthéser
            let is_fn_field = self.program.structs.get(&type_name).is_some_and(|info| {
                info.fields
                    .iter()
                    .any(|(name, ty)| name == method && matches!(ty, Ty::FnPtr { .. }))
            });
            let help = format!("pour appeler le champ, parenthéser : (valeur.{method})(…)");
            self.diagnostic(
                span,
                format!("méthode '{method}' introuvable sur '{}'", recv_ty.display()),
                is_fn_field.then_some(help.as_str()),
            );
            return Ty::Error;
        };
        if method == "drop" {
            self.diagnostic(
                span,
                "appel explicite à 'drop' interdit",
                Some("le destructeur est invoqué automatiquement"),
            );
            return Ty::Error;
        }
        if !self.method_receiver_ok(&sig, method, recv_ty, span) {
            return Ty::Error;
        }
        self.check_unsafe_call(&sig, span);
        if sig.type_params.is_empty() {
            return self.sig_call_ty_inner(&sig, args, span, method);
        }
        let pre_bound = impl_pre_bound(&sig, recv_ty);
        self.generic_sig_call(&sig, args, type_args, span, method, pre_bound, expected)
    }

    /// `b.m(..)` avec `b: Box<X>` : si `Box` n'a pas de méthode `m`, l'appel
    /// vise `X` sur le contenu (enregistré sous `@autoderef:`) ; `None` sinon.
    fn box_autoderef_call_ty(
        &mut self,
        recv_ty: &Ty,
        method: &str,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Option<Ty> {
        if method_owner_key(recv_ty) == BOX_NAME
            && self
                .program
                .method_slots(BOX_NAME, split_forced(method).0)
                .is_empty()
        {
            if let Some(inner) = box_inner(recv_ty) {
                let shared = matches!(recv_ty, Ty::Ref { mutable: false, .. });
                let inner_recv = Ty::Ref {
                    mutable: !shared,
                    inner: Box::new(inner.clone()),
                };
                if let Some(site) = self.callee_span {
                    self.recorded.insert(
                        autoderef_key(site),
                        Ty::Adt {
                            name: "@box".to_string(),
                            args: Vec::new(),
                        },
                    );
                }
                return Some(self.method_call_ty(
                    &inner_recv,
                    method,
                    args,
                    type_args,
                    span,
                    expected,
                ));
            }
        }
        None
    }

    /// Receveur compatible avec la forme de `self` de la méthode ; signale
    /// et renvoie `false` sinon.
    fn method_receiver_ok(
        &mut self,
        sig: &crate::resolve::FnSig,
        method: &str,
        recv_ty: &Ty,
        span: Span,
    ) -> bool {
        // `&mut self` exige un receveur mutable ; `self` par valeur
        // sur une référence déplacerait le contenu (interdit pour les
        // types non copiables — tous les ADT en v0.1)
        match (sig.self_ref, recv_ty) {
            (Some(true), Ty::Ref { mutable: false, .. }) => {
                self.diagnostic(
                    span,
                    format!("méthode '{method}' (&mut self) sur une référence partagée"),
                    Some("emprunter le receveur avec '&mut'"),
                );
                return false;
            }
            (None, Ty::Ref { .. } | Ty::RawPtr { .. }) => {
                self.diagnostic(
                    span,
                    format!("méthode '{method}' (self par valeur) sur une référence"),
                    Some("déclarer le receveur avec 'self', '&self' ou '&mut self'"),
                );
                return false;
            }
            _ => {}
        }
        true
    }

    /// Corps de `sig_call_ty` sans gestion des génériques (chemin
    /// non générique et arity déjà vérifiés par l'appelant).
    fn sig_call_ty_inner(
        &mut self,
        sig: &crate::resolve::FnSig,
        args: &[Expr],
        span: Span,
        name: &str,
    ) -> Ty {
        if sig.params.len() != args.len() {
            self.diagnostic(
                span,
                format!(
                    "'{}' attend {} argument(s), {} fourni(s)",
                    name,
                    sig.params.len(),
                    args.len()
                ),
                None,
            );
            return sig.ret.clone();
        }
        for (arg, expected) in args.iter().zip(sig.params.iter()) {
            let aty = self.infer(arg, Some(expected));
            self.unify(arg.span, &aty, expected, "argument");
        }
        sig.ret.clone()
    }

    fn variant_call_ty(
        &mut self,
        path: &crate::ast::Path,
        args: &[Expr],
        span: Span,
        expected: Option<&Ty>,
    ) -> Option<Ty> {
        // Option::Some(x), Result::Ok(x), Enum::Variante(x), Some(x)
        let (enum_name, variant_name) = if path.segments.len() == 2 {
            (
                path.segments[0].name.as_str(),
                path.segments[1].name.as_str(),
            )
        } else if path.segments.len() == 1 {
            // variante non qualifiée : chercher dans tous les enums
            let name = path.segments[0].name.as_str();
            let mut found = None;
            for (enum_name, info) in &self.program.enums {
                if info.variants.iter().any(|(v, _)| v == name) {
                    if found.is_some() {
                        self.diagnostic(span, format!("variante '{name}' ambiguë"), None);
                        return Some(Ty::Error);
                    }
                    found = Some(enum_name.clone());
                }
            }
            return found.and_then(|e| self.variant_call_in(&e, name, args, span, expected));
        } else {
            return None;
        };
        self.variant_call_in(enum_name, variant_name, args, span, expected)
    }

    fn variant_call_in(
        &mut self,
        enum_name: &str,
        variant: &str,
        args: &[Expr],
        span: Span,
        expected: Option<&Ty>,
    ) -> Option<Ty> {
        let info = self.program.enums.get(enum_name)?.clone();
        let payloads: Vec<Ty> =
            info.variants
                .iter()
                .find(|(v, _)| v == variant)
                .map(|(_, p)| {
                    p.iter()
                        .map(|t| substitute_params(t.clone(), &info.type_params))
                        .collect()
                })?;
        if payloads.len() != args.len() {
            self.diagnostic(
                span,
                format!(
                    "la variante '{}.{}' attend {} argument(s), {} fourni(s)",
                    enum_name,
                    variant,
                    payloads.len(),
                    args.len()
                ),
                None,
            );
            return Some(Ty::Adt {
                name: enum_name.to_string(),
                args: vec![Ty::Error; info.type_params.len()],
            });
        }
        let exp_args: &[Ty] = match expected {
            Some(Ty::Adt { name, args }) if name.as_str() == enum_name => args,
            _ => &[],
        };
        let mut inferred: HashMap<String, Ty> = HashMap::new();
        for (arg, payload) in args.iter().zip(payloads.iter()) {
            // le type attendu de l'enum (`-> Option<i64>`), quand il fixe
            // le payload, type l'argument : `Some(42)` devient `Option<i64>`
            let from_expected = instantiate(payload, &info.type_params, exp_args);
            let target =
                if exp_args.len() == info.type_params.len() && !ty_has_error(&from_expected) {
                    &from_expected
                } else {
                    payload
                };
            let arg_ty = self.infer(arg, Some(target));
            self.unify(arg.span, &arg_ty, target, "variante");
            // coercion `&T → &dyn I` acceptée : la charge utile a le type attendu
            let arg_ty = if self.recorded.contains_key(&coerce_key(arg.span)) {
                target.clone()
            } else {
                arg_ty
            };
            collect_type_params(payload, &arg_ty, &mut inferred);
        }
        // paramètres non inférés depuis les arguments : on retombe sur
        // le type attendu (`return Err(e)` dans `-> Result<T, E>`…)
        let args_ty: Vec<Ty> = info
            .type_params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                inferred
                    .get(p)
                    .cloned()
                    .or_else(|| exp_args.get(i).cloned())
                    .unwrap_or(Ty::Error)
            })
            .collect();
        Some(Ty::Adt {
            name: enum_name.to_string(),
            args: args_ty,
        })
    }

    fn sig_call_ty(
        &mut self,
        sig: &crate::resolve::FnSig,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        name: &str,
        expected: Option<&Ty>,
    ) -> Ty {
        if sig.params.len() != args.len() {
            self.diagnostic(
                span,
                format!(
                    "'{}' attend {} argument(s), {} fourni(s)",
                    name,
                    sig.params.len(),
                    args.len()
                ),
                None,
            );
            return sig.ret.clone();
        }
        if sig.type_params.is_empty() {
            return self.sig_call_ty_inner(sig, args, span, name);
        }
        self.generic_sig_call(sig, args, type_args, span, name, HashMap::new(), expected)
    }

    /// Appel d'une fonction/méthode générique : résout les arguments de
    /// type (explicites `f<i32>(x)` ou inférés des arguments), puis
    /// vérifie les arguments contre la signature instanciée.
    /// `pre_bound` lie les paramètres d'`impl` via le receveur ;
    /// `expected` (type attendu de l'appel) lie, en dernier recours, les
    /// paramètres que ni le receveur ni les arguments ne déterminent
    /// (`let v: Vec<i64> = Vec::new()`).
    #[allow(clippy::too_many_arguments)]
    fn generic_sig_call(
        &mut self,
        sig: &crate::resolve::FnSig,
        args: &[Expr],
        type_args: &[crate::ast::TypeArg],
        span: Span,
        name: &str,
        pre_bound: HashMap<String, Ty>,
        expected: Option<&Ty>,
    ) -> Ty {
        // lu avant d'analyser les arguments (les appels imbriqués
        // réécrivent `callee_span`)
        let site = self.callee_span;
        if sig.params.len() != args.len() {
            self.diagnostic(
                span,
                format!(
                    "'{}' attend {} argument(s), {} fourni(s)",
                    name,
                    sig.params.len(),
                    args.len()
                ),
                None,
            );
            return sig.ret.clone();
        }
        // arguments de type explicites : lient les paramètres non
        // déjà fixés par le receveur (queue de `type_params`)
        let mut bound: HashMap<String, Ty> = pre_bound;
        let has_explicit = self.bind_explicit_type_args(sig, type_args, span, name, &mut bound);
        // les arguments de type explicites peuvent eux-mêmes contenir
        // des paramètres du contexte appelant (ex. `id<T>(x)` dans
        // `wrap<U>`) : on les laisse tels quels.
        let args_final: Vec<Ty> = sig
            .type_params
            .iter()
            .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
            .collect();
        let complete = args_final.iter().all(|a| !a.is_error());
        if !complete && !has_explicit {
            // inférence depuis les arguments
            let (inferred_arg_tys, mut subst) =
                self.infer_generic_args(sig, args, &bound, expected);
            self.infer_from_bounds(sig, &bound, &mut subst);
            let final_args: Vec<Ty> = sig
                .type_params
                .iter()
                .map(|p| {
                    bound
                        .get(p)
                        .cloned()
                        .or_else(|| subst.get(p).cloned())
                        .unwrap_or(Ty::Error)
                })
                .collect();
            // revérification des arguments contre la signature instanciée
            for (arg, (param, aty)) in args
                .iter()
                .zip(sig.params.iter().zip(inferred_arg_tys.iter()))
            {
                let expected = instantiate(param, &sig.type_params, &final_args);
                self.unify(arg.span, aty, &expected, "argument");
            }
            for (i, p) in sig.type_params.iter().enumerate() {
                if final_args[i].is_error() {
                    self.diagnostic(
                        span,
                        format!(
                            "paramètre de type '{}' non inféré : annoter le type attendu (ex. `let v: Vec<i32> = …`) ou fournir les arguments de type (ex. {name}<i32>(...))",
                            p
                        ),
                        None,
                    );
                }
            }
            self.record_call_inst(site, &final_args);
            self.check_bounds(sig, &final_args, span);
            return instantiate(&sig.ret, &sig.type_params, &final_args);
        }
        // tous les paramètres sont liés (explicites + receveur)
        for (arg, param) in args.iter().zip(sig.params.iter()) {
            let expected = instantiate(param, &sig.type_params, &args_final);
            let aty = self.infer(arg, Some(&expected));
            self.unify(arg.span, &aty, &expected, "argument");
        }
        self.record_call_inst(site, &args_final);
        self.check_bounds(sig, &args_final, span);
        instantiate(&sig.ret, &sig.type_params, &args_final)
    }

    /// Complète `subst` avec ce que les bornes imposent : pour `I: Iterator<A>`
    /// avec `I` connu et `A` libre, l'unique `impl Iterator<_> for I` donne `A`.
    /// Ne remplace jamais un paramètre déjà lié (arguments, type attendu).
    fn infer_from_bounds(
        &self,
        sig: &crate::resolve::FnSig,
        bound: &HashMap<String, Ty>,
        subst: &mut HashMap<String, Ty>,
    ) {
        for _ in 0..sig.type_params.len() {
            let known: Vec<Ty> = sig
                .type_params
                .iter()
                .map(|p| {
                    bound
                        .get(p)
                        .or_else(|| subst.get(p))
                        .cloned()
                        .unwrap_or(Ty::Error)
                })
                .collect();
            let mut changed = false;
            for (param, bounds) in &sig.bounds {
                let Some(index) = sig.type_params.iter().position(|p| p == param) else {
                    continue;
                };
                if ty_has_error(&known[index]) {
                    continue;
                }
                for b in bounds {
                    let forms: Vec<Ty> = b
                        .args
                        .iter()
                        .map(|a| substitute_params(a.clone(), &sig.type_params))
                        .collect();
                    if forms.iter().all(|f| !contains_type_param(f)) {
                        continue;
                    }
                    let Some(given) = implemented_interface_args(
                        self.program,
                        &self.bounds,
                        &known[index],
                        &b.interface,
                        0,
                    ) else {
                        continue;
                    };
                    if given.len() != forms.len() {
                        continue;
                    }
                    let mut found: HashMap<String, Ty> = HashMap::new();
                    for (form, actual) in forms.iter().zip(given.iter()) {
                        collect_type_params(form, actual, &mut found);
                    }
                    for (p, t) in found {
                        if !bound.contains_key(&p) && !subst.contains_key(&p) {
                            subst.insert(p, t);
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Arguments de type explicites (`f<i32>(x)`) : lient la queue de
    /// `type_params` dans `bound` ; renvoie `true` s'il y en avait.
    fn bind_explicit_type_args(
        &mut self,
        sig: &crate::resolve::FnSig,
        type_args: &[crate::ast::TypeArg],
        span: Span,
        name: &str,
        bound: &mut HashMap<String, Ty>,
    ) -> bool {
        let explicit: Vec<Ty> = type_args
            .iter()
            .filter_map(|a| match a {
                // `f<T>(x)` dans un contexte générique : `T` désigne le
                // paramètre de la fonction appelante (forme TypeParam)
                crate::ast::TypeArg::Type(t) => {
                    Some(substitute_params(ty_of(t), &self.type_params))
                }
                _ => None,
            })
            .collect();
        let tail = &sig.type_params[sig.impl_param_count.min(sig.type_params.len())..];
        if !explicit.is_empty() {
            if explicit.len() != tail.len() {
                self.diagnostic(
                    span,
                    format!(
                        "'{}' attend {} argument(s) de type, {} fourni(s)",
                        name,
                        tail.len(),
                        explicit.len()
                    ),
                    None,
                );
            } else {
                for (p, t) in tail.iter().zip(explicit.iter()) {
                    bound.insert(p.clone(), t.clone());
                }
            }
        }
        !explicit.is_empty()
    }

    /// Infère les types des arguments d'un appel générique et la
    /// substitution qu'ils induisent : littéraux sans suffixe différés, puis
    /// type attendu du résultat en dernier recours. Renvoie `(types, subst)`.
    fn infer_generic_args(
        &mut self,
        sig: &crate::resolve::FnSig,
        args: &[Expr],
        bound: &HashMap<String, Ty>,
        expected: Option<&Ty>,
    ) -> (Vec<Ty>, HashMap<String, Ty>) {
        let mut inferred_arg_tys: Vec<Ty> = vec![Ty::Error; args.len()];
        let mut subst: HashMap<String, Ty> = HashMap::new();
        // un littéral numérique sans suffixe (`0`) est la pire source de
        // type pour un paramètre générique : il ne lie `A` qu'en dernier
        // recours (`v.fold(0, add)` avec `add: fn(i64, &i64) -> i64`)
        let mut deferred: Vec<usize> = Vec::new();
        for (i, (arg, param)) in args.iter().zip(sig.params.iter()).enumerate() {
            let param_form = substitute_params(param.clone(), &sig.type_params);
            if contains_type_param(&param_form) && is_untyped_numeric_literal(arg) {
                deferred.push(i);
                continue;
            }
            // un paramètre concret (`capacity: usize`) donne son type
            // attendu au littéral ; un paramètre générique laisse
            // l'argument libre pour que `T` s'en déduise
            let hint = (!contains_type_param(&param_form)).then_some(&param_form);
            let aty = self.infer(arg, hint);
            inferred_arg_tys[i] = aty.clone();
            collect_type_params(&param_form, &aty, &mut subst);
        }
        // ce que le type attendu du résultat fixe (`let b: Box<i64> =
        // Box::new(5)`) : il départage un littéral, mais jamais un
        // argument typé
        let mut hints: HashMap<String, Ty> = HashMap::new();
        if let Some(exp) = expected.filter(|e| !e.is_error()) {
            let ret_form = substitute_params(sig.ret.clone(), &sig.type_params);
            collect_type_params(&ret_form, exp, &mut hints);
        }
        for i in deferred {
            let param_form = substitute_params(sig.params[i].clone(), &sig.type_params);
            // ce que les autres arguments et le receveur ont déjà lié
            // fixe le type du littéral, puis le type attendu du résultat
            let known: Vec<Ty> = sig
                .type_params
                .iter()
                .map(|p| {
                    bound
                        .get(p)
                        .or_else(|| subst.get(p))
                        .or_else(|| hints.get(p))
                        .cloned()
                        .unwrap_or(Ty::Error)
                })
                .collect();
            let fixed = instantiate(&param_form, &sig.type_params, &known);
            let hint = (!ty_has_error(&fixed)).then_some(&fixed);
            let aty = self.infer(&args[i], hint);
            inferred_arg_tys[i] = aty.clone();
            collect_type_params(&param_form, &aty, &mut subst);
        }
        // dernier recours : le type de retour confronté au type
        // attendu lie ce que les arguments laissent libre
        // (`let v: Vec<i64> = Vec::new()`). Les arguments priment.
        if let Some(exp) = expected.filter(|e| !e.is_error()) {
            let ret_form = substitute_params(sig.ret.clone(), &sig.type_params);
            let mut from_expected: HashMap<String, Ty> = HashMap::new();
            collect_type_params(&ret_form, exp, &mut from_expected);
            for (p, t) in from_expected {
                if !bound.contains_key(&p) {
                    subst.entry(p).or_insert(t);
                }
            }
        }
        (inferred_arg_tys, subst)
    }

    /// Mémorise l'instanciation résolue d'un appel générique pour le
    /// codegen (voir `call_inst_key`). Ignorée si un argument reste
    /// non résolu : le diagnostic correspondant a déjà été émis.
    fn record_call_inst(&mut self, site: Option<Span>, inst: &[Ty]) {
        let Some(site) = site else {
            return;
        };
        if inst.is_empty() || inst.iter().any(|t| t.is_error()) {
            return;
        }
        self.recorded.insert(
            call_inst_key(site),
            Ty::Adt {
                name: "@inst".to_string(),
                args: inst.to_vec(),
            },
        );
    }

    fn check_unsafe_call(&mut self, sig: &crate::resolve::FnSig, span: Span) {
        if (sig.is_extern || sig.is_unsafe) && self.in_unsafe == 0 {
            self.diagnostic(
                span,
                "appel de fonction unsafe/extern hors bloc unsafe",
                Some("encadrer l'appel dans unsafe { }"),
            );
        }
    }

    fn struct_literal_ty(
        &mut self,
        path: &crate::ast::Path,
        fields: &[crate::ast::StructLiteralField],
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        let name = path
            .segments
            .last()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let Some(info) = self.program.structs.get(&name).cloned() else {
            self.diagnostic(span, format!("structure '{name}' inconnue"), None);
            return Ty::Error;
        };
        // arguments de type : d'abord le type attendu (`let b: Box<i64>`),
        // sinon inférés depuis les types des champs fournis.
        let mut args: Vec<Ty> = match expected {
            Some(Ty::Adt {
                name: en,
                args: eargs,
            }) if *en == name && eargs.len() == info.type_params.len() => eargs.clone(),
            _ => Vec::new(),
        };
        // types des valeurs fournies, inférés une seule fois
        let mut value_tys: HashMap<String, Ty> = HashMap::new();
        if args.is_empty() && !info.type_params.is_empty() {
            // inference : associer chaque champ déclaré à la valeur fournie
            let mut subst: HashMap<String, Ty> = HashMap::new();
            for f in fields {
                if let Some((_, fty)) = info.fields.iter().find(|(n, _)| *n == f.name.name) {
                    let param_form = substitute_params(fty.clone(), &info.type_params);
                    // un champ de type concret (`len: usize`) donne son
                    // type attendu au littéral (`0` devient `usize`) ;
                    // un champ générique laisse l'initialiseur libre
                    let field_expected = (!contains_type_param(&param_form)).then_some(&param_form);
                    let vty = self.infer(&f.value, field_expected);
                    value_tys.insert(f.name.name.clone(), vty.clone());
                    collect_type_params(&param_form, &vty, &mut subst);
                }
            }
            args = info
                .type_params
                .iter()
                .map(|p| subst.get(p).cloned().unwrap_or(Ty::Error))
                .collect();
        }
        // exactement un initialiseur par champ
        let mut seen: HashSet<String> = HashSet::new();
        for f in fields {
            if !seen.insert(f.name.name.clone()) {
                self.diagnostic(f.span, format!("champ '{}' dupliqué", f.name.name), None);
            }
            let Some((_, fty)) = info
                .fields
                .iter()
                .find(|(n, _)| *n == f.name.name)
                .map(|(n, t)| (n.clone(), t.clone()))
            else {
                self.diagnostic(
                    f.span,
                    format!("champ '{}' inconnu de '{name}'", f.name.name),
                    None,
                );
                continue;
            };
            let fty = instantiate(&fty, &info.type_params, &args);
            let vty = match value_tys.get(&f.name.name) {
                Some(v) => v.clone(),
                None => self.infer(&f.value, Some(&fty)),
            };
            self.unify(f.value.span, &vty, &fty, "champ");
        }
        for (fname, _) in &info.fields {
            if !seen.contains(fname) {
                self.diagnostic(
                    span,
                    format!("champ '{fname}' manquant dans '{name}'"),
                    None,
                );
            }
        }
        if args.iter().any(|a| a.is_error()) && !info.type_params.is_empty() {
            self.diagnostic(
                span,
                format!(
                    "paramètre de type de '{}' non inféré : annoter le type ou typer les champs",
                    name
                ),
                None,
            );
        }
        Ty::Adt { name, args }
    }

    fn field_ty(&mut self, base: &Ty, field: &str, span: Span) -> Ty {
        let (type_name, args) = match base {
            Ty::Adt { name, args } => (name.clone(), args.clone()),
            Ty::Ref { inner, .. } => match &**inner {
                Ty::Adt { name, args } => (name.clone(), args.clone()),
                _ => (String::new(), Vec::new()),
            },
            _ => (String::new(), Vec::new()),
        };
        if let Some(info) = self.program.structs.get(&type_name) {
            if let Some((_, ty)) = info.fields.iter().find(|(n, _)| n == field) {
                return instantiate(ty, &info.type_params, &args);
            }
            self.diagnostic(
                span,
                format!("champ '{field}' inconnu de '{type_name}'"),
                None,
            );
            return Ty::Error;
        }
        self.diagnostic(
            span,
            format!(
                "accès au champ '{field}' impossible sur '{}'",
                base.display()
            ),
            None,
        );
        Ty::Error
    }

    fn binary_ty(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
        expected: Option<&Ty>,
    ) -> Ty {
        // opérations dont le résultat a le type des opérandes : le type
        // attendu (`&(4 * 7919)` attendu `&i64`) donne leur type aux
        // littéraux ; comparaisons et opérateurs logiques n'en héritent pas
        let operand_expected = match op {
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::Rem
            | BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::Shl
            | BinaryOp::Shr => expected.filter(|t| matches!(t, Ty::Int { .. } | Ty::Float { .. })),
            _ => None,
        };
        // un littéral sans suffixe à gauche (`48 + d`, `0 < n`) prend le type
        // numérique de l'opérande de droite quand rien d'autre ne le fixe
        let (lty, rty) = if operand_expected.is_none()
            && !matches!(op, BinaryOp::Shl | BinaryOp::Shr)
            && is_untyped_literal_arithmetic(left)
            && !is_untyped_literal_arithmetic(right)
        {
            let rty = self.infer(right, None);
            let hint = matches!(rty, Ty::Int { .. } | Ty::Float { .. }).then(|| rty.clone());
            let lty = self.infer(left, hint.as_ref());
            (lty, rty)
        } else {
            let lty = self.infer(left, operand_expected);
            let rty = self.infer(right, Some(&lty));
            (lty, rty)
        };
        use BinaryOp::*;
        match op {
            Or | And => {
                self.unify(left.span, &lty, &Ty::Bool, "opérande");
                self.unify(right.span, &rty, &Ty::Bool, "opérande");
                Ty::Bool
            }
            // texte (`string`, `&str`, `&string`) : comparé par octets
            Eq | NotEq | Less | LessEq | Greater | GreaterEq
                if is_text_ty(&lty) && is_text_ty(&rty) =>
            {
                Ty::Bool
            }
            Eq | NotEq => {
                if !(lty.is_error() || lty.is_scalar() && lty == rty) {
                    self.diagnostic(
                        span,
                        "== et != exigent deux opérandes scalaires du même type, ou deux textes",
                        None,
                    );
                }
                Ty::Bool
            }
            Less | LessEq | Greater | GreaterEq => {
                let ok = matches!(lty, Ty::Int { .. } | Ty::Float { .. } | Ty::Char) && lty == rty;
                if !ok && !lty.is_error() {
                    self.diagnostic(
                        span,
                        "comparaison exige deux opérandes du même type entier, flottant ou char, ou deux textes",
                        None,
                    );
                }
                Ty::Bool
            }
            Add | Sub | Mul | Div => {
                if !(lty.is_error() || lty.is_numeric() && lty == rty) {
                    self.diagnostic(
                        span,
                        "opération arithmétique exige deux opérandes du même type numérique",
                        None,
                    );
                    return Ty::Error;
                }
                lty
            }
            Rem | BitAnd | BitOr | BitXor | Shl | Shr => {
                if !(lty.is_error() || lty.is_int() && rty.is_int()) {
                    self.diagnostic(span, "opérateur exige des entiers", None);
                    return Ty::Error;
                }
                lty
            }
        }
    }

    // ----- match -----

    fn check_match(&mut self, sty: &Ty, arms: &[crate::ast::MatchArm], span: Span) {
        // motifs empruntés : un sujet `&T` / `&mut T` est filtré à travers la
        // référence, et ses champs sont liés par référence (`&Champ`)
        let (pattern_ty, by_ref) = borrowed_subject(sty, self.program);
        let sty = &pattern_ty;
        for arm in arms {
            self.with_scope(|this| {
                this.pattern_scope(&arm.pattern, sty, by_ref, false);
                if let Some(guard) = &arm.guard {
                    let gty = this.infer(guard, Some(&Ty::Bool));
                    if gty != Ty::Bool && !gty.is_error() {
                        this.diagnostic(
                            guard.span,
                            format!(
                                "la garde d'un bras doit être un bool, pas '{}'",
                                gty.display()
                            ),
                            None,
                        );
                    }
                }
                match &arm.body {
                    MatchArmBody::Block(b) => this.block(b),
                    MatchArmBody::Expr(e) => {
                        this.infer(e, None);
                    }
                }
            });
        }
        // exhaustivité (motifs imbriqués compris) : la valeur quelconque
        // `_` est-elle encore utile après tous les bras ?
        // un bras gardé ne couvre rien : sa garde peut être fausse
        let rows: Vec<Vec<SimplePattern>> = arms
            .iter()
            .filter(|arm| arm.guard.is_none())
            .map(|arm| vec![simplify_pattern(&arm.pattern, sty, self.program)])
            .collect();
        let Some(witness) = missing_pattern(&rows, std::slice::from_ref(sty), self.program) else {
            return;
        };
        let witness = witness.join(", ");
        match sty {
            Ty::Adt { name, .. }
                if self.program.enums.contains_key(name)
                    || self.program.structs.contains_key(name) =>
            {
                self.diagnostic(
                    span,
                    format!("match non exhaustif sur '{}'", name),
                    Some(&format!(
                        "motif non couvert : {witness} ; couvrir toutes les variantes ou utiliser '_'"
                    )),
                );
            }
            Ty::Bool => {
                self.diagnostic(
                    span,
                    "match sur booléen non exhaustif",
                    Some("couvrir true et false ou utiliser '_'"),
                );
            }
            Ty::Error => {}
            _ => {
                self.diagnostic(
                    span,
                    "match non exhaustif : clause '_' requise pour ce type",
                    None,
                );
            }
        }
    }

    /// Lie les identifiants de motif dans la portée du bras. `by_ref` :
    /// sujet emprunté (`Some(mutable)`), les liaisons sont alors des
    /// références vers le sujet (un identifiant seul) ou vers ses champs.
    /// `nested` : motif placé dans un champ de variante (`Ok(Some(x))`,
    /// nova.md §23.8), dont la forme est vérifiée ici.
    fn pattern_scope(&mut self, pattern: &Pattern, sty: &Ty, by_ref: Option<bool>, nested: bool) {
        // filtrage à travers une référence : un motif de variante, de
        // structure ou un littéral appliqué à un champ `&T` filtre `T`, et
        // ses liaisons deviennent des références (`&mut` seulement si tout
        // le chemin l'est)
        if let Some((inner, mutable)) = filter_through_ref(pattern, sty, self.program) {
            let by_ref = Some(by_ref.map_or(mutable, |outer| outer && mutable));
            return self.pattern_scope(pattern, &inner, by_ref, nested);
        }
        match pattern {
            Pattern::Binding { name } => {
                // un identifiant peut nommer une variante sans payload
                if enum_variant_fields(sty, &name.name, self.program).is_some() {
                    return; // variante, pas une liaison
                }
                // `None` sur un `Result` : une initiale majuscule nomme une
                // variante, jamais une liaison attrape-tout
                if name.name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    self.unknown_variant_error(name.span, &name.name, sty);
                }
                let ty = borrowed_binding_ty(sty, by_ref);
                self.scopes.last_mut().expect("scope").insert(
                    name.name.clone(),
                    Binding {
                        ty: ty.clone(),
                        is_param: false,
                    },
                );
                self.recorded.insert(name.name.clone(), ty);
            }
            Pattern::TupleVariant { path, args, span } => {
                // l'enum vient du type du sujet ; la variante est le
                // dernier segment du chemin (`Some` ou `Option::Some`)
                let vname = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
                let Some(fields) = enum_variant_fields(sty, vname, self.program) else {
                    if nested && !sty.is_error() {
                        self.nested_pattern_error(*span, vname, sty);
                    } else if !nested {
                        self.unknown_variant_error(*span, vname, sty);
                    }
                    // les liaisons restent déclarées (type erreur) : pas
                    // d'erreurs « nom inconnu » en cascade dans le bras
                    for arg in args {
                        self.pattern_scope(arg, &Ty::Error, by_ref, true);
                    }
                    return;
                };
                if nested && fields.len() != args.len() {
                    self.diagnostic(
                        *span,
                        format!(
                            "la variante '{}' attend {} champ(s), le motif en donne {}",
                            vname,
                            fields.len(),
                            args.len()
                        ),
                        None,
                    );
                }
                for (i, arg) in args.iter().enumerate() {
                    let cty = fields.get(i).cloned().unwrap_or(Ty::Error);
                    self.pattern_scope(arg, &cty, by_ref, true);
                }
            }
            Pattern::Struct { .. } => self.struct_pattern_scope(pattern, sty, by_ref),
            Pattern::Path(path) if !nested => {
                let vname = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
                if enum_variant_fields(sty, vname, self.program).is_none() {
                    self.unknown_variant_error(path.span, vname, sty);
                }
            }
            Pattern::Path(path) if nested => {
                let vname = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
                if !sty.is_error() && enum_variant_fields(sty, vname, self.program).is_none() {
                    self.nested_pattern_error(path.span, vname, sty);
                }
            }
            Pattern::Range {
                start,
                end,
                inclusive,
                span,
            } => self.range_pattern_check(start, end, *inclusive, *span, sty),
            Pattern::Literal { literal, span } if nested => {
                let fits = match literal {
                    Literal::Integer { .. } => sty.is_int(),
                    Literal::Float { .. } => matches!(sty, Ty::Float { .. }),
                    Literal::Bool { .. } => matches!(sty, Ty::Bool),
                    Literal::Char { .. } => matches!(sty, Ty::Char),
                    Literal::String { .. } => {
                        matches!(sty, Ty::Str | Ty::String)
                            || matches!(sty, Ty::Ref { inner, .. } if matches!(&**inner, Ty::Str))
                    }
                    _ => false,
                };
                if !fits && !sty.is_error() {
                    self.diagnostic(
                        *span,
                        format!(
                            "motif littéral incompatible avec le champ de type '{}'",
                            sty.display()
                        ),
                        None,
                    );
                }
            }
            _ => {}
        }
    }

    /// `a..b` / `a..=b` (nova.md §23.18) : bornes entières sur un sujet
    /// entier, `char` sur un `char`, et plage non vide.
    fn range_pattern_check(
        &mut self,
        start: &Literal,
        end: &Literal,
        inclusive: bool,
        span: Span,
        sty: &Ty,
    ) {
        let integer = matches!(start, Literal::Integer { .. });
        let fits = if integer {
            sty.is_int()
        } else {
            matches!(sty, Ty::Char)
        };
        if !fits {
            if !sty.is_error() {
                self.diagnostic(
                    span,
                    format!(
                        "motif de plage incompatible avec le type '{}'",
                        sty.display()
                    ),
                    Some("une plage filtre un entier (bornes entières) ou un char (bornes char)"),
                );
            }
            return;
        }
        let (Some(low), Some(high)) = (literal_bound(start), literal_bound(end)) else {
            return;
        };
        if low > high || (low == high && !inclusive) {
            self.diagnostic(
                span,
                "plage de motif vide",
                Some("la borne de début doit être inférieure à la borne de fin (ou égale avec `..=`)"),
            );
        }
    }

    /// `Nom { a, b: motif, .. }` : la structure doit être le type filtré ;
    /// chaque champ cité existe et n'est cité qu'une fois ; sans `..`, tous
    /// les champs sont cités.
    fn struct_pattern_scope(&mut self, pattern: &Pattern, sty: &Ty, by_ref: Option<bool>) {
        let Pattern::Struct {
            path,
            fields,
            rest,
            span,
        } = pattern
        else {
            return;
        };
        let name = path
            .segments
            .last()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let declared = struct_fields(sty, &name, self.program);
        let Some(declared) = declared else {
            if !sty.is_error() {
                self.diagnostic(
                    *span,
                    format!(
                        "motif de structure '{}' sur une valeur de type '{}'",
                        name,
                        sty.display()
                    ),
                    None,
                );
            }
            for field in fields {
                self.pattern_scope(&field.pattern, &Ty::Error, by_ref, true);
            }
            return;
        };
        let mut seen: HashSet<String> = HashSet::new();
        for field in fields {
            let fty = declared
                .iter()
                .find(|(n, _)| *n == field.name.name)
                .map(|(_, t)| t.clone());
            if fty.is_none() {
                self.diagnostic(
                    field.name.span,
                    format!(
                        "la structure '{}' n'a pas de champ '{}'",
                        name, field.name.name
                    ),
                    None,
                );
            }
            if !seen.insert(field.name.name.clone()) {
                self.diagnostic(
                    field.name.span,
                    format!("champ '{}' cité deux fois dans le motif", field.name.name),
                    None,
                );
            }
            self.pattern_scope(&field.pattern, &fty.unwrap_or(Ty::Error), by_ref, true);
        }
        if !rest {
            let missing: Vec<&str> = declared
                .iter()
                .map(|(n, _)| n.as_str())
                .filter(|n| !seen.contains(*n))
                .collect();
            if !missing.is_empty() {
                self.diagnostic(
                    *span,
                    format!(
                        "motif de '{}' sans les champs {}",
                        name,
                        missing
                            .iter()
                            .map(|n| format!("'{n}'"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    Some("citer chaque champ ou terminer le motif par `..`"),
                );
            }
        }
        // décomposer par valeur déplace les champs non copiables : interdit
        // si la structure a un destructeur, qui ne pourrait plus s'exécuter
        if by_ref.is_none()
            && self
                .program
                .methods
                .contains_key(&(name.clone(), "drop".to_string()))
            && declared.iter().any(|(_, t)| !t.is_copyable())
        {
            self.diagnostic(
                *span,
                format!(
                    "impossible de décomposer par valeur '{}', qui a un destructeur",
                    name
                ),
                Some("filtrer une référence : `match &valeur { … }`"),
            );
        }
    }

    /// Motif de variante au premier niveau d'un `match` sur un enum dont
    /// la variante n'existe pas (`Some(n)` sur un `Result`). Ne dit rien
    /// si le sujet n'est pas un enum (le reste du typage s'en charge).
    fn unknown_variant_error(&mut self, span: Span, vname: &str, sty: &Ty) {
        let Ty::Adt { name, .. } = sty else {
            return;
        };
        let Some(info) = self.program.enums.get(name) else {
            return;
        };
        let known: Vec<String> = info.variants.iter().map(|(v, _)| v.clone()).collect();
        self.diagnostic(
            span,
            format!("'{}' n'est pas une variante de '{}'", vname, sty.display()),
            Some(&format!("variantes de '{}' : {}", name, known.join(", "))),
        );
    }

    fn nested_pattern_error(&mut self, span: Span, vname: &str, sty: &Ty) {
        self.diagnostic(
            span,
            format!(
                "'{}' n'est pas une variante du champ de type '{}'",
                vname,
                sty.display()
            ),
            Some("un motif imbriqué filtre un champ de type enum, directement (pas à travers une référence)"),
        );
    }

    /// Un type de valeur (paramètre, retour, `let`, champ) ne peut pas être un
    /// `dyn I` nu : il n'a pas de taille.
    fn check_sized(&mut self, ty: &Ty, span: Span) -> bool {
        if let Some(name) = unknown_type_name(ty, self.program, &[]) {
            self.diagnostics.push(unknown_type_diagnostic(&name, span));
            return false;
        }
        if let Some(problem) = dyn_problem(ty, self.program) {
            self.diagnostic(
                span,
                problem,
                Some("déclarer `interface Nom { … }` ou l'importer"),
            );
            return true;
        }
        if unsized_by_value(ty) {
            self.diagnostic(
                span,
                format!("le type '{}' n'a pas de taille connue", ty.display()),
                Some("un objet-interface se manipule derrière une référence : `&dyn I`, `&mut dyn I`"),
            );
        }
        true
    }

    /// Coercion d'une référence vers un objet-interface. `true` si elle a eu
    /// lieu (ou si une erreur précise a été émise), `false` si les types ne
    /// sont pas dans ce rapport (le diagnostic de discordance s'applique).
    fn try_dyn_coercion(&mut self, span: Span, actual: &Ty, expected: &Ty) -> bool {
        // `Box<T>` → `Box<dyn I>` : la boîte change de pointeur (mince → gras)
        if let (
            Ty::Adt {
                name: actual_name,
                args: actual_args,
            },
            Ty::Adt {
                name: expected_name,
                args: expected_args,
            },
        ) = (actual, expected)
        {
            if actual_name == BOX_NAME && expected_name == BOX_NAME {
                if let ([source], [target @ Ty::Dyn { interface, args }]) =
                    (actual_args.as_slice(), expected_args.as_slice())
                {
                    if matches!(source, Ty::Dyn { .. }) {
                        return false;
                    }
                    if !self.program.interfaces.contains_key(interface) {
                        self.diagnostic(span, format!("interface '{interface}' inconnue"), None);
                        return true;
                    }
                    if !type_implements(self.program, &self.bounds, source, interface, args, 0) {
                        self.diagnostic(
                            span,
                            format!(
                                "le type '{}' n'implémente pas l'interface '{interface}' : coercion vers '{}' impossible",
                                source.display(),
                                expected.display()
                            ),
                            Some(implements_help(interface)),
                        );
                        return true;
                    }
                    self.recorded.insert(
                        coerce_key(span),
                        Ty::Adt {
                            name: "@dynbox".to_string(),
                            args: vec![source.clone(), target.clone()],
                        },
                    );
                    return true;
                }
            }
            return false;
        }
        let (
            Ty::Ref {
                mutable: actual_mut,
                inner: source,
            },
            Ty::Ref {
                mutable: expected_mut,
                inner: target,
            },
        ) = (actual, expected)
        else {
            return false;
        };
        let Ty::Dyn { interface, args } = &**target else {
            return false;
        };
        if matches!(**source, Ty::Dyn { .. }) {
            return false;
        }
        if *expected_mut && !*actual_mut {
            self.diagnostic(
                span,
                format!(
                    "'{}' est une référence partagée : `&mut dyn {interface}` exige `&mut`",
                    actual.display()
                ),
                Some("emprunter avec `&mut`"),
            );
            return true;
        }
        if !self.program.interfaces.contains_key(interface) {
            self.diagnostic(span, format!("interface '{interface}' inconnue"), None);
            return true;
        }
        if !type_implements(self.program, &self.bounds, source, interface, args, 0) {
            self.diagnostic(
                span,
                format!(
                    "le type '{}' n'implémente pas l'interface '{interface}' : coercion vers '{}' impossible",
                    source.display(),
                    target.display()
                ),
                Some(implements_help(interface)),
            );
            return true;
        }
        self.recorded.insert(
            coerce_key(span),
            Ty::Adt {
                name: "@dyn".to_string(),
                args: vec![(**source).clone(), (**target).clone()],
            },
        );
        true
    }

    /// Appel `x.m(..)` dont le receveur est un objet-interface (`&dyn I`,
    /// `&mut dyn I`) : typé contre la signature de `I`, distribué à l'exécution
    /// par la vtable.
    fn dyn_method_call_ty(
        &mut self,
        recv_ty: &Ty,
        interface: &str,
        iface_args: &[Ty],
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Ty {
        let method = split_forced(method).0;
        let Some(info) = self.program.interfaces.get(interface) else {
            self.diagnostic(span, format!("interface '{interface}' inconnue"), None);
            return Ty::Error;
        };
        let Some((_, sig, _)) = info.methods.iter().find(|(name, _, _)| name == method) else {
            self.diagnostic(
                span,
                format!("méthode '{method}' introuvable sur 'dyn {interface}'"),
                Some("un objet-interface n'a que les méthodes de son interface"),
            );
            for arg in args {
                self.infer(arg, None);
            }
            return Ty::Error;
        };
        let mut sig = sig.clone();
        let params = info.type_params.clone();
        if !dyn_dispatchable(&sig) {
            self.diagnostic(
                span,
                format!("la méthode '{method}' n'est pas appelable sur 'dyn {interface}'"),
                Some(
                    "un objet-interface n'expose que les méthodes à receveur `&self`/`&mut self`, \
                     sans paramètre de type propre, ni `async`, ni `Self` dans la signature",
                ),
            );
            for arg in args {
                self.infer(arg, None);
            }
            return Ty::Error;
        }
        sig.params = sig
            .params
            .iter()
            .map(|p| instantiate(p, &params, iface_args))
            .collect();
        sig.ret = instantiate(&sig.ret, &params, iface_args);
        if let (Some(true), Ty::Ref { mutable: false, .. }) = (sig.self_ref, recv_ty) {
            self.diagnostic(
                span,
                format!("méthode '{method}' (&mut self) sur une référence partagée"),
                Some("emprunter le receveur avec '&mut'"),
            );
            return Ty::Error;
        }
        self.sig_call_ty_inner(&sig, args, span, method)
    }

    fn unify(&mut self, span: Span, actual: &Ty, expected: &Ty, what: &str) {
        if actual.is_error() || expected.is_error() || actual == expected {
            return;
        }
        // §1689 : &T -> *const T / &mut T -> *mut T (ou *const T) est la
        // « conversion depuis une adresse » — elle exige un bloc unsafe.
        // &str est un pointeur fat, non convertible en pointeur mince.
        if let (
            Ty::Ref {
                inner: rin,
                mutable: rm,
            },
            Ty::RawPtr {
                inner: ein,
                mutable: em,
            },
        ) = (actual, expected)
        {
            if **rin == **ein && (*rm || !*em) && !matches!(&**rin, Ty::Str) {
                if self.in_unsafe == 0 {
                    self.diagnostic(
                        span,
                        "conversion adresse → pointeur brut hors bloc unsafe",
                        Some("encadrer dans unsafe { }"),
                    );
                }
                return;
            }
        }
        // `&string` (ou `&mut string`) → `&str` : vue sur le texte possédé,
        // sans copie (nova.md §23.5)
        if let (
            Ty::Ref { inner: source, .. },
            Ty::Ref {
                inner: target,
                mutable: false,
            },
        ) = (actual, expected)
        {
            if matches!(**source, Ty::String) && matches!(**target, Ty::Str) {
                self.recorded.insert(
                    coerce_key(span),
                    Ty::Adt {
                        name: "@strref".to_string(),
                        args: Vec::new(),
                    },
                );
                return;
            }
        }
        // `&T → &dyn I`, `&mut T → &mut dyn I` (ou `&dyn I`) : coercion
        // d'objet-interface
        if self.try_dyn_coercion(span, actual, expected) {
            return;
        }
        // un paramètre de type est une variable d'inférence :
        // `collect_type_params` l'associe au type concret
        if contains_type_param(expected) {
            return;
        }
        let help = self.defaulted_literal_help(span, actual, expected);
        self.diagnostic(
            span,
            format!(
                "type inattendu pour {} : '{}' au lieu de '{}'",
                what,
                actual.display(),
                expected.display()
            ),
            help.as_deref(),
        );
    }

    /// Aide pour une incompatibilité numérique due à une liaison `let x = 1`
    /// restée au type par défaut du littéral : le type attendu plus loin ne
    /// remonte pas jusqu'au `let` (§22.6 : « sinon `i32` »).
    fn defaulted_literal_help(&self, span: Span, actual: &Ty, expected: &Ty) -> Option<String> {
        fn numeric_core(ty: &Ty) -> Option<&Ty> {
            match ty {
                Ty::Ref { inner, .. } => numeric_core(inner),
                Ty::Int { .. } | Ty::Float { .. } => Some(ty),
                _ => None,
            }
        }
        let (found, wanted) = (numeric_core(actual)?, numeric_core(expected)?);
        let (_, name) = self.defaulted_uses.iter().rev().find(|(use_span, name)| {
            use_span.start >= span.start
                && use_span.end <= span.end
                && self.literal_defaulted.get(name) == Some(found)
        })?;
        let shown = name;
        Some(format!(
            "'{shown}' a pris le type '{}' par défaut (littéral sans suffixe) : \
             annoter la déclaration, `let {shown}: {} = …`, ou suffixer le littéral",
            found.display(),
            wanted.display()
        ))
    }
}

/// Lie les paramètres d'`impl` via le type `self` de l'impl (`self_form`)
/// confronté au type concret du receveur : `b.get()` sur `Box<i64>` fixe
/// `T = i64`, et un impl niché comme `Option<Result<T, E>>` lie `T`/`E` dans
/// les arguments internes (même règle que `impl_pre_bound` du codegen).
pub(crate) fn impl_pre_bound(sig: &crate::resolve::FnSig, recv_ty: &Ty) -> HashMap<String, Ty> {
    let mut pre_bound: HashMap<String, Ty> = HashMap::new();
    let mut cur = recv_ty;
    while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = cur {
        cur = inner;
    }
    if let Some(form) = &sig.self_form {
        let n_impl = sig.impl_param_count.min(sig.type_params.len());
        let impl_params = &sig.type_params[..n_impl];
        let param_form = substitute_params(form.clone(), impl_params);
        collect_type_params(&param_form, cur, &mut pre_bound);
    }
    pre_bound
}

/// Sujet de `match` : un enum emprunté (`&E` / `&mut E`) est filtré à
/// travers la référence. Rend le type filtré et, pour un sujet emprunté, la
/// mutabilité de l'emprunt (les liaisons du motif seront `&Champ` ou
/// `&mut Champ`). Les autres sujets (`&str` et ses motifs de chaînes
/// compris) sont filtrés tels quels.
/// Texte comparable par `==`/`<`… : `string`, `str`, `&str`, `&string`.
pub(crate) fn is_text_ty(ty: &Ty) -> bool {
    match ty {
        Ty::String | Ty::Str => true,
        Ty::Ref { inner, .. } => matches!(&**inner, Ty::String | Ty::Str),
        _ => false,
    }
}

pub(crate) fn borrowed_subject(sty: &Ty, program: &Program) -> (Ty, Option<bool>) {
    match sty {
        Ty::Ref { mutable, inner } if matches!(&**inner, Ty::Adt { name, .. } if program.enums.contains_key(name) || program.structs.contains_key(name)) => {
            ((**inner).clone(), Some(*mutable))
        }
        _ => (sty.clone(), None),
    }
}

/// Type d'une liaison de motif : le champ lui-même, ou une référence vers
/// lui si le sujet est emprunté.
fn borrowed_binding_ty(field: &Ty, by_ref: Option<bool>) -> Ty {
    match by_ref {
        Some(mutable) => Ty::Ref {
            mutable,
            inner: Box::new(field.clone()),
        },
        None => field.clone(),
    }
}

/// Littéral numérique sans suffixe (éventuellement négatif ou parenthésé) :
/// son type est celui du contexte, sinon `i32`/`f64`.
fn is_unsuffixed_numeric_literal(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Paren(inner) => is_unsuffixed_numeric_literal(inner),
        ExprKind::Unary { expr, .. } => is_unsuffixed_numeric_literal(expr),
        ExprKind::Literal(Literal::Integer { text, .. }) => split_int_suffix(text).1.is_none(),
        ExprKind::Literal(Literal::Float { text, .. }) => {
            !(text.ends_with("f32") || text.ends_with("f64"))
        }
        _ => false,
    }
}

fn this_type_mismatch(checker: &mut FnChecker, span: Span, actual: &Ty, expected: &Ty) {
    checker.unify(span, actual, expected, "initialisation");
}

fn numeric_literal_adopts(expr: &Expr, expected: &Ty) -> bool {
    matches!(
        (&expr.kind, expected),
        (ExprKind::Literal(Literal::Integer { .. }), Ty::Int { .. })
            | (ExprKind::Literal(Literal::Float { .. }), Ty::Float { .. })
    )
}

/// Valeur d'une borne de plage : entier (signe, base et `_` compris) ou
/// point de code d'un `char`.
pub(crate) fn literal_bound(literal: &Literal) -> Option<i128> {
    match literal {
        Literal::Integer { text, .. } => int_literal_value(text),
        Literal::Char { text, .. } => text.chars().next().map(|c| c as i128),
        _ => None,
    }
}

/// Valeur d'un littéral entier : `-` initial, préfixes `0x`/`0b`/`0o`,
/// séparateurs `_` et suffixe de type admis.
pub(crate) fn int_literal_value(text: &str) -> Option<i128> {
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (digits, _suffix) = split_int_suffix(text);
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    let (radix, rest) = if let Some(h) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        (16, h)
    } else if let Some(b) = digits
        .strip_prefix("0b")
        .or_else(|| digits.strip_prefix("0B"))
    {
        (2, b)
    } else if let Some(o) = digits
        .strip_prefix("0o")
        .or_else(|| digits.strip_prefix("0O"))
    {
        (8, o)
    } else {
        (10, digits.as_str())
    };
    let value = i128::from_str_radix(rest, radix).ok()?;
    Some(if negative { -value } else { value })
}

pub(crate) fn split_int_suffix(text: &str) -> (&str, Option<&str>) {
    for suffix in [
        "i128", "u128", "i64", "u64", "i32", "u32", "i16", "u16", "i8", "u8", "isize", "usize",
    ] {
        if let Some(rest) = text.strip_suffix(suffix) {
            if int_digits_ok(rest) {
                return (rest, Some(suffix));
            }
        }
    }
    (text, None)
}

/// Partie chiffrée d'un littéral entier, sans suffixe : décimale, ou
/// préfixée `0x`/`0o`/`0b` (nova.md §23.22), `_` admis.
fn int_digits_ok(rest: &str) -> bool {
    let body = ["0x", "0X", "0o", "0O", "0b", "0B"]
        .iter()
        .find_map(|prefix| rest.strip_prefix(prefix));
    match body {
        Some(body) => !body.is_empty() && body.chars().all(|c| c.is_ascii_hexdigit() || c == '_'),
        None => !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '_'),
    }
}

pub(crate) fn split_float_suffix(text: &str) -> (&str, Option<&str>) {
    for suffix in ["f32", "f64"] {
        if let Some(rest) = text.strip_suffix(suffix) {
            if rest.chars().any(|c| c.is_ascii_digit()) {
                return (rest, Some(suffix));
            }
        }
    }
    (text, None)
}

pub(crate) fn int_ty_named(name: &str) -> Option<Ty> {
    Some(match name {
        "i8" => Ty::Int {
            signed: true,
            bits: 8,
        },
        "i16" => Ty::Int {
            signed: true,
            bits: 16,
        },
        "i32" => Ty::Int {
            signed: true,
            bits: 32,
        },
        "i64" => Ty::Int {
            signed: true,
            bits: 64,
        },
        "i128" => Ty::Int {
            signed: true,
            bits: 128,
        },
        "isize" => Ty::Int {
            signed: true,
            bits: 64,
        },
        "u8" => Ty::Int {
            signed: false,
            bits: 8,
        },
        "u16" => Ty::Int {
            signed: false,
            bits: 16,
        },
        "u32" => Ty::Int {
            signed: false,
            bits: 32,
        },
        "u64" => Ty::Int {
            signed: false,
            bits: 64,
        },
        "u128" => Ty::Int {
            signed: false,
            bits: 128,
        },
        "usize" => Ty::Int {
            signed: false,
            bits: 64,
        },
        _ => return None,
    })
}

/// `as` permis : même type, élargissement entier même signe, uN→iM (M>N),
/// f32→f64.
fn cast_ok(from: &Ty, to: &Ty) -> bool {
    if from == to || from.is_error() || to.is_error() {
        return true;
    }
    match (from, to) {
        (
            Ty::Int {
                signed: s1,
                bits: b1,
            },
            Ty::Int {
                signed: s2,
                bits: b2,
            },
        ) => (*s1 == *s2 && *b2 >= *b1) || (!*s1 && *s2 && *b2 > *b1),
        (Ty::Float { bits: 32 }, Ty::Float { bits: 64 }) => true,
        // un `char` est un point de code (≤ 0x10FFFF) : il tient dans tout
        // entier d'au moins 32 bits ; `u8` → `char` est toujours valide
        (Ty::Char, Ty::Int { bits, .. }) => *bits >= 32,
        (
            Ty::Int {
                signed: false,
                bits: 8,
            },
            Ty::Char,
        ) => true,
        _ => false,
    }
}

/// Première partie non hachable d'un type clé, ou `None` s'il l'est :
/// entiers (≤ 64 bits), `bool`, `char`, chaînes, et structures / enums /
/// tableaux de tels types. Les flottants (NaN, ±0), références, pointeurs
/// et futures n'ont pas d'égalité structurelle fiable.
pub(crate) fn unhashable_part(
    ty: &Ty,
    program: &Program,
    visiting: &mut HashSet<String>,
) -> Option<Ty> {
    match ty {
        Ty::Bool | Ty::Char | Ty::String | Ty::Str => None,
        Ty::Int { bits, .. } if *bits <= 64 => None,
        // `&str` est une vue de texte comparée par contenu
        Ty::Ref {
            inner,
            mutable: false,
        } if matches!(&**inner, Ty::Str) => None,
        Ty::Array { elem, .. } => unhashable_part(elem, program, visiting),
        Ty::Adt { name, args } => {
            if !visiting.insert(name.clone()) {
                return None; // récursion : jugée par le premier passage
            }
            let mut bad = None;
            if let Some(info) = program.structs.get(name) {
                for (_, fty) in &info.fields {
                    let fty = instantiate(fty, &info.type_params, args);
                    if let Some(found) = unhashable_part(&fty, program, visiting) {
                        bad = Some(found);
                        break;
                    }
                }
            } else if let Some(info) = program.enums.get(name) {
                'variants: for (_, payloads) in &info.variants {
                    for pty in payloads {
                        let pty = instantiate(pty, &info.type_params, args);
                        if let Some(found) = unhashable_part(&pty, program, visiting) {
                            bad = Some(found);
                            break 'variants;
                        }
                    }
                }
            } else {
                bad = Some(ty.clone());
            }
            visiting.remove(name);
            bad
        }
        other => Some(other.clone()),
    }
}

/// Littéral numérique sans suffixe (`0`, `-1`, `2.5`, `(3)`) : son type
/// vient du contexte, pas de lui.
pub(crate) fn is_untyped_numeric_literal(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Paren(inner)
        | ExprKind::Unary {
            op: crate::ast::UnaryOp::Neg,
            expr: inner,
            ..
        } => is_untyped_numeric_literal(inner),
        ExprKind::Literal(Literal::Integer { text, .. }) => split_int_suffix(text).1.is_none(),
        ExprKind::Literal(Literal::Float { text, .. }) => split_float_suffix(text).1.is_none(),
        _ => false,
    }
}

/// Expression faite seulement de littéraux numériques sans suffixe et
/// d'opérations arithmétiques (`-5 - 1`, `(2 * 3) + 1`) : comme un littéral,
/// son type vient du contexte. Dans `n == -9223372036854775807 - 1`, elle
/// doit se calculer à la largeur de `n`, pas en `i32`.
pub(crate) fn is_untyped_literal_arithmetic(expr: &Expr) -> bool {
    use crate::ast::BinaryOp;
    match &expr.kind {
        ExprKind::Paren(inner)
        | ExprKind::Unary {
            op: crate::ast::UnaryOp::Neg,
            expr: inner,
            ..
        } => is_untyped_literal_arithmetic(inner),
        ExprKind::Binary {
            op:
                BinaryOp::Add
                | BinaryOp::Sub
                | BinaryOp::Mul
                | BinaryOp::Div
                | BinaryOp::Rem
                | BinaryOp::BitAnd
                | BinaryOp::BitOr
                | BinaryOp::BitXor,
            left,
            right,
            ..
        } => is_untyped_literal_arithmetic(left) && is_untyped_literal_arithmetic(right),
        _ => is_untyped_numeric_literal(expr),
    }
}

/// Type écrit par `mem.write(p, i, v)` : celui de la valeur, sauf pour un
/// littéral numérique sans suffixe, qui prend le type pointé quand il est
/// numérique de même nature (`mem.write(p: *mut i64, 0, 42)` écrit un `i64`,
/// pas un `i32` qui ne remplirait que la moitié de l'élément).
pub(crate) fn mem_write_elem(value: &Expr, value_ty: Ty, pointer_ty: &Ty) -> Ty {
    match (pointer_ty, &value_ty) {
        (Ty::RawPtr { inner, .. }, Ty::Int { .. })
            if matches!(**inner, Ty::Int { .. }) && is_untyped_numeric_literal(value) =>
        {
            (**inner).clone()
        }
        (Ty::RawPtr { inner, .. }, Ty::Float { .. })
            if matches!(**inner, Ty::Float { .. }) && is_untyped_numeric_literal(value) =>
        {
            (**inner).clone()
        }
        _ => value_ty,
    }
}

/// Instanciation d'une fonction générique prise comme valeur là où un
/// `fn(A) -> R` est attendu : chaque paramètre de type doit être lié par
/// les paramètres ou le retour attendus, sinon `None`.
fn generic_fn_value_inst(sig: &crate::resolve::FnSig, expected: &Ty) -> Option<Vec<Ty>> {
    let Ty::FnPtr {
        params,
        c_abi: false,
        ..
    } = expected
    else {
        return None;
    };
    if params.len() != sig.params.len() {
        return None;
    }
    let form = Ty::FnPtr {
        params: sig
            .params
            .iter()
            .map(|p| substitute_params(p.clone(), &sig.type_params))
            .collect(),
        ret: Box::new(substitute_params(sig.ret.clone(), &sig.type_params)),
        c_abi: false,
    };
    let mut bound: HashMap<String, Ty> = HashMap::new();
    collect_type_params(&form, expected, &mut bound);
    sig.type_params
        .iter()
        .map(|p| bound.get(p).cloned().filter(|t| !t.is_error()))
        .collect()
}

/// `true` si le type contient un `Ty::Error` (inférence incomplète).
fn ty_has_error(ty: &Ty) -> bool {
    match ty {
        Ty::Error => true,
        Ty::Adt { args, .. } | Ty::Dyn { args, .. } => args.iter().any(ty_has_error),
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => ty_has_error(inner),
        Ty::Array { elem, .. } => ty_has_error(elem),
        Ty::Future(inner) => ty_has_error(inner),
        Ty::FnPtr { params, ret, .. } => params.iter().any(ty_has_error) || ty_has_error(ret),
        _ => false,
    }
}

/// `true` si l'expression désigne un emplacement mémoire (liaison, champ,
/// indice, déréférencement) plutôt qu'une valeur temporaire. `is_binding`
/// dit quelles têtes de chemin sont des liaisons locales : `x.a` arrive
/// parfois comme un chemin à deux segments (le parseur fusionne
/// `ident.ident`), c'est alors un champ de `x`, donc un emplacement, et non
/// une valeur temporaire à détruire.
pub(crate) fn is_place_expr_with(expr: &Expr, is_binding: &dyn Fn(&str) -> bool) -> bool {
    match &expr.kind {
        ExprKind::Path(path) => {
            path.segments.len() == 1
                || path
                    .segments
                    .first()
                    .is_some_and(|head| is_binding(&head.name))
        }
        ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => {
            is_place_expr_with(base, is_binding)
        }
        ExprKind::Paren(inner) => is_place_expr_with(inner, is_binding),
        ExprKind::Unary {
            op: crate::ast::UnaryOp::Deref,
            ..
        } => true,
        _ => false,
    }
}

fn block_guarantees_return(block: &crate::ast::Block, program: &Program) -> bool {
    let Some(last) = block.statements.last() else {
        return false;
    };
    match &last.kind {
        StatementKind::Return { value } => value.is_some(),
        StatementKind::If {
            then_branch,
            else_branch: Some(else_b),
            ..
        } => {
            let else_returns = match else_b {
                crate::ast::ElseBranch::Block(b) => block_guarantees_return(b, program),
                crate::ast::ElseBranch::If(nested) => stmt_guarantees_return(nested, program),
            };
            block_guarantees_return(then_branch, program) && else_returns
        }
        StatementKind::Match { arms, .. } => {
            !arms.is_empty()
                && arms.iter().all(|a| match &a.body {
                    MatchArmBody::Block(b) => block_guarantees_return(b, program),
                    // `=> panic(...)` diverge aussi
                    MatchArmBody::Expr(e) => is_panic_call(e, program),
                })
        }
        StatementKind::Try { body, handlers } => {
            block_guarantees_return(body, program)
                && !handlers.is_empty()
                && handlers
                    .iter()
                    .all(|h| block_guarantees_return(&h.body, program))
        }
        // un bloc `unsafe { … }` s'exécute toujours : il garantit le
        // retour si son corps le garantit
        StatementKind::UnsafeBlock(inner) => block_guarantees_return(inner, program),
        // `panic(...)` diverge : le chemin ne revient jamais
        StatementKind::Expr(e) if is_panic_call(e, program) => true,
        _ => false,
    }
}

/// `true` si l'expression est un appel au builtin `panic` (une
/// fonction utilisateur du même nom prime).
fn is_panic_call(expr: &crate::ast::Expr, program: &Program) -> bool {
    let mut e = expr;
    while let crate::ast::ExprKind::Paren(inner) = &e.kind {
        e = inner;
    }
    let crate::ast::ExprKind::Call { callee, .. } = &e.kind else {
        return false;
    };
    let crate::ast::ExprKind::Path(path) = &callee.kind else {
        return false;
    };
    path.segments.len() == 1
        && path.segments[0].name == "panic"
        && !program.functions.contains_key("panic")
}

fn stmt_guarantees_return(stmt: &crate::ast::Statement, program: &Program) -> bool {
    match &stmt.kind {
        StatementKind::Return { value } => value.is_some(),
        StatementKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            block_guarantees_return(then_branch, program)
                && else_branch.as_ref().is_some_and(|e| match e {
                    crate::ast::ElseBranch::Block(b) => block_guarantees_return(b, program),
                    crate::ast::ElseBranch::If(n) => stmt_guarantees_return(n, program),
                })
        }
        StatementKind::UnsafeBlock(inner) => block_guarantees_return(inner, program),
        // `panic(...)` diverge : le chemin ne revient jamais
        StatementKind::Expr(e) if is_panic_call(e, program) => true,
        _ => false,
    }
}

/// Champs (instanciés) de la variante `variant` si `ty` est un enum qui la
/// déclare.
pub(crate) fn enum_variant_fields(ty: &Ty, variant: &str, program: &Program) -> Option<Vec<Ty>> {
    let Ty::Adt { name, args } = ty else {
        return None;
    };
    let info = program.enums.get(name)?;
    let (_, payloads) = info.variants.iter().find(|(v, _)| v == variant)?;
    Some(
        payloads
            .iter()
            .map(|p| instantiate(p, &info.type_params, args))
            .collect(),
    )
}

/// Champs (nom, type instancié) de la structure `name` si `ty` est elle.
pub(crate) fn struct_fields(ty: &Ty, name: &str, program: &Program) -> Option<Vec<(String, Ty)>> {
    let Ty::Adt { name: tname, args } = ty else {
        return None;
    };
    if tname != name {
        return None;
    }
    let info = program.structs.get(tname)?;
    Some(
        info.fields
            .iter()
            .map(|(n, t)| (n.clone(), instantiate(t, &info.type_params, args)))
            .collect(),
    )
}

/// Motif qui inspecte la valeur (variante, structure, littéral) appliqué à
/// une référence `&T` vers un enum, une structure ou un scalaire : rend `T`
/// et la mutabilité de la référence. Un littéral texte sur `&str` compare le
/// texte lui-même et n'est pas concerné.
pub(crate) fn filter_through_ref(
    pattern: &Pattern,
    ty: &Ty,
    program: &Program,
) -> Option<(Ty, bool)> {
    let Ty::Ref { mutable, inner } = ty else {
        return None;
    };
    let inspects = match pattern {
        Pattern::TupleVariant { .. } | Pattern::Struct { .. } | Pattern::Path(_) => true,
        Pattern::Binding { name } => enum_variant_fields(inner, &name.name, program).is_some(),
        Pattern::Literal { literal, .. } => {
            !matches!(literal, Literal::String { .. }) && inner.is_scalar()
        }
        Pattern::Range { .. } => inner.is_scalar(),
        Pattern::Wildcard { .. } => false,
    };
    let filterable = match &**inner {
        Ty::Adt { name, .. } => {
            program.enums.contains_key(name) || program.structs.contains_key(name)
        }
        other => other.is_scalar() || matches!(other, Ty::Ref { .. }),
    };
    (inspects && filterable).then(|| ((**inner).clone(), *mutable))
}

/// Motif réduit à ce qui compte pour l'exhaustivité : quelconque, ou un
/// constructeur (variante, `true`/`false`, littéral) et ses sous-motifs.
#[derive(Clone, Debug)]
enum SimplePattern {
    Any,
    Ctor(String, Vec<SimplePattern>),
}

fn simplify_pattern(pattern: &Pattern, ty: &Ty, program: &Program) -> SimplePattern {
    if let Some((inner, _)) = filter_through_ref(pattern, ty, program) {
        return simplify_pattern(pattern, &inner, program);
    }
    match pattern {
        Pattern::Struct { path, fields, .. } => {
            let name = path
                .segments
                .last()
                .map(|s| s.name.clone())
                .unwrap_or_default();
            let declared = struct_fields(ty, &name, program).unwrap_or_default();
            let args = declared
                .iter()
                .map(|(fname, fty)| {
                    fields
                        .iter()
                        .find(|f| f.name.name == *fname)
                        .map_or(SimplePattern::Any, |f| {
                            simplify_pattern(&f.pattern, fty, program)
                        })
                })
                .collect();
            SimplePattern::Ctor(name, args)
        }
        Pattern::Wildcard { .. } => SimplePattern::Any,
        Pattern::Binding { name } => {
            if enum_variant_fields(ty, &name.name, program).is_some() {
                SimplePattern::Ctor(name.name.clone(), Vec::new())
            } else {
                SimplePattern::Any
            }
        }
        Pattern::Path(path) => SimplePattern::Ctor(
            path.segments
                .last()
                .map(|s| s.name.clone())
                .unwrap_or_default(),
            Vec::new(),
        ),
        Pattern::TupleVariant { path, args, .. } => {
            let vname = path
                .segments
                .last()
                .map(|s| s.name.clone())
                .unwrap_or_default();
            let fields = enum_variant_fields(ty, &vname, program).unwrap_or_default();
            let args = args
                .iter()
                .enumerate()
                .map(|(i, a)| simplify_pattern(a, fields.get(i).unwrap_or(&Ty::Error), program))
                .collect();
            SimplePattern::Ctor(vname, args)
        }
        Pattern::Literal { literal, .. } => match literal {
            Literal::Bool { value, .. } => SimplePattern::Ctor(value.to_string(), Vec::new()),
            // domaine infini : un littéral ne couvre jamais tout le type
            other => SimplePattern::Ctor(format!("#{other:?}"), Vec::new()),
        },
        // domaine infini aussi : une plage ne couvre jamais tout le type
        Pattern::Range { .. } => SimplePattern::Ctor(format!("#{pattern:?}"), Vec::new()),
    }
}

/// Constructeurs d'un type à domaine fini (enum, `bool`) avec les types de
/// leurs champs ; `None` pour les autres types.
fn finite_constructors(ty: &Ty, program: &Program) -> Option<Vec<(String, Vec<Ty>)>> {
    match ty {
        Ty::Ref { inner, .. } => finite_constructors(inner, program),
        Ty::Adt { name, .. } if program.structs.contains_key(name) => Some(vec![(
            name.clone(),
            struct_fields(ty, name, program)
                .unwrap_or_default()
                .into_iter()
                .map(|(_, t)| t)
                .collect(),
        )]),
        Ty::Bool => Some(vec![
            ("true".to_string(), Vec::new()),
            ("false".to_string(), Vec::new()),
        ]),
        Ty::Adt { name, .. } if program.enums.contains_key(name) => Some(
            program.enums[name]
                .variants
                .iter()
                .map(|(v, _)| {
                    let fields = enum_variant_fields(ty, v, program).unwrap_or_default();
                    (v.clone(), fields)
                })
                .collect(),
        ),
        _ => None,
    }
}

/// Valeurs non couvertes par la matrice `rows` (une ligne par bras, une
/// colonne par type de `tys`) : rend un exemple (un motif par colonne) ou
/// `None` si tout est couvert. Algorithme d'« utilité » classique,
/// spécialisé par constructeur pour les types finis.
fn missing_pattern(
    rows: &[Vec<SimplePattern>],
    tys: &[Ty],
    program: &Program,
) -> Option<Vec<String>> {
    // aucun bras : n'importe quelle valeur manque (sans déplier les types,
    // qui peuvent être récursifs à travers une référence)
    if rows.is_empty() {
        return Some(vec!["_".to_string(); tys.len()]);
    }
    let (head_ty, rest_tys) = tys.split_first()?;
    // une ligne entièrement quelconque couvre tout (et évite de déplier
    // inutilement les types des champs)
    if rows
        .iter()
        .any(|row| row.iter().all(|p| matches!(p, SimplePattern::Any)))
    {
        return None;
    }
    let Some(constructors) = finite_constructors(head_ty, program) else {
        // domaine infini : seuls les bras quelconques en tête couvrent
        let default: Vec<Vec<SimplePattern>> = rows
            .iter()
            .filter(|row| matches!(row.first(), Some(SimplePattern::Any)))
            .map(|row| row[1..].to_vec())
            .collect();
        return missing_pattern(&default, rest_tys, program).map(|w| {
            let mut out = vec!["_".to_string()];
            out.extend(w);
            out
        });
    };
    for (ctor, fields) in constructors {
        let arity = fields.len();
        let specialized: Vec<Vec<SimplePattern>> = rows
            .iter()
            .filter_map(|row| {
                let (head, tail) = row.split_first()?;
                let mut out = match head {
                    SimplePattern::Any => vec![SimplePattern::Any; arity],
                    SimplePattern::Ctor(name, args) if *name == ctor => {
                        let mut args = args.clone();
                        args.resize(arity, SimplePattern::Any);
                        args
                    }
                    SimplePattern::Ctor(..) => return None,
                };
                out.extend(tail.iter().cloned());
                Some(out)
            })
            .collect();
        let mut sub_tys = fields.clone();
        sub_tys.extend(rest_tys.iter().cloned());
        if let Some(witness) = missing_pattern(&specialized, &sub_tys, program) {
            let (field_w, rest_w) = witness.split_at(arity);
            let struct_names = match head_ty {
                Ty::Ref { inner, .. } => struct_fields(inner, &ctor, program),
                other => struct_fields(other, &ctor, program),
            };
            let head = if let Some(names) = struct_names {
                let parts: Vec<String> = names
                    .iter()
                    .zip(field_w)
                    .map(|((n, _), w)| format!("{n}: {w}"))
                    .collect();
                format!("{ctor} {{ {} }}", parts.join(", "))
            } else if arity == 0 {
                ctor
            } else {
                format!("{ctor}({})", field_w.join(", "))
            };
            let mut out = vec![head];
            out.extend(rest_w.iter().cloned());
            return Some(out);
        }
    }
    None
}

/// Remplace les `Adt` dont le nom est un paramètre de type par `Ty::TypeParam`.
pub(crate) fn substitute_params(ty: Ty, params: &[String]) -> Ty {
    match ty {
        Ty::Adt { name, args: _ } if params.contains(&name) => Ty::TypeParam(name),
        Ty::Adt { name, args } => Ty::Adt {
            name,
            args: args
                .into_iter()
                .map(|a| substitute_params(a, params))
                .collect(),
        },
        Ty::Ref { mutable, inner } => Ty::Ref {
            mutable,
            inner: Box::new(substitute_params(*inner, params)),
        },
        Ty::RawPtr { mutable, inner } => Ty::RawPtr {
            mutable,
            inner: Box::new(substitute_params(*inner, params)),
        },
        Ty::Array { elem, len } => Ty::Array {
            elem: Box::new(substitute_params(*elem, params)),
            len,
        },
        Ty::Future(inner) => Ty::Future(Box::new(substitute_params(*inner, params))),
        Ty::FnPtr {
            params: ps,
            ret,
            c_abi,
        } => Ty::FnPtr {
            params: ps
                .into_iter()
                .map(|p| substitute_params(p, params))
                .collect(),
            ret: Box::new(substitute_params(*ret, params)),
            c_abi,
        },
        Ty::Dyn { interface, args } => Ty::Dyn {
            interface,
            args: args
                .into_iter()
                .map(|a| substitute_params(a, params))
                .collect(),
        },
        other => other,
    }
}

pub(crate) fn collect_type_params(expected: &Ty, actual: &Ty, map: &mut HashMap<String, Ty>) {
    // associe les paramètres de type de `expected` aux types concrets
    match (expected, actual) {
        (Ty::TypeParam(name), concrete) => {
            map.entry(name.clone()).or_insert_with(|| concrete.clone());
        }
        (Ty::Adt { args: e, .. }, Ty::Adt { args: a, .. }) => {
            for (e, a) in e.iter().zip(a.iter()) {
                collect_type_params(e, a, map);
            }
        }
        (Ty::Dyn { args: e, .. }, Ty::Dyn { args: a, .. }) => {
            for (e, a) in e.iter().zip(a.iter()) {
                collect_type_params(e, a, map);
            }
        }
        (Ty::Array { elem: e, .. }, Ty::Array { elem: a, .. }) => {
            collect_type_params(e, a, map);
        }
        (Ty::Ref { inner: e, .. }, Ty::Ref { inner: a, .. }) => {
            collect_type_params(e, a, map);
        }
        // `*mut T` face à `*mut i64` (mutabilité ignorée : la
        // conversion `*mut` → `*const` est vérifiée par `unify`)
        (Ty::RawPtr { inner: e, .. }, Ty::RawPtr { inner: a, .. }) => {
            collect_type_params(e, a, map);
        }
        (Ty::Future(e), Ty::Future(a)) => {
            collect_type_params(e, a, map);
        }
        // `fn(T) -> U` face à `fn(i64) -> bool` lie `T` et `U`
        (
            Ty::FnPtr {
                params: ep,
                ret: er,
                ..
            },
            Ty::FnPtr {
                params: ap,
                ret: ar,
                ..
            },
        ) => {
            for (e, a) in ep.iter().zip(ap.iter()) {
                collect_type_params(e, a, map);
            }
            collect_type_params(er, ar, map);
        }
        _ => {}
    }
}

/// Substitue les paramètres de type d'un enum/générique par les
/// arguments concrets (`T` → `i64` dans `Option<i64>`).
pub(crate) fn instantiate(ty: &Ty, params: &[String], args: &[Ty]) -> Ty {
    match ty {
        Ty::Adt { name, .. } if params.iter().any(|p| p == name) => {
            let i = params.iter().position(|p| p == name).unwrap_or(0);
            args.get(i).cloned().unwrap_or(Ty::Error)
        }
        Ty::Adt { name, args: inner } => Ty::Adt {
            name: name.clone(),
            args: inner.iter().map(|a| instantiate(a, params, args)).collect(),
        },
        // variables de type déjà substituées (`substitute_params`)
        Ty::TypeParam(name) if params.iter().any(|p| p == name) => {
            let i = params.iter().position(|p| p == name).unwrap_or(0);
            args.get(i).cloned().unwrap_or(Ty::Error)
        }
        Ty::Ref { mutable, inner } => Ty::Ref {
            mutable: *mutable,
            inner: Box::new(instantiate(inner, params, args)),
        },
        Ty::RawPtr { mutable, inner } => Ty::RawPtr {
            mutable: *mutable,
            inner: Box::new(instantiate(inner, params, args)),
        },
        Ty::Array { elem, len } => Ty::Array {
            elem: Box::new(instantiate(elem, params, args)),
            len: *len,
        },
        Ty::Future(inner) => Ty::Future(Box::new(instantiate(inner, params, args))),
        Ty::FnPtr {
            params: ps,
            ret,
            c_abi,
        } => Ty::FnPtr {
            params: ps.iter().map(|p| instantiate(p, params, args)).collect(),
            ret: Box::new(instantiate(ret, params, args)),
            c_abi: *c_abi,
        },
        Ty::Dyn {
            interface,
            args: inner,
        } => Ty::Dyn {
            interface: interface.clone(),
            args: inner.iter().map(|a| instantiate(a, params, args)).collect(),
        },
        other => other.clone(),
    }
}

/// `true` si le type contient un paramètre de type non instancié.
pub(crate) fn contains_type_param(ty: &Ty) -> bool {
    match ty {
        Ty::TypeParam(_) => true,
        Ty::Adt { args, .. } | Ty::Dyn { args, .. } => args.iter().any(contains_type_param),
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => contains_type_param(inner),
        Ty::Array { elem, .. } => contains_type_param(elem),
        Ty::Future(inner) => contains_type_param(inner),
        Ty::FnPtr { params, ret, .. } => {
            params.iter().any(contains_type_param) || contains_type_param(ret)
        }
        _ => false,
    }
}
