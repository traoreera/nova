//! Analyse ownership/emprunts v0.1 sur l'AST (étape 4, partie syntaxique).
//!
//! L'analyse utilise le TypeEnv pour déterminer la copiable des liaisons.
//! Elle suit les provenances de références dans les alias et agrégats; les
//! résumés de signature relient les retours de références aux arguments des
//! appels. Les formes dont l'origine interprocédurale ne peut pas être prouvée
//! restent refusées. Les signatures qui exposent plusieurs durées de vie de
//! retour conservent séparément les origines de chaque paramètre lié.

use std::collections::{HashMap, HashSet};

use crate::ast::{
    AstFile, Block, ElseBranch, ExceptClause, Expr, ExprKind, FunctionDecl, Identifier, MatchArm,
    MatchArmBody, ParamKind, Pattern, ReceiverKind, Statement, StatementKind, TopLevelItem,
};
use crate::diagnostic::{Diagnostic, DiagnosticPhase};
use crate::resolve::Program;
use crate::source::{SourceFile, Span};
use crate::types::TypeEnv;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Shared,
    Mut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BindState {
    Uninit,
    Init,
    Moved,
    MaybeMoved,
}

#[derive(Clone, Debug)]
struct Binding {
    uid: usize,
    mutable: bool,
    copyable: bool,
    state: BindState,
    depth: usize,
    ref_kind: Option<RefKind>,
    reference_origins: Vec<ReferenceOrigin>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ReferenceOrigin {
    Parameter(String),
    Local(String),
    Static,
    Unknown,
}

#[derive(Clone, Debug)]
struct Borrow {
    target: String,
    /// Champs successifs depuis la liaison racine que l'emprunt couvre
    /// (`&mut p.a.b` → `["a", "b"]`) ; vide = toute la liaison. Deux emprunts
    /// de la même racine ne se gênent que si l'un des chemins est un préfixe
    /// de l'autre : `&mut p.a` et `&mut p.b` coexistent.
    path: Vec<String>,
    kind: RefKind,
    temp: bool,
    depth: usize,
    /// uids des liaisons qui détiennent la référence issue de
    /// l'emprunt (`let r = &x` → `r`). L'emprunt est vivant tant
    /// qu'au moins un porteur est vivant (NLL).
    carriers: Vec<usize>,
    /// Emprunt pris À TRAVERS une référence (`node.suivant()` avec
    /// `node: &Node`, `&p.a` avec `p: &mut Paire`) : il porte sur le référent,
    /// pas sur la liaison. Réaffecter la liaison (`node = next`) ne le
    /// contredit donc pas, et l'abandonne (`analyze_assignment`).
    via_ref: bool,
}

/// Résumé d'origine d'un appel : quels arguments (receveur compris, en
/// position 0) peuvent alimenter les références de la valeur retournée.
/// Publié dans `Program` pour que les appels entre fichiers (une méthode
/// de la std appelée depuis le programme) soient résolus comme les
/// appels locaux.
#[derive(Clone, Debug, Default)]
pub struct CallOriginSummary {
    pub(crate) argument_indices: Vec<usize>,
    pub(crate) returns_static: bool,
    pub(crate) is_known: bool,
    /// Pour une méthode `&mut self` : arguments (receveur = 0) que la
    /// méthode peut ranger DANS le receveur (`push(value: T)`,
    /// `insert(key: K, value: V)`). Leurs références vivent alors autant que
    /// le conteneur.
    pub(crate) stored_indices: Vec<usize>,
    /// Sous-ensemble de `argument_indices` qui n'alimente le résultat que par
    /// une sortie générique PAR VALEUR (`-> Option<T>`) : le résultat ne peut
    /// alors contenir que ce que l'argument porte (les références qu'il
    /// range), jamais une référence vers l'argument lui-même — `T` est choisi
    /// avant l'emprunt. `it.next()` ne retient donc pas `it` ; seul un résultat
    /// lié par une durée de vie (`-> &T`, `-> Option<&T>`) emprunte le receveur.
    pub(crate) value_indices: Vec<usize>,
}

impl CallOriginSummary {
    /// Forme textuelle de `nova owned` : `connu|inconnu statique|-
    /// args[i,j] stockés[k]`.
    pub fn describe(&self) -> String {
        let list = |v: &[usize]| {
            v.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            "{} {} args[{}] stockés[{}]",
            if self.is_known { "connu" } else { "inconnu" },
            if self.returns_static { "statique" } else { "-" },
            list(&self.argument_indices),
            list(&self.stored_indices)
        )
    }
}

#[derive(Clone)]
struct Env {
    scopes: Vec<HashMap<String, Binding>>,
    borrows: Vec<Borrow>,
    depth: usize,
    next_uid: usize,
}

impl Env {
    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut Binding> {
        self.scopes.iter_mut().rev().find_map(|s| s.get_mut(name))
    }

    fn declare(&mut self, name: &str, mutable: bool, copyable: bool) {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.scopes.last_mut().expect("scope").insert(
            name.to_string(),
            Binding {
                uid,
                mutable,
                copyable,
                state: BindState::Init,
                depth: self.depth,
                ref_kind: None,
                reference_origins: Vec::new(),
            },
        );
    }

    fn declare_ref_param(&mut self, name: &str, copyable: bool, contains_reference: bool) {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.scopes.last_mut().expect("scope").insert(
            name.to_string(),
            Binding {
                uid,
                mutable: false,
                copyable,
                state: BindState::Init,
                depth: self.depth,
                ref_kind: None,
                reference_origins: if contains_reference {
                    vec![ReferenceOrigin::Parameter(name.to_string())]
                } else {
                    Vec::new()
                },
            },
        );
    }
}

pub struct DropSite {
    pub span: Span,
    pub names: Vec<String>,
}

pub struct OwnershipReport {
    pub diagnostics: Vec<Diagnostic>,
    pub drops: Vec<DropSite>,
}

/// `env` : environnement de types produit par `types::check_typed`.
/// Quand il est disponible, la copiable d'une liaison vient de son
/// `Ty` réel au lieu de l'heuristique syntaxique.
pub fn analyze(
    _source: &SourceFile,
    file: &AstFile,
    env: Option<&TypeEnv>,
    program: Option<&Program>,
) -> OwnershipReport {
    let mut analyzer = Analyzer {
        diagnostics: Vec::new(),
        drops: Vec::new(),
        drop_stack: Vec::new(),
        fn_env: HashMap::new(),
        program,
        returns_reference: false,
        return_lifetimes: HashSet::new(),
        allowed_return_params: HashSet::new(),
        call_origins: collect_call_origin_summaries(file),
        dead_carriers: HashSet::new(),
        pinned_carriers: HashSet::new(),
        stmt_cursor: 0,
        dies_after: HashMap::new(),
        current_stmt: 0,
        used_uids: HashSet::new(),
        bounds: HashMap::new(),
        phantom_carriers: 0,
    };
    for item in &file.items {
        match item {
            TopLevelItem::Function(function) => {
                analyzer.analyze_function(function, env, &function.name.name, &[])
            }
            TopLevelItem::Impl(imp) => {
                let type_name = impl_key(&imp.ty);
                for method in &imp.methods {
                    let slot = crate::resolve::impl_method_slot(imp, &method.name.name);
                    let key = format!("{type_name}::{slot}");
                    analyzer.analyze_function(method, env, &key, &imp.type_params);
                }
            }
            _ => {}
        }
    }
    OwnershipReport {
        diagnostics: analyzer.diagnostics,
        drops: analyzer.drops,
    }
}

struct Analyzer<'a> {
    diagnostics: Vec<Diagnostic>,
    drops: Vec<DropSite>,
    drop_stack: Vec<Vec<String>>,
    fn_env: HashMap<String, crate::types::Ty>,
    program: Option<&'a Program>,
    returns_reference: bool,
    return_lifetimes: HashSet<String>,
    allowed_return_params: HashSet<String>,
    call_origins: HashMap<String, CallOriginSummary>,
    /// uids des liaisons dont le dernier usage est passé : les
    /// emprunts qu'elles portent ne bloquent plus (NLL).
    dead_carriers: HashSet<usize>,
    /// uids de liaisons détenant une référence dont la provenance
    /// n'a pas pu être suivie : tous les emprunts persistés restent
    /// vivants tant que la liaison est en portée (conservateur).
    pinned_carriers: HashSet<usize>,
    stmt_cursor: usize,
    /// index de statement → uids dont c'est le dernier usage.
    dies_after: HashMap<usize, Vec<usize>>,
    /// index du statement en cours d'analyse (pour savoir si c'est le
    /// dernier usage d'une liaison)
    current_stmt: usize,
    /// uids des liaisons utilisées au moins une fois dans la fonction ; une
    /// liaison absente d'ici ne sera jamais relue, donc ne peut retenir
    /// aucun emprunt
    used_uids: HashSet<usize>,
    /// bornes de la fonction analysée : paramètre de type → interfaces
    bounds: HashMap<String, Vec<String>>,
    /// compteur de porteurs factices (`usize::MAX - n`) : ils ne sont dans
    /// aucune portée, donc jamais vivants
    phantom_carriers: usize,
}

impl<'a> Analyzer<'a> {
    /// `true` seulement si le type de la liaison est CONNU et ne peut
    /// contenir aucune référence (scalaire, structure sans référence…). Un
    /// type inconnu (analyse sans `TypeEnv`) reste traité prudemment.
    fn binding_known_without_reference(&self, name: &str) -> bool {
        self.fn_env.get(name).is_some_and(|ty| {
            !semantic_ty_contains_reference(ty, self.program, &mut HashSet::new())
        })
    }

    fn binding_may_contain_reference(&self, name: &str) -> bool {
        self.fn_env
            .get(name)
            .is_some_and(|ty| semantic_ty_contains_reference(ty, self.program, &mut HashSet::new()))
    }

    fn prepare_return_lifetimes(
        &mut self,
        function: &FunctionDecl,
        impl_type_params: &[crate::ast::TypeParam],
    ) {
        self.returns_reference = false;
        self.return_lifetimes.clear();
        self.allowed_return_params.clear();

        let Some(return_type) = function.return_type.as_ref() else {
            return;
        };
        let mut output_lifetimes = Vec::new();
        collect_reference_lifetimes(return_type, &mut output_lifetimes);
        let generic_params = type_param_names(function, impl_type_params);
        let generic_return = ast_type_mentions_any_type_param(return_type, &generic_params);
        if output_lifetimes.is_empty() && !generic_return {
            return;
        }
        self.returns_reference = true;

        let declared_lifetimes: HashSet<String> = function
            .type_params
            .iter()
            .chain(impl_type_params)
            .filter_map(|param| match param {
                crate::ast::TypeParam::Lifetime(lifetime) => Some(lifetime.name.clone()),
                crate::ast::TypeParam::Ident(..) => None,
            })
            .collect();
        let (input_lifetimes, mut invalid_lifetime) =
            input_lifetimes(function, &declared_lifetimes);

        let mut returns_static = false;
        for lifetime in output_lifetimes {
            match lifetime {
                Some(name) if name == "static" => returns_static = true,
                Some(name) => {
                    self.return_lifetimes.insert(name.clone());
                    if !declared_lifetimes.contains(&name) || !input_lifetimes.contains(&name) {
                        invalid_lifetime = true;
                    }
                }
                None => {
                    // un receveur `self` par valeur compte aussi : sa valeur peut
                    // porter des références (`VecIter` garde un `&Vec<T>`), et les
                    // méthodes par défaut d'une interface recopiées dans un
                    // `impl Iterator<&T> for VecIter<T>` rendent `Vec<&T>`
                    let self_elision = function
                        .params
                        .iter()
                        .any(|param| matches!(&param.kind, ParamKind::Receiver(_)));
                    if self_elision {
                        self.allowed_return_params.insert("self".to_string());
                    } else {
                        invalid_lifetime = true;
                    }
                }
            }
        }

        for param in &function.params {
            let (name, ty) = match &param.kind {
                ParamKind::Named { name, ty } => (Some(name.name.as_str()), Some(ty)),
                ParamKind::Receiver(receiver) => {
                    if let Some(lifetime) = &receiver.lifetime {
                        if self.return_lifetimes.contains(&lifetime.name)
                            || lifetime.name == "static"
                        {
                            self.allowed_return_params.insert("self".to_string());
                        }
                    }
                    (Some("self"), None)
                }
            };
            let Some(name) = name else { continue };
            if let Some(ty) = ty {
                let mut lifetimes = Vec::new();
                collect_reference_lifetimes(ty, &mut lifetimes);
                if lifetimes_back_output(
                    &lifetimes,
                    &self.return_lifetimes,
                    returns_static && self.return_lifetimes.is_empty(),
                ) {
                    self.allowed_return_params.insert(name.to_string());
                }
            }
        }

        if generic_return && self.return_lifetimes.is_empty() {
            for param in &function.params {
                match &param.kind {
                    ParamKind::Receiver(_) => {
                        self.allowed_return_params.insert("self".to_string());
                    }
                    ParamKind::Named { name, .. } => {
                        self.allowed_return_params.insert(name.name.clone());
                    }
                }
            }
        }

        if invalid_lifetime {
            self.diagnostic(
                return_type.span(),
                "durée de vie de retour absente, non déclarée ou non liée à un paramètre emprunté",
                Some("déclarer une durée de vie nommée et la lier au paramètre retourné"),
            );
        }
    }

    fn analyze_function(
        &mut self,
        function: &FunctionDecl,
        type_env: Option<&TypeEnv>,
        key: &str,
        impl_type_params: &[crate::ast::TypeParam],
    ) {
        self.fn_env = type_env
            .and_then(|e| e.get(key))
            .cloned()
            .unwrap_or_default();
        self.prepare_return_lifetimes(function, impl_type_params);
        self.bounds = function
            .type_params
            .iter()
            .chain(impl_type_params)
            .filter_map(|param| match param {
                crate::ast::TypeParam::Ident(name, bounds) if !bounds.is_empty() => Some((
                    name.name.clone(),
                    bounds
                        .iter()
                        .filter_map(crate::resolve::bound_ref_of)
                        .map(|b| b.interface)
                        .collect(),
                )),
                _ => None,
            })
            .collect();
        let mut env = Env {
            scopes: vec![HashMap::new()],
            borrows: Vec::new(),
            depth: 1,
            next_uid: 0,
        };
        self.dead_carriers.clear();
        self.pinned_carriers.clear();
        self.stmt_cursor = 0;
        self.dies_after.clear();
        // `self` par valeur : comme un paramètre nommé, ses références
        // internes (via un paramètre de type, p. ex. `Option<T>`) sont
        // réputées provenir du receveur.
        let self_ty_may_contain_reference = self.fn_env.get("self").is_some_and(|ty| {
            semantic_ty_contains_reference(ty, self.program, &mut HashSet::new())
        });
        for param in &function.params {
            match &param.kind {
                ParamKind::Receiver(receiver) => {
                    self.declare_self_param(&mut env, receiver, key, self_ty_may_contain_reference);
                }
                ParamKind::Named { name, ty } => {
                    let copyable = self
                        .fn_env
                        .get(&name.name)
                        .map(|t| t.is_copyable())
                        .unwrap_or(true);
                    let generic_params = type_param_names(function, impl_type_params);
                    let contains_reference = ast_type_contains_reference(ty)
                        || ast_type_mentions_any_type_param(ty, &generic_params)
                        || self.binding_may_contain_reference(&name.name);
                    env.declare_ref_param(&name.name, copyable, contains_reference);
                }
            }
        }
        if let Some(body) = &function.body {
            let last_use = compute_last_use(function);
            self.used_uids = last_use.keys().copied().collect();
            for (uid, index) in last_use {
                self.dies_after.entry(index).or_default().push(uid);
            }
            self.analyze_block(&mut env, body);
        }
    }

    /// Déclare le receveur `self` (uid suivant, dans l'ordre des paramètres) ;
    /// sa forme effective vient de la signature enregistrée quand elle existe.
    fn declare_self_param(
        &mut self,
        env: &mut Env,
        receiver: &crate::ast::Receiver,
        key: &str,
        self_ty_may_contain_reference: bool,
    ) {
        let sig_self_ref = self.program.and_then(|p| {
            self.fn_env
                .get("self")
                .and_then(|t| match t {
                    crate::types::Ty::Ref { inner, .. } => match inner.as_ref() {
                        crate::types::Ty::Adt { name, .. } => Some(name.clone()),
                        _ => None,
                    },
                    crate::types::Ty::Adt { name, .. } => Some(name.clone()),
                    _ => None,
                })
                .and_then(|tn| {
                    // la clé de la fonction est `Type::slot`
                    let slot = key.rsplit_once("::").map_or(key, |(_, slot)| slot);
                    p.methods.get(&(tn, slot.to_string()))
                })
                .and_then(|s| s.self_ref)
        });
        let receiver_kind = match sig_self_ref {
            Some(true) => ReceiverKind::Ref { mutable: true },
            Some(false) => ReceiverKind::Ref { mutable: false },
            None => receiver.kind,
        };
        let copyable = self
            .fn_env
            .get("self")
            .map(|t| t.is_copyable())
            .unwrap_or(matches!(receiver_kind, ReceiverKind::Ref { .. }));
        let uid = env.next_uid;
        env.next_uid += 1;
        env.scopes[0].insert(
            "self".to_string(),
            Binding {
                uid,
                mutable: matches!(receiver_kind, ReceiverKind::Ref { mutable: true }),
                copyable,
                state: BindState::Init,
                depth: env.depth,
                ref_kind: None,
                reference_origins: if matches!(receiver_kind, ReceiverKind::Ref { .. })
                    || self_ty_may_contain_reference
                {
                    vec![ReferenceOrigin::Parameter("self".to_string())]
                } else {
                    Vec::new()
                },
            },
        );
    }

