//! Résolution des noms de premier niveau (étape 3, première moitié).
//!
//! Construit la table des symboles d'un fichier : structures, enums,
//! fonctions libres et méthodes d'`impl`, avec conversion des types
//! syntaxiques en types sémantiques. La résolution fine des chemins
//! dans les expressions est faite par `types.rs`.

use std::collections::HashMap;

use crate::ast::{AstFile, FunctionDecl, TopLevelItem};
use crate::diagnostic::{Diagnostic, DiagnosticPhase};
use crate::types::Ty;

#[derive(Clone, Debug)]
pub struct StructInfo {
    pub name: String,
    pub type_params: Vec<String>,
    pub fields: Vec<(String, Ty)>,
    pub repr_c: bool,
    pub align: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct EnumInfo {
    pub name: String,
    pub type_params: Vec<String>,
    /// (nom de variante, types des payloads)
    pub variants: Vec<(String, Vec<Ty>)>,
}

#[derive(Clone, Debug)]
pub struct FnSig {
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub is_async: bool,
    pub is_extern: bool,
    pub is_export: bool,
    pub is_unsafe: bool,
    pub has_body: bool,
    /// Paramètres de type de la fonction (et de l'`impl` pour les
    /// méthodes, dans cet ordre) — monomorphisés à l'appel.
    pub type_params: Vec<String>,
    /// Nombre de paramètres de type venus de l'`impl` (liés par le
    /// receveur) — les suivants appartiennent à la méthode.
    pub impl_param_count: usize,
    /// `Some(mutable)` pour les méthodes `&self`/`&mut self` ;
    /// `None` pour `self` par valeur ou les fonctions libres.
    pub self_ref: Option<bool>,
    /// Type `self` déclaré par l'`impl` (`Box<T>`, `Box<i64>`…),
    /// paramètres sous forme `Adt` brute — `None` pour les fonctions
    /// libres. Sert à lier les paramètres de type de l'`impl` au
    /// type concret du receveur.
    pub self_form: Option<Ty>,
    /// bornes `T: Interface<A>` des paramètres de type (de l'`impl`, puis de
    /// la fonction) : `(paramètre, interfaces exigées)`
    pub bounds: Vec<(String, Vec<BoundRef>)>,
    /// interface (nom qualifié) dont cette méthode est l'implémentation ;
    /// `None` pour une fonction libre ou une méthode inhérente
    pub interface: Option<String>,
    /// fonction associée : aucun receveur (`fn new() -> Self`), appelée
    /// `Type::new()` ou `T::new()` (`self_ref` vaut `None` comme pour `self`)
    pub is_static: bool,
}

/// Identifiant d'une implémentation d'interface, utilisé dans le « slot » de
/// ses méthodes : `Ord`, `Convert<i64>`. Sans `::` (le nom MIR d'une méthode
/// est `Type::slot`, coupé au dernier `::`).
pub fn interface_slot_id(interface: &str, args: &[Ty]) -> String {
    Ty::Adt {
        name: interface.to_string(),
        args: args.to_vec(),
    }
    .display()
    .replace("::", ".")
}

/// Slot d'une méthode dans la table `(type, slot)` : le nom lui-même pour une
/// méthode inhérente, `nom@Interface` pour une méthode d'`impl Interface`.
/// C'est ce qui permet à deux interfaces de partager un nom de méthode.
pub fn method_slot(plain: &str, slot_id: Option<&str>) -> String {
    match slot_id {
        Some(id) => format!("{plain}@{id}"),
        None => plain.to_string(),
    }
}

/// Slot de la méthode `plain` dans l'`impl` `imp` (inhérent ou d'interface).
pub fn impl_method_slot(imp: &crate::ast::ImplDecl, plain: &str) -> String {
    let id = imp
        .interface
        .as_ref()
        .and_then(bound_ref_of)
        .map(|bound| interface_slot_id(&bound.interface, &bound.args));
    method_slot(plain, id.as_deref())
}

/// Nom de méthode sans son éventuel suffixe `@Interface`.
pub fn plain_method_name(slot: &str) -> &str {
    slot.split_once('@').map_or(slot, |(plain, _)| plain)
}

/// Une borne `Interface<A, B>` posée sur un paramètre de type.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundRef {
    pub interface: String,
    pub args: Vec<Ty>,
}