    // ----- environnement -----

    fn diagnostic(&mut self, span: Span, cause: impl Into<String>, help: Option<&str>) {
        let mut d = Diagnostic::new(DiagnosticPhase::Semantic, span, cause);
        if let Some(help) = help {
            d = d.with_help(help);
        }
        self.diagnostics.push(d);
    }

    /// `true` si la liaison d'uid `uid` est encore en portée et que
    /// son dernier usage n'est pas passé.
    fn carrier_alive(&self, env: &Env, uid: usize) -> bool {
        env.scopes
            .iter()
            .rev()
            .any(|scope| scope.values().any(|b| b.uid == uid))
            && !self.dead_carriers.contains(&uid)
    }

    fn pinned_alive(&self, env: &Env) -> bool {
        self.pinned_carriers.iter().any(|uid| {
            env.scopes
                .iter()
                .rev()
                .any(|scope| scope.values().any(|b| b.uid == *uid))
        })
    }

    /// Un emprunt persisté est vivant tant qu'au moins un de ses
    /// porteurs l'est ; les temporaires vivent jusqu'à la fin du
    /// statement (`clear_temp_borrows`).
    fn borrow_is_live(&self, env: &Env, borrow: &Borrow) -> bool {
        if borrow.temp {
            return true;
        }
        if self.pinned_alive(env) {
            return true;
        }
        borrow
            .carriers
            .iter()
            .any(|uid| self.carrier_alive(env, *uid))
    }

    fn has_mut_borrow(&self, env: &Env, name: &str, path: &[String]) -> bool {
        env.borrows.iter().any(|b| {
            b.target == name
                && b.kind == RefKind::Mut
                && paths_overlap(&b.path, path)
                && self.borrow_is_live(env, b)
        })
    }

    fn has_any_borrow(&self, env: &Env, name: &str, path: &[String]) -> bool {
        env.borrows.iter().any(|b| {
            b.target == name && paths_overlap(&b.path, path) && self.borrow_is_live(env, b)
        })
    }

    /// Comme `has_any_borrow`, sans les emprunts pris à travers la référence
    /// `name` : ceux-là portent sur son référent, que réaffecter la liaison
    /// ne touche pas.
    fn has_own_borrow(&self, env: &Env, name: &str, path: &[String]) -> bool {
        env.borrows.iter().any(|b| {
            b.target == name
                && !b.via_ref
                && paths_overlap(&b.path, path)
                && self.borrow_is_live(env, b)
        })
    }

    fn clear_temp_borrows(&mut self, env: &mut Env) {
        env.borrows.retain(|b| !b.temp);
    }

    fn with_scope(&mut self, env: &mut Env, f: impl FnOnce(&mut Self, &mut Env)) {
        env.scopes.push(HashMap::new());
        env.depth += 1;
        f(self, env);
        env.depth -= 1;
        env.scopes.pop();
        env.borrows.retain(|b| b.depth <= env.depth || b.temp);
    }

    // ----- expressions -----

    fn eval_value(&mut self, env: &mut Env, expr: &Expr) -> bool {
        self.eval_expr(env, expr, true)
    }

    fn eval_place(&mut self, env: &mut Env, expr: &Expr) -> bool {
        self.eval_expr(env, expr, false)
    }

    /// Type connu d'un emplacement simple, utilisé pour empêcher les
    /// déplacements partiels d'une valeur non copiable.
    fn place_ty(&self, expr: &Expr) -> Option<crate::types::Ty> {
        use crate::types::Ty;

        match &expr.kind {
            ExprKind::Path(path) if path.segments.len() == 1 => {
                self.fn_env.get(&path.segments[0].name).cloned()
            }
            ExprKind::Paren(inner) => self.place_ty(inner),
            ExprKind::FieldAccess { base, field } => {
                // `f()?.champ`, `g().champ` : la base peut être un temporaire
                let mut base_ty = self.place_ty(base).or_else(|| self.expr_ty(base))?;
                loop {
                    let inner = match &base_ty {
                        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => Some((**inner).clone()),
                        _ => None,
                    };
                    let Some(inner) = inner else { break };
                    base_ty = inner;
                }
                let Ty::Adt { name, .. } = base_ty else {
                    return None;
                };
                self.program?
                    .structs
                    .get(&name)?
                    .fields
                    .iter()
                    .find(|(name, _)| name == &field.name)
                    .map(|(_, ty)| ty.clone())
            }
            ExprKind::Index { base, .. } => {
                let mut base_ty = self.place_ty(base)?;
                loop {
                    let inner = match &base_ty {
                        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => Some((**inner).clone()),
                        _ => None,
                    };
                    let Some(inner) = inner else { break };
                    base_ty = inner;
                }
                match base_ty {
                    Ty::Array { elem, .. } => Some(*elem),
                    _ => None,
                }
            }
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr: inner,
                ..
            } => match self.place_ty(inner)? {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => Some(*inner),
                _ => None,
            },
            _ => None,
        }
    }

    fn expr_ty(&self, expr: &Expr) -> Option<crate::types::Ty> {
        use crate::types::Ty;
        match &expr.kind {
            ExprKind::Path(path) if path.segments.len() == 1 => {
                self.fn_env.get(&path.segments[0].name).cloned()
            }
            ExprKind::Paren(inner) => self.expr_ty(inner),
            // `x?` : la valeur de `Ok`/`Some`
            ExprKind::Try { expr: inner, .. } => match self.expr_ty(inner)? {
                Ty::Adt { name, args }
                    if matches!(name.rsplit("::").next(), Some("Result" | "Option")) =>
                {
                    args.into_iter().next()
                }
                _ => None,
            },
            // type exact enregistré par le typage pour l'appel qui sert de base à
            // un accès de champ (`v.get_mut(i).champ`)
            ExprKind::Call { .. }
                if self
                    .fn_env
                    .contains_key(&crate::types::call_ref_key(expr.span)) =>
            {
                self.fn_env
                    .get(&crate::types::call_ref_key(expr.span))
                    .cloned()
            }
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::Path(path) => {
                    let program = self.program?;
                    // `recv.m(..)` : méthode appelée sur une liaison
                    if let [recv, method] = path.segments.as_slice() {
                        if let Some(ty) = self.fn_env.get(&recv.name) {
                            let (owner, resolved) =
                                self.resolved_method(callee.span, ty, &method.name)?;
                            return method_ret_ty(program, owner, resolved);
                        }
                    }
                    let full = path
                        .segments
                        .iter()
                        .map(|segment| segment.name.as_str())
                        .collect::<Vec<_>>()
                        .join("::");
                    program
                        .functions
                        .get(&full)
                        .or_else(|| program.functions.get(&path.segments.last()?.name))
                        .map(|sig| sig.ret.clone())
                }
                ExprKind::FieldAccess { base, field } => {
                    let type_name = self
                        .expr_ty(base)
                        .and_then(|recv_ty| match recv_ty {
                            Ty::Adt { name, .. } => Some(name),
                            Ty::Ref { inner, .. } => match *inner {
                                Ty::Adt { name, .. } => Some(name),
                                _ => None,
                            },
                            _ => None,
                        })
                        .or_else(|| match &base.kind {
                            ExprKind::Path(path) => {
                                path.segments.last().map(|segment| segment.name.clone())
                            }
                            _ => None,
                        })?;
                    let program = self.program?;
                    let (owner, resolved) =
                        self.resolved_method_for_owner(callee.span, &type_name, &field.name)?;
                    method_ret_ty(program, owner, resolved)
                }
                _ => None,
            },
            ExprKind::Borrow { mutable, expr, .. } => Some(Ty::Ref {
                mutable: *mutable,
                inner: Box::new(self.expr_ty(expr)?),
            }),
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr,
                ..
            } => match self.expr_ty(expr)? {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => Some(*inner),
                _ => None,
            },
            _ => self.place_ty(expr),
        }
    }

    fn reject_partial_move(&mut self, expr: &Expr, consume: bool) -> bool {
        let copyable = self.place_ty(expr).is_some_and(|ty| ty.is_copyable());
        if consume && !copyable {
            self.diagnostic(
                expr.span,
                "déplacement partiel depuis un champ ou un indice interdit",
                Some("emprunter la valeur ou déplacer l'objet entier"),
            );
        }
        copyable
    }

    fn reference_origins(&self, env: &Env, expr: &Expr) -> Vec<ReferenceOrigin> {
        match &expr.kind {
            ExprKind::Literal(crate::ast::Literal::String { .. }) => {
                vec![ReferenceOrigin::Static]
            }
            ExprKind::Path(path) => self.path_reference_origins(env, path),
            ExprKind::Borrow { expr: inner, .. } => self.borrow_reference_origins(env, inner),
            ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => {
                self.reference_origins(env, base)
            }
            ExprKind::StructLiteral { fields, .. } => {
                let mut origins = Vec::new();
                for field in fields {
                    extend_unique(&mut origins, self.reference_origins(env, &field.value));
                }
                origins
            }
            ExprKind::ArrayLiteral { elements } => {
                let mut origins = Vec::new();
                for element in elements {
                    extend_unique(&mut origins, self.reference_origins(env, element));
                }
                origins
            }
            ExprKind::Paren(inner)
            | ExprKind::Try { expr: inner, .. }
            | ExprKind::Await { expr: inner, .. } => self.reference_origins(env, inner),
            // `*v.get(i)` : la valeur lue (`&str` rangé dans un `Vec<&str>`)
            // vient du contenu du conteneur, dont les origines sont celles
            // des références qu'on y a rangées
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr: inner,
                ..
            } => self.reference_origins(env, inner),
            ExprKind::Call { callee, args, .. } => {
                self.call_reference_origins(env, expr, callee, args)
            }
            _ => Vec::new(),
        }
    }

    /// Origines d'un chemin : celles de la liaison, ou `Static` pour une
    /// variante sans payload.
    fn path_reference_origins(&self, env: &Env, path: &crate::ast::Path) -> Vec<ReferenceOrigin> {
        if path.segments.len() == 1 {
            let name = &path.segments[0].name;
            if let Some(binding) = env.lookup(name) {
                return if binding.reference_origins.is_empty()
                    && self.binding_may_contain_reference(name)
                {
                    vec![ReferenceOrigin::Unknown]
                } else {
                    binding.reference_origins.clone()
                };
            }
        }
        // chemin désignant une variante sans payload
        // (`None`, `E::A`) : aucune référence à suivre
        if self.is_variant_path(path) {
            return vec![ReferenceOrigin::Static];
        }
        Vec::new()
    }

    /// `true` si l'emplacement `expr` (`a.b`, `a[i].c`) est dans le stockage
    /// propre de sa racine : le type de la racine et celui de chaque base
    /// traversée sont connus et aucun n'est une référence ni un pointeur.
    /// Un type inconnu donne `false` (les origines de la racine, comme avant).
    fn place_inline(&self, expr: &Expr) -> bool {
        use crate::types::Ty;
        let Some(ty) = self.place_ty(expr) else {
            return false;
        };
        if matches!(ty, Ty::Ref { .. } | Ty::RawPtr { .. }) {
            return false;
        }
        match &expr.kind {
            ExprKind::Path(_) => true,
            ExprKind::Paren(inner) => self.place_inline(inner),
            ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => {
                self.place_inline(base)
            }
            _ => false,
        }
    }

    /// Origines de `&inner` : la racine empruntée, ou les origines de la
    /// référence qu'elle contient quand l'emprunt sélectionne son référent.
    fn borrow_reference_origins(&self, env: &Env, inner: &Expr) -> Vec<ReferenceOrigin> {
        // `&*mem.addr<T>(p, i)` : réemprunt d'un pointeur brut,
        // durée de vie non bornée (comme `&*ptr` en Rust) — la
        // validité est la responsabilité du bloc `unsafe`
        let mut target: &Expr = inner;
        while let ExprKind::Paren(next) = &target.kind {
            target = next;
        }
        if let ExprKind::Unary {
            op: crate::ast::UnaryOp::Deref,
            expr: pointer,
            ..
        } = &target.kind
        {
            if self.is_mem_builtin_call(pointer) {
                return vec![ReferenceOrigin::Static];
            }
        }
        let Some((root, through_deref)) = self.place_root(inner) else {
            return vec![ReferenceOrigin::Unknown];
        };
        let selects_referent = through_deref
            || matches!(
                &inner.kind,
                ExprKind::FieldAccess { .. } | ExprKind::Index { .. }
            );
        let root_is_reference = self
            .fn_env
            .get(&root)
            .is_some_and(|ty| matches!(ty, crate::types::Ty::Ref { .. }))
            || env
                .lookup(&root)
                .is_some_and(|binding| !binding.reference_origins.is_empty());
        if selects_referent && root_is_reference {
            let mut origins = env
                .lookup(&root)
                .map(|binding| {
                    if binding.reference_origins.is_empty() {
                        vec![ReferenceOrigin::Unknown]
                    } else {
                        binding.reference_origins.clone()
                    }
                })
                .unwrap_or_else(|| vec![ReferenceOrigin::Unknown]);
            // `&self.x` sur un `self` PASSÉ PAR VALEUR (`self_ty_may_contain_reference`)
            // emprunte le stockage de ce paramètre, pas son référent : en plus des
            // références qu'il porte, le résultat dépend de la liaison locale
            if !through_deref && self.place_inline(inner) {
                origins.push(ReferenceOrigin::Local(root));
            }
            origins
        } else {
            vec![ReferenceOrigin::Local(root)]
        }
    }

    /// Origines du résultat d'un appel : builtin `mem.*`, appel indirect,
    /// constructeur de variante ou résumé d'origines de l'appelé.
    fn call_reference_origins(
        &self,
        env: &Env,
        expr: &Expr,
        callee: &Expr,
        args: &[Expr],
    ) -> Vec<ReferenceOrigin> {
        if self.is_mem_builtin_call(expr) {
            return vec![ReferenceOrigin::Static];
        }
        // appel par pointeur de fonction : `fn(A) -> R` n'exprime aucune
        // relation de durée de vie, le résultat peut donc dériver de
        // n'importe lequel de ses arguments (lecture « élision »)
        if self.is_indirect_call(callee) {
            let mut origins = Vec::new();
            for arg in args {
                let mut argument_origins = self.reference_origins(env, arg);
                // une liaison passée par valeur transmet ce qu'elle porte, pas
                // une référence vers elle-même
                if argument_origins.is_empty() && !matches!(arg.kind, ExprKind::Path(_)) {
                    if let Some((root, _)) = self.place_root(arg) {
                        argument_origins.push(ReferenceOrigin::Local(root));
                    }
                }
                extend_unique(&mut origins, argument_origins);
            }
            // aucun argument ne porte de référence : valeur neuve
            if origins.is_empty() {
                origins.push(ReferenceOrigin::Static);
            }
            return origins;
        }
        let Some(summary) = self.call_origin_summary(callee) else {
            // constructeur de variante d'enum (`Some(v)`,
            // `Ok(x)`, `Shape.Circle(r)`) : les origines sont
            // celles des arguments du payload
            if self.is_variant_call(callee) {
                let mut origins = Vec::new();
                for arg in args {
                    extend_unique(&mut origins, self.reference_origins(env, arg));
                }
                // aucune charge utile porteuse de référence
                // (`None`, `Some(5)`) : rien à suivre
                if origins.is_empty() {
                    origins.push(ReferenceOrigin::Static);
                }
                return origins;
            }
            return vec![ReferenceOrigin::Unknown];
        };
        if !summary.is_known {
            return vec![ReferenceOrigin::Unknown];
        }
        let mut origins = Vec::new();
        if summary.returns_static {
            origins.push(ReferenceOrigin::Static);
        }
        // receveur synthétique pour `recv.méthode(...)` écrit en chemin
        let path_receiver: Option<Expr> = match &callee.kind {
            ExprKind::Path(path) => {
                self.receiver_path_call(path, callee.span)
                    .map(|(recv, _)| Expr {
                        span: recv.span,
                        kind: ExprKind::Path(crate::ast::Path {
                            span: recv.span,
                            segments: vec![recv.clone()],
                        }),
                    })
            }
            _ => None,
        };
        let has_receiver =
            path_receiver.is_some() || matches!(&callee.kind, ExprKind::FieldAccess { .. });
        for index in summary.argument_indices.iter().copied() {
            let argument = if has_receiver {
                if index == 0 {
                    match &callee.kind {
                        ExprKind::FieldAccess { base, .. } => Some(base.as_ref()),
                        _ => path_receiver.as_ref(),
                    }
                } else {
                    args.get(index - 1)
                }
            } else {
                args.get(index)
            };
            if let Some(argument) = argument {
                let mut argument_origins = self.reference_origins(env, argument);
                if argument_origins.is_empty() && !summary.value_indices.contains(&index) {
                    if let Some((root, _)) = self.place_root(argument) {
                        argument_origins.push(ReferenceOrigin::Local(root));
                    }
                }
                extend_unique(&mut origins, argument_origins);
            } else {
                return vec![ReferenceOrigin::Unknown];
            }
        }
        // résumé connu sans aucune source (`Vec::new()`) : valeur
        // neuve, aucune référence à suivre (même règle que `None`)
        if origins.is_empty() {
            origins.push(ReferenceOrigin::Static);
        }
        origins
    }

    /// `true` si le chemin désigne une variante d'enum utilisée sans
    /// arguments (`None`, `E::A`) — jamais une liaison ni une fonction.
    fn is_variant_path(&self, path: &crate::ast::Path) -> bool {
        let Some(program) = self.program else {
            return false;
        };
        let Some(last) = path.segments.last() else {
            return false;
        };
        let has_variant =
            |e: &crate::resolve::EnumInfo| e.variants.iter().any(|(n, _)| n == &last.name);
        match path.segments.len() {
            1 => program.enums.values().any(has_variant),
            2 => program
                .enums
                .get(&path.segments[0].name)
                .is_some_and(has_variant),
            _ => false,
        }
    }

    /// `true` si l'appel construit une variante d'enum (`Some(x)`,
    /// `Enum::Var(x)`) — pas une fonction utilisateur du même nom.
    fn is_variant_call(&self, callee: &Expr) -> bool {
        let Some(program) = self.program else {
            return false;
        };
        let ExprKind::Path(path) = &callee.kind else {
            return false;
        };
        let Some(last) = path.segments.last() else {
            return false;
        };
        if path.segments.len() == 1 && program.functions.contains_key(&last.name) {
            return false;
        }
        let has_variant =
            |e: &crate::resolve::EnumInfo| e.variants.iter().any(|(n, _)| n == &last.name);
        match path.segments.len() {
            1 => program.enums.values().any(has_variant),
            2 => program
                .enums
                .get(&path.segments[0].name)
                .is_some_and(has_variant),
            _ => false,
        }
    }

    /// Résumé indexé par clé (`f`, `Type::méthode`) : table du fichier
    /// courant, puis table globale du programme (autres fichiers, std).
    fn summary_for_key(&self, key: &str) -> Option<&CallOriginSummary> {
        self.call_origins.get(key).or_else(|| {
            self.program
                .and_then(|program| program.call_origins.get(key))
        })
    }

    /// `recv.méthode(...)`, écrit comme chemin `[recv, méthode]` avec
    /// `recv` une liaison de type ADT (ou référence vers un ADT) :
    /// retourne `(recv, "Type::méthode")`. Un chemin `Type::méthode` dont
    /// la tête n'est pas une liaison est une méthode statique, pas un appel
    /// à receveur.
    fn receiver_path_call<'e>(
        &self,
        path: &'e crate::ast::Path,
        callee_span: Span,
    ) -> Option<(&'e crate::ast::PathSegment, String)> {
        let [recv, method] = path.segments.as_slice() else {
            return None;
        };
        let ty = self.fn_env.get(&recv.name)?;
        let (owner, resolved) = self.resolved_method(callee_span, ty, &method.name)?;
        Some((recv, format!("{owner}::{resolved}")))
    }

    /// Méthode que l'appel dont le `callee` occupe `callee_span` invoque sur un
    /// receveur de type `ty` : `(propriétaire, nom résolu)`. Le propriétaire est
    /// le nom du struct/enum ou du type primitif, ou — pour un paramètre de type
    /// borné — l'interface qui fournit la méthode ; le nom résolu est le slot
    /// (`nom@Interface`) d'une méthode d'interface, sinon le nom simple. Le choix
    /// fait par le vérificateur (`@slot`/`@bound`) prime ; à défaut, l'unique
    /// candidate.
    fn resolved_method(
        &self,
        callee_span: Span,
        ty: &crate::types::Ty,
        plain: &str,
    ) -> Option<(String, String)> {
        let mut ty = ty;
        while let crate::types::Ty::Ref { inner, .. } | crate::types::Ty::RawPtr { inner, .. } = ty
        {
            ty = inner;
        }
        // le type d'un champ `inner: I` (struct générique) s'écrit `Adt("I")`
        // dans la table des structs : sous la borne `I: Interface` de l'`impl`,
        // c'est le paramètre de type `I` (`self.inner.next()`)
        let as_param;
        if let crate::types::Ty::Adt { name, args } = ty {
            if args.is_empty() && self.bounds.contains_key(name) {
                as_param = crate::types::Ty::TypeParam(name.clone());
                ty = &as_param;
            }
        }
        // `b.m(..)` avec `b: Box<X>` déréférencé automatiquement : la méthode est
        // celle de `X` (la boîte reste le receveur : sa mutabilité compte)
        if self
            .fn_env
            .contains_key(&crate::types::autoderef_key(callee_span))
        {
            if let Some(inner) = crate::types::box_inner(ty) {
                ty = inner;
                while let crate::types::Ty::Ref { inner, .. }
                | crate::types::Ty::RawPtr { inner, .. } = ty
                {
                    ty = inner;
                }
            }
        }
        let plain = crate::types::split_forced(plain).0;
        let recorded = self
            .fn_env
            .get(&crate::types::call_slot_key(callee_span))
            .cloned();
        // objet-interface : la méthode est celle de l'interface
        if let crate::types::Ty::Dyn { interface, .. } = ty {
            return Some((interface.clone(), plain.to_string()));
        }
        if let crate::types::Ty::TypeParam(param) = ty {
            let program = self.program?;
            if let Some(crate::types::Ty::Adt { name, args }) = &recorded {
                if name == "@bound" {
                    if let Some(crate::types::Ty::Adt { name: iface, .. }) = args.first() {
                        return Some((iface.clone(), plain.to_string()));
                    }
                }
            }
            return self.bounds.get(param)?.iter().find_map(|interface| {
                program
                    .interfaces
                    .get(interface)
                    .filter(|info| info.methods.iter().any(|(name, _, _)| name == plain))
                    .map(|info| (info.name.clone(), plain.to_string()))
            });
        }
        let key = crate::types::method_owner_key(ty);
        if key.is_empty() {
            return None;
        }
        self.resolved_method_for_owner(callee_span, &key, plain)
    }

    /// Comme `resolved_method` quand le propriétaire (clé de type) est connu.
    fn resolved_method_for_owner(
        &self,
        callee_span: Span,
        owner: &str,
        plain: &str,
    ) -> Option<(String, String)> {
        let plain = crate::types::split_forced(plain).0;
        if let Some(crate::types::Ty::Adt { name, args }) =
            self.fn_env.get(&crate::types::call_slot_key(callee_span))
        {
            if name == "@slot" {
                if let Some(crate::types::Ty::Adt { name: slot, .. }) = args.first() {
                    return Some((owner.to_string(), slot.clone()));
                }
            }
        }
        match self.program.and_then(|p| p.lookup_method(owner, plain)) {
            Some((slot, _)) => Some((owner.to_string(), slot.clone())),
            // type sans méthode connue sous ce nom (méthode de la std résolue
            // ailleurs) : on garde le nom simple
            None => Some((owner.to_string(), plain.to_string())),
        }
    }

    fn call_origin_summary(&self, callee: &Expr) -> Option<&CallOriginSummary> {
        match &callee.kind {
            ExprKind::Path(path) => {
                // `v.get(i)` : méthode appelée sur une liaison
                if let Some((_, key)) = self.receiver_path_call(path, callee.span) {
                    return self.summary_for_key(&key);
                }
                // méthode statique `Type::méthode(...)` : résumé indexé
                // par `Type::méthode`, avant le repli sur le nom nu
                if let [head, tail] = path.segments.as_slice() {
                    // fonction associée d'une interface : le choix du
                    // vérificateur donne la clé (`Interface::f` via une borne,
                    // `Type::f@Interface` pour un type connu)
                    if let Some(crate::types::Ty::Adt { name, args }) =
                        self.fn_env.get(&crate::types::call_slot_key(callee.span))
                    {
                        let key = match (name.as_str(), args.first()) {
                            ("@bound", Some(crate::types::Ty::Adt { name: iface, .. })) => {
                                Some(format!("{iface}::{}", tail.name))
                            }
                            ("@slot", Some(crate::types::Ty::Adt { name: slot, .. })) => {
                                Some(format!("{}::{slot}", head.name))
                            }
                            _ => None,
                        };
                        if let Some(summary) = key.and_then(|k| self.summary_for_key(&k)) {
                            return Some(summary);
                        }
                    }
                    if let Some(summary) =
                        self.summary_for_key(&format!("{}::{}", head.name, tail.name))
                    {
                        return Some(summary);
                    }
                }
                path.segments
                    .last()
                    .and_then(|segment| self.summary_for_key(&segment.name))
            }
            ExprKind::FieldAccess { base, field } => {
                let mut ty = self.expr_ty(base)?;
                if let crate::types::Ty::Ref { inner, .. } = &ty {
                    ty = (**inner).clone();
                }
                let (owner, resolved) = self.resolved_method(callee.span, &ty, &field.name)?;
                self.summary_for_key(&format!("{owner}::{resolved}"))
            }
            _ => None,
        }
    }

    /// `true` si l'expression construit une valeur qui ne peut porter
    /// aucune référence suivie : littéraux, liaisons dont le type n'en
    /// contient pas (pointeurs bruts inclus — leur validité relève de
    /// `unsafe`, pas des durées de vie), et agrégats de telles valeurs.
    fn cannot_carry_reference(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Literal(crate::ast::Literal::String { .. }) => false,
            ExprKind::Literal(_) => true,
            ExprKind::Paren(inner) => self.cannot_carry_reference(inner),
            ExprKind::StructLiteral { fields, .. } => fields
                .iter()
                .all(|field| self.cannot_carry_reference(&field.value)),
            ExprKind::ArrayLiteral { elements } => elements
                .iter()
                .all(|element| self.cannot_carry_reference(element)),
            ExprKind::Path(path) if path.segments.len() == 1 => {
                self.fn_env.get(&path.segments[0].name).is_some_and(|ty| {
                    !semantic_ty_contains_reference(ty, self.program, &mut HashSet::new())
                })
            }
            _ => false,
        }
    }

    /// `true` si le callee est une valeur de type `fn(..)` : une liaison locale
    /// de ce type (`f(x)`), ou toute expression qui n'est ni un chemin ni une
    /// méthode (`(s.op)(x)`, `table[i](x)`, `pick(c)(x)`).
    fn is_indirect_call(&self, callee: &Expr) -> bool {
        match &callee.kind {
            ExprKind::Path(path) if path.segments.len() == 1 => matches!(
                self.fn_env.get(&path.segments[0].name),
                Some(crate::types::Ty::FnPtr { .. })
            ),
            ExprKind::Path(_) | ExprKind::FieldAccess { .. } => false,
            _ => true,
        }
    }

    /// `true` pour un appel aux builtins `mem.*` (sauf si l'utilisateur
    /// définit sa propre fonction `mem::alloc`) : leur résultat vient de
    /// la mémoire brute, hors du suivi des emprunts.
    fn is_mem_builtin_call(&self, expr: &Expr) -> bool {
        let mut expr = expr;
        while let ExprKind::Paren(inner) = &expr.kind {
            expr = inner;
        }
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return false;
        };
        let ExprKind::Path(path) = &callee.kind else {
            return false;
        };
        path.segments.len() == 2
            && path.segments[0].name == "mem"
            && !self
                .program
                .is_some_and(|program| program.functions.contains_key("mem::alloc"))
    }

    fn check_return_borrow(&mut self, env: &Env, expr: &Expr) {
        if !self.returns_reference {
            return;
        }
        let mut origins = self.reference_origins(env, expr);
        if origins.is_empty() {
            // valeur construite sans aucune référence (`Vec { ptr, len: 0 }`
            // avec `ptr` pointeur brut) : rien à lier à la signature, même
            // si le type de retour mentionne un paramètre générique
            if self.cannot_carry_reference(expr) {
                return;
            }
            origins.push(ReferenceOrigin::Unknown);
        }
        if origins.iter().any(|origin| match origin {
            ReferenceOrigin::Parameter(name) => !self.allowed_return_params.contains(name),
            ReferenceOrigin::Local(_) | ReferenceOrigin::Unknown => true,
            ReferenceOrigin::Static => false,
        }) {
            self.diagnostic(
                expr.span,
                "la référence retournée ne provient pas d'une durée de vie liée à la signature",
                Some("retourner une référence issue du paramètre qui porte la même durée de vie"),
            );
        }
    }

    fn check_reference_origin_escape(
        &mut self,
        env: &Env,
        origins: &[ReferenceOrigin],
        target_depth: usize,
        span: Span,
    ) {
        for origin in origins {
            if let ReferenceOrigin::Local(owner) = origin {
                if env
                    .lookup(owner)
                    .is_some_and(|binding| binding.depth > target_depth)
                {
                    self.diagnostic(
                        span,
                        format!("la référence vers '{owner}' sort de sa portée propriétaire"),
                        Some(
                            "ne pas stocker cette référence dans une liaison de portée plus longue",
                        ),
                    );
                }
            }
        }
    }

    fn eval_expr(&mut self, env: &mut Env, expr: &Expr, consume: bool) -> bool {
        match &expr.kind {
            ExprKind::Literal(_) => true,
            ExprKind::Path(path) => {
                let Some(root) = path.segments.first() else {
                    return false;
                };
                if path.segments.len() == 1 {
                    let copyable = env.lookup(&root.name).map(|b| b.copyable).unwrap_or(false);
                    self.use_binding(env, &root.name, root.span, consume);
                    copyable
                } else {
                    // chemin multi-segments : lecture, pas de déplacement partiel
                    let fields: Vec<String> = path.segments[1..]
                        .iter()
                        .map(|segment| segment.name.clone())
                        .collect();
                    self.check_binding_state_at(env, &root.name, &fields, root.span);
                    false
                }
            }
            ExprKind::Call { callee, args, .. } => {
                // `print` est un builtin qui emprunte ses arguments :
                // il n'y a pas de déplacement
                let borrows = is_builtin_borrow_call(callee);
                let reborrowed = self.reborrowed_args(expr, callee, args);
                // emprunt en deux phases : les arguments sont évalués AVANT
                // que le receveur ne soit emprunté — `v.push(v.len())` lit
                // `v` pendant que l'emprunt mutable n'est pas encore pris
                for (arg, reborrow) in args.iter().zip(reborrowed) {
                    if borrows || reborrow {
                        self.eval_expr(env, arg, false);
                    } else {
                        self.eval_value(env, arg);
                    }
                }
                self.eval_callee(env, callee);
                self.store_into_receiver(env, callee, args);
                self.release_receiver_borrow(env, callee);
                self.release_argument_borrows(env, expr, callee, args);
                false
            }
            ExprKind::FieldAccess { .. } => {
                let copyable = self.reject_partial_move(expr, consume);
                self.eval_field_chain(env, expr);
                copyable
            }
            ExprKind::Index { base, index } => {
                let copyable = self.reject_partial_move(expr, consume);
                self.eval_place(env, base);
                self.eval_value(env, index);
                copyable
            }
            ExprKind::Try { expr: inner, .. } | ExprKind::Await { expr: inner, .. } => {
                self.eval_value(env, inner)
            }
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr: inner,
                ..
            } => self.eval_deref(env, expr, inner, consume),
            ExprKind::Unary { expr: inner, .. } => self.eval_value(env, inner),
            ExprKind::Borrow {
                mutable,
                expr: inner,
                amp_span,
            } => {
                self.eval_borrow(env, *mutable, inner, *amp_span);
                !mutable
            }
            // comparaison : opérandes lus (deux `string` restent utilisables)
            ExprKind::Binary {
                left, right, op, ..
            } if crate::mir::is_comparison(*op) => {
                self.eval_expr(env, left, false);
                self.eval_expr(env, right, false);
                false
            }
            ExprKind::Binary { left, right, .. } => {
                self.eval_value(env, left);
                self.eval_value(env, right);
                false
            }
            ExprKind::Cast { expr: inner, .. } => {
                self.eval_value(env, inner);
                false
            }
            ExprKind::StructLiteral { fields, .. } => {
                for field in fields {
                    self.eval_value(env, &field.value);
                }
                false
            }
            ExprKind::ArrayLiteral { elements } => {
                let mut all_copy = !elements.is_empty();
                for element in elements {
                    all_copy &= self.eval_value(env, element);
                }
                all_copy
            }
            ExprKind::Paren(inner) => self.eval_expr(env, inner, consume),
        }
    }

    /// `*p` : lecture de la place pointée ; consommer le contenu d'une
    /// référence vers un type non copiable est un déplacement interdit.
    fn eval_deref(&mut self, env: &mut Env, expr: &Expr, inner: &Expr, consume: bool) -> bool {
        // `*p` n'évalue pas p en position valeur : pas de déplacement
        let ok = self.eval_place(env, inner);
        // `let t = *r` / `f(*r)` déplaceraient le contenu
        // pointé : interdit pour les types non copiables
        // (la spec interdit de déplacer hors d'un emprunt)
        if consume {
            let mut operand = inner;
            while let ExprKind::Paren(i) = &operand.kind {
                operand = i;
            }
            if let ExprKind::Path(path) = &operand.kind {
                if path.segments.len() == 1 {
                    if let Some(ty) = self.fn_env.get(&path.segments[0].name).cloned() {
                        let pointee = match &ty {
                            crate::types::Ty::Ref { inner, .. }
                            | crate::types::Ty::RawPtr { inner, .. } => Some(&**inner),
                            _ => None,
                        };
                        if pointee.is_some_and(|t| !t.is_copyable()) {
                            self.diagnostic(
                                expr.span,
                                "déplacement à travers une référence",
                                Some("emprunter ou utiliser un type copiable"),
                            );
                        }
                    }
                }
            }
        }
        ok
    }

    /// Fin de l'appel `recv.méthode(..)` : si le résultat ne peut contenir
    /// aucune référence (`Option<i64>` pour `q.pop_front()`), l'emprunt
    /// temporaire du receveur n'a plus d'objet — on le libère sans attendre
    /// la fin du statement, pour que `print(q.pop_front(), q.pop_back())` ou
    /// `a.pop() + a.pop()` ne se bloquent pas eux-mêmes. Un résultat qui
    /// peut porter une référence garde l'emprunt (il sera persisté par le
    /// `let` qui le reçoit).
    fn release_receiver_borrow(&mut self, env: &mut Env, callee: &Expr) {
        let Some((root, path, Some(self_mut))) = self.method_receiver_info(callee) else {
            return;
        };
        if self.call_result_may_hold_reference(callee) {
            return;
        }
        let kind = if self_mut {
            RefKind::Mut
        } else {
            RefKind::Shared
        };
        if let Some(index) = env
            .borrows
            .iter()
            .rposition(|b| b.temp && b.target == root && b.path == path && b.kind == kind)
        {
            env.borrows.remove(index);
        }
    }

    /// Fin de l'appel `f(&mut p, &q)` : un emprunt écrit directement comme
    /// argument n'a plus d'objet quand le résultat ne peut contenir aucune
    /// référence et que l'appel ne range aucun argument dans un autre
    /// (résumé trouvé, `stored_indices` vide). On le libère sans attendre la
    /// fin du statement : `print(f(&mut p), p.b.n)` lit `p` après l'appel.
    /// Type du résultat ou résumé introuvable → l'emprunt reste jusqu'à la
    /// fin du statement, comme avant.
    fn release_argument_borrows(
        &mut self,
        env: &mut Env,
        call: &Expr,
        callee: &Expr,
        args: &[Expr],
    ) {
        let Some(ret) = self.expr_ty(call) else {
            return;
        };
        if ret.is_error() || semantic_ty_contains_reference(&ret, self.program, &mut HashSet::new())
        {
            return;
        }
        // `is_known` n'entre pas en jeu : il dit d'où vient une *référence
        // résultat*, et celui-ci n'en porte pas ; seuls les rangements comptent
        let without_stores = self
            .call_origin_summary(callee)
            .is_some_and(|summary| summary.stored_indices.is_empty());
        if !without_stores {
            return;
        }
        for arg in args {
            let mut inner = arg;
            while let ExprKind::Paren(next) = &inner.kind {
                inner = next;
            }
            let ExprKind::Borrow {
                mutable,
                expr: place,
                ..
            } = &inner.kind
            else {
                continue;
            };
            let Some((root, _)) = self.place_root(place) else {
                continue;
            };
            let path = self.place_path(place).map(|(_, p)| p).unwrap_or_default();
            let kind = if *mutable {
                RefKind::Mut
            } else {
                RefKind::Shared
            };
            if let Some(index) = env
                .borrows
                .iter()
                .rposition(|b| b.temp && b.target == root && b.path == path && b.kind == kind)
            {
                env.borrows.remove(index);
            }
        }
    }

    /// Le type de retour de la méthode appelée, instancié par le type du
    /// receveur (`Option<T>` sur une `VecDeque<i64>` → `Option<i64>`),
    /// peut-il contenir une référence ? Prudent : paramètres de méthode non
    /// liés ou type inconnu → oui.
    fn call_result_may_hold_reference(&self, callee: &Expr) -> bool {
        use crate::types::Ty;
        let receiver_ty = match &callee.kind {
            ExprKind::Path(path) => path
                .segments
                .first()
                .and_then(|recv| self.fn_env.get(&recv.name).cloned()),
            ExprKind::FieldAccess { base, .. } => self.expr_ty(base),
            _ => None,
        };
        let Some(mut receiver_ty) = receiver_ty else {
            return true;
        };
        while let Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } = receiver_ty {
            receiver_ty = *inner;
        }
        let Ty::Adt { name, .. } = &receiver_ty else {
            return true;
        };
        let method = match &callee.kind {
            ExprKind::Path(path) => path.segments.last().map(|s| s.name.clone()),
            ExprKind::FieldAccess { field, .. } => Some(field.name.clone()),
            _ => None,
        };
        let Some(sig) = method.and_then(|m| {
            let (owner, resolved) = self.resolved_method_for_owner(callee.span, name, &m)?;
            self.lookup_method_sig(&owner, &resolved)
        }) else {
            return true;
        };
        let impl_count = sig.impl_param_count.min(sig.type_params.len());
        let mut bound: HashMap<String, Ty> = HashMap::new();
        if let Some(form) = &sig.self_form {
            let impl_params = &sig.type_params[..impl_count];
            crate::types::collect_type_params(
                &crate::types::substitute_params(form.clone(), impl_params),
                &receiver_ty,
                &mut bound,
            );
        }
        let args: Vec<Ty> = sig
            .type_params
            .iter()
            .map(|p| bound.get(p).cloned().unwrap_or(Ty::Error))
            .collect();
        let ret = crate::types::instantiate(&sig.ret, &sig.type_params, &args);
        semantic_ty_contains_reference(&ret, self.program, &mut HashSet::new())
    }

    /// `v.push(&x)` : les références contenues dans un argument rangé dans le
    /// receveur (`&mut self`) vivent désormais autant que `v`. Leurs origines
    /// s'ajoutent à celles du conteneur, `x` ne peut pas mourir avant lui
    /// (échappement), et les emprunts de l'argument sont retenus par `v`.
    /// Arguments `&mut` réempruntés plutôt que déplacés (nova.md §23.9) :
    /// une liaison de type `&mut T` passée telle quelle reste utilisable
    /// après l'appel si le résultat ne peut contenir aucune référence, si
    /// l'appel ne la range pas dans son receveur et si elle n'apparaît
    /// qu'une fois dans l'appel (receveur compris).
    fn reborrowed_args(&self, call: &Expr, callee: &Expr, args: &[Expr]) -> Vec<bool> {
        let none = vec![false; args.len()];
        let Some(ret) = self.expr_ty(call) else {
            return none;
        };
        if ret.is_error() || semantic_ty_contains_reference(&ret, self.program, &mut HashSet::new())
        {
            return none;
        }
        let stored = self
            .call_origin_summary(callee)
            .map(|summary| summary.stored_indices.clone())
            .unwrap_or_default();
        let single_name = |e: &Expr| match &e.kind {
            ExprKind::Path(path) if path.segments.len() == 1 => Some(path.segments[0].name.clone()),
            _ => None,
        };
        let callee_root = match &callee.kind {
            ExprKind::Path(path) => path.segments.first().map(|s| s.name.clone()),
            _ => None,
        };
        args.iter()
            .enumerate()
            .map(|(index, arg)| {
                let Some(name) = single_name(arg) else {
                    return false;
                };
                let mutable_ref = matches!(
                    self.fn_env.get(&name),
                    Some(crate::types::Ty::Ref { mutable: true, .. })
                );
                mutable_ref
                    && !stored.contains(&(index + 1))
                    && callee_root.as_deref() != Some(name.as_str())
                    && args
                        .iter()
                        .filter(|other| single_name(other).as_deref() == Some(name.as_str()))
                        .count()
                        == 1
            })
            .collect()
    }

    fn store_into_receiver(&mut self, env: &mut Env, callee: &Expr, args: &[Expr]) {
        let Some(summary) = self.call_origin_summary(callee).cloned() else {
            return;
        };
        if summary.stored_indices.is_empty() {
            return;
        }
        let Some((root, _, Some(true))) = self.method_receiver_info(callee) else {
            return;
        };
        // un conteneur dont le type ne peut contenir aucune référence
        // (`Vec<i64>`, `Vec<Res>`) n'a rien à retenir
        if self.binding_known_without_reference(&root) {
            return;
        }
        // `p.seen.insert(clé, v)` : c'est le type du CHAMP receveur qui compte,
        // pas celui de la racine (`p: &mut Parser` est une référence)
        if let ExprKind::FieldAccess { base, .. } = &callee.kind {
            if let Some(mut ty) = self.expr_ty(base) {
                while let crate::types::Ty::Ref { inner, .. } = ty {
                    ty = *inner;
                }
                if !ty.is_error()
                    && !semantic_ty_contains_reference(&ty, self.program, &mut HashSet::new())
                {
                    return;
                }
            }
        }
        let Some((uid, depth)) = env.lookup(&root).map(|b| (b.uid, b.depth)) else {
            return;
        };
        for index in summary.stored_indices {
            let Some(arg) = index.checked_sub(1).and_then(|i| args.get(i)) else {
                continue;
            };
            let mut origins = self.reference_origins(env, arg);
            origins.retain(|origin| !matches!(origin, ReferenceOrigin::Static));
            if origins.is_empty() {
                continue;
            }
            self.check_reference_origin_escape(env, &origins, depth, arg.span);
            if let Some(binding) = env.lookup_mut(&root) {
                extend_unique(&mut binding.reference_origins, origins);
            }
            self.persist_borrows(env, arg, uid, depth);
            self.copy_carriers_from(env, arg, uid);
        }
    }

    /// Lecture de `p.a.b` : la chaîne de champs est vérifiée sur son propre
    /// chemin (`["a", "b"]`), pas sur la liaison entière, pour qu'un emprunt
    /// mutable de `p.c` ne la bloque pas. Une base qui n'est pas une liaison
    /// (`f().a`, `v[i].a`, `(*p).a`) s'évalue comme avant.
    fn eval_field_chain(&mut self, env: &mut Env, expr: &Expr) {
        let mut fields: Vec<String> = Vec::new();
        let mut cur = expr;
        loop {
            match &cur.kind {
                ExprKind::FieldAccess { base, field } => {
                    fields.push(field.name.clone());
                    cur = base;
                }
                ExprKind::Paren(inner) => cur = inner,
                _ => break,
            }
        }
        fields.reverse();
        match &cur.kind {
            ExprKind::Path(path) if !path.segments.is_empty() => {
                let mut full: Vec<String> = path.segments[1..]
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                full.extend(fields);
                let root = &path.segments[0];
                self.check_binding_state_at(env, &root.name, &full, root.span);
            }
            _ => {
                self.eval_place(env, cur);
            }
        }
    }

    fn eval_callee(&mut self, env: &mut Env, expr: &Expr) {
        match &expr.kind {
            ExprKind::Path(path) => {
                if path.segments.len() == 2 {
                    let recv = path.segments[0].name.clone();
                    let method = path.segments[1].name.clone();
                    if let Some(ty) = self.fn_env.get(&recv).cloned() {
                        let (recv_is_mut_ref, pointee) = match &ty {
                            crate::types::Ty::Ref { mutable, inner } => (*mutable, inner.as_ref()),
                            crate::types::Ty::RawPtr { mutable, inner } => {
                                (*mutable, inner.as_ref())
                            }
                            other => (false, other),
                        };
                        if let Some((owner, resolved)) =
                            self.resolved_method(expr.span, pointee, &method)
                        {
                            if let Some(sig) = self.lookup_method_sig(&owner, &resolved) {
                                self.check_method_receiver(
                                    env,
                                    &recv,
                                    &[],
                                    recv_is_mut_ref,
                                    sig.self_ref,
                                    path.segments[1].span,
                                    crate::resolve::plain_method_name(&method),
                                );
                                return;
                            }
                        }
                    }
                }
                if let Some(root) = path.segments.first() {
                    self.check_binding_state(env, &root.name, root.span);
                }
            }
            ExprKind::FieldAccess { base, field } => {
                if let Some((recv_name, recv_is_mut_ref, recv_ty_name, resolved)) =
                    self.resolve_method_receiver(base, &field.name, expr.span)
                {
                    if let Some(sig) = self.lookup_method_sig(&recv_ty_name, &resolved) {
                        // `self` par valeur sur une PARTIE d'une liaison
                        // (`bag.opt.unwrap_or(0)`) : déplacement partiel
                        // d'un champ non copiable, interdit ; sur un champ
                        // copiable c'est une simple lecture
                        let is_part = !matches!(&base.kind, ExprKind::Path(_));
                        if sig.self_ref.is_none()
                            && is_part
                            && recv_name.is_some()
                            && self.place_ty(base).is_some()
                        {
                            self.reject_partial_move(base, true);
                            self.eval_place(env, base);
                            return;
                        }
                        if let Some(recv_name) = recv_name {
                            let recv_path =
                                self.place_path(base).map(|(_, p)| p).unwrap_or_default();
                            self.check_method_receiver(
                                env,
                                &recv_name,
                                &recv_path,
                                recv_is_mut_ref,
                                sig.self_ref,
                                field.span,
                                &field.name,
                            );
                        } else {
                            // emplacement atteint à travers la référence que rend
                            // un appel (`v.get(i).items.push(x)`) : une méthode
                            // `&mut self` exige que tout le chemin soit `&mut`
                            if sig.self_ref == Some(true)
                                && !recv_is_mut_ref
                                && self.place_ref_access(base) == Some(false)
                            {
                                self.diagnostic(
                                    field.span,
                                    format!(
                                        "appel de '{}' (&mut self) à travers une référence partagée",
                                        field.name
                                    ),
                                    Some("l'appel qui rend la référence doit la rendre mutable (`&mut`)"),
                                );
                            }
                            self.eval_place(env, base);
                        }
                        return;
                    }
                }
                self.eval_place(env, base);
            }
            _ => {
                self.eval_place(env, expr);
            }
        }
    }

    /// Mutabilité qu'accordent à un emplacement les références que son
    /// chemin traverse : `Some(true)` si le chemin passe par une
    /// `&mut`/`*mut` (et aucune référence partagée), `Some(false)` s'il
    /// passe par une référence partagée, `None` s'il n'en traverse aucune
    /// (la mutabilité vient alors de la liaison racine). Permet
    /// `o.inner.items.push(x)` quand `o: &mut Outer`.
    fn place_ref_access(&self, expr: &Expr) -> Option<bool> {
        use crate::types::Ty;
        let (mut shared, mut mutable) = (false, false);
        let mut cur = expr;
        loop {
            // la racine peut être un appel qui rend une référence
            // (`v.get_mut(i).champ`) : sa mutabilité est celle du chemin
            let cur_ty = self.place_ty(cur).or_else(|| {
                matches!(cur.kind, ExprKind::Call { .. })
                    .then(|| self.expr_ty(cur))
                    .flatten()
            });
            if let Some(Ty::Ref { mutable: m, .. } | Ty::RawPtr { mutable: m, .. }) = cur_ty {
                if m {
                    mutable = true;
                } else {
                    shared = true;
                }
            }
            match &cur.kind {
                ExprKind::FieldAccess { base, .. } | ExprKind::Index { base, .. } => cur = base,
                ExprKind::Paren(inner) => cur = inner,
                ExprKind::Unary {
                    op: crate::ast::UnaryOp::Deref,
                    expr: inner,
                    ..
                } => cur = inner,
                _ => break,
            }
        }
        if shared {
            Some(false)
        } else if mutable {
            Some(true)
        } else {
            None
        }
    }

    fn resolve_method_receiver(
        &self,
        base: &Expr,
        method: &str,
        callee_span: Span,
    ) -> Option<(Option<String>, bool, String, String)> {
        let mut ty = self.expr_ty(base)?;
        let own_mut = match &ty {
            crate::types::Ty::Ref { mutable, inner } => {
                let mutable = *mutable;
                ty = (**inner).clone();
                mutable
            }
            crate::types::Ty::RawPtr { mutable, inner } => {
                let mutable = *mutable;
                ty = (**inner).clone();
                mutable
            }
            _ => false,
        };
        // le receveur lui-même est une `&mut`, ou son chemin passe par une
        // `&mut` sans référence partagée
        let recv_mut = own_mut || self.place_ref_access(base) == Some(true);
        let (type_name, resolved) = self.resolved_method(callee_span, &ty, method)?;
        let root = self.place_root(base).map(|(name, _)| name);
        Some((root, recv_mut, type_name, resolved))
    }

    fn lookup_method_sig(&self, type_name: &str, method: &str) -> Option<crate::resolve::FnSig> {
        self.program.and_then(|p| {
            p.methods
                .get(&(type_name.to_string(), method.to_string()))
                .cloned()
                // `type_name` peut être une interface (receveur borné `T: I`)
                .or_else(|| {
                    p.interfaces.get(type_name).and_then(|info| {
                        info.methods
                            .iter()
                            .find(|(name, _, _)| name == method)
                            .map(|(_, sig, _)| sig.clone())
                    })
                })
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn check_method_receiver(
        &mut self,
        env: &mut Env,
        recv: &str,
        path: &[String],
        recv_is_mut_ref: bool,
        self_ref: Option<bool>,
        span: Span,
        method: &str,
    ) {
        let Some(binding) = env.lookup(recv).cloned() else {
            return;
        };
        if binding.state != BindState::Init {
            self.check_binding_state_at(env, recv, path, span);
            return;
        }
        match self_ref {
            Some(true) => {
                if !recv_is_mut_ref && !binding.mutable {
                    self.diagnostic(
                        span,
                        format!("appel de '{method}' (&mut self) sur '{recv}' non mutable"),
                        Some("déclarer la variable avec 'let mut' ou passer une référence mutable"),
                    );
                }
                if self.has_any_borrow(env, recv, path) {
                    self.diagnostic(
                        span,
                        format!("'{recv}' est déjà emprunté pour l'appel de '{method}'"),
                        Some("attendre la fin de l'emprunt"),
                    );
                } else {
                    env.borrows.push(Borrow {
                        target: recv.to_string(),
                        path: path.to_vec(),
                        kind: RefKind::Mut,
                        temp: true,
                        depth: env.depth,
                        carriers: Vec::new(),
                        via_ref: self.root_is_reference(recv),
                    });
                }
            }
            Some(false) => {
                if self.has_mut_borrow(env, recv, path) {
                    self.diagnostic(
                        span,
                        format!("'{recv}' est mutablement emprunté pendant l'appel de '{method}'"),
                        Some("attendre la fin de l'emprunt mutable"),
                    );
                } else {
                    env.borrows.push(Borrow {
                        target: recv.to_string(),
                        path: path.to_vec(),
                        kind: RefKind::Shared,
                        temp: true,
                        depth: env.depth,
                        carriers: Vec::new(),
                        via_ref: self.root_is_reference(recv),
                    });
                }
            }
            None => {
                if !binding.copyable {
                    if self.has_any_borrow(env, recv, &[]) {
                        self.diagnostic(
                            span,
                            format!(
                                "'{recv}' est emprunté pendant un appel par valeur de '{method}'"
                            ),
                            Some("attendre la fin de l'emprunt"),
                        );
                        return;
                    }
                    if let Some(b) = env.lookup_mut(recv) {
                        b.state = BindState::Moved;
                    }
                }
            }
        }
    }

    fn check_binding_state(&mut self, env: &Env, name: &str, span: Span) {
        self.check_binding_state_at(env, name, &[], span);
    }

    /// Comme `check_binding_state`, pour une lecture limitée au champ `path`
    /// de la liaison : seuls les emprunts mutables qui recouvrent ce champ
    /// la gênent.
    fn check_binding_state_at(&mut self, env: &Env, name: &str, path: &[String], span: Span) {
        let Some(binding) = env.lookup(name) else {
            return; // nom non résolu : phase de résolution ultérieure
        };
        match binding.state {
            BindState::Moved => {
                self.diagnostic(
                    span,
                    format!("utilisation de '{name}' après son déplacement"),
                    Some("déplacer la valeur une seule fois"),
                );
            }
            BindState::MaybeMoved => {
                self.diagnostic(
                    span,
                    format!("'{name}' peut avoir été déplacé selon le chemin d'exécution"),
                    Some("initialiser à nouveau avant utilisation"),
                );
            }
            BindState::Uninit => {
                self.diagnostic(
                    span,
                    format!("utilisation de '{name}' avant son initialisation"),
                    None,
                );
            }
            BindState::Init => {}
        }
        if self.has_mut_borrow(env, name, path) {
            self.diagnostic(
                span,
                format!("'{name}' est mutablement emprunté"),
                Some("attendre la fin de l'emprunt"),
            );
        }
    }

    /// Utilisation d'une liaison en position valeur : vérifie l'état,
    /// marque le déplacement si non copiable.
    fn use_binding(&mut self, env: &mut Env, name: &str, span: Span, consume: bool) {
        let copyable = match env.lookup(name) {
            Some(binding) => binding.copyable,
            None => return, // non résolu : phase ultérieure
        };
        self.check_binding_state(env, name, span);
        if consume && !copyable {
            if self.has_any_borrow(env, name, &[]) {
                self.diagnostic(
                    span,
                    format!("déplacement de '{name}' pendant qu'il est emprunté"),
                    Some("attendre la fin de l'emprunt"),
                );
                return;
            }
            if let Some(binding) = env.lookup_mut(name) {
                if binding.state == BindState::Init {
                    binding.state = BindState::Moved;
                }
            }
        }
    }

    /// Extrait la racine d'un emplacement ; `through_deref` indique que
    /// l'accès passe par un déréférencement (`*p`, `(*p).f`).
    fn place_root(&self, expr: &Expr) -> Option<(String, bool)> {
        match &expr.kind {
            ExprKind::Path(path) => path.segments.first().map(|s| (s.name.clone(), false)),
            ExprKind::FieldAccess { base, .. } => self.place_root(base),
            ExprKind::Index { base, .. } => self.place_root(base),
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr: inner,
                ..
            } => self.place_root(inner).map(|(name, _)| (name, true)),
            ExprKind::Paren(inner) => self.place_root(inner),
            ExprKind::Borrow { expr: inner, .. } => self.place_root(inner),
            _ => None,
        }
    }

    /// Racine et chemin de champs d'un emplacement : `p.a.b` → (`p`, `["a",
    /// "b"]`). Le chemin s'arrête au premier indice ou déréférencement
    /// (`p.v[i].x` → `["v"]`, `(*p).a` → `[]`) : cet accès couvre tout ce qui
    /// précède, les champs suivants ne le précisent pas.
    fn place_path(&self, expr: &Expr) -> Option<(String, Vec<String>)> {
        self.place_path_walk(expr)
            .map(|(root, path, _)| (root, path))
    }

    fn place_path_walk(&self, expr: &Expr) -> Option<(String, Vec<String>, bool)> {
        match &expr.kind {
            ExprKind::Path(path) => {
                let first = path.segments.first()?;
                let fields = path.segments[1..]
                    .iter()
                    .map(|segment| segment.name.clone())
                    .collect();
                Some((first.name.clone(), fields, false))
            }
            ExprKind::FieldAccess { base, field } => {
                let (root, mut fields, closed) = self.place_path_walk(base)?;
                if !closed {
                    fields.push(field.name.clone());
                }
                Some((root, fields, closed))
            }
            ExprKind::Index { base, .. } => {
                let (root, fields, _) = self.place_path_walk(base)?;
                Some((root, fields, true))
            }
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr: inner,
                ..
            } => {
                let (root, fields, _) = self.place_path_walk(inner)?;
                Some((root, fields, true))
            }
            ExprKind::Paren(inner) | ExprKind::Borrow { expr: inner, .. } => {
                self.place_path_walk(inner)
            }
            _ => None,
        }
    }

    /// `p.a`, `p.a.b`, `v[i]`, `p.v[i]` : un emplacement atteint par champ ou
    /// indice depuis sa racine (pas la racine seule).
    fn is_field_or_index_place(&self, expr: &Expr) -> bool {
        matches!(
            &expr.kind,
            ExprKind::FieldAccess { .. } | ExprKind::Index { .. }
        ) || matches!(&expr.kind, ExprKind::Path(p) if p.segments.len() > 1)
    }

    /// La liaison `root` est-elle une référence ou un pointeur mutable ? Son
    /// type réel (paramètre `&mut T` inclus) fait foi, pas son `let mut`.
    fn root_is_mut_ref(&self, env: &Env, root: &str) -> bool {
        env.lookup(root)
            .is_some_and(|b| b.ref_kind == Some(RefKind::Mut))
            || self.fn_env.get(root).is_some_and(|t| {
                matches!(
                    t,
                    crate::types::Ty::Ref { mutable: true, .. }
                        | crate::types::Ty::RawPtr { mutable: true, .. }
                )
            })
    }

    /// La liaison est-elle une référence (`&T`/`&mut T`) selon le typage ?
    /// Sans type (analyse non typée) : non, donc rien ne change.
    fn root_is_reference(&self, root: &str) -> bool {
        self.fn_env
            .get(root)
            .is_some_and(|t| matches!(t, crate::types::Ty::Ref { .. }))
    }

    fn eval_borrow(&mut self, env: &mut Env, mutable: bool, inner: &Expr, amp_span: Span) {
        let Some((root, through_deref)) = self.place_root(inner) else {
            self.eval_place(env, inner);
            return;
        };
        let path = self.place_path(inner).map(|(_, p)| p).unwrap_or_default();

        // évalue d'abord l'emplacement : la lecture a lieu avant l'emprunt
        self.eval_place(env, inner);

        let kind = if mutable {
            RefKind::Mut
        } else {
            RefKind::Shared
        };
        let (state, is_mutable) = match env.lookup(&root) {
            Some(binding) => (binding.state, binding.mutable),
            None => return,
        };

        if state != BindState::Init {
            self.diagnostic(
                amp_span,
                format!("emprunt de '{root}' dont la valeur n'est pas dans un état initialisé"),
                None,
            );
            return;
        }
        if mutable {
            // `&mut p.a` / `&mut *p` à travers une `&mut` : la liaison n'a pas
            // à être `mut`, c'est la référence qui donne l'accès
            let accessible = is_mutable
                || through_deref
                || (self.is_field_or_index_place(inner) && self.root_is_mut_ref(env, &root));
            if !accessible {
                self.diagnostic(
                    amp_span,
                    format!("emprunt mutable de '{root}' qui n'est pas déclaré 'mut'"),
                    Some("déclarer la variable avec 'let mut'"),
                );
                return;
            }
            if self.has_any_borrow(env, &root, &path) {
                self.diagnostic(
                    amp_span,
                    format!("'{root}' est déjà emprunté"),
                    Some("un seul emprunt mutable à la fois"),
                );
                return;
            }
        } else if self.has_mut_borrow(env, &root, &path) {
            self.diagnostic(
                amp_span,
                format!("emprunt partagé de '{root}' pendant un emprunt mutable"),
                Some("attendre la fin de l'emprunt mutable"),
            );
            return;
        }

        let via_ref =
            (through_deref || self.is_field_or_index_place(inner)) && self.root_is_reference(&root);
        env.borrows.push(Borrow {
            target: root,
            path,
            kind,
            temp: true,
            depth: env.depth,
            carriers: Vec::new(),
            via_ref,
        });
    }

    /// Persiste les emprunts `&`/`&mut` contenus dans `value`
    /// (y compris imbriqués : `Some(&x)`, `[&x, r]`) et les rattache
    /// au porteur `carrier` (uid de la liaison réceptrice). L'emprunt
    /// vit alors tant que ce porteur — ou un porteur qui en a hérité
    /// la référence — est vivant (NLL).
    fn persist_borrows(
        &mut self,
        env: &mut Env,
        value: &Expr,
        carrier: usize,
        depth: usize,
    ) -> usize {
        let mut count = 0;
        self.persist_borrows_walk(env, value, carrier, depth, &mut count);
        count
    }

    /// Racine, chemin de champs et nature (`self_ref`) du receveur d'un appel
    /// `recv.méthode(..)` — forme chemin `[recv, méthode]` ou
    /// `base.méthode(..)` —, ou `None` pour un appel sans receveur.
    fn method_receiver_info(&self, callee: &Expr) -> Option<(String, Vec<String>, Option<bool>)> {
        match &callee.kind {
            ExprKind::Path(path) => {
                let (recv, key) = self.receiver_path_call(path, callee.span)?;
                // le type peut être qualifié (`std::collections::vec::Vec`) :
                // la méthode est après le DERNIER `::`
                let (type_name, method) = key.rsplit_once("::")?;
                let sig = self.lookup_method_sig(type_name, method)?;
                Some((recv.name.clone(), Vec::new(), sig.self_ref))
            }
            ExprKind::FieldAccess { base, field } => {
                let (root, _, type_name, resolved) =
                    self.resolve_method_receiver(base, &field.name, callee.span)?;
                let sig = self.lookup_method_sig(&type_name, &resolved)?;
                let path = self.place_path(base).map(|(_, p)| p).unwrap_or_default();
                Some((root?, path, sig.self_ref))
            }
            _ => None,
        }
    }

    fn persist_borrows_walk(
        &mut self,
        env: &mut Env,
        expr: &Expr,
        carrier: usize,
        depth: usize,
        count: &mut usize,
    ) {
        // appel dont le résumé est connu : seuls les arguments qui peuvent
        // alimenter le résultat lui transmettent leurs emprunts, receveur
        // compris (`let r = t.first(&key)` retient `t`, pas `key`)
        if let ExprKind::Call { callee, args, .. } = &expr.kind {
            if let Some(summary) = self.call_origin_summary(callee).cloned() {
                if summary.is_known {
                    let receiver = self.method_receiver_info(callee);
                    let is_field_call = matches!(&callee.kind, ExprKind::FieldAccess { .. });
                    if summary.argument_indices.contains(&0) {
                        // résultat par valeur : l'emprunt du receveur reste
                        // temporaire, rien n'est retenu
                        let retained = if summary.value_indices.contains(&0) {
                            None
                        } else {
                            receiver.as_ref()
                        };
                        if let Some((root, path, Some(self_mut))) = retained {
                            let kind = if *self_mut {
                                RefKind::Mut
                            } else {
                                RefKind::Shared
                            };
                            if let Some(borrow) = env.borrows.iter_mut().rev().find(|b| {
                                b.temp && &b.target == root && &b.path == path && b.kind == kind
                            }) {
                                borrow.temp = false;
                                borrow.depth = depth;
                                if !borrow.carriers.contains(&carrier) {
                                    borrow.carriers.push(carrier);
                                }
                                *count += 1;
                            }
                        }
                        if let ExprKind::FieldAccess { base, .. } = &callee.kind {
                            self.persist_borrows_walk(env, base, carrier, depth, count);
                        }
                    }
                    let offset = usize::from(receiver.is_some() || is_field_call);
                    for (i, arg) in args.iter().enumerate() {
                        if summary.argument_indices.contains(&(i + offset)) {
                            self.persist_borrows_walk(env, arg, carrier, depth, count);
                        }
                    }
                    return;
                }
            }
        }
        if let ExprKind::Borrow {
            mutable,
            expr: inner,
            ..
        } = &expr.kind
        {
            if let Some((root, _)) = self.place_root(inner) {
                let path = self.place_path(inner).map(|(_, p)| p).unwrap_or_default();
                let kind = if *mutable {
                    RefKind::Mut
                } else {
                    RefKind::Shared
                };
                if let Some(borrow) = env
                    .borrows
                    .iter_mut()
                    .rev()
                    .find(|b| b.temp && b.target == root && b.path == path && b.kind == kind)
                {
                    borrow.temp = false;
                    borrow.depth = depth;
                    if !borrow.carriers.contains(&carrier) {
                        borrow.carriers.push(carrier);
                    }
                    *count += 1;
                }
            }
        }
        for child in expr_children(expr) {
            self.persist_borrows_walk(env, child, carrier, depth, count);
        }
    }

    /// Retire `uid` des porteurs de tous les emprunts : la liaison ne
    /// détient plus les références qu'elle portait (réaffectation
    /// complète `x = v`).
    fn release_carrier(&mut self, env: &mut Env, uid: usize) {
        for borrow in env.borrows.iter_mut() {
            borrow.carriers.retain(|c| *c != uid);
        }
    }

    /// Propage les porteurs : chaque emprunt porté par `from_uid`
    /// gagne `to_uid` comme porteur supplémentaire (`let s = r`,
    /// `s = r.f`, `let o = opt`…).
    fn copy_carriers(&mut self, env: &mut Env, from_uid: usize, to_uid: usize) -> bool {
        let mut found = false;
        for borrow in env.borrows.iter_mut() {
            if borrow.carriers.contains(&from_uid) {
                if !borrow.carriers.contains(&to_uid) {
                    borrow.carriers.push(to_uid);
                }
                found = true;
            }
        }
        found
    }

    /// Après `let c = value` / `c = value` : propage les porteurs des
    /// références contenues dans `value` vers la liaison `carrier`,
    /// ou épingle conservativement si la provenance est opaque.
    /// Seules les références qui atteignent réellement le résultat
    /// comptent : pour un appel, les arguments désignés par le
    /// résumé de provenance ; sinon les places lues par `value`.
    fn propagate_ref_value(
        &mut self,
        env: &mut Env,
        value: &Expr,
        carrier: usize,
        origins: &[ReferenceOrigin],
        persisted: usize,
    ) {
        // le résultat ne peut pas contenir de référence : rien à
        // propager (`let v = f(r)` avec `f() -> i64`)
        if let Some(ty) = self.expr_ty(value) {
            if !semantic_ty_contains_reference(&ty, self.program, &mut HashSet::new()) {
                return;
            }
        }
        let copied = self.copy_carriers_from(env, value, carrier);
        // des emprunts ont été rattachés au porteur (receveur d'un appel,
        // `&x` d'un argument) : les origines locales sont suivies, seule une
        // origine INCONNUE justifie encore l'épinglage
        let traced = persisted > 0
            && !origins
                .iter()
                .any(|o| matches!(o, ReferenceOrigin::Unknown));
        if !copied
            && !traced
            && !contains_borrow_expr(value)
            && origins
                .iter()
                .any(|o| matches!(o, ReferenceOrigin::Local(_) | ReferenceOrigin::Unknown))
        {
            self.pinned_carriers.insert(carrier);
        }
    }

    /// Propage les porteurs des références qui peuvent se retrouver
    /// dans la valeur produite par `expr`.
    fn copy_carriers_from(&mut self, env: &mut Env, expr: &Expr, carrier: usize) -> bool {
        let mut copied = false;
        match &expr.kind {
            ExprKind::Call { callee, args, .. } => {
                let summary = self.call_origin_summary(callee).cloned();
                match summary {
                    // résumé connu : seuls les arguments qui
                    // alimentent la sortie propagent leurs porteurs
                    Some(summary) if summary.is_known => {
                        for index in &summary.argument_indices {
                            let argument = if matches!(callee.kind, ExprKind::FieldAccess { .. }) {
                                if *index == 0 {
                                    match &callee.kind {
                                        ExprKind::FieldAccess { base, .. } => Some(base.as_ref()),
                                        _ => None,
                                    }
                                } else {
                                    args.get(index - 1)
                                }
                            } else {
                                args.get(*index)
                            };
                            if let Some(argument) = argument {
                                copied |= self.copy_carriers_from(env, argument, carrier);
                            }
                        }
                    }
                    // variante d'enum (`Some(r)`) ou appel inconnu :
                    // tous les arguments sont des sources possibles
                    _ => {
                        if let ExprKind::FieldAccess { base, .. } = &callee.kind {
                            copied |= self.copy_carriers_from(env, base, carrier);
                        }
                        for arg in args {
                            copied |= self.copy_carriers_from(env, arg, carrier);
                        }
                    }
                }
            }
            ExprKind::Path(path) => {
                if let Some(segment) = path.segments.first() {
                    if let Some(binding) = env.lookup(&segment.name) {
                        let from = binding.uid;
                        copied = self.copy_carriers(env, from, carrier);
                    }
                }
            }
            ExprKind::FieldAccess { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::Borrow { expr: base, .. }
            | ExprKind::Paren(base)
            | ExprKind::Try { expr: base, .. }
            | ExprKind::Await { expr: base, .. }
            | ExprKind::Cast { expr: base, .. }
            | ExprKind::Unary { expr: base, .. } => {
                copied = self.copy_carriers_from(env, base, carrier);
                if matches!(expr.kind, ExprKind::Index { .. }) {
                    if let ExprKind::Index { index, .. } = &expr.kind {
                        copied |= self.copy_carriers_from(env, index, carrier);
                    }
                }
            }
            ExprKind::StructLiteral { fields, .. } => {
                for field in fields {
                    copied |= self.copy_carriers_from(env, &field.value, carrier);
                }
            }
            ExprKind::ArrayLiteral { elements } => {
                for element in elements {
                    copied |= self.copy_carriers_from(env, element, carrier);
                }
            }
            // scalaire ou opération sans propagation de référence
            ExprKind::Literal(_) | ExprKind::Binary { .. } => {}
        }
        copied
    }

    // ----- instructions -----

    fn analyze_block(&mut self, env: &mut Env, block: &Block) {
        self.drop_stack.push(Vec::new());
        self.with_scope(env, |this, env| {
            for statement in &block.statements {
                this.analyze_statement(env, statement);
                this.clear_temp_borrows(env);
            }
        });
        let mut names = self.drop_stack.pop().expect("drop scope");
        names.reverse();
        if !names.is_empty() {
            self.drops.push(DropSite {
                span: block.span,
                names,
            });
        }
    }

    /// Porteur dont les emprunts passent aux variables de motif d'un `match`.
    ///
    /// Si le scrutinee est une liaison dont c'est le dernier usage et que les
    /// bras ne citent pas, c'est son propre porteur, tué avant les bras. Si
    /// c'est une expression (`m.get(&k)`), c'est un porteur factice, jamais
    /// vivant, auquel on rattache les emprunts temporaires de l'expression.
    /// Dans les deux cas, seuls les bras qui lient une référence gardent
    /// l'emprunt. Rend `None` pour le comportement prudent historique
    /// (emprunt vivant jusqu'à la fin du statement).
    fn scrutinee_carrier(
        &mut self,
        env: &mut Env,
        scrutinee: &Expr,
        arms: &[crate::ast::MatchArm],
        match_stmt: usize,
    ) -> Option<usize> {
        // le scrutinee ne peut pas porter de référence : rien à faire
        if self.expr_ty(scrutinee).is_some_and(|ty| {
            !semantic_ty_contains_reference(&ty, self.program, &mut HashSet::new())
        }) {
            return None;
        }
        let mut inner = scrutinee;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if let ExprKind::Path(path) = &inner.kind {
            if path.segments.len() != 1 {
                return None;
            }
            let name = &path.segments[0].name;
            let uid = env.lookup(name)?.uid;
            let last_use_here = self
                .dies_after
                .get(&match_stmt)
                .is_some_and(|uids| uids.contains(&uid));
            let cited_in_arms = arms.iter().any(|arm| {
                arm.guard.as_ref().is_some_and(|g| expr_mentions(g, name))
                    || match &arm.body {
                        MatchArmBody::Block(block) => block_mentions(block, name),
                        MatchArmBody::Expr(expr) => expr_mentions(expr, name),
                    }
            });
            if last_use_here && !cited_in_arms {
                self.dead_carriers.insert(uid);
                return Some(uid);
            }
            return None;
        }
        // expression : emprunts temporaires rattachés à un porteur factice
        self.phantom_carriers += 1;
        let phantom = usize::MAX - self.phantom_carriers;
        let persisted = self.persist_borrows(env, scrutinee, phantom, env.depth);
        // `match it.next() { Some(x) => … }` avec `-> Option<T>` : l'emprunt du
        // receveur ne passe pas à `x` (résumé « par valeur »), il finit avec
        // l'évaluation du sujet
        if persisted == 0 && self.value_only_receiver_call(scrutinee) {
            self.clear_temp_borrows(env);
        }
        (persisted > 0).then_some(phantom)
    }

    /// `true` si `expr` est un appel dont le résumé est connu et dont le
    /// résultat ne tient son lien avec le receveur que par une sortie générique
    /// par valeur (`CallOriginSummary::value_indices`).
    fn value_only_receiver_call(&self, expr: &Expr) -> bool {
        let mut expr = expr;
        while let ExprKind::Paren(inner) = &expr.kind {
            expr = inner;
        }
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return false;
        };
        self.call_origin_summary(callee)
            .is_some_and(|summary| summary.is_known && summary.value_indices.contains(&0))
    }

    fn analyze_statement(&mut self, env: &mut Env, statement: &Statement) {
        let index = self.stmt_cursor;
        self.stmt_cursor += 1;
        self.current_stmt = index;
        self.analyze_statement_inner(env, statement);
        // les liaisons dont c'était le dernier usage ne portent
        // plus leurs emprunts (NLL)
        if let Some(uids) = self.dies_after.get(&index) {
            for uid in uids {
                self.dead_carriers.insert(*uid);
            }
        }
    }

    fn analyze_statement_inner(&mut self, env: &mut Env, statement: &Statement) {
        match &statement.kind {
            StatementKind::Let {
                mutable,
                name,
                ty,
                value,
            } => {
                self.analyze_let(env, *mutable, name, ty, value);
            }
            StatementKind::Assignment { target, value, .. } => {
                self.analyze_assignment(env, target, value);
            }
            StatementKind::Return { value } => {
                if let Some(value) = value {
                    self.check_return_borrow(env, value);
                    self.eval_value(env, value);
                }
            }
            StatementKind::Expr(expr) => {
                self.eval_value(env, expr);
            }
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.analyze_if(env, condition, then_branch, else_branch);
            }
            StatementKind::While { condition, body } => {
                self.eval_value(env, condition);
                self.clear_temp_borrows(env);
                let entry = env.scopes.clone();
                self.analyze_block(env, body);
                let exit = env.scopes.clone();
                env.scopes = entry.clone();
                self.merge_states(env, &[entry, exit]);
            }
            StatementKind::For {
                name,
                iterable,
                end,
                body,
            } => {
                self.eval_value(env, iterable);
                self.eval_value(env, end);
                self.clear_temp_borrows(env);
                let entry = env.scopes.clone();
                self.with_scope(env, |this, env| {
                    let copyable = this
                        .fn_env
                        .get(&name.name)
                        .map(|t| t.is_copyable())
                        .unwrap_or(true);
                    env.declare(&name.name, false, copyable);
                    this.analyze_block(env, body);
                });
                let exit = env.scopes.clone();
                env.scopes = entry.clone();
                self.merge_states(env, &[entry, exit]);
            }
            StatementKind::Match { scrutinee, arms } => {
                self.analyze_match(env, scrutinee, arms);
            }
            StatementKind::Break | StatementKind::Continue => {}
            StatementKind::UnsafeBlock(block) => self.analyze_block(env, block),
            StatementKind::Try { body, handlers } => {
                self.analyze_try(env, body, handlers);
            }
            StatementKind::Raise { value } => {
                self.eval_value(env, value);
            }
        }
    }

    /// `let` : déclare la liaison, vérifie la provenance des références qu'elle
    /// reçoit et lui transmet les emprunts persistants de l'initialiseur.
    fn analyze_let(
        &mut self,
        env: &mut Env,
        mutable: bool,
        name: &Identifier,
        ty: &Option<crate::ast::Type>,
        value: &Expr,
    ) {
        let mut reference_origins = self.reference_origins(env, value);
        let heuristic = self.eval_value(env, value);
        let copyable = self
            .fn_env
            .get(&name.name)
            .map(|t| t.is_copyable())
            .unwrap_or(heuristic);
        env.declare(&name.name, mutable, copyable);
        if ty.as_ref().is_some_and(ast_type_contains_reference)
            || self.binding_may_contain_reference(&name.name)
        {
            if reference_origins.is_empty() {
                reference_origins.push(ReferenceOrigin::Unknown);
            }
            if reference_origins.contains(&ReferenceOrigin::Unknown) {
                self.diagnostic(
                    value.span,
                    "la provenance de la référence retournée par cet appel est inconnue",
                    Some("utiliser une référence dont la durée de vie peut être suivie"),
                );
            }
            self.check_reference_origin_escape(env, &reference_origins, env.depth, value.span);
            if let Some(binding) = env.lookup_mut(&name.name) {
                binding.reference_origins = reference_origins.clone();
            }
        }
        if let Some(kind) = borrow_kind_of(value) {
            if let Some(binding) = env.lookup_mut(&name.name) {
                binding.ref_kind = Some(kind);
            }
        }
        // seule une liaison qui peut détenir une référence retient les
        // emprunts de son initialiseur : `let i = self.find(&key)` avec
        // `i: usize` laisse `key` libre dès la fin du statement
        let may_carry = ty.as_ref().is_some_and(ast_type_contains_reference)
            || !self.binding_known_without_reference(&name.name);
        if may_carry {
            if let Some(binding) = env.lookup(&name.name) {
                let (uid, depth) = (binding.uid, binding.depth);
                let persisted = self.persist_borrows(env, value, uid, depth);
                self.propagate_ref_value(env, value, uid, &reference_origins, persisted);
            }
        }
        if !copyable {
            if let Some(drops) = self.drop_stack.last_mut() {
                drops.push(name.name.clone());
            }
        }
    }

    /// Affectation : mutabilité de la cible, provenance des références écrites,
    /// puis réinitialisation de la liaison racine.
    fn analyze_assignment(&mut self, env: &mut Env, target: &Expr, value: &Expr) {
        let root = self.place_root(target);
        if let Some((root_name, through_deref)) = &root {
            // écrire à travers `*p` ou `p.champ`/`p.champ[i]` où
            // p: &mut T n'exige pas que la liaison soit 'mut' ;
            // le type réel de la racine (paramètre &mut inclus)
            // fait foi
            let via_mut_ref = !through_deref
                && self.is_field_or_index_place(target)
                && self.root_is_mut_ref(env, root_name);
            let path = self.place_path(target).map(|(_, p)| p).unwrap_or_default();
            let rebind = matches!(&target.kind, ExprKind::Path(p) if p.segments.len() == 1);
            self.check_assignable(
                env,
                root_name,
                &path,
                target.span,
                *through_deref || via_mut_ref,
                rebind,
            );
        } else {
            self.diagnostic(
                target.span,
                "cible d'affectation non résoluble",
                Some("variable, champ ou indice"),
            );
        }
        // `a = v` sur une variable simple réinitialise la
        // liaison : un état `Moved` est autorisé (spec 22.6)
        // et `check_assignable` a déjà vérifié mutabilité et
        // emprunts — pas besoin d'`eval_place` qui signalerait
        // à tort une « utilisation après déplacement ».
        let simple_rebind = matches!(&target.kind, ExprKind::Path(p) if p.segments.len() == 1);
        if !simple_rebind {
            self.eval_place(env, target);
        }
        let mut value_origins = self.reference_origins(env, value);
        let target_contains_reference = self.place_ty(target).is_some_and(|ty| {
            semantic_ty_contains_reference(&ty, self.program, &mut HashSet::new())
        });
        if let Some((root_name, _)) = &root {
            if target_contains_reference {
                if value_origins.is_empty() {
                    value_origins.push(ReferenceOrigin::Unknown);
                }
                if value_origins.contains(&ReferenceOrigin::Unknown) {
                    self.diagnostic(
                        value.span,
                        "la provenance de la référence retournée par cet appel est inconnue",
                        Some("utiliser une référence dont la durée de vie peut être suivie"),
                    );
                }
                let target_depth = env
                    .lookup(root_name)
                    .map(|binding| binding.depth)
                    .unwrap_or(env.depth);
                self.check_reference_origin_escape(env, &value_origins, target_depth, value.span);
            }
        }
        self.eval_value(env, value);
        // `node = next` : la liaison désigne un autre référent ; les emprunts
        // pris à travers l'ancienne référence ne la concernent plus
        if simple_rebind {
            if let Some((root_name, _)) = &root {
                if self.root_is_reference(root_name) {
                    env.borrows
                        .retain(|b| !(b.via_ref && &b.target == root_name));
                }
            }
        }
        // les porteurs de références suivent la réaffectation :
        // `x = v` simple remplace tout ce que x détenait ;
        // `x.f = v` / `*p = v` ne touchent qu'au sous-emplacement
        if let Some((root_name, _)) = &root {
            if let Some(binding) = env.lookup(root_name) {
                let (uid, depth) = (binding.uid, binding.depth);
                if simple_rebind {
                    self.release_carrier(env, uid);
                }
                // une cible qui ne peut rien détenir (`n = f(&x)` avec
                // `n: i64`) ne retient pas les emprunts de la valeur
                if !self.binding_known_without_reference(root_name) {
                    let persisted = self.persist_borrows(env, value, uid, depth);
                    self.propagate_ref_value(env, value, uid, &value_origins, persisted);
                }
            }
        }
        // la cible est réinitialisée par la nouvelle valeur
        if let Some((root_name, _)) = &root {
            if let Some(binding) = env.lookup_mut(root_name) {
                binding.state = BindState::Init;
                if self.binding_may_contain_reference(root_name) {
                    if simple_rebind {
                        binding.reference_origins = if value_origins.is_empty() {
                            vec![ReferenceOrigin::Unknown]
                        } else {
                            value_origins
                        };
                    } else {
                        extend_unique(&mut binding.reference_origins, value_origins);
                    }
                } else if simple_rebind {
                    binding.reference_origins.clear();
                }
                if let Some(kind) = borrow_kind_of(value) {
                    binding.ref_kind = Some(kind);
                }
            }
        }
    }

    /// `if` : chaque branche part de l'état d'entrée, puis les états de sortie
    /// sont fusionnés (une branche absente vaut l'état d'entrée).
    fn analyze_if(
        &mut self,
        env: &mut Env,
        condition: &Expr,
        then_branch: &Block,
        else_branch: &Option<ElseBranch>,
    ) {
        self.eval_value(env, condition);
        // la condition est un booléen : ses emprunts temporaires
        // (`v.len()`) ne doivent pas bloquer les branches
        self.clear_temp_borrows(env);
        let entry = env.scopes.clone();
        let mut exits = Vec::new();
        self.analyze_block(env, then_branch);
        // une branche qui quitte toujours la fonction (`return`, `raise`,
        // `panic`) n'atteint pas la suite : son état n'y est pas fusionné
        if !self.block_leaves_function(then_branch) {
            exits.push(env.scopes.clone());
        }
        env.scopes = entry.clone();
        match else_branch {
            Some(ElseBranch::Block(block)) => {
                self.analyze_block(env, block);
                if !self.block_leaves_function(block) {
                    exits.push(env.scopes.clone());
                }
            }
            Some(ElseBranch::If(nested)) => {
                self.analyze_statement(env, nested);
                if !self.statement_leaves_function(nested) {
                    exits.push(env.scopes.clone());
                }
            }
            None => exits.push(entry.clone()),
        }
        env.scopes = entry;
        self.merge_states(env, &exits);
    }

    /// Le bloc quitte-t-il toujours la fonction (sa dernière instruction est
    /// `return`, `raise`, `panic(..)`, ou un `if`/`else` dont toutes les
    /// branches la quittent) ? `break` et `continue` n'en sont pas : l'état
    /// qu'ils emportent compte pour la boucle.
    fn block_leaves_function(&self, block: &Block) -> bool {
        block
            .statements
            .last()
            .is_some_and(|last| self.statement_leaves_function(last))
    }

    fn statement_leaves_function(&self, statement: &Statement) -> bool {
        match &statement.kind {
            StatementKind::Return { .. } | StatementKind::Raise { .. } => true,
            StatementKind::Expr(expr) => self.is_panic_call(expr),
            StatementKind::UnsafeBlock(block) => self.block_leaves_function(block),
            StatementKind::If {
                then_branch,
                else_branch: Some(else_branch),
                ..
            } => {
                self.block_leaves_function(then_branch)
                    && match else_branch {
                        ElseBranch::Block(block) => self.block_leaves_function(block),
                        ElseBranch::If(nested) => self.statement_leaves_function(nested),
                    }
            }
            _ => false,
        }
    }

    /// Appel du builtin `panic` (une fonction utilisateur `panic` prime).
    fn is_panic_call(&self, expr: &Expr) -> bool {
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return false;
        };
        let ExprKind::Path(path) = &callee.kind else {
            return false;
        };
        path.segments.len() == 1
            && path.segments[0].name == "panic"
            && !self
                .program
                .is_some_and(|program| program.functions.contains_key("panic"))
    }

    /// `match` : chaque bras déclare ses variables de motif (héritant de la
    /// provenance et des emprunts du scrutinee) puis les sorties sont fusionnées.
    fn analyze_match(&mut self, env: &mut Env, scrutinee: &Expr, arms: &[MatchArm]) {
        let match_stmt = self.current_stmt;
        self.eval_value(env, scrutinee);
        // un sujet qui ne peut contenir aucune référence (`self.find(&x.nom)`
        // rendant `Option<usize>`) libère ses emprunts temporaires avant les
        // bras, comme la condition d'un `if`
        if self.expr_ty(scrutinee).is_some_and(|ty| {
            !semantic_ty_contains_reference(&ty, self.program, &mut HashSet::new())
        }) {
            self.clear_temp_borrows(env);
        }
        // les payloads liés par les motifs héritent de la
        // provenance du scrutinee (`Some(v)` ← `o`)
        let scrutinee_origins = self.reference_origins(env, scrutinee);
        // Emprunts du scrutinee : ils ne vivent que dans les bras dont
        // un motif lie une référence — `match m.get(&k) { Some(v) =>
        // .., None => m.insert(..) }` laisse `m` libre dans `None`.
        let source_carrier = self.scrutinee_carrier(env, scrutinee, arms, match_stmt);
        let entry = env.scopes.clone();
        let mut exits = Vec::new();
        for arm in arms {
            env.scopes = entry.clone();
            self.with_scope(env, |this, env| {
                for pattern in pattern_bindings(&arm.pattern) {
                    let copyable = this
                        .fn_env
                        .get(&pattern.name)
                        .map(|t| t.is_copyable())
                        .unwrap_or(true);
                    env.declare(&pattern.name, false, copyable);
                    // une liaison dont le type ne peut contenir aucune
                    // référence (`Some(info)` ← `v.pop()`, `info: Info`)
                    // n'hérite d'aucune provenance
                    if !scrutinee_origins.is_empty()
                        && !this.binding_known_without_reference(&pattern.name)
                    {
                        if let Some(binding) = env.lookup_mut(&pattern.name) {
                            binding.reference_origins = scrutinee_origins.clone();
                        }
                    }
                    // `None` est une variante, pas une liaison : seules
                    // les vraies variables de motif retiennent l'emprunt
                    let is_variable = !pattern.name.starts_with(|c: char| c.is_uppercase());
                    if let Some(source) = source_carrier {
                        if is_variable && !this.binding_known_without_reference(&pattern.name) {
                            if let Some(uid) = env.lookup(&pattern.name).map(|b| b.uid) {
                                this.copy_carriers(env, source, uid);
                                // `Some(v) => m.insert(..)` avec `v` jamais
                                // relue : elle ne retient rien
                                if !this.used_uids.contains(&uid) {
                                    this.dead_carriers.insert(uid);
                                }
                            }
                        }
                    }
                }
                if let Some(guard) = &arm.guard {
                    this.analyze_guard(env, guard);
                }
                match &arm.body {
                    MatchArmBody::Block(block) => this.analyze_block(env, block),
                    MatchArmBody::Expr(expr) => {
                        this.eval_value(env, expr);
                    }
                }
            });
            self.clear_temp_borrows(env);
            let leaves = match &arm.body {
                MatchArmBody::Block(block) => self.block_leaves_function(block),
                MatchArmBody::Expr(expr) => self.is_panic_call(expr),
            };
            if !leaves {
                exits.push(env.scopes.clone());
            }
        }
        env.scopes = entry.clone();
        exits.push(entry);
        self.merge_states(env, &exits);
    }

    /// Garde d'un bras (nova.md §23.8) : évaluée comme une condition, ses
    /// emprunts temporaires finissent avec elle. Elle ne peut rien déplacer :
    /// si elle est fausse, le bras suivant doit retrouver les valeurs intactes.
    fn analyze_guard(&mut self, env: &mut Env, guard: &Expr) {
        let before: Vec<(String, BindState)> = env
            .scopes
            .iter()
            .flat_map(|scope| scope.iter().map(|(n, b)| (n.clone(), b.state)))
            .collect();
        self.eval_value(env, guard);
        self.clear_temp_borrows(env);
        for (name, state) in before {
            if state != BindState::Init {
                continue;
            }
            let moved = env
                .lookup(&name)
                .is_some_and(|b| matches!(b.state, BindState::Moved | BindState::MaybeMoved));
            if moved {
                self.diagnostic(
                    guard.span,
                    format!("la garde d'un bras ne peut pas déplacer '{name}'"),
                    Some("une garde ne fait que lire : emprunter la valeur (`&x`) ou la tester dans le corps du bras"),
                );
                if let Some(binding) = env.lookup_mut(&name) {
                    binding.state = BindState::Init;
                }
            }
        }
    }

    /// `try`/`except` : chaque gestionnaire part de l'état d'entrée du `try`.
    fn analyze_try(&mut self, env: &mut Env, body: &Block, handlers: &[ExceptClause]) {
        let entry = env.scopes.clone();
        self.analyze_block(env, body);
        let body_exit = env.scopes.clone();
        let mut exits = vec![body_exit];
        for handler in handlers {
            env.scopes = entry.clone();
            self.with_scope(env, |this, env| {
                if let Some(binding) = &handler.binding {
                    let copyable = this
                        .fn_env
                        .get(&binding.name)
                        .map(|t| t.is_copyable())
                        .unwrap_or(false);
                    env.declare(&binding.name, false, copyable);
                }
                this.analyze_block(env, &handler.body);
            });
            exits.push(env.scopes.clone());
        }
        env.scopes = entry;
        self.merge_states(env, &exits);
    }

    fn check_assignable(
        &mut self,
        env: &Env,
        name: &str,
        path: &[String],
        span: Span,
        skip_mut_check: bool,
        rebind: bool,
    ) {
        let Some(binding) = env.lookup(name) else {
            return;
        };
        if !binding.mutable && !skip_mut_check {
            self.diagnostic(
                span,
                format!("affectation de '{name}' qui n'est pas déclaré 'mut'"),
                Some("déclarer la variable avec 'let mut'"),
            );
        }
        if binding.state == BindState::Uninit {
            self.diagnostic(
                span,
                format!("affectation de '{name}' avant son initialisation"),
                None,
            );
        }
        // `node = next` sur une référence : seuls comptent les emprunts de la
        // liaison elle-même, pas ceux de son référent
        let borrowed = if rebind && self.root_is_reference(name) {
            self.has_own_borrow(env, name, path)
        } else {
            self.has_any_borrow(env, name, path)
        };
        if borrowed {
            self.diagnostic(
                span,
                format!("affectation de '{name}' pendant qu'il est emprunté"),
                Some("attendre la fin de l'emprunt"),
            );
        }
    }

    /// Fusionne les états de fin de plusieurs chemins d'exécution :
    /// `Init` partout → `Init`, `Moved` partout → `Moved`, sinon `MaybeMoved`.
    fn merge_states(&mut self, env: &mut Env, exits: &[Vec<HashMap<String, Binding>>]) {
        let mut names: Vec<String> = Vec::new();
        for scopes in exits {
            for scope in scopes {
                for name in scope.keys() {
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
            }
        }
        for name in names {
            let mut states = Vec::new();
            let mut origins = Vec::new();
            for exit in exits {
                for scope in exit.iter().rev() {
                    if let Some(binding) = scope.get(&name) {
                        states.push(binding.state);
                        extend_unique(&mut origins, binding.reference_origins.clone());
                        break;
                    }
                }
            }
            if states.is_empty() {
                continue;
            }
            let merged = merge_bind_states(&states);
            for scope in env.scopes.iter_mut().rev() {
                if let Some(binding) = scope.get_mut(&name) {
                    binding.state = merged;
                    binding.reference_origins = origins;
                    break;
                }
            }
        }
    }
}