/// `interface Nom<P> { … }` : un comportement implémentable.
#[derive(Clone, Debug)]
pub struct InterfaceInfo {
    pub name: String,
    pub type_params: Vec<String>,
    /// méthodes de l'interface : `(nom, signature, fournie par défaut)`.
    /// Dans la signature, `Self` est `Ty::SelfT` et les paramètres de
    /// l'interface sont des `Ty::Adt` bruts portant leur nom.
    pub methods: Vec<(String, FnSig, bool)>,
}

/// `impl<P: Borne> Interface<A> for Cible { … }`
#[derive(Clone, Debug)]
pub struct ImplInfo {
    pub interface: String,
    /// arguments de l'interface, en termes des paramètres de l'`impl`
    pub interface_args: Vec<Ty>,
    /// type implémenté, paramètres de l'`impl` sous forme `Adt` brute
    pub target: Ty,
    pub impl_params: Vec<String>,
    /// bornes que l'`impl` pose sur ses propres paramètres
    pub bounds: Vec<(String, Vec<BoundRef>)>,
    pub span: crate::source::Span,
    /// identifiant d'interface des slots de ses méthodes (`Ord`, `Convert<i64>`)
    pub slot_id: String,
}

impl ImplInfo {
    /// Slot de la méthode `plain` dans cet `impl`.
    pub fn slot(&self, plain: &str) -> String {
        method_slot(plain, Some(&self.slot_id))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub interfaces: HashMap<String, InterfaceInfo>,
    pub impls: Vec<ImplInfo>,
    pub structs: HashMap<String, StructInfo>,
    pub enums: HashMap<String, EnumInfo>,
    pub functions: HashMap<String, FnSig>,
    /// (type, méthode) → signature ; `self` est exclu des params
    pub methods: HashMap<(String, String), FnSig>,
    /// clé (`f` ou `Type::méthode`) → résumé d'origine des références
    /// retournées ; partagé entre fichiers pour l'analyse d'ownership
    pub call_origins: HashMap<String, crate::ownership::CallOriginSummary>,
    /// position de la déclaration de chaque méthode, pour signaler les
    /// doublons trouvés en fusionnant les fichiers
    pub method_spans: HashMap<(String, String), crate::source::Span>,
    pub interface_spans: HashMap<String, crate::source::Span>,
    /// (type, nom simple) → slots des méthodes de ce nom, pour retrouver les
    /// candidates d'un appel `x.nom(..)` sans parcourir toute la table
    pub method_index: HashMap<(String, String), Vec<String>>,
}

impl Program {
    /// Enregistre une méthode (et son index par nom simple).
    pub fn insert_method(&mut self, type_key: String, slot: String, sig: FnSig) {
        let plain = plain_method_name(&slot).to_string();
        let slots = self
            .method_index
            .entry((type_key.clone(), plain))
            .or_default();
        if !slots.contains(&slot) {
            slots.push(slot.clone());
        }
        self.methods.insert((type_key, slot), sig);
    }

    /// Slots des méthodes de nom simple `plain` pour le type `type_key`.
    pub fn method_slots(&self, type_key: &str, plain: &str) -> &[String] {
        self.method_index
            .get(&(type_key.to_string(), plain.to_string()))
            .map_or(&[], Vec::as_slice)
    }

    /// Méthode `plain` du type `type_key` quand le choix est sans ambiguïté :
    /// la méthode inhérente si elle existe, sinon l'unique implémentation
    /// d'interface. Repli des étapes qui n'ont pas la décision du vérificateur.
    pub fn lookup_method(&self, type_key: &str, plain: &str) -> Option<(&String, &FnSig)> {
        let slots = self.method_slots(type_key, plain);
        let chosen = slots
            .iter()
            .find(|slot| !slot.contains('@'))
            .or_else(|| (slots.len() == 1).then(|| &slots[0]))?;
        self.methods
            .get(&(type_key.to_string(), chosen.clone()))
            .map(|sig| (chosen, sig))
    }

    /// L'`impl` de `interface<args>` qui couvre le type concret `ty`, avec ses
    /// paramètres d'`impl` liés (`impl<T> Show for Pair<T>` pour `Pair<i64>`
    /// lie `T = i64`). `args` vide : n'importe quels arguments d'interface.
    pub fn find_impl(&self, ty: &Ty, interface: &str, args: &[Ty]) -> Option<&ImplInfo> {
        self.impls
            .iter()
            .find(|imp| imp.interface == interface && impl_matches(imp, ty, args))
    }