fn collect_reference_lifetimes(ty: &crate::ast::Type, out: &mut Vec<Option<String>>) {
    match ty {
        crate::ast::Type::Ref {
            lifetime, inner, ..
        } => {
            out.push(lifetime.as_ref().map(|lifetime| lifetime.name.clone()));
            collect_reference_lifetimes(inner, out);
        }
        crate::ast::Type::Array { elem, .. } => collect_reference_lifetimes(elem, out),
        crate::ast::Type::Path { type_args, .. } => {
            for arg in type_args {
                if let crate::ast::TypeArg::Type(inner) = arg {
                    collect_reference_lifetimes(inner, out);
                } else if let crate::ast::TypeArg::Lifetime(lifetime) = arg {
                    out.push(Some(lifetime.name.clone()));
                }
            }
        }
        _ => {}
    }
}

/// Clé d'un `impl` : nom du type (chemin ou primitif), comme dans `types.rs`.
fn impl_key(ty: &crate::ast::Type) -> String {
    let key = crate::types::impl_type_name(ty);
    if key.is_empty() {
        "<impl>".to_string()
    } else {
        key
    }
}

pub fn collect_call_origin_summaries(file: &AstFile) -> HashMap<String, CallOriginSummary> {
    let mut summaries = HashMap::new();
    for item in &file.items {
        match item {
            TopLevelItem::Function(function) => {
                summaries.insert(
                    function.name.name.clone(),
                    call_origin_summary_for(function, &[]),
                );
            }
            // méthodes d'une interface : résumé indexé `Interface::méthode`,
            // utilisé pour les appels sur un paramètre borné `T: Interface`
            TopLevelItem::Interface(decl) => {
                // dans une interface, `Self` est un paramètre de type
                // implicite : `-> Self` peut contenir ce que porte le receveur
                let mut params = decl.type_params.clone();
                params.push(crate::ast::TypeParam::Ident(
                    crate::ast::Identifier {
                        name: "Self".to_string(),
                        span: decl.span,
                    },
                    Vec::new(),
                ));
                for method in &decl.methods {
                    summaries.insert(
                        format!("{}::{}", decl.name.name, method.name.name),
                        call_origin_summary_for(method, &params),
                    );
                }
            }
            TopLevelItem::Impl(imp) => {
                let type_name = impl_key(&imp.ty);
                for method in &imp.methods {
                    summaries.insert(
                        format!(
                            "{type_name}::{}",
                            crate::resolve::impl_method_slot(imp, &method.name.name)
                        ),
                        call_origin_summary_for(method, &imp.type_params),
                    );
                }
            }
            _ => {}
        }
    }
    summaries
}