    /// Fusionne le `Program` d'un fichier dans le programme global. Les
    /// méthodes sont indexées par `(type, nom)` pour tout le programme : deux
    /// fichiers qui en définissent une pour le même type (une `impl` de
    /// l'interface `Ord` de la std pour `i64` et la sienne, par exemple) se
    /// heurteraient au codegen ; on les refuse ici, avec la position du
    /// doublon, plutôt que de laisser l'un écraser l'autre.
    pub fn merge_file(&mut self, other: Program) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        let Program {
            interfaces,
            impls,
            structs,
            enums,
            functions,
            methods,
            call_origins,
            method_spans,
            interface_spans,
            method_index: _,
        } = other;
        for (name, info) in interfaces {
            if self.interfaces.contains_key(&name) {
                if let Some(span) = interface_spans.get(&name) {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticPhase::Semantic,
                        *span,
                        format!("l'interface '{name}' est déjà déclarée dans un autre module"),
                    ));
                }
                continue;
            }
            self.interfaces.insert(name, info);
        }
        // ordre de déclaration : l'ordre des candidates d'une méthode (et donc
        // les diagnostics d'ambiguïté) ne doit pas dépendre de la `HashMap`
        let mut methods: Vec<_> = methods.into_iter().collect();
        methods.sort_by_key(|(key, _)| method_spans.get(key).map_or(usize::MAX, |span| span.start));
        for (key, sig) in methods {
            if self.methods.contains_key(&key) {
                if let Some(span) = method_spans.get(&key) {
                    let (type_key, slot) = (&key.0, &key.1);
                    let (message, help) = match &sig.interface {
                        Some(interface) => (
                            format!(
                                "l'interface '{interface}' est déjà implémentée pour le type '{type_key}' dans un autre module (méthode '{}')",
                                plain_method_name(slot)
                            ),
                            "une interface s'implémente une seule fois par type dans tout le programme",
                        ),
                        None => (
                            format!(
                                "la méthode '{slot}' est déjà définie pour le type '{type_key}' dans un autre module"
                            ),
                            "une méthode inhérente est unique par type dans tout le programme : renommer l'une des deux",
                        ),
                    };
                    diagnostics.push(
                        Diagnostic::new(DiagnosticPhase::Semantic, *span, message).with_help(help),
                    );
                }
                continue;
            }
            self.insert_method(key.0, key.1, sig);
        }
        self.impls.extend(impls);
        self.structs.extend(structs);
        self.enums.extend(enums);
        self.functions.extend(functions);
        self.call_origins.extend(call_origins);
        diagnostics
    }
}

/// `imp` s'applique-t-il au type concret `ty` (cible et arguments d'interface) ?
fn impl_matches(imp: &ImplInfo, ty: &Ty, args: &[Ty]) -> bool {
    let target = crate::types::substitute_params(imp.target.clone(), &imp.impl_params);
    let mut bound: HashMap<String, Ty> = HashMap::new();
    crate::types::collect_type_params(&target, ty, &mut bound);
    let fixed: Vec<Ty> = imp
        .impl_params
        .iter()
        .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
        .collect();
    if crate::types::instantiate(&target, &imp.impl_params, &fixed) != *ty {
        return false;
    }
    if args.is_empty() {
        return true;
    }
    let interface_args: Vec<Ty> = imp
        .interface_args
        .iter()
        .map(|a| {
            crate::types::instantiate(
                &crate::types::substitute_params(a.clone(), &imp.impl_params),
                &imp.impl_params,
                &fixed,
            )
        })
        .collect();
    interface_args == args
}

pub fn collect(file: &AstFile) -> (Program, Vec<Diagnostic>) {
    let mut program = Program::default();
    let mut diagnostics = Vec::new();

    // types génériques intégrés (spec §types) : Option<T>, Result<T, E>
    seed_builtin_enums(&mut program);

    // premier passage : structures et enums
    for item in &file.items {
        match item {
            TopLevelItem::Struct(decl) => {
                collect_struct(&mut program, decl, &mut diagnostics);
            }
            TopLevelItem::Enum(decl) => {
                collect_enum(&mut program, decl);
            }
            TopLevelItem::Interface(decl) => {
                collect_interface(&mut program, decl, &mut diagnostics);
            }
            _ => {}
        }
    }

    // second passage : fonctions libres et méthodes
    for item in &file.items {
        match item {
            TopLevelItem::Function(function) => {
                validate_attributes(
                    &function.attributes,
                    &["extern", "export", "link"],
                    &mut diagnostics,
                );
                collect_function(
                    &mut program,
                    function,
                    &ImplContext {
                        type_key: None,
                        provider: None,
                        params: &[],
                        self_ty: None,
                        bounds: &[],
                    },
                    &mut diagnostics,
                );
            }
            TopLevelItem::Impl(imp) => {
                collect_impl(&mut program, imp, &mut diagnostics);
            }
            _ => {}
        }
    }
    program.call_origins = crate::ownership::collect_call_origin_summaries(file);
    (program, diagnostics)
}

/// Premier passage : enregistre une structure (champs, `@repr(C)`, `@align`).
fn collect_struct(
    program: &mut Program,
    decl: &crate::ast::StructDecl,
    diagnostics: &mut Vec<Diagnostic>,
) {
    validate_attributes(&decl.attributes, &["repr", "align"], diagnostics);
    if program.structs.contains_key(&decl.name.name) {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            decl.name.span,
            format!("déclaration en double de la structure '{}'", decl.name.name),
        ));
        return;
    }
    let fields = decl
        .fields
        .iter()
        .map(|f| (f.name.name.clone(), crate::types::ty_of(&f.ty)))
        .collect();
    let type_params = type_param_names(&decl.type_params);
    let repr_c = decl.attributes.iter().any(|a| a.name.name == "repr");
    if repr_c && !type_params.is_empty() {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            decl.name.span,
            "@repr(C) ne peut pas être appliqué à une structure générique",
        ));
    }
    let align = decl
        .attributes
        .iter()
        .find(|attribute| attribute.name.name == "align")
        .and_then(attribute_alignment);
    program.structs.insert(
        decl.name.name.clone(),
        StructInfo {
            name: decl.name.name.clone(),
            type_params,
            fields,
            repr_c,
            align,
        },
    );
}

/// Premier passage : enregistre un enum et les types de ses variantes.
fn collect_enum(program: &mut Program, decl: &crate::ast::EnumDecl) {
    let variants = decl
        .variants
        .iter()
        .map(|v| {
            (
                v.name.name.clone(),
                v.fields
                    .as_ref()
                    .map(|fs| fs.iter().map(crate::types::ty_of).collect())
                    .unwrap_or_default(),
            )
        })
        .collect();
    let type_params = type_param_names(&decl.type_params);
    program.enums.insert(
        decl.name.name.clone(),
        EnumInfo {
            name: decl.name.name.clone(),
            type_params,
            variants,
        },
    );
}

/// Premier passage : enregistre une interface et les signatures de ses
/// méthodes (doublons signalés).
fn collect_interface(
    program: &mut Program,
    decl: &crate::ast::InterfaceDecl,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if program.interfaces.contains_key(&decl.name.name) {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            decl.name.span,
            format!("déclaration en double de l'interface '{}'", decl.name.name),
        ));
        return;
    }
    let iface_params = type_param_names(&decl.type_params);
    let mut seen: Vec<&str> = Vec::new();
    let methods = decl
        .methods
        .iter()
        .filter_map(|method| {
            if seen.contains(&method.name.name.as_str()) {
                diagnostics.push(Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    method.name.span,
                    format!(
                        "méthode '{}' déclarée deux fois dans l'interface '{}'",
                        method.name.name, decl.name.name
                    ),
                ));
                return None;
            }
            seen.push(method.name.name.as_str());
            let sig = signature_of(method, false, false, &[], None, &[]);
            Some((method.name.name.clone(), sig, method.body.is_some()))
        })
        .collect();
    program
        .interface_spans
        .insert(decl.name.name.clone(), decl.name.span);
    program.interfaces.insert(
        decl.name.name.clone(),
        InterfaceInfo {
            name: decl.name.name.clone(),
            type_params: iface_params,
            methods,
        },
    );
}