/// Indices (receveur = 0) des paramètres qu'une méthode `&mut self` peut
/// ranger dans `self` : valeur dont le type est un paramètre de type
/// (`T`, `Option<T>`) ou une référence portant une durée de vie NOMMÉE de
/// l'`impl` (`&'a i64` pour `struct Holder<'a>`). Une référence anonyme
/// (`key: &K`) est seulement lue pendant l'appel.
fn stored_argument_indices(
    function: &FunctionDecl,
    impl_type_params: &[crate::ast::TypeParam],
) -> Vec<usize> {
    let mutable_receiver = function.params.iter().any(|param| {
        matches!(
            &param.kind,
            ParamKind::Receiver(receiver)
                if receiver.kind == crate::ast::ReceiverKind::Ref { mutable: true }
        )
    });
    if !mutable_receiver {
        return Vec::new();
    }
    let type_params = type_param_names(function, impl_type_params);
    let impl_lifetimes: HashSet<String> = impl_type_params
        .iter()
        .filter_map(|param| match param {
            crate::ast::TypeParam::Lifetime(lifetime) => Some(lifetime.name.clone()),
            crate::ast::TypeParam::Ident(..) => None,
        })
        .collect();
    let mut stored = Vec::new();
    let mut index = 0;
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(_) => index += 1,
            ParamKind::Named { ty, .. } => {
                let mut lifetimes = Vec::new();
                collect_reference_lifetimes(ty, &mut lifetimes);
                let holds_impl_lifetime = lifetimes
                    .iter()
                    .flatten()
                    .any(|lifetime| impl_lifetimes.contains(lifetime));
                if ast_type_mentions_type_param_by_value(ty, &type_params) || holds_impl_lifetime {
                    stored.push(index);
                }
                index += 1;
            }
        }
    }
    stored
}