/// Second passage : enregistre un bloc `impl` (et l'`ImplInfo` d'une
/// interface implémentée) puis chacune de ses méthodes.
fn collect_impl(
    program: &mut Program,
    imp: &crate::ast::ImplDecl,
    diagnostics: &mut Vec<Diagnostic>,
) {
    // clé des méthodes : nom du type (chemin) ou type primitif
    // (`impl Ord for i64` → "i64")
    let key = crate::types::impl_type_name(&imp.ty);
    if key.is_empty() {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticPhase::Semantic,
                imp.ty.span(),
                "un `impl` ne peut cibler qu'un struct, un enum ou un type primitif",
            )
            .with_help(
                "pas d'`impl` pour une référence, un pointeur, un tableau ou un \
                 pointeur de fonction : l'écrire pour le type pointé",
            ),
        );
        return;
    }
    let type_name = Some(key);
    let impl_params = type_param_names(&imp.type_params);
    let impl_bounds = bounds_of(&imp.type_params);
    // (nom d'interface, identifiant de slot) de cet `impl`
    let mut provider: Option<(String, String)> = None;
    if let Some(interface) = &imp.interface {
        if let Some(bound) = bound_ref_of(interface) {
            let slot_id = interface_slot_id(&bound.interface, &bound.args);
            provider = Some((bound.interface.clone(), slot_id.clone()));
            program.impls.push(ImplInfo {
                interface: bound.interface,
                interface_args: bound.args,
                target: crate::types::ty_of(&imp.ty),
                impl_params: impl_params.clone(),
                bounds: impl_bounds.clone(),
                span: imp.span,
                slot_id,
            });
        }
    }
    for method in &imp.methods {
        validate_attributes(
            &method.attributes,
            &["extern", "export", "link"],
            diagnostics,
        );
        collect_function(
            program,
            method,
            &ImplContext {
                type_key: type_name.as_deref(),
                provider: provider.as_ref(),
                params: &impl_params,
                self_ty: Some(&imp.ty),
                bounds: &impl_bounds,
            },
            diagnostics,
        );
    }
}

/// Attributs v0.1 : noms connus uniquement, sans doublon et arguments typés.
fn validate_attributes(
    attrs: &[crate::ast::Attribute],
    allowed: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut seen: Vec<&str> = Vec::new();
    for attr in attrs {
        let name = attr.name.name.as_str();
        if !allowed.contains(&name) {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    attr.name.span,
                    format!("attribut '{name}' inconnu"),
                )
                .with_help(format!("attributs autorisés : {}", allowed.join(", "))),
            );
            continue;
        }
        if seen.contains(&name) {
            diagnostics.push(Diagnostic::new(
                DiagnosticPhase::Semantic,
                attr.name.span,
                format!("attribut '{name}' dupliqué"),
            ));
            continue;
        }
        seen.push(name);
        let valid = match name {
            "repr" => matches!(
                attr.args.as_slice(),
                [crate::ast::AttributeArg::Identifier(identifier)] if identifier.name == "C"
            ),
            "extern" | "export" => matches!(
                attr.args.as_slice(),
                [crate::ast::AttributeArg::StringLiteral(crate::ast::Literal::String { text, .. })]
                    if text == "C"
            ),
            "link" => matches!(
                attr.args.as_slice(),
                [crate::ast::AttributeArg::StringLiteral(crate::ast::Literal::String { text, .. })]
                    if is_library_name(text)
            ),
            "align" => {
                attr.args.len() == 1
                    && matches!(
                        attr.args.first(),
                        Some(crate::ast::AttributeArg::IntegerLiteral(crate::ast::Literal::Integer { text, .. }))
                            if parse_alignment(text).is_some_and(|alignment| alignment.is_power_of_two() && alignment <= (1 << 29))
                    )
            }
            _ => true,
        };
        if !valid {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    attr.span,
                    match name {
                        "repr" => "@repr attend l'argument C".to_string(),
                        "link" => "@link attend le nom d'une bibliothèque".to_string(),
                        "align" => {
                            "@align attend une puissance de deux valide pour la cible".to_string()
                        }
                        _ => format!("@{name} attend l'argument \"C\""),
                    },
                )
                .with_help(if name == "align" {
                    "utiliser un entier puissance de deux compris entre 1 et 536870912"
                } else if name == "link" {
                    "par exemple @link(\"m\") pour libm (lettres, chiffres, '_', '-', '.', '+')"
                } else {
                    "seule l'ABI C est supportée en v0.1"
                }),
            );
        }
    }
}

/// Nom de bibliothèque accepté par `@link` : passé à l'éditeur de liens
/// en `-l<nom>`, donc non vide et sans espace ni séparateur de chemin.
pub fn is_library_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
}