fn call_origin_summary_for(
    function: &FunctionDecl,
    impl_type_params: &[crate::ast::TypeParam],
) -> CallOriginSummary {
    let stored_indices = stored_argument_indices(function, impl_type_params);
    let Some(output) = function.return_type.as_ref() else {
        return CallOriginSummary {
            stored_indices,
            ..CallOriginSummary::default()
        };
    };
    let mut output_lifetimes = Vec::new();
    collect_reference_lifetimes(output, &mut output_lifetimes);
    // sortie mentionnant un paramètre de type (`-> T`, `-> Option<T>`) :
    // le résultat peut contenir une référence venues de n'importe
    // quel argument — toutes les paramètres sont des sources
    let generic_params = type_param_names(function, impl_type_params);
    // `-> T`, `-> Option<T>` : le résultat peut contenir ce que les
    // arguments portent. `-> Option<&V>` ne contient que la référence, dont
    // l'origine est réglée par les durées de vie (élision → receveur) : `V`
    // sous une référence n'ajoute pas d'autre source.
    let generic_output = generic_params
        .iter()
        .any(|name| ast_type_mentions_type_param_by_value(output, &HashSet::from([name.clone()])));
    let value_output = ast_type_value_only(output, &generic_params);
    let has_reference_output = !output_lifetimes.is_empty() || generic_output;
    if !has_reference_output {
        return CallOriginSummary {
            stored_indices,
            ..CallOriginSummary::default()
        };
    }

    let mut summary = CallOriginSummary {
        is_known: true,
        stored_indices,
        ..CallOriginSummary::default()
    };
    let output_names: HashSet<String> = output_lifetimes.iter().flatten().cloned().collect();
    summary.returns_static = output_names.contains("static");
    let mut argument_index = 0;
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(receiver) => {
                let by_lifetime = receiver
                    .lifetime
                    .as_ref()
                    .is_some_and(|lifetime| output_names.contains(&lifetime.name))
                    || (receiver.lifetime.is_none()
                        && output_lifetimes.iter().any(Option::is_none));
                if generic_output || by_lifetime {
                    summary.argument_indices.push(argument_index);
                    // `&self` / `&mut self` : le résultat par valeur ne contient
                    // pas l'emprunt lui-même (un `self` par valeur, si)
                    if value_output
                        && !by_lifetime
                        && matches!(receiver.kind, ReceiverKind::Ref { .. })
                    {
                        summary.value_indices.push(argument_index);
                    }
                }
                argument_index += 1;
            }
            ParamKind::Named { ty, .. } => {
                let mut input_lifetimes = Vec::new();
                collect_reference_lifetimes(ty, &mut input_lifetimes);
                // une sortie générique peut recevoir une référence de
                // n'importe quel argument — sauf d'un scalaire ou d'un
                // pointeur brut (`index: usize`), qui n'en porte aucune
                let by_lifetime = input_lifetimes
                    .iter()
                    .flatten()
                    .any(|lifetime| output_names.contains(lifetime));
                if (generic_output && !ast_type_cannot_carry_reference(ty)) || by_lifetime {
                    summary.argument_indices.push(argument_index);
                    // paramètre `&I` / `&mut I` : même raisonnement que pour le
                    // receveur ; un paramètre `T` par valeur, lui, transmet
                    // l'emprunt qu'il est
                    if value_output && !by_lifetime && matches!(ty, crate::ast::Type::Ref { .. }) {
                        summary.value_indices.push(argument_index);
                    }
                }
                argument_index += 1;
            }
        }
    }

    // A lifetime elided from an output may only be inferred from a borrowed
    // receiver. For other unsupported forms, retain the fail-closed behavior.
    // Exception : une sortie purement générique (`Vec::new() -> Vec<T>`) dont
    // aucun paramètre ne peut porter de référence ne reçoit rien de
    // personne — elle est connue, et ne porte aucune origine. Un paramètre
    // scalaire (`capacity: usize`) ne fait entrer aucune référence :
    // `Vec::with_capacity(n)` est aussi neuf que `Vec::new()`.
    let fresh_generic = generic_output
        && output_lifetimes.is_empty()
        && function.params.iter().all(|param| match &param.kind {
            ParamKind::Receiver(_) => false,
            ParamKind::Named { ty, .. } => ast_type_cannot_carry_reference(ty),
        });
    if summary.argument_indices.is_empty() && !summary.returns_static && !fresh_generic {
        summary.is_known = false;
    }
    summary
}