fn attribute_alignment(attribute: &crate::ast::Attribute) -> Option<u64> {
    let [crate::ast::AttributeArg::IntegerLiteral(crate::ast::Literal::Integer { text, .. })] =
        attribute.args.as_slice()
    else {
        return None;
    };
    parse_alignment(text)
}

fn parse_alignment(text: &str) -> Option<u64> {
    let (digits, _) = crate::types::split_int_suffix(text);
    let digits: String = digits
        .chars()
        .filter(|character| *character != '_')
        .collect();
    let (radix, digits) = if let Some(digits) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        (16, digits)
    } else if let Some(digits) = digits
        .strip_prefix("0b")
        .or_else(|| digits.strip_prefix("0B"))
    {
        (2, digits)
    } else if let Some(digits) = digits
        .strip_prefix("0o")
        .or_else(|| digits.strip_prefix("0O"))
    {
        (8, digits)
    } else {
        (10, digits.as_str())
    };
    u64::from_str_radix(digits, radix).ok()
}

/// Contexte d'`impl` d'une méthode à collecter.
struct ImplContext<'a> {
    /// clé du type cible (`None` : fonction libre)
    type_key: Option<&'a str>,
    /// (interface, identifiant de slot) pour un `impl Interface for …`
    provider: Option<&'a (String, String)>,
    params: &'a [String],
    self_ty: Option<&'a crate::ast::Type>,
    bounds: &'a [(String, Vec<BoundRef>)],
}

fn collect_function(
    program: &mut Program,
    function: &FunctionDecl,
    context: &ImplContext,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ImplContext {
        type_key: impl_type,
        provider,
        params: impl_params,
        self_ty: impl_self,
        bounds: impl_bounds,
    } = *context;
    let mut extern_ = false;
    let mut export = false;
    let mut link = false;
    // les attributs sont validés en amont par `validate_attributes`
    // (noms connus, sans doublon, argument "C")
    for attr in &function.attributes {
        match attr.name.name.as_str() {
            "extern" => extern_ = true,
            "export" => export = true,
            "link" => link = true,
            _ => {}
        }
    }
    if link && !extern_ {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            function.name.span,
            "@link exige une fonction @extern(\"C\")",
        ));
    }
    if extern_ && function.body.is_some() {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            function.name.span,
            "@extern(\"C\") exige une fonction sans corps",
        ));
    }
    if export && function.body.is_none() {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            function.name.span,
            "@export(\"C\") exige une fonction avec corps",
        ));
    }
    if (extern_ || export) && function.is_async {
        diagnostics.push(Diagnostic::new(
            DiagnosticPhase::Semantic,
            function.name.span,
            "une fonction async ne peut pas être déclarée @extern ou @export",
        ));
    }
    let mut sig = signature_of(
        function,
        extern_,
        export,
        impl_params,
        impl_self,
        impl_bounds,
    );
    if let Some(type_name) = impl_type {
        // méthode inhérente : son nom ; méthode d'`impl Interface` :
        // `nom@Interface` (deux interfaces peuvent partager un nom)
        let slot = method_slot(&function.name.name, provider.map(|(_, id)| id.as_str()));
        sig.interface = provider.map(|(interface, _)| interface.clone());
        let key = (type_name.to_string(), slot);
        if program.methods.contains_key(&key) {
            let message = match provider {
                Some((interface, _)) => format!(
                    "méthode '{}' déjà définie pour ce type par une autre implémentation de '{interface}'",
                    function.name.name
                ),
                None => format!("méthode '{}' déjà définie pour ce type", function.name.name),
            };
            diagnostics.push(Diagnostic::new(
                DiagnosticPhase::Semantic,
                function.name.span,
                message,
            ));
        }
        program.method_spans.insert(key.clone(), function.name.span);
        program.insert_method(key.0, key.1, sig);
    } else {
        if program.functions.contains_key(&function.name.name) {
            diagnostics.push(Diagnostic::new(
                DiagnosticPhase::Semantic,
                function.name.span,
                format!("fonction '{}' déjà définie", function.name.name),
            ));
        }
        program.functions.insert(function.name.name.clone(), sig);
    }
}