fn lifetimes_back_output(
    input: &[Option<String>],
    output: &HashSet<String>,
    output_is_static: bool,
) -> bool {
    let mut can_back = false;
    for lifetime in input {
        match lifetime.as_deref() {
            Some("static") => can_back = true,
            Some(name) if output.contains(name) => can_back = true,
            Some(_) | None => return false,
        }
    }
    can_back && (!output_is_static || input.iter().all(|l| l.as_deref() == Some("static")))
}

/// `true` si une valeur de ce type ne peut contenir aucune référence suivie :
/// scalaires, chaînes possédées, pointeurs bruts (leur validité relève
/// d'`unsafe`) et tableaux de tels types.
fn ast_type_cannot_carry_reference(ty: &crate::ast::Type) -> bool {
    use crate::ast::Type;
    match ty {
        Type::Void { .. }
        | Type::Bool { .. }
        | Type::Char { .. }
        | Type::Int { .. }
        | Type::Float { .. }
        | Type::String { .. }
        | Type::RawPtr { .. } => true,
        Type::Array { elem, .. } => ast_type_cannot_carry_reference(elem),
        _ => false,
    }
}

fn ast_type_contains_reference(ty: &crate::ast::Type) -> bool {
    match ty {
        crate::ast::Type::Ref { .. } => true,
        crate::ast::Type::Array { elem, .. } => ast_type_contains_reference(elem),
        crate::ast::Type::Path { type_args, .. } => type_args.iter().any(|arg| match arg {
            crate::ast::TypeArg::Lifetime(_) => true,
            crate::ast::TypeArg::Type(inner) => ast_type_contains_reference(inner),
        }),
        _ => false,
    }
}

/// Durées de vie des paramètres (receveur compris) d'une fonction, et si l'une
/// d'elles n'est ni `'static` ni déclarée.
fn input_lifetimes(
    function: &FunctionDecl,
    declared_lifetimes: &HashSet<String>,
) -> (HashSet<String>, bool) {
    let mut input_lifetimes = HashSet::new();
    let mut invalid_lifetime = false;
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(receiver) => {
                if let Some(lifetime) = &receiver.lifetime {
                    input_lifetimes.insert(lifetime.name.clone());
                    if lifetime.name != "static" && !declared_lifetimes.contains(&lifetime.name) {
                        invalid_lifetime = true;
                    }
                }
            }
            ParamKind::Named { ty, .. } => {
                let mut lifetimes = Vec::new();
                collect_reference_lifetimes(ty, &mut lifetimes);
                for lifetime in lifetimes.into_iter().flatten() {
                    if lifetime != "static" && !declared_lifetimes.contains(&lifetime) {
                        invalid_lifetime = true;
                    }
                    input_lifetimes.insert(lifetime);
                }
            }
        }
    }
    (input_lifetimes, invalid_lifetime)
}

fn type_param_names(
    function: &FunctionDecl,
    impl_type_params: &[crate::ast::TypeParam],
) -> HashSet<String> {
    function
        .type_params
        .iter()
        .chain(impl_type_params)
        .filter_map(|param| match param {
            crate::ast::TypeParam::Ident(name, _) => Some(name.name.clone()),
            crate::ast::TypeParam::Lifetime(_) => None,
        })
        .collect()
}

/// Comme `ast_type_mentions_any_type_param`, mais sans descendre sous une
/// référence ni un pointeur brut : seul un paramètre porté PAR VALEUR compte.
fn ast_type_mentions_type_param_by_value(ty: &crate::ast::Type, names: &HashSet<String>) -> bool {
    match ty {
        crate::ast::Type::Path { path, type_args } => {
            path.segments
                .last()
                .is_some_and(|segment| names.contains(&segment.name))
                || type_args.iter().any(|arg| match arg {
                    crate::ast::TypeArg::Type(inner) => {
                        ast_type_mentions_type_param_by_value(inner, names)
                    }
                    crate::ast::TypeArg::Lifetime(_) => false,
                })
        }
        crate::ast::Type::Array { elem, .. } => ast_type_mentions_type_param_by_value(elem, names),
        crate::ast::Type::SelfType { .. } => names.contains("Self"),
        _ => false,
    }
}

/// Type de retour d'une méthode : celle du type (`owner`, `slot`), ou, quand le
/// propriétaire est une interface (appel à travers une borne `T: I`), la
/// signature déclarée par l'interface.
fn method_ret_ty(
    program: &crate::resolve::Program,
    owner: String,
    slot: String,
) -> Option<crate::types::Ty> {
    if let Some(sig) = program.methods.get(&(owner.clone(), slot.clone())) {
        return Some(sig.ret.clone());
    }
    program
        .interfaces
        .get(&owner)?
        .methods
        .iter()
        .find(|(name, _, _)| *name == slot)
        .map(|(_, sig, _)| sig.ret.clone())
}

/// `true` si le type ne se compose que de paramètres de type, de scalaires et
/// de conteneurs de la std sans référence (`Option`, `Result`, `Vec`, `Box`) :
/// une valeur de ce type ne contient que ce que ses paramètres portent, jamais
/// une référence vers l'argument qui l'a produite. Un autre type nommé
/// (`VecIter<T>`, qui garde un `&Vec<T>`) peut, lui, retenir l'emprunt du
/// receveur : il reste lié à lui.
fn ast_type_value_only(ty: &crate::ast::Type, names: &HashSet<String>) -> bool {
    match ty {
        crate::ast::Type::Path { path, type_args } => {
            let Some(last) = path.segments.last() else {
                return false;
            };
            if type_args.is_empty() && names.contains(&last.name) {
                return true;
            }
            matches!(last.name.as_str(), "Option" | "Result" | "Vec" | "Box")
                && type_args.iter().all(|arg| match arg {
                    crate::ast::TypeArg::Type(inner) => ast_type_value_only(inner, names),
                    crate::ast::TypeArg::Lifetime(_) => false,
                })
        }
        crate::ast::Type::Array { elem, .. } => ast_type_value_only(elem, names),
        other => ast_type_cannot_carry_reference(other),
    }
}

fn ast_type_mentions_any_type_param(ty: &crate::ast::Type, names: &HashSet<String>) -> bool {
    match ty {
        crate::ast::Type::Path { path, type_args } => {
            path.segments
                .last()
                .is_some_and(|segment| names.contains(&segment.name))
                || type_args.iter().any(|arg| match arg {
                    crate::ast::TypeArg::Type(inner) => {
                        ast_type_mentions_any_type_param(inner, names)
                    }
                    crate::ast::TypeArg::Lifetime(_) => false,
                })
        }
        crate::ast::Type::Ref { inner, .. }
        | crate::ast::Type::RawPtr { inner, .. }
        | crate::ast::Type::Array { elem: inner, .. } => {
            ast_type_mentions_any_type_param(inner, names)
        }
        crate::ast::Type::SelfType { .. } => names.contains("Self"),
        _ => false,
    }
}

pub(crate) fn semantic_ty_contains_reference(
    ty: &crate::types::Ty,
    program: Option<&Program>,
    visiting: &mut HashSet<String>,
) -> bool {
    match ty {
        crate::types::Ty::Ref { .. } => true,
        crate::types::Ty::Array { elem, .. } | crate::types::Ty::Future(elem) => {
            semantic_ty_contains_reference(elem, program, visiting)
        }
        crate::types::Ty::Adt { name, args } => {
            if args
                .iter()
                .any(|arg| semantic_ty_contains_reference(arg, program, visiting))
            {
                return true;
            }
            if !visiting.insert(name.clone()) {
                return false;
            }
            let contains = program.is_some_and(|program| {
                program.structs.get(name).is_some_and(|info| {
                    info.fields.iter().any(|(_, field_ty)| {
                        semantic_ty_contains_reference(field_ty, Some(program), visiting)
                    })
                }) || program.enums.get(name).is_some_and(|info| {
                    info.variants.iter().any(|(_, fields)| {
                        fields.iter().any(|field_ty| {
                            semantic_ty_contains_reference(field_ty, Some(program), visiting)
                        })
                    })
                })
            });
            visiting.remove(name);
            contains
        }
        crate::types::Ty::TypeParam(_) | crate::types::Ty::Error => true,
        _ => false,
    }
}

/// Deux chemins de champs se recouvrent quand l'un est un préfixe de l'autre
/// (le chemin vide couvre toute la liaison).
fn paths_overlap(a: &[String], b: &[String]) -> bool {
    let common = a.len().min(b.len());
    a[..common] == b[..common]
}

fn extend_unique(target: &mut Vec<ReferenceOrigin>, additions: Vec<ReferenceOrigin>) {
    for origin in additions {
        if !target.contains(&origin) {
            target.push(origin);
        }
    }
}

/// `&x` / `&mut x` (à travers les parenthèses) → nature de l'emprunt.
fn borrow_kind_of(expr: &Expr) -> Option<RefKind> {
    match &expr.kind {
        ExprKind::Paren(inner) => borrow_kind_of(inner),
        ExprKind::Borrow { mutable, .. } => Some(if *mutable {
            RefKind::Mut
        } else {
            RefKind::Shared
        }),
        _ => None,
    }
}

/// `true` si `name` apparaît (comme racine d'un chemin) dans le bloc.
fn block_mentions(block: &Block, name: &str) -> bool {
    block
        .statements
        .iter()
        .any(|statement| statement_mentions(statement, name))
}

fn statement_mentions(statement: &Statement, name: &str) -> bool {
    match &statement.kind {
        StatementKind::Let { value, .. } => expr_mentions(value, name),
        StatementKind::Assignment { target, value, .. } => {
            expr_mentions(target, name) || expr_mentions(value, name)
        }
        StatementKind::Return { value } => value.as_ref().is_some_and(|v| expr_mentions(v, name)),
        StatementKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            expr_mentions(condition, name)
                || block_mentions(then_branch, name)
                || match else_branch {
                    Some(ElseBranch::Block(block)) => block_mentions(block, name),
                    Some(ElseBranch::If(nested)) => statement_mentions(nested, name),
                    None => false,
                }
        }
        StatementKind::While { condition, body } => {
            expr_mentions(condition, name) || block_mentions(body, name)
        }
        StatementKind::For {
            iterable,
            end,
            body,
            ..
        } => {
            expr_mentions(iterable, name) || expr_mentions(end, name) || block_mentions(body, name)
        }
        StatementKind::Match { scrutinee, arms } => {
            expr_mentions(scrutinee, name)
                || arms
                    .iter()
                    .any(|arm| arm.guard.as_ref().is_some_and(|g| expr_mentions(g, name)))
                || arms.iter().any(|arm| match &arm.body {
                    MatchArmBody::Block(block) => block_mentions(block, name),
                    MatchArmBody::Expr(expr) => expr_mentions(expr, name),
                })
        }
        StatementKind::UnsafeBlock(block) => block_mentions(block, name),
        StatementKind::Try { body, handlers } => {
            block_mentions(body, name)
                || handlers
                    .iter()
                    .any(|handler| block_mentions(&handler.body, name))
        }
        StatementKind::Raise { value } | StatementKind::Expr(value) => expr_mentions(value, name),
        StatementKind::Break | StatementKind::Continue => false,
    }
}

fn expr_mentions(expr: &Expr, name: &str) -> bool {
    if let ExprKind::Path(path) = &expr.kind {
        if path.segments.first().is_some_and(|s| s.name == name) {
            return true;
        }
    }
    expr_children(expr)
        .into_iter()
        .any(|child| expr_mentions(child, name))
}

fn pattern_bindings(pattern: &Pattern) -> Vec<Identifier> {
    let mut out = Vec::new();
    match pattern {
        Pattern::Binding { name } => out.push(name.clone()),
        Pattern::TupleVariant { args, .. } => {
            for arg in args {
                out.extend(pattern_bindings(arg));
            }
        }
        Pattern::Struct { fields, .. } => {
            for field in fields {
                out.extend(pattern_bindings(&field.pattern));
            }
        }
        _ => {}
    }
    out
}

fn merge_bind_states(states: &[BindState]) -> BindState {
    if states.is_empty() {
        return BindState::Init;
    }
    if states.iter().all(|s| *s == states[0]) {
        return states[0];
    }
    if states
        .iter()
        .all(|s| matches!(s, BindState::Init | BindState::Uninit))
    {
        return BindState::Init;
    }
    if states.iter().all(|s| *s == BindState::Moved) {
        return BindState::Moved;
    }
    BindState::MaybeMoved
}

/// Sous-expressions directes d'une expression (pour les parcours
/// structurels : persistance des emprunts, racines de placements).
fn expr_children(expr: &Expr) -> Vec<&Expr> {
    match &expr.kind {
        ExprKind::Call { callee, args, .. } => {
            let mut out = vec![callee.as_ref()];
            out.extend(args.iter());
            out
        }
        ExprKind::FieldAccess { base, .. } => vec![base.as_ref()],
        ExprKind::Index { base, index } => vec![base.as_ref(), index.as_ref()],
        ExprKind::Try { expr: inner, .. }
        | ExprKind::Await { expr: inner, .. }
        | ExprKind::Paren(inner) => vec![inner.as_ref()],
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Borrow { expr: inner, .. }
        | ExprKind::Cast { expr: inner, .. } => vec![inner.as_ref()],
        ExprKind::Binary { left, right, .. } => vec![left.as_ref(), right.as_ref()],
        ExprKind::StructLiteral { fields, .. } => fields.iter().map(|f| &f.value).collect(),
        ExprKind::ArrayLiteral { elements } => elements.iter().collect(),
        ExprKind::Literal(_) | ExprKind::Path(_) => Vec::new(),
    }
}

/// `true` si l'expression contient un emprunt `&`/`&mut` explicite.
fn contains_borrow_expr(expr: &Expr) -> bool {
    if matches!(expr.kind, ExprKind::Borrow { .. }) {
        return true;
    }
    expr_children(expr)
        .iter()
        .any(|child| contains_borrow_expr(child))
}

/// `true` si l'appel est un builtin qui emprunte ses arguments
/// (`print`, `String.from`, `mem.str_ptr`, `mem.str_len`) : pas de
/// déplacement.
fn is_builtin_borrow_call(callee: &Expr) -> bool {
    let ExprKind::Path(path) = &callee.kind else {
        return false;
    };
    let names: Vec<&str> = path.segments.iter().map(|s| s.name.as_str()).collect();
    matches!(
        names.as_slice(),
        ["print"] | ["String", "from"] | ["mem", "str_ptr"] | ["mem", "str_len"]
    )
}

// ----- dernier usage des liaisons (NLL) -----

/// Pré-passe sur le corps d'une fonction : pour chaque uid de
/// liaison, l'index du dernier statement qui l'utilise
/// (un usage dans une boucle qui n'englobe pas la déclaration compte
/// pour toute cette boucle, qui peut itérer : il vaut l'index du
/// statement de la boucle la plus externe dans ce cas ; une liaison
/// déclarée dans le corps d'une boucle est neuve à chaque itération,
/// son dernier usage y reste donc linéaire, `nova.md` §23.19). Les uids sont attribués dans le même ordre que
/// `Env::declare`/`declare_ref_param` pour que les deux passes
/// désignent la même liaison.
fn compute_last_use(function: &FunctionDecl) -> HashMap<usize, usize> {
    let mut visitor = LastUse {
        scopes: vec![HashMap::new()],
        next_uid: 0,
        uses: HashMap::new(),
        cursor: 0,
        stmt_idx: 0,
        loops: Vec::new(),
        decl_depth: Vec::new(),
    };
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(_) => visitor.declare("self"),
            ParamKind::Named { name, .. } => visitor.declare(&name.name),
        }
    }
    if let Some(body) = &function.body {
        visitor.block(body);
    }
    visitor.uses
}

struct LastUse {
    scopes: Vec<HashMap<String, usize>>,
    next_uid: usize,
    uses: HashMap<usize, usize>,
    cursor: usize,
    stmt_idx: usize,
    /// index des statements de boucle englobant le statement courant
    loops: Vec<usize>,
    /// nombre de boucles englobant la déclaration de chaque uid
    decl_depth: Vec<usize>,
}

impl LastUse {
    fn declare(&mut self, name: &str) {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.decl_depth.push(self.loops.len());
        self.scopes
            .last_mut()
            .expect("scope")
            .insert(name.to_string(), uid);
    }

    fn block(&mut self, block: &Block) {
        self.scopes.push(HashMap::new());
        for statement in &block.statements {
            self.stmt(statement);
        }
        self.scopes.pop();
    }

    fn stmt(&mut self, statement: &Statement) {
        let index = self.cursor;
        self.cursor += 1;
        let saved = self.stmt_idx;
        self.stmt_idx = index;
        match &statement.kind {
            StatementKind::Let { name, value, .. } => {
                self.expr(value);
                self.declare(&name.name);
            }
            StatementKind::Assignment { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            StatementKind::Return { value } => {
                if let Some(value) = value {
                    self.expr(value);
                }
            }
            StatementKind::Expr(expr) => self.expr(expr),
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition);
                self.block(then_branch);
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(nested)) => self.stmt(nested),
                    None => {}
                }
            }
            StatementKind::While { condition, body } => {
                self.expr(condition);
                self.loops.push(self.stmt_idx);
                self.block(body);
                self.loops.pop();
            }
            StatementKind::For {
                name,
                iterable,
                end,
                body,
            } => {
                self.expr(iterable);
                self.expr(end);
                self.scopes.push(HashMap::new());
                self.declare(&name.name);
                self.loops.push(self.stmt_idx);
                self.block(body);
                self.loops.pop();
                self.scopes.pop();
            }
            StatementKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for arm in arms {
                    self.scopes.push(HashMap::new());
                    for pattern in pattern_bindings(&arm.pattern) {
                        self.declare(&pattern.name);
                    }
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    match &arm.body {
                        MatchArmBody::Block(block) => self.block(block),
                        MatchArmBody::Expr(expr) => self.expr(expr),
                    }
                    self.scopes.pop();
                }
            }
            StatementKind::Break | StatementKind::Continue => {}
            StatementKind::UnsafeBlock(block) => self.block(block),
            StatementKind::Try { body, handlers } => {
                self.block(body);
                for handler in handlers {
                    self.scopes.push(HashMap::new());
                    if let Some(binding) = &handler.binding {
                        self.declare(&binding.name);
                    }
                    self.block(&handler.body);
                    self.scopes.pop();
                }
            }
            StatementKind::Raise { value } => self.expr(value),
        }
        self.stmt_idx = saved;
    }

    fn expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Path(path) => {
                if let Some(segment) = path.segments.first() {
                    self.use_name(&segment.name);
                }
            }
            _ => {
                for child in expr_children(expr) {
                    self.expr(child);
                }
            }
        }
    }

    fn use_name(&mut self, name: &str) {
        let Some(uid) = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
        else {
            return;
        };
        let depth = self.decl_depth[uid];
        let index = if self.loops.len() > depth {
            self.loops[depth]
        } else {
            self.stmt_idx
        };
        let entry = self.uses.entry(uid).or_insert(0);
        *entry = (*entry).max(index);
    }
}