/// `Option<T>`, `Result<T, E>` et `ConversionError` sont des enums intégrés
/// (spec §types).
fn seed_builtin_enums(program: &mut Program) {
    let param = |name: &str| Ty::Adt {
        name: name.to_string(),
        args: Vec::new(),
    };
    program
        .enums
        .entry("Option".to_string())
        .or_insert(EnumInfo {
            name: "Option".to_string(),
            type_params: vec!["T".to_string()],
            variants: vec![
                ("None".to_string(), Vec::new()),
                ("Some".to_string(), vec![param("T")]),
            ],
        });
    program
        .enums
        .entry("Result".to_string())
        .or_insert(EnumInfo {
            name: "Result".to_string(),
            type_params: vec!["T".to_string(), "E".to_string()],
            variants: vec![
                ("Ok".to_string(), vec![param("T")]),
                ("Err".to_string(), vec![param("E")]),
            ],
        });
    program
        .enums
        .entry("ConversionError".to_string())
        .or_insert(EnumInfo {
            name: "ConversionError".to_string(),
            type_params: Vec::new(),
            variants: vec![
                ("OutOfRange".to_string(), Vec::new()),
                ("Inexact".to_string(), Vec::new()),
            ],
        });
}

pub(crate) fn type_param_names(params: &[crate::ast::TypeParam]) -> Vec<String> {
    params
        .iter()
        .filter_map(|p| match p {
            crate::ast::TypeParam::Ident(id, _) => Some(id.name.clone()),
            _ => None,
        })
        .collect()
}

/// Bornes `T: Interface + Autre` d'une liste de paramètres de type.
pub(crate) fn bounds_of(params: &[crate::ast::TypeParam]) -> Vec<(String, Vec<BoundRef>)> {
    params
        .iter()
        .filter_map(|param| match param {
            crate::ast::TypeParam::Ident(name, bounds) if !bounds.is_empty() => Some((
                name.name.clone(),
                bounds.iter().filter_map(bound_ref_of).collect(),
            )),
            _ => None,
        })
        .collect()
}

/// `Interface<A>` (un `Type::Path`) → borne.
pub(crate) fn bound_ref_of(ty: &crate::ast::Type) -> Option<BoundRef> {
    let crate::ast::Type::Path { path, type_args } = ty else {
        return None;
    };
    Some(BoundRef {
        interface: path.segments.last()?.name.clone(),
        args: type_args
            .iter()
            .filter_map(|arg| match arg {
                crate::ast::TypeArg::Type(inner) => Some(crate::types::ty_of(inner)),
                crate::ast::TypeArg::Lifetime(_) => None,
            })
            .collect(),
    })
}

fn signature_of(
    function: &FunctionDecl,
    extern_: bool,
    export: bool,
    impl_params: &[String],
    impl_self: Option<&crate::ast::Type>,
    impl_bounds: &[(String, Vec<BoundRef>)],
) -> FnSig {
    let mut params = Vec::new();
    let mut self_ref = None;
    // `Self` dans les types de la signature = le type de l'`impl`
    let self_sem = impl_self.map(crate::types::ty_of);
    for param in &function.params {
        match &param.kind {
            crate::ast::ParamKind::Receiver(receiver) => {
                self_ref = match receiver.kind {
                    crate::ast::ReceiverKind::Value => None,
                    crate::ast::ReceiverKind::Ref { mutable } => Some(mutable),
                };
            }
            crate::ast::ParamKind::Named { ty, .. } => params.push(crate::types::substitute_self(
                crate::types::ty_of(ty),
                self_sem.as_ref(),
            )),
        }
    }
    let ret = function
        .return_type
        .as_ref()
        .map(|t| crate::types::substitute_self(crate::types::ty_of(t), self_sem.as_ref()))
        .unwrap_or(Ty::Void);
    FnSig {
        params,
        ret: if function.is_async {
            Ty::Future(Box::new(ret))
        } else {
            ret
        },
        is_async: function.is_async,
        is_extern: extern_,
        is_export: export,
        is_unsafe: function.is_unsafe,
        has_body: function.body.is_some(),
        // params de l'impl d'abord (liés par le receveur), puis ceux
        // de la méthode
        type_params: impl_params
            .iter()
            .cloned()
            .chain(type_param_names(&function.type_params))
            .collect(),
        impl_param_count: impl_params.len(),
        self_ref,
        self_form: impl_self.map(crate::types::ty_of),
        bounds: impl_bounds
            .iter()
            .cloned()
            .chain(bounds_of(&function.type_params))
            .collect(),
        interface: None,
        is_static: !function
            .params
            .iter()
            .any(|p| matches!(p.kind, crate::ast::ParamKind::Receiver(_))),
    }
}
