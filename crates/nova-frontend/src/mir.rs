//! MIR v0.1 : abaissement du HIR en graphe de contrôle explicite.
//!
//! - chaque fonction devient une liste de blocs de base ;
//! - les sorties de contrôle (`if`/`while`/`for`/`match`/`try`) deviennent
//!   des terminateurs `Goto`/`Branch`/`Switch`/`SwitchType` ;
//! - les destructions sont explicites : `Drop { name }` est émis avant
//!   chaque sortie de portée lexicale (fin de bloc, `return`, `break`,
//!   `continue`, propagation d'exception), en ordre inverse
//!   d'initialisation et des portées internes vers les externes ;
//! - les expressions restent des `ast::Expr` (MIR « léger » : la
//!   forme trois-adresses viendra avec le typage).
//!
//! Copiable/non-copiable : heuristique identique à l'analyse
//! d'ownership (voir `ownership.rs`) — à affiner avec l'étape 3.

use crate::ast::{
    AssignmentOp, BinaryOp, Expr, ExprKind, Identifier, Literal, Path, PathSegment, Pattern, Type,
};
use crate::hir::{HirArmBody, HirBlock, HirElse, HirFile, HirFunction, HirStmt};
use crate::resolve::Program;
use crate::source::Span;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct MirModule {
    pub functions: Vec<MirFunction>,
}

#[derive(Clone, Debug)]
pub struct MirFunction {
    pub name: String,
    /// position du nom de la fonction : à défaut d'instruction, celle des
    /// erreurs du codegen
    pub span: Span,
    pub params: Vec<String>,
    pub blocks: Vec<BasicBlock>,
    /// liaisons à *drop flag* : déplacées sur certains chemins seulement.
    /// Le codegen leur associe un booléen « encore possédée » (vrai à
    /// chaque initialisation, faux à chaque déplacement) et rend leurs
    /// destructions conditionnelles.
    pub drop_flags: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct BasicBlock {
    pub statements: Vec<MirStatement>,
    pub terminator: Terminator,
    pub terminator_unwind: UnwindContext,
    pub alive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UnwindContext {
    pub drops: Vec<String>,
    pub target: Option<(String, usize)>,
    /// Toutes les liaisons à détruire pour quitter la fonction depuis ce
    /// point, `try` englobants compris : le retour anticipé de `?`.
    pub return_drops: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum MirStatement {
    /// Contexte actif pour propager une exception depuis une expression
    /// contenue dans l'instruction.
    UnwindContext(UnwindContext),
    /// `let name = value`
    Let { name: String, value: Box<Expr> },
    /// `target = value` (`op=` déjà désucré en binaire par le HIR)
    Assign { target: Box<Expr>, value: Box<Expr> },
    /// expression évaluée pour ses effets
    Eval(Box<Expr>),
    /// destruction explicite d'une liaison en fin de portée
    Drop { name: String },
    /// liaison de la valeur levée dans un `try` : le codegen
    /// l'enveloppe dans la paire {tag, payload} des exceptions
    LetExc { name: String, value: Box<Expr> },
    /// liaison d'un champ payload d'une variante de `match` :
    /// `name = sujet.variante[field]` (extraction enum, tag déjà vérifié)
    LetVariant {
        name: String,
        subject: String,
        variant: String,
        field: usize,
    },
    /// liaison d'un champ payload par référence, sur un sujet emprunté
    /// (`subject: &Enum`) : `name = &(*sujet).variante[field]`
    LetVariantRef {
        name: String,
        subject: String,
        variant: String,
        field: usize,
    },
    /// le sujet d'un `match` a remis TOUS ses champs non copiables à des
    /// liaisons de bras : son étiquette est invalidée pour que sa
    /// destruction de fin de `match` ne retombe pas sur des champs à zéro
    ForgetVariant { subject: String },
    /// `name = value`, évalué au type de retour de la fonction : la valeur
    /// d'un `return` est calculée avant les destructions de fin de fonction,
    /// qui pourraient libérer ce qu'elle lit (`return f(local.champ)`)
    LetReturn { name: String, value: Box<Expr> },
    /// mise à jour du drop flag de `name` (déplacement : `false`). Les
    /// initialisations (`Let`, `LetVariant`, `Assign`, paramètres)
    /// remettent le flag à vrai sans instruction dédiée.
    SetDropFlag { name: String, value: bool },
}

#[derive(Clone, Debug)]
pub enum Terminator {
    Goto(usize),
    Branch {
        condition: Expr,
        then_block: usize,
        else_block: usize,
    },
    Return {
        value: Option<Expr>,
    },
    /// propagation d'exception vers l'appelant
    Raise {
        value: Expr,
    },
    /// aiguillage `match` : premier motif correspondant gagne
    Switch {
        subject: String,
        arms: Vec<(Pattern, usize)>,
        otherwise: usize,
    },
    /// aiguillage `except` : premier type correspondant gagne,
    /// `None` = clause fourre-tout
    SwitchType {
        subject: String,
        arms: Vec<(Option<Type>, usize)>,
        otherwise: usize,
    },
    /// `panic(msg)` : abandon du programme via le canal d'exception
    /// avec le tag réservé `@panic` — jamais intercepté par `except`,
    /// tous les destructeurs du chemin sont exécutés au préalable.
    Panic {
        msg: Option<Expr>,
    },
    Unreachable,
}

pub fn lower<'a>(
    file: &'a HirFile,
    env: &'a crate::types::TypeEnv,
    program: &'a Program,
) -> MirModule {
    MirModule {
        functions: file
            .functions
            .iter()
            .map(|f| lower_function(f, env.get(&f.name), program))
            .collect(),
    }
}

fn lower_function<'a>(
    function: &'a HirFunction,
    bindings: Option<&'a HashMap<String, crate::types::Ty>>,
    program: &'a Program,
) -> MirFunction {
    let mut ctx = FnCtx {
        blocks: vec![BasicBlock {
            statements: Vec::new(),
            terminator: Terminator::Unreachable,
            terminator_unwind: UnwindContext::default(),
            alive: true,
        }],
        current: 0,
        loops: Vec::new(),
        exceptions: Vec::new(),
        scopes: Vec::new(),
        temp_counter: 0,
        bindings,
        program,
        decl_depth: HashMap::new(),
        flagged: Vec::new(),
        moved_log: Vec::new(),
    };
    if let Some(body) = &function.body {
        let exit = ctx.new_block();
        // les paramètres appartiennent à la portée fonction : valeurs
        // possédées, ils sont détruits en dernier (spec 22.6)
        ctx.scopes
            .push(function.params.iter().map(|p| p.name.clone()).collect());
        for p in &function.params {
            ctx.decl_depth.insert(p.name.clone(), 0);
        }
        ctx.lower_block(body, exit);
        // chemin de sortie normale : détruire les paramètres dans le
        // bloc de jointure (les `return` les ont déjà fait inline)
        if !ctx.scopes.is_empty() {
            ctx.current = exit;
            ctx.exit_scopes_to(0);
        }
        // fin de fonction sans `return` explicite
        if matches!(ctx.blocks[exit].terminator, Terminator::Unreachable) {
            ctx.blocks[exit].terminator = Terminator::Return { value: None };
        }
    } else {
        ctx.seal(Terminator::Return { value: None });
    }
    // seules les liaisons réellement déplacées sur une partie des chemins
    // gardent leurs mises à jour de flag
    let flagged = ctx.flagged;
    let mut blocks = ctx.blocks;
    for block in &mut blocks {
        let mut kept = Vec::with_capacity(block.statements.len());
        for stmt in block.statements.drain(..) {
            if let MirStatement::SetDropFlag { name, .. } = &stmt {
                if !flagged.contains(name) {
                    // retire aussi le contexte d'unwind qui la précède
                    if matches!(kept.last(), Some(MirStatement::UnwindContext(_))) {
                        kept.pop();
                    }
                    continue;
                }
            }
            kept.push(stmt);
        }
        block.statements = kept;
    }
    MirFunction {
        name: function.name.clone(),
        span: function.span,
        params: function.params.iter().map(|p| p.name.clone()).collect(),
        blocks,
        drop_flags: flagged,
    }
}

struct LoopCtx {
    break_block: usize,
    cont_block: usize,
    /// profondeur de `scopes` à laquelle continue/break ramènent
    scope_len: usize,
    /// état des portées externes (`..scope_len`) à chaque `break` et
    /// `continue` : la sortie de boucle les fusionne avec l'état d'entrée
    exits: Vec<Vec<Vec<String>>>,
}

struct ExceptCtx {
    dispatch: usize,
    exc_name: String,
    /// profondeur de `scopes` à laquelle un `raise` sort
    scope_len: usize,
}

struct FnCtx<'a> {
    blocks: Vec<BasicBlock>,
    current: usize,
    loops: Vec<LoopCtx>,
    exceptions: Vec<ExceptCtx>,
    /// noms des liaisons à détruire par bloc lexical (piles parallèles)
    scopes: Vec<Vec<String>>,
    temp_counter: usize,
    /// types des liaisons de la fonction (TypeEnv) pour la copiable
    bindings: Option<&'a HashMap<String, crate::types::Ty>>,
    program: &'a Program,
    /// indice de la portée qui a déclaré chaque liaison : une
    /// réinitialisation après déplacement la ré-enregistre là, et non dans
    /// le bloc courant (qui la détruirait trop tôt)
    decl_depth: HashMap<String, usize>,
    /// liaisons qui ont besoin d'un drop flag (voir `MirFunction`)
    flagged: Vec<String>,
    /// journal des déplacements, pour les `try` : une exception peut
    /// surgir entre un déplacement et une réinitialisation du corps
    moved_log: Vec<String>,
}

impl<'a> FnCtx<'a> {
    fn new_block(&mut self) -> usize {
        self.blocks.push(BasicBlock {
            statements: Vec::new(),
            terminator: Terminator::Unreachable,
            terminator_unwind: UnwindContext::default(),
            alive: true,
        });
        self.blocks.len() - 1
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.temp_counter += 1;
        format!("__nova_{prefix}_{}", self.temp_counter)
    }

    fn alive(&self) -> bool {
        self.blocks[self.current].alive
    }

    /// Si le bloc courant est déjà scellé, bascule sur un bloc mort :
    /// le code inatteignable est ignoré mais les portées restent
    /// équilibrées.
    fn ensure_open(&mut self) {
        if !matches!(
            self.blocks[self.current].terminator,
            Terminator::Unreachable
        ) {
            let id = self.new_block();
            self.blocks[id].alive = false;
            self.current = id;
        }
    }

    fn emit(&mut self, stmt: MirStatement) {
        self.ensure_open();
        if self.alive() {
            let unwind_context = self.unwind_context();
            self.blocks[self.current]
                .statements
                .push(MirStatement::UnwindContext(unwind_context));
            self.blocks[self.current].statements.push(stmt);
        }
    }

    fn seal(&mut self, terminator: Terminator) {
        self.ensure_open();
        if self.alive() {
            self.blocks[self.current].terminator_unwind = self.unwind_context();
            self.blocks[self.current].terminator = terminator;
        }
    }

    fn unwind_context(&self) -> UnwindContext {
        let target = self
            .exceptions
            .last()
            .map(|exception| (exception.exc_name.clone(), exception.dispatch));
        let scope_start = self
            .exceptions
            .last()
            .map(|exception| exception.scope_len)
            .unwrap_or(0);
        let drops = self
            .scopes
            .iter()
            .skip(scope_start)
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .collect();
        let return_drops = self
            .scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .collect();
        UnwindContext {
            drops,
            target,
            return_drops,
        }
    }

    /// `let` + enregistrement dans la portée courante si non copiable.
    /// Si la valeur est un déplacement (`let b = a` sur non-copiable),
    /// la source est retirée des portées : elle ne sera pas détruite.
    fn emit_let(&mut self, name: String, value: Expr) {
        // `let mut out: Option<string> = None` : la valeur initiale est
        // copiable, mais la liaison ne l'est pas — une affectation ultérieure
        // (dans un bras, une branche) lui donnera une valeur à détruire dans
        // sa portée de déclaration
        let binding_owned = self
            .bindings
            .and_then(|b| b.get(&name))
            .is_some_and(|t| !t.is_copyable() && !matches!(t, crate::types::Ty::Ref { .. }));
        let needs_drop = binding_owned || !self.expr_copyable(&value);
        self.consume_moves_in_expr(&value);
        self.emit(MirStatement::Let {
            name: name.clone(),
            value: Box::new(value),
        });
        if needs_drop {
            self.register_owned(name);
        } else if let Some(depth) = self.scopes.len().checked_sub(1) {
            self.decl_depth.insert(name, depth);
        }
    }

    /// Un builtin emprunteur (`print`, `String.from`, `mem.str_ptr`…) ne
    /// détruit pas ses arguments : une valeur possédée temporaire passée
    /// directement (`print(f())`, `f` rendant une `string`) serait perdue.
    /// Elle est d'abord liée à une variable cachée, détruite à la sortie de
    /// la portée comme toute liaison. Seul l'appel au niveau de l'instruction
    /// est traité : rien n'est sorti d'une condition ni d'un opérande `&&`.
    fn hoist_borrowed_temporaries(&mut self, expr: &Expr) -> Expr {
        let ExprKind::Call {
            callee,
            args,
            type_args,
        } = &expr.kind
        else {
            return expr.clone();
        };
        if !is_builtin_borrow_call(callee) {
            return expr.clone();
        }
        let new_args = args
            .iter()
            .map(|arg| self.hoist_temporary_root(arg))
            .collect();
        Expr {
            kind: ExprKind::Call {
                callee: callee.clone(),
                args: new_args,
                type_args: type_args.clone(),
            },
            span: expr.span,
        }
    }

    /// Argument d'un builtin emprunteur : un résultat d'appel possédé
    /// (`f()`), ou la racine d'un accès de champ sur un tel résultat
    /// (`f().champ.sous`), est lié à une variable cachée ; l'argument devient
    /// un chemin vers elle. Le reste est rendu tel quel.
    fn hoist_temporary_root(&mut self, arg: &Expr) -> Expr {
        match &arg.kind {
            ExprKind::Call { .. } if !self.expr_ty(arg).is_some_and(|t| t.is_copyable()) => {
                let name = self.fresh("tmp");
                self.emit_let(name.clone(), arg.clone());
                Expr {
                    kind: ExprKind::Path(crate::ast::Path {
                        segments: vec![PathSegment {
                            name,
                            span: arg.span,
                        }],
                        span: arg.span,
                    }),
                    span: arg.span,
                }
            }
            ExprKind::FieldAccess { base, field } => {
                let base = self.hoist_temporary_root(base);
                Expr {
                    kind: ExprKind::FieldAccess {
                        base: Box::new(base),
                        field: field.clone(),
                    },
                    span: arg.span,
                }
            }
            _ => arg.clone(),
        }
    }

    /// `f()` en instruction, `f` rendant une valeur possédée (`string`,
    /// structure à détruire…) : le résultat ignoré doit être détruit.
    fn discarded_owned_result(&self, expr: &Expr) -> bool {
        matches!(expr.kind, ExprKind::Call { .. })
            && self
                .expr_ty(expr)
                .is_some_and(|t| !t.is_copyable() && !matches!(t, crate::types::Ty::Ref { .. }))
    }

    /// Lie le résultat ignoré à une variable cachée, détruite dès la fin de
    /// l'instruction (et non à la sortie de la portée).
    fn drop_discarded_result(&mut self, expr: Expr) {
        let name = self.fresh("tmp");
        self.emit_let(name.clone(), expr);
        if let Some(scope) = self.scopes.last_mut() {
            if scope.last() == Some(&name) {
                scope.pop();
            }
        }
        self.emit(MirStatement::Drop { name });
    }

    /// Enregistre `name` dans la portée courante comme valeur possédée.
    fn register_owned(&mut self, name: String) {
        if let Some(depth) = self.scopes.len().checked_sub(1) {
            self.decl_depth.insert(name.clone(), depth);
            self.scopes[depth].push(name);
        }
    }

    fn mark_flagged(&mut self, name: &str) {
        if !self.flagged.iter().any(|n| n == name) {
            self.flagged.push(name.to_string());
        }
    }

    /// Copiable d'une expression : littéraux, scalaires, références
    /// partagées ; `Path` résolu via TypeEnv quand disponible.
    fn expr_copyable(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Literal(_) => true,
            ExprKind::Path(path) if path.segments.len() == 1 => {
                match self.bindings.and_then(|b| b.get(&path.segments[0].name)) {
                    Some(ty) => ty.is_copyable(),
                    None => true, // param/liaison sans type : supposé copiable
                }
            }
            ExprKind::Borrow { mutable, .. } => !mutable,
            ExprKind::Paren(inner) => self.expr_copyable(inner),
            _ => false,
        }
    }

    /// Si `expr` est un `Path` simple vers une liaison non copiable,
    /// la retire des portées (déplacement : plus de Drop).
    fn consume_moved_path(&mut self, expr: &Expr) {
        if let ExprKind::Path(path) = &expr.kind {
            if path.segments.len() == 1 {
                let name = &path.segments[0].name;
                let moved = self
                    .bindings
                    .and_then(|b| b.get(name))
                    // une référence (`&mut T`) ne possède rien : la « déplacer »
                    // (ou la réemprunter, §23.9) ne retire aucune destruction
                    .map(|t| !t.is_copyable() && !matches!(t, crate::types::Ty::Ref { .. }))
                    .unwrap_or(false);
                if moved {
                    let mut removed = false;
                    for scope in self.scopes.iter_mut().rev() {
                        if let Some(pos) = scope.iter().position(|n| n == name) {
                            scope.remove(pos);
                            removed = true;
                            break;
                        }
                    }
                    if removed {
                        self.moved_log.push(name.clone());
                        self.emit(MirStatement::SetDropFlag {
                            name: name.clone(),
                            value: false,
                        });
                    }
                }
            }
        }
    }

    /// Type approximatif d'une expression pour la désambiguïsation des
    /// motifs de `match` : suit les liaisons (TypeEnv), les accès
    /// champs/indices et les retours de fonctions non génériques.
    /// `None` quand le type ne peut pas être déterminé — le motif
    /// reste alors un `Binding` (comportement conservateur).
    fn expr_ty(&self, expr: &Expr) -> Option<crate::types::Ty> {
        use crate::types::Ty;
        match &expr.kind {
            ExprKind::Path(path) => {
                let mut ty = self
                    .bindings
                    .and_then(|b| b.get(&path.segments[0].name))?
                    .clone();
                for seg in path.segments.iter().skip(1) {
                    ty = self.field_ty(&ty, &seg.name)?;
                }
                Some(ty)
            }
            ExprKind::FieldAccess { base, field } => {
                let base_ty = self.expr_ty(base)?;
                self.field_ty(&base_ty, &field.name)
            }
            ExprKind::Index { base, .. } => match self.expr_ty(base)? {
                Ty::Array { elem, .. } => Some(*elem),
                _ => None,
            },
            ExprKind::Paren(inner) => self.expr_ty(inner),
            // `x?` : la valeur de `Ok`/`Some`. Sans cela, `match f()? { Row => … }`
            // n'a pas de type de sujet et `Row` reste une liaison attrape-tout.
            ExprKind::Try { expr: inner, .. } => match self.expr_ty(inner)? {
                Ty::Adt { name, args }
                    if matches!(name.rsplit("::").next(), Some("Result" | "Option")) =>
                {
                    args.into_iter().next()
                }
                _ => None,
            },
            ExprKind::Borrow { mutable, expr, .. } => Some(Ty::Ref {
                mutable: *mutable,
                inner: Box::new(self.expr_ty(expr)?),
            }),
            ExprKind::Unary {
                op: crate::ast::UnaryOp::Deref,
                expr: inner,
                ..
            } => match self.expr_ty(inner)? {
                Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => Some(*inner),
                _ => None,
            },
            ExprKind::Call { callee, .. } => self.call_ret_ty(callee),
            _ => None,
        }
    }

    /// Type d'un champ `ty.nom` à travers structs et références.
    fn field_ty(&self, ty: &crate::types::Ty, field: &str) -> Option<crate::types::Ty> {
        use crate::types::Ty;
        match ty {
            Ty::Adt { name, args } => {
                let info = self.program.structs.get(name)?;
                let (_, fty) = info.fields.iter().find(|(n, _)| n == field)?;
                Some(crate::types::instantiate(fty, &info.type_params, args))
            }
            Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => self.field_ty(inner, field),
            _ => None,
        }
    }

    /// Type de retour d'un appel `f(...)` / `x.m(...)` / `T::f(...)` ;
    /// `None` pour les signatures génériques (paramètres non résolus).
    fn call_ret_ty(&self, callee: &Expr) -> Option<crate::types::Ty> {
        use crate::types::Ty;
        // appel à travers un pointeur de fonction : `f(x)` (liaison locale) ou
        // `(s.op)(x)` — le type de retour est celui du type `fn(..) -> R`
        if let Some(Ty::FnPtr { ret, .. }) = self.expr_ty(callee) {
            return (!crate::types::contains_type_param(&ret)).then_some(*ret);
        }
        // `a.b.m()` : receveur quelconque, typé récursivement
        if let ExprKind::FieldAccess { base, field } = &callee.kind {
            let recv_ty = self.expr_ty(base)?;
            return self.method_ret_ty(callee.span, &recv_ty, &field.name);
        }
        let ExprKind::Path(path) = &callee.kind else {
            return None;
        };
        let segs: Vec<&str> = path.segments.iter().map(|s| s.name.as_str()).collect();
        // `x.m()` : paramètres de l'`impl` liés par le receveur
        if segs.len() == 2 {
            if let Some(recv_ty) = self.bindings.and_then(|b| b.get(segs[0])) {
                return self.method_ret_ty(callee.span, &recv_ty.clone(), segs[1]);
            }
        }
        let ret = match segs.len() {
            1 => self.program.functions.get(segs[0]).map(|s| s.ret.clone()),
            // `T::f()` : table des méthodes indexée par le nom du type
            2 => self
                .program
                .methods
                .get(&(segs[0].to_string(), segs[1].to_string()))
                .map(|s| s.ret.clone()),
            _ => None,
        }?;
        if crate::types::contains_type_param(&ret) {
            None
        } else {
            Some(ret)
        }
    }

    /// Réécrit un motif dont l'identifiant nomme une variante sans
    /// payload du type examiné (`None`, `Option::None`…) en
    /// `TupleVariant` sans arguments — comme le fait le typage. Sans
    /// cela, `Pattern::Binding` serait abaissé en liaison (ce qui
    /// masquerait le constructeur dans le corps du bras) et le
    /// dispatch enum le traiterait en fourre-tout.
    fn variant_pattern(&self, pattern: &Pattern, sty: Option<&crate::types::Ty>) -> Pattern {
        let Some(mut sty) = sty else {
            // type du sujet inconnu (`match self.inner.next()` : appel à travers
            // une borne d'interface) : un motif nu à initiale majuscule est une
            // variante (règle du langage) si une enum en porte une de ce nom
            if let Pattern::Binding { name } = pattern {
                if name.name.starts_with(|c: char| c.is_uppercase())
                    && self
                        .program
                        .enums
                        .values()
                        .any(|e| e.variants.iter().any(|(n, _)| n == &name.name))
                {
                    return Pattern::TupleVariant {
                        span: name.span,
                        path: Path {
                            segments: vec![PathSegment {
                                name: name.name.clone(),
                                span: name.span,
                            }],
                            span: name.span,
                        },
                        args: Vec::new(),
                    };
                }
            }
            return pattern.clone();
        };
        // filtrage à travers une référence : le motif vise le type référencé
        while let crate::types::Ty::Ref { inner, .. } = sty {
            sty = inner;
        }
        let is_variant =
            |n: &str| crate::types::enum_variant_fields(sty, n, self.program).is_some();
        let bare = |name: &str, span: Span| Pattern::TupleVariant {
            span,
            path: Path {
                segments: vec![PathSegment {
                    name: name.to_string(),
                    span,
                }],
                span,
            },
            args: Vec::new(),
        };
        match pattern {
            Pattern::Binding { name } if is_variant(&name.name) => bare(&name.name, name.span),
            Pattern::Path(path) if path.segments.last().is_some_and(|s| is_variant(&s.name)) => {
                Pattern::TupleVariant {
                    span: path.span,
                    path: path.clone(),
                    args: Vec::new(),
                }
            }
            // motifs imbriqués : chaque champ est normalisé selon son type
            Pattern::TupleVariant { path, args, span } => {
                let vname = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
                let fields =
                    crate::types::enum_variant_fields(sty, vname, self.program).unwrap_or_default();
                Pattern::TupleVariant {
                    path: path.clone(),
                    span: *span,
                    args: args
                        .iter()
                        .enumerate()
                        .map(|(i, a)| self.variant_pattern(a, fields.get(i)))
                        .collect(),
                }
            }
            Pattern::Struct {
                path,
                fields,
                rest,
                span,
            } => {
                let name = path.segments.last().map(|s| s.name.as_str()).unwrap_or("");
                let declared =
                    crate::types::struct_fields(sty, name, self.program).unwrap_or_default();
                Pattern::Struct {
                    path: path.clone(),
                    rest: *rest,
                    span: *span,
                    fields: fields
                        .iter()
                        .map(|f| crate::ast::FieldPattern {
                            name: f.name.clone(),
                            pattern: self.variant_pattern(
                                &f.pattern,
                                declared
                                    .iter()
                                    .find(|(n, _)| *n == f.name.name)
                                    .map(|(_, t)| t),
                            ),
                        })
                        .collect(),
                }
            }
            _ => pattern.clone(),
        }
    }

    /// Signature de la méthode que `recv.plain(..)` appelle, selon le choix du
    /// vérificateur (`@slot` direct, `@bound` via une borne) ou, à défaut,
    /// l'unique candidate. Le booléen vaut `true` pour la signature d'une
    /// *interface* (receveur de type paramètre).
    /// Type de retour de `recv.m(..)`, les paramètres de l'`impl` liés par
    /// le receveur (`v.pop()` sur `Vec<S>` : `Option<S>`). `None` si un
    /// paramètre reste libre ou si la méthode vient d'une interface.
    fn method_ret_ty(
        &self,
        callee_span: crate::source::Span,
        recv_ty: &crate::types::Ty,
        method: &str,
    ) -> Option<crate::types::Ty> {
        let (sig, from_interface) = self.method_sig_for_call(callee_span, recv_ty, method)?;
        if from_interface {
            return None;
        }
        let bound = crate::types::impl_pre_bound(sig, recv_ty);
        let args: Vec<crate::types::Ty> = sig
            .type_params
            .iter()
            .map(|p| {
                bound
                    .get(p)
                    .cloned()
                    .unwrap_or_else(|| crate::types::Ty::TypeParam(p.clone()))
            })
            .collect();
        let ret = crate::types::instantiate(&sig.ret, &sig.type_params, &args);
        (!crate::types::contains_type_param(&ret)).then_some(ret)
    }

    fn method_sig_for_call(
        &self,
        callee_span: crate::source::Span,
        recv_ty: &crate::types::Ty,
        plain: &str,
    ) -> Option<(&crate::resolve::FnSig, bool)> {
        let mut ty = recv_ty;
        while let crate::types::Ty::Ref { inner, .. } | crate::types::Ty::RawPtr { inner, .. } = ty
        {
            ty = inner;
        }
        let plain = crate::types::split_forced(plain).0;
        let recorded = self
            .bindings
            .and_then(|b| b.get(&crate::types::call_slot_key(callee_span)));
        if let crate::types::Ty::Dyn { interface, .. } = ty {
            let info = self.program.interfaces.get(interface)?;
            return info
                .methods
                .iter()
                .find(|(method, _, _)| method == plain)
                .map(|(_, sig, _)| (sig, true));
        }
        if let crate::types::Ty::TypeParam(_) = ty {
            let Some(crate::types::Ty::Adt { name, args }) = recorded else {
                return None;
            };
            if name != "@bound" {
                return None;
            }
            let Some(crate::types::Ty::Adt { name: iface, .. }) = args.first() else {
                return None;
            };
            let info = self.program.interfaces.get(iface)?;
            return info
                .methods
                .iter()
                .find(|(method, _, _)| method == plain)
                .map(|(_, sig, _)| (sig, true));
        }
        let owner = crate::types::method_owner_key(ty);
        if owner.is_empty() {
            return None;
        }
        if let Some(crate::types::Ty::Adt { name, args }) = recorded {
            if name == "@slot" {
                if let Some(crate::types::Ty::Adt { name: slot, .. }) = args.first() {
                    return self
                        .program
                        .methods
                        .get(&(owner, slot.clone()))
                        .map(|sig| (sig, false));
                }
            }
        }
        self.program
            .lookup_method(&owner, plain)
            .map(|(_, sig)| (sig, false))
    }

    /// `x.m()` : si la méthode prend `self` par valeur, le receveur
    /// est déplacé (ownership transferée au paramètre `self`) ;
    /// `&self`/`&mut self` n'empruntent que temporairement.
    fn consume_method_receiver(&mut self, callee: &Expr) {
        let ExprKind::Path(path) = &callee.kind else {
            return;
        };
        if path.segments.len() < 2 {
            return;
        }
        let recv_name = &path.segments[0].name;
        let Some(recv_ty) = self.bindings.and_then(|b| b.get(recv_name)) else {
            return;
        };
        let method = &path.segments[1].name;
        let Some((sig, _)) = self.method_sig_for_call(callee.span, recv_ty, method) else {
            return;
        };
        if sig.self_ref.is_none() {
            let recv_expr = Expr {
                span: callee.span,
                kind: ExprKind::Path(Path {
                    segments: vec![PathSegment {
                        name: recv_name.clone(),
                        span: callee.span,
                    }],
                    span: callee.span,
                }),
            };
            self.consume_moved_path(&recv_expr);
        }
    }

    /// Marche une expression et consomme les déplacements : tout
    /// `Path` non copiable passé en argument d'appel est déplacé,
    /// où qu'il soit imbriqué (`f(g(a))`, `x = f(a) + 1`, …).
    fn consume_moves_in_expr(&mut self, expr: &Expr) {
        self.consume_moves(expr, true);
    }

    /// `panic(...)` builtin : `Some(message)` quand l'expression est un
    /// appel au builtin `panic` (`None` si l'appel a 0 argument).
    /// Une fonction utilisateur nommée `panic` prime, comme pour
    /// `print`/`spawn`.
    fn panic_call(&self, expr: &Expr) -> Option<Option<Expr>> {
        let mut e = expr;
        while let ExprKind::Paren(inner) = &e.kind {
            e = inner;
        }
        let ExprKind::Call { callee, args, .. } = &e.kind else {
            return None;
        };
        let ExprKind::Path(path) = &callee.kind else {
            return None;
        };
        if path.segments.len() != 1 || path.segments[0].name != "panic" {
            return None;
        }
        if self.program.functions.contains_key("panic") {
            return None;
        }
        Some(args.first().cloned())
    }

    /// `panic(msg)` : le message est seulement lu (copié par le
    /// codegen), jamais déplacé — la source reste détruite une fois
    /// par `exit_scopes_to`. Le panic ignore tous les `try` : il ne
    /// peut pas être intercepté, même par un `except` sans type.
    fn lower_panic(&mut self, msg: Option<Expr>) {
        self.drop_scopes_to(0);
        self.seal(Terminator::Panic { msg });
    }

    /// `consume_self=false` : l'expression n'est pas elle-même un
    /// déplacement (argument d'un builtin emprunteur comme `print`).
    fn consume_moves(&mut self, expr: &Expr, consume_self: bool) {
        if consume_self {
            self.consume_moved_path(expr);
        }
        match &expr.kind {
            ExprKind::Call { callee, args, .. } => {
                self.consume_moves_in_expr(callee);
                // `print`/`String.from` empruntent leurs arguments :
                // on parcourt les expressions sans consommer les
                // `Path` directs (un appel imbriqué consomme toujours).
                let borrows = is_builtin_borrow_call(callee);
                for a in args {
                    self.consume_moves(a, !borrows);
                }
                self.consume_method_receiver(callee);
            }
            // `s.champ` / `a[i]` est un accès à un emplacement : la
            // racine n'est jamais déplacée (les moves partiels sont
            // interdits ; lire un champ copiable ne consomme pas le
            // propriétaire — sinon sa destruction serait perdue).
            ExprKind::FieldAccess { base, .. } => self.consume_moves(base, false),
            ExprKind::Index { base, index } => {
                self.consume_moves(base, false);
                self.consume_moves_in_expr(index);
            }
            // `&x` / `&mut x` emprunte `x` : il ne le déplace pas. (Avant, la
            // consommation était transmise à travers l'emprunt : `size(&r)`
            // retirait `r` de la liste des destructions, qui n'avaient alors
            // jamais lieu.) Les sous-expressions de `x` sont tout de même
            // parcourues, un appel imbriqué consommant toujours ses arguments.
            ExprKind::Borrow { expr, .. } => self.consume_moves(expr, false),
            ExprKind::Try { expr, .. }
            | ExprKind::Await { expr, .. }
            | ExprKind::Unary { expr, .. }
            | ExprKind::Cast { expr, .. }
            | ExprKind::Paren(expr) => self.consume_moves(expr, consume_self),
            // une comparaison lit ses opérandes (`a == b` sur deux `string`) :
            // seuls les appels imbriqués consomment
            ExprKind::Binary {
                left, right, op, ..
            } if is_comparison(*op) => {
                self.consume_moves(left, false);
                self.consume_moves(right, false);
            }
            ExprKind::Binary { left, right, .. } => {
                self.consume_moves_in_expr(left);
                self.consume_moves_in_expr(right);
            }
            ExprKind::StructLiteral { fields, .. } => {
                for f in fields {
                    self.consume_moves_in_expr(&f.value);
                }
            }
            ExprKind::ArrayLiteral { elements } => {
                for e in elements {
                    self.consume_moves_in_expr(e);
                }
            }
            _ => {}
        }
    }

    /// Émet les `Drop` des portées au-dessus de `len`, de la plus interne à
    /// la plus externe, SANS les dépiler : sortie par `return`, `break`,
    /// `continue`, `raise` ou `panic`. Le code qui suit la branche
    /// divergente continue de voir ses variables (et les détruit) ; seule
    /// la fin lexicale d'un bloc dépile (`exit_scopes_to`).
    fn drop_scopes_to(&mut self, len: usize) {
        let names: Vec<String> = self
            .scopes
            .iter()
            .skip(len)
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .collect();
        for name in names {
            self.emit(MirStatement::Drop { name });
        }
    }

    /// Émet les `Drop` des portées quittées, de la plus interne à la
    /// plus externe, puis tronque la pile à `len`.
    fn exit_scopes_to(&mut self, len: usize) {
        while self.scopes.len() > len {
            let names = self.scopes.pop().expect("scope");
            for name in names.iter().rev() {
                self.emit(MirStatement::Drop { name: name.clone() });
            }
        }
    }

    /// `true` si le bloc courant ne peut pas atteindre la suite : il est mort
    /// ou déjà scellé (`return`, `raise`, `panic`, `break`, `continue`).
    fn diverged(&self) -> bool {
        !self.alive()
            || !matches!(
                self.blocks[self.current].terminator,
                Terminator::Unreachable
            )
    }

    /// Abaisse un bloc lexical : saut vers `join` en sortie normale. Rend
    /// `true` si le bloc diverge (il n'atteint jamais `join`).
    fn lower_block(&mut self, block: &HirBlock, join: usize) -> bool {
        self.lower_block_with_pre(block, join, Vec::new(), Vec::new())
    }

    /// Comme `lower_block` mais émet `pre` dans la portée avant le corps ;
    /// `owned` liste les liaisons de `pre` qui possèdent une valeur à
    /// détruire en sortie de portée.
    fn lower_block_with_pre(
        &mut self,
        block: &HirBlock,
        join: usize,
        pre: Vec<MirStatement>,
        owned: Vec<String>,
    ) -> bool {
        self.scopes.push(Vec::new());
        for stmt in pre {
            self.emit(stmt);
        }
        for name in owned {
            self.register_owned(name);
        }
        for stmt in &block.statements {
            self.lower_stmt(stmt);
        }
        let diverged = self.diverged();
        self.exit_scopes_to(self.scopes.len().saturating_sub(1));
        self.seal(Terminator::Goto(join));
        diverged
    }

    /// Portées après une construction à plusieurs branches : l'état d'entrée,
    /// moins ce que retirent les branches qui atteignent la suite. Une
    /// branche divergente (qui se termine par `return`…) n'influence pas le
    /// code qui suit : ses déplacements ne doivent pas faire oublier de
    /// détruire la variable sur les autres chemins.
    ///
    /// Une liaison encore possédée sur *au moins un* chemin reste à détruire
    /// (sinon fuite) ; si elle n'est pas possédée sur *tous* les chemins, elle
    /// reçoit un drop flag : sa destruction sera conditionnelle. Une liaison
    /// déplacée sur tous les chemins disparaît. Sans chemin qui atteint la
    /// suite (toutes les branches divergent), l'état d'entrée est conservé :
    /// le code qui suit est mort.
    fn merge_branch_scopes(
        &mut self,
        entry: &[Vec<String>],
        reaching: &[Vec<Vec<String>>],
    ) -> Vec<Vec<String>> {
        if reaching.is_empty() {
            return entry.to_vec();
        }
        let mut merged: Vec<Vec<String>> = Vec::with_capacity(entry.len());
        for (index, entry_scope) in entry.iter().enumerate() {
            let mut names: Vec<String> = Vec::new();
            let candidates = entry_scope
                .iter()
                .chain(reaching.iter().filter_map(|r| r.get(index)).flatten());
            for name in candidates {
                if names.contains(name) {
                    continue;
                }
                let held = |r: &Vec<Vec<String>>| r.get(index).is_some_and(|s| s.contains(name));
                if !reaching.iter().any(held) {
                    continue;
                }
                if !reaching.iter().all(held) {
                    self.mark_flagged(name);
                }
                names.push(name.clone());
            }
            merged.push(names);
        }
        merged
    }

    /// Les portées `..len` de l'état courant (états de sortie de boucle).
    fn outer_scopes(&self, len: usize) -> Vec<Vec<String>> {
        self.scopes.iter().take(len).cloned().collect()
    }

    fn lower_stmt(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::Let { name, value, .. } => {
                let value = self.hoist_borrowed_temporaries(value);
                self.emit_let(name.name.clone(), value);
            }
            HirStmt::Assign { target, op, value } => {
                self.lower_assign(target, op, value);
            }
            HirStmt::Expr(expr) => {
                if let Some(msg) = self.panic_call(expr) {
                    self.lower_panic(msg);
                } else {
                    let expr = self.hoist_borrowed_temporaries(expr);
                    if self.discarded_owned_result(&expr) {
                        self.drop_discarded_result(expr);
                    } else {
                        self.consume_moves_in_expr(&expr);
                        self.emit(MirStatement::Eval(Box::new(expr)))
                    }
                }
            }
            HirStmt::Return { value } => {
                if let Some(v) = value {
                    self.consume_moves_in_expr(v);
                }
                // la valeur est calculée avant les destructions qu'elle
                // pourrait lire ; un nom ou un littéral n'en a pas besoin
                let pending_drops = self.scopes.iter().any(|scope| !scope.is_empty());
                let value = match value {
                    Some(v)
                        if pending_drops
                            && !matches!(v.kind, ExprKind::Path(_) | ExprKind::Literal(_)) =>
                    {
                        let name = self.fresh("ret");
                        self.emit(MirStatement::LetReturn {
                            name: name.clone(),
                            value: Box::new(v.clone()),
                        });
                        // étendue vide : les décisions du typage enregistrées
                        // sur celle de la valeur (`@coerce`…) ne s'appliquent
                        // qu'une fois, au calcul de la valeur
                        let mut span = v.span;
                        span.end = span.start;
                        span.end_position = span.start_position;
                        Some(path_expr(&name, span))
                    }
                    other => other.clone(),
                };
                self.drop_scopes_to(0);
                self.seal(Terminator::Return { value });
            }
            HirStmt::Break => match self.loops.last() {
                Some(loop_) => {
                    let (brk, len) = (loop_.break_block, loop_.scope_len);
                    self.record_loop_exit(len);
                    self.drop_scopes_to(len);
                    self.seal(Terminator::Goto(brk));
                }
                None => {
                    self.drop_scopes_to(0);
                    self.seal(Terminator::Unreachable);
                }
            },
            HirStmt::Continue => match self.loops.last() {
                Some(loop_) => {
                    let (cont, len) = (loop_.cont_block, loop_.scope_len);
                    self.record_loop_exit(len);
                    self.drop_scopes_to(len);
                    self.seal(Terminator::Goto(cont));
                }
                None => {
                    self.drop_scopes_to(0);
                    self.seal(Terminator::Unreachable);
                }
            },
            HirStmt::Raise { value } => {
                if let Some(exc) = self.exceptions.last() {
                    let (dispatch, name, len) = (exc.dispatch, exc.exc_name.clone(), exc.scope_len);
                    self.emit(MirStatement::LetExc {
                        name,
                        value: Box::new(value.clone()),
                    });
                    self.drop_scopes_to(len);
                    self.seal(Terminator::Goto(dispatch));
                } else {
                    self.drop_scopes_to(0);
                    self.seal(Terminator::Raise {
                        value: value.clone(),
                    });
                }
            }
            HirStmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.consume_moves_in_expr(condition);
                self.lower_if(condition, then_branch, else_branch.as_ref())
            }
            HirStmt::While { condition, body } => {
                self.consume_moves_in_expr(condition);
                self.lower_while(condition, body)
            }
            HirStmt::For {
                name,
                iterable,
                end,
                body,
            } => self.lower_for(name, iterable, end, body),
            HirStmt::Match { scrutinee, arms } => {
                self.consume_moves_in_expr(scrutinee);
                self.lower_match(scrutinee, arms)
            }
            HirStmt::Try { body, handlers } => self.lower_try(body, handlers),
            HirStmt::Unsafe(block) => {
                let join = self.new_block();
                self.lower_block(block, join);
                self.current = join;
            }
        }
    }

    /// Affectation (composée ou non) : consomme les déplacements de la valeur
    /// et ré-enregistre pour destruction une liaison simple réinitialisée.
    fn lower_assign(&mut self, target: &Expr, op: &Option<AssignmentOp>, value: &Expr) {
        let value = match op {
            None => value.clone(),
            Some(op) => {
                let binop = match op {
                    AssignmentOp::Add => BinaryOp::Add,
                    AssignmentOp::Sub => BinaryOp::Sub,
                    AssignmentOp::Mul => BinaryOp::Mul,
                    AssignmentOp::Div => BinaryOp::Div,
                    AssignmentOp::Rem => BinaryOp::Rem,
                    AssignmentOp::Assign => unreachable!(),
                };
                Expr {
                    span: value.span,
                    kind: ExprKind::Binary {
                        left: Box::new(target.clone()),
                        op: binop,
                        op_span: value.span,
                        right: Box::new(value.clone()),
                    },
                }
            }
        };
        self.consume_moves_in_expr(&value);
        // réaffectation d'une valeur non copiable sur une
        // variable simple : la liaison doit être détruite en
        // fin de portée (ré-enregistrée si elle avait été
        // déplacée)
        if let ExprKind::Path(p) = &target.kind {
            if p.segments.len() == 1 {
                let n = p.segments[0].name.clone();
                let owned_ty = self
                    .bindings
                    .and_then(|b| b.get(&n))
                    .is_some_and(|t| !t.is_copyable());
                let present = self.scopes.iter().any(|sc| sc.contains(&n));
                if !present && (owned_ty || !self.expr_copyable(&value)) {
                    // réinitialisation d'une liaison déplacée :
                    // l'ancienne valeur ne doit pas être détruite
                    // (le flag est faux), la nouvelle l'est dans la
                    // portée de déclaration
                    if owned_ty {
                        self.mark_flagged(&n);
                    }
                    let depth = self
                        .decl_depth
                        .get(&n)
                        .copied()
                        .filter(|d| *d < self.scopes.len())
                        .unwrap_or(self.scopes.len().saturating_sub(1));
                    if let Some(scope) = self.scopes.get_mut(depth) {
                        scope.push(n);
                    }
                }
            }
        }
        self.emit(MirStatement::Assign {
            target: Box::new(target.clone()),
            value: Box::new(value),
        });
    }

    fn record_loop_exit(&mut self, len: usize) {
        if !self.diverged() {
            let state = self.outer_scopes(len);
            if let Some(loop_) = self.loops.last_mut() {
                loop_.exits.push(state);
            }
        }
    }

    /// Sortie d'une boucle : l'état d'entrée (condition fausse d'emblée),
    /// la fin du corps, chaque `break` et chaque `continue`.
    fn finish_loop(&mut self, entry: Vec<Vec<String>>, body_end: Option<Vec<Vec<String>>>) {
        let loop_ = self.loops.pop().expect("boucle");
        let mut reaching = vec![entry.clone()];
        reaching.extend(body_end);
        reaching.extend(loop_.exits);
        self.scopes = self.merge_branch_scopes(&entry, &reaching);
    }

    fn lower_if(
        &mut self,
        condition: &Expr,
        then_branch: &HirBlock,
        else_branch: Option<&HirElse>,
    ) {
        self.ensure_open();
        let then_block = self.new_block();
        let else_block = self.new_block();
        let join = self.new_block();
        self.seal(Terminator::Branch {
            condition: condition.clone(),
            then_block,
            else_block,
        });
        let entry = self.scopes.clone();
        let mut reaching: Vec<Vec<Vec<String>>> = Vec::new();
        self.current = then_block;
        if !self.lower_block(then_branch, join) {
            reaching.push(self.scopes.clone());
        }
        // la branche `else` part de l'état d'entrée, pas de celui où la
        // branche `then` a pu déplacer une variable
        self.scopes = entry.clone();
        match else_branch {
            Some(HirElse::Block(block)) => {
                self.current = else_block;
                if !self.lower_block(block, join) {
                    reaching.push(self.scopes.clone());
                }
            }
            Some(HirElse::If(stmt)) => {
                self.current = else_block;
                self.lower_stmt(stmt);
                let diverged = self.diverged();
                self.seal(Terminator::Goto(join));
                if !diverged {
                    reaching.push(self.scopes.clone());
                }
            }
            None => {
                self.blocks[else_block].terminator = Terminator::Goto(join);
                reaching.push(entry.clone());
            }
        }
        self.scopes = self.merge_branch_scopes(&entry, &reaching);
        self.current = join;
    }

    fn lower_while(&mut self, condition: &Expr, body: &HirBlock) {
        self.ensure_open();
        let header = self.new_block();
        let body_entry = self.new_block();
        let exit = self.new_block();
        self.seal(Terminator::Goto(header));
        self.current = header;
        self.seal(Terminator::Branch {
            condition: condition.clone(),
            then_block: body_entry,
            else_block: exit,
        });
        let entry = self.scopes.clone();
        self.loops.push(LoopCtx {
            break_block: exit,
            cont_block: header,
            scope_len: self.scopes.len(),
            exits: Vec::new(),
        });
        self.current = body_entry;
        let diverged = self.lower_block(body, header);
        let body_end = (!diverged).then(|| self.scopes.clone());
        self.finish_loop(entry, body_end);
        self.current = exit;
    }

    fn lower_for(&mut self, name: &Identifier, iterable: &Expr, end: &Expr, body: &HirBlock) {
        self.ensure_open();
        // désucrage :
        //   let __iter = iterable ; let __end = end ; let mut __i = __iter
        //   while __i < __end { let name = __i ; corps ; __i = __i + 1 }
        // `continue` saute à l'incrément, `break` à la sortie.
        let span = name.span;
        let iter = self.fresh("iter");
        let end_tmp = self.fresh("end");
        let i_tmp = self.fresh("i");
        // les temporaries appartiennent à la portée courante
        for (tmp, value) in [
            (iter.clone(), iterable.clone()),
            (end_tmp.clone(), end.clone()),
        ] {
            self.emit_let(tmp, value);
        }
        self.emit_let(i_tmp.clone(), path_expr(&iter, span));

        let header = self.new_block();
        let body_entry = self.new_block();
        let incr = self.new_block();
        let exit = self.new_block();
        self.seal(Terminator::Goto(header));
        self.current = header;
        self.seal(Terminator::Branch {
            condition: Expr {
                span,
                kind: ExprKind::Binary {
                    left: Box::new(path_expr(&i_tmp, span)),
                    op: BinaryOp::Less,
                    op_span: span,
                    right: Box::new(path_expr(&end_tmp, span)),
                },
            },
            then_block: body_entry,
            else_block: exit,
        });

        let entry = self.scopes.clone();
        self.loops.push(LoopCtx {
            break_block: exit,
            cont_block: incr,
            scope_len: self.scopes.len(),
            exits: Vec::new(),
        });

        // corps : `let name = __i` puis le corps, puis saut vers incr
        self.current = body_entry;
        self.scopes.push(Vec::new());
        self.emit_let(name.name.clone(), path_expr(&i_tmp, span));
        for stmt in &body.statements {
            self.lower_stmt(stmt);
        }
        let diverged = self.diverged();
        self.exit_scopes_to(self.scopes.len().saturating_sub(1));
        self.seal(Terminator::Goto(incr));
        let body_end = (!diverged).then(|| self.scopes.clone());

        self.current = incr;
        self.emit(MirStatement::Assign {
            target: Box::new(path_expr(&i_tmp, span)),
            value: Box::new(Expr {
                span,
                kind: ExprKind::Binary {
                    left: Box::new(path_expr(&i_tmp, span)),
                    op: BinaryOp::Add,
                    op_span: span,
                    right: Box::new(Expr {
                        span,
                        kind: ExprKind::Literal(Literal::Integer {
                            text: "1".to_string(),
                            span,
                        }),
                    }),
                },
            }),
        });
        self.seal(Terminator::Goto(header));
        self.finish_loop(entry, body_end);
        self.current = exit;
    }

    fn lower_match(&mut self, scrutinee: &Expr, arms: &[crate::hir::HirMatchArm]) {
        self.ensure_open();
        let subject = self.fresh("match");
        self.emit_let(subject.clone(), scrutinee.clone());
        let join = self.new_block();
        let otherwise = self.new_block();
        self.blocks[otherwise].alive = false;
        let targets: Vec<usize> = (0..arms.len()).map(|_| self.new_block()).collect();
        // type du sujet pour distinguer variante et liaison dans les
        // motifs identifiants (le typage fait la même distinction)
        let sty = self.expr_ty(scrutinee);
        // motifs empruntés : un sujet `&Enum` est filtré à travers la
        // référence et ses champs sont liés par adresse
        let (sty, by_ref) = match sty {
            Some(ty) => {
                let (filtered, by_ref) = crate::types::borrowed_subject(&ty, self.program);
                (Some(filtered), by_ref.is_some())
            }
            None => (None, false),
        };
        let patterns: Vec<Pattern> = arms
            .iter()
            .map(|arm| self.variant_pattern(&arm.pattern, sty.as_ref()))
            .collect();
        let cascade = arms.iter().any(|arm| arm.guard.is_some())
            || patterns.iter().any(|p| {
                is_nested_pattern(p)
                    || matches!(p, Pattern::Struct { .. })
                    || sty.as_ref().is_some_and(|t| {
                        crate::types::filter_through_ref(p, t, self.program).is_some()
                    })
            });
        if cascade {
            // motifs imbriqués, de structure ou gardés (nova.md §23.8) :
            // chaque bras est testé à son tour, champ par champ à travers des
            // références, puis sa garde ; un échec passe au bras suivant. Rien
            // n'est déplacé avant que le bras soit choisi.
            let tests: Vec<usize> = (0..arms.len()).map(|_| self.new_block()).collect();
            self.seal(Terminator::Goto(
                tests.first().copied().unwrap_or(otherwise),
            ));
            for (i, pattern) in patterns.iter().enumerate() {
                self.current = tests[i];
                let fail = tests.get(i + 1).copied().unwrap_or(otherwise);
                let guard_block = arms[i].guard.as_ref().map(|_| self.new_block());
                let test = PatternTest {
                    subject: &subject,
                    sty: sty.as_ref(),
                    subject_is_ref: by_ref,
                    success: guard_block.unwrap_or(targets[i]),
                    fail,
                };
                self.lower_pattern_test(pattern, &test);
                if let (Some(block), Some(guard)) = (guard_block, &arms[i].guard) {
                    self.current = block;
                    self.lower_guard(pattern, guard, &subject, sty.as_ref(), by_ref);
                    self.seal(Terminator::Branch {
                        condition: guard.clone(),
                        then_block: targets[i],
                        else_block: fail,
                    });
                }
            }
        } else {
            let switch_arms: Vec<(Pattern, usize)> = patterns
                .iter()
                .cloned()
                .zip(targets.iter())
                .map(|(pattern, target)| (pattern, *target))
                .collect();
            self.seal(Terminator::Switch {
                subject: subject.clone(),
                arms: switch_arms,
                otherwise,
            });
        }
        let entry = self.scopes.clone();
        let mut reaching: Vec<Vec<Vec<String>>> = Vec::new();
        for ((arm, target), pattern) in arms.iter().zip(targets.iter()).zip(patterns.iter()) {
            self.current = *target;
            // chaque bras part de l'état d'entrée : ce qu'un autre bras a
            // déplacé ne le concerne pas
            self.scopes = entry.clone();
            let (pre, owned, consumed) = self.arm_bindings(pattern, &subject, sty.as_ref(), by_ref);
            if consumed {
                // tous les champs possédés de la structure filtrée sont
                // passés aux liaisons du bras : le sujet n'a plus rien à détruire
                self.forget_owned(&subject);
            }
            let diverged = match &arm.body {
                HirArmBody::Block(block) => self.lower_block_with_pre(block, join, pre, owned),
                HirArmBody::Expr(expr) => {
                    self.scopes.push(owned);
                    for stmt in pre {
                        self.emit(stmt);
                    }
                    let diverged = if let Some(msg) = self.panic_call(expr) {
                        self.lower_panic(msg);
                        true
                    } else {
                        // un bras-expression déplace comme une instruction :
                        // `Some(v) => consume(r)` consomme `r`
                        self.consume_moves_in_expr(expr);
                        self.emit(MirStatement::Eval(Box::new(expr.clone())));
                        false
                    };
                    self.exit_scopes_to(self.scopes.len().saturating_sub(1));
                    self.seal(Terminator::Goto(join));
                    diverged
                }
            };
            if !diverged {
                reaching.push(self.scopes.clone());
            }
        }
        self.scopes = self.merge_branch_scopes(&entry, &reaching);
        self.current = join;
    }

    /// Teste `pattern` contre `test.subject` : branche vers `test.success`
    /// s'il correspond, vers `test.fail` sinon. Une variante ou un littéral
    /// est testé par un `Switch` ; une structure ne teste rien elle-même.
    /// Les champs portant un motif à tester sont ensuite atteints par
    /// référence (`LetVariantRef`, `&base.champ`) et testés à leur tour. Une
    /// référence est traversée quand le motif inspecte la valeur pointée.
    /// Aucune valeur n'est déplacée.
    fn lower_pattern_test(&mut self, pattern: &Pattern, test: &PatternTest<'_>) {
        let span = pattern.span();
        if let Some((inner, _)) = test
            .sty
            .and_then(|t| crate::types::filter_through_ref(pattern, t, self.program))
        {
            let target = if test.subject_is_ref {
                let target = self.fresh("mderef");
                self.emit(MirStatement::Let {
                    name: target.clone(),
                    value: Box::new(deref_expr(test.subject, span)),
                });
                target
            } else {
                test.subject.to_string()
            };
            let inner_test = PatternTest {
                subject: &target,
                sty: Some(&inner),
                subject_is_ref: true,
                success: test.success,
                fail: test.fail,
            };
            return self.lower_pattern_test(pattern, &inner_test);
        }
        if let Pattern::Literal { .. } | Pattern::Range { .. } = pattern {
            let value = if test.subject_is_ref {
                let value = self.fresh("mlit");
                self.emit(MirStatement::Let {
                    name: value.clone(),
                    value: Box::new(deref_expr(test.subject, span)),
                });
                value
            } else {
                test.subject.to_string()
            };
            self.seal(Terminator::Switch {
                subject: value,
                arms: vec![(pattern.clone(), test.success)],
                otherwise: test.fail,
            });
            return;
        }
        let children = self.refutable_children(pattern, test.sty);
        let next = if children.is_empty() {
            test.success
        } else {
            self.new_block()
        };
        if matches!(pattern, Pattern::Struct { .. }) {
            // une structure n'a qu'une forme : seuls ses champs sont testés
            self.seal(Terminator::Goto(next));
        } else {
            self.seal(Terminator::Switch {
                subject: test.subject.to_string(),
                arms: vec![(flat_pattern(pattern), next)],
                otherwise: test.fail,
            });
        }
        if children.is_empty() {
            return;
        }
        self.current = next;
        // référence vers le sujet (un sujet emprunté en est déjà une)
        let base = if test.subject_is_ref {
            test.subject.to_string()
        } else {
            let base = self.fresh("mtest");
            self.emit(MirStatement::Let {
                name: base.clone(),
                value: Box::new(borrow_expr(path_expr(test.subject, span), span)),
            });
            base
        };
        let count = children.len();
        for (k, child) in children.into_iter().enumerate() {
            let field = self.fresh("mfield");
            self.emit(self.field_ref_stmt(&field, &base, &child.access, span));
            let cont = if k + 1 == count {
                test.success
            } else {
                self.new_block()
            };
            let inner = PatternTest {
                subject: &field,
                sty: child.ty.as_ref(),
                subject_is_ref: true,
                success: cont,
                fail: test.fail,
            };
            self.lower_pattern_test(&child.pattern, &inner);
            if k + 1 < count {
                self.current = cont;
            }
        }
    }

    /// Champs d'une variante ou d'une structure dont le motif n'accepte pas
    /// toute valeur, avec leur type.
    fn refutable_children(
        &self,
        pattern: &Pattern,
        sty: Option<&crate::types::Ty>,
    ) -> Vec<ChildPattern> {
        match pattern {
            Pattern::TupleVariant { path, args, .. } => {
                let variant = last_segment(path);
                let fields = sty
                    .and_then(|t| crate::types::enum_variant_fields(t, &variant, self.program))
                    .unwrap_or_default();
                args.iter()
                    .enumerate()
                    .filter(|(_, a)| !is_irrefutable_leaf(a))
                    .map(|(i, a)| ChildPattern {
                        access: FieldAccessKind::Variant(variant.clone(), i),
                        pattern: a.clone(),
                        ty: fields.get(i).cloned(),
                    })
                    .collect()
            }
            Pattern::Struct { path, fields, .. } => {
                let declared = sty
                    .and_then(|t| crate::types::struct_fields(t, &last_segment(path), self.program))
                    .unwrap_or_default();
                fields
                    .iter()
                    .filter(|f| !is_irrefutable_leaf(&f.pattern))
                    .map(|f| ChildPattern {
                        access: FieldAccessKind::Field(f.name.name.clone()),
                        pattern: f.pattern.clone(),
                        ty: declared
                            .iter()
                            .find(|(n, _)| *n == f.name.name)
                            .map(|(_, t)| t.clone()),
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// `name = &(*base).champ` : référence vers un champ de variante ou de
    /// structure, `base` étant une référence vers la valeur.
    fn field_ref_stmt(
        &self,
        name: &str,
        base: &str,
        access: &FieldAccessKind,
        span: Span,
    ) -> MirStatement {
        match access {
            FieldAccessKind::Variant(variant, index) => MirStatement::LetVariantRef {
                name: name.to_string(),
                subject: base.to_string(),
                variant: variant.clone(),
                field: *index,
            },
            FieldAccessKind::Field(field) => MirStatement::Let {
                name: name.to_string(),
                value: Box::new(borrow_expr(field_expr(base, field, span), span)),
            },
        }
    }

    /// Liaisons visibles par la garde d'un bras : sur un sujet emprunté, les
    /// mêmes références que dans le corps ; sinon des copies bit à bit lues
    /// dans une copie du sujet, qui ne possèdent rien. Le corps du bras fera
    /// ensuite les vrais déplacements.
    fn lower_guard(
        &mut self,
        pattern: &Pattern,
        guard: &Expr,
        subject: &str,
        sty: Option<&crate::types::Ty>,
        by_ref: bool,
    ) {
        let span = guard.span;
        let mut pre = Vec::new();
        if by_ref {
            match pattern {
                Pattern::Binding { name } => pre.push(MirStatement::Let {
                    name: name.name.clone(),
                    value: Box::new(path_expr(subject, name.span)),
                }),
                _ => self.borrowed_lets(pattern, subject, sty, &mut pre),
            }
        } else {
            let peek = self.fresh("mpeek");
            self.emit(MirStatement::Let {
                name: peek.clone(),
                value: Box::new(Expr {
                    span,
                    kind: ExprKind::Unary {
                        op: crate::ast::UnaryOp::Deref,
                        op_span: span,
                        expr: Box::new(borrow_expr(path_expr(subject, span), span)),
                    },
                }),
            });
            let mut ignored = Vec::new();
            match pattern {
                Pattern::Binding { name } => pre.push(MirStatement::Let {
                    name: name.name.clone(),
                    value: Box::new(deref_expr_of(
                        borrow_expr(path_expr(&peek, span), span),
                        span,
                    )),
                }),
                _ => {
                    self.owned_lets(pattern, &peek, sty, &mut pre, &mut ignored);
                }
            }
        }
        for stmt in pre {
            self.emit(stmt);
        }
    }

    /// Retire `name` des valeurs à détruire, comme un déplacement.
    fn forget_owned(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(pos) = scope.iter().position(|n| n == name) {
                scope.remove(pos);
                self.moved_log.push(name.to_string());
                self.emit(MirStatement::SetDropFlag {
                    name: name.to_string(),
                    value: false,
                });
                return;
            }
        }
    }

    /// Liaisons d'un motif de bras : les instructions à émettre, les noms
    /// qui possèdent désormais une valeur à détruire en sortie de bras, et si
    /// le sujet a cédé tout son contenu (structure décomposée par valeur).
    ///
    /// Un champ non copiable d'une variante (`Some(v)`, `Pair(a, _)`) est
    /// DÉPLACÉ hors du sujet : soit vers la variable du motif, soit — pour
    /// `_` ou un motif non lié — vers une liaison cachée, détruite à la sortie
    /// du bras. Un champ filtré par un motif imbriqué (`Ok(Some(v))`) est
    /// déplacé vers une liaison cachée, elle-même décomposée de la même
    /// façon. Quand tout a été déplacé, le sujet est vidé (`ForgetVariant`) :
    /// sa destruction de fin de `match` ne rencontre ni champ à zéro
    /// (`Res::drop` sur zéro) ni valeur oubliée (fuite).
    fn arm_bindings(
        &mut self,
        pattern: &Pattern,
        subject: &str,
        sty: Option<&crate::types::Ty>,
        by_ref: bool,
    ) -> (Vec<MirStatement>, Vec<String>, bool) {
        let mut pre = Vec::new();
        let mut owned = Vec::new();
        let mut consumed = false;
        match pattern {
            Pattern::Binding { name } => pre.push(MirStatement::Let {
                name: name.name.clone(),
                value: Box::new(path_expr(subject, name.span)),
            }),
            // sujet emprunté : les liaisons sont des références vers les
            // champs, rien n'est déplacé hors du sujet ni détruit en sortie
            _ if by_ref => self.borrowed_lets(pattern, subject, sty, &mut pre),
            _ => consumed = self.owned_lets(pattern, subject, sty, &mut pre, &mut owned),
        }
        (pre, owned, consumed)
    }

    /// Décompose `subject`, possédé, selon `pattern`. Rend vrai si `subject`
    /// (une structure) a cédé tous ses champs non copiables et ne doit plus
    /// être détruit.
    fn owned_lets(
        &mut self,
        pattern: &Pattern,
        subject: &str,
        sty: Option<&crate::types::Ty>,
        pre: &mut Vec<MirStatement>,
        owned: &mut Vec<String>,
    ) -> bool {
        // le sujet est une référence que le motif traverse : liaisons par
        // référence vers la valeur pointée
        if let Some((inner, _)) =
            sty.and_then(|t| crate::types::filter_through_ref(pattern, t, self.program))
        {
            self.borrowed_lets(pattern, subject, Some(&inner), pre);
            return false;
        }
        let span = pattern.span();
        let (children, is_struct): (Vec<OwnedChild>, bool) = match pattern {
            Pattern::TupleVariant { path, args, .. } => {
                let variant = last_segment(path);
                let fields =
                    sty.and_then(|t| crate::types::enum_variant_fields(t, &variant, self.program));
                (
                    args.iter()
                        .enumerate()
                        .map(|(i, a)| {
                            (
                                FieldAccessKind::Variant(variant.clone(), i),
                                Some(a.clone()),
                                fields.as_ref().and_then(|f| f.get(i).cloned()),
                            )
                        })
                        .collect(),
                    false,
                )
            }
            Pattern::Struct { path, fields, .. } => {
                let declared = sty
                    .and_then(|t| crate::types::struct_fields(t, &last_segment(path), self.program))
                    .unwrap_or_default();
                (
                    declared
                        .into_iter()
                        .map(|(fname, fty)| {
                            let cited = fields
                                .iter()
                                .find(|f| f.name.name == fname)
                                .map(|f| f.pattern.clone());
                            (FieldAccessKind::Field(fname), cited, Some(fty))
                        })
                        .collect(),
                    true,
                )
            }
            _ => return false,
        };
        let mut moved = false;
        for (access, sub, field_ty) in children {
            // type inconnu : rien n'est réputé possédé (comportement historique)
            let owns = field_ty.as_ref().is_some_and(|t| !t.is_copyable());
            let take = |name: &str| match &access {
                FieldAccessKind::Variant(variant, index) => MirStatement::LetVariant {
                    name: name.to_string(),
                    subject: subject.to_string(),
                    variant: variant.clone(),
                    field: *index,
                },
                FieldAccessKind::Field(field) => MirStatement::Let {
                    name: name.to_string(),
                    value: Box::new(field_expr(subject, field, span)),
                },
            };
            match &sub {
                Some(Pattern::Binding { name }) => {
                    pre.push(take(&name.name));
                    if owns {
                        owned.push(name.name.clone());
                    }
                }
                Some(inner @ (Pattern::TupleVariant { .. } | Pattern::Struct { .. })) => {
                    let hidden = self.fresh("moved");
                    pre.push(take(&hidden));
                    if owns {
                        owned.push(hidden.clone());
                    }
                    if self.owned_lets(inner, &hidden, field_ty.as_ref(), pre, owned) {
                        owned.retain(|n| *n != hidden);
                    }
                }
                _ => {
                    if !owns {
                        continue;
                    }
                    let hidden = self.fresh("moved");
                    pre.push(take(&hidden));
                    owned.push(hidden);
                }
            }
            moved |= owns;
        }
        if is_struct {
            return moved;
        }
        if moved {
            pre.push(MirStatement::ForgetVariant {
                subject: subject.to_string(),
            });
        }
        false
    }

    /// Liaisons d'un motif sur un sujet emprunté (`subject` est une
    /// référence vers une valeur de type `sty`) : chaque variable reçoit
    /// l'adresse de son champ, à toute profondeur ; une référence rencontrée
    /// en chemin est suivie.
    fn borrowed_lets(
        &mut self,
        pattern: &Pattern,
        subject: &str,
        sty: Option<&crate::types::Ty>,
        pre: &mut Vec<MirStatement>,
    ) {
        let span = pattern.span();
        if let Some((inner, _)) =
            sty.and_then(|t| crate::types::filter_through_ref(pattern, t, self.program))
        {
            let target = self.fresh("mderef");
            pre.push(MirStatement::Let {
                name: target.clone(),
                value: Box::new(deref_expr(subject, span)),
            });
            self.borrowed_lets(pattern, &target, Some(&inner), pre);
            return;
        }
        let children: Vec<(FieldAccessKind, Pattern, Option<crate::types::Ty>)> = match pattern {
            Pattern::TupleVariant { path, args, .. } => {
                let variant = last_segment(path);
                let fields = sty
                    .and_then(|t| crate::types::enum_variant_fields(t, &variant, self.program))
                    .unwrap_or_default();
                args.iter()
                    .enumerate()
                    .map(|(i, a)| {
                        (
                            FieldAccessKind::Variant(variant.clone(), i),
                            a.clone(),
                            fields.get(i).cloned(),
                        )
                    })
                    .collect()
            }
            Pattern::Struct { path, fields, .. } => {
                let declared = sty
                    .and_then(|t| crate::types::struct_fields(t, &last_segment(path), self.program))
                    .unwrap_or_default();
                fields
                    .iter()
                    .map(|f| {
                        (
                            FieldAccessKind::Field(f.name.name.clone()),
                            f.pattern.clone(),
                            declared
                                .iter()
                                .find(|(n, _)| *n == f.name.name)
                                .map(|(_, t)| t.clone()),
                        )
                    })
                    .collect()
            }
            _ => return,
        };
        for (access, sub, field_ty) in children {
            let name = match &sub {
                Pattern::Binding { name } => name.name.clone(),
                Pattern::TupleVariant { .. } | Pattern::Struct { .. } => self.fresh("mref"),
                _ => continue,
            };
            pre.push(self.field_ref_stmt(&name, subject, &access, span));
            if !matches!(sub, Pattern::Binding { .. }) {
                self.borrowed_lets(&sub, &name, field_ty.as_ref(), pre);
            }
        }
    }

    fn lower_try(&mut self, body: &HirBlock, handlers: &[crate::hir::HirTryHandler]) {
        self.ensure_open();
        let span = body.span;
        let join = self.new_block();
        let dispatch = self.new_block();
        let propagate = self.new_block();
        let exc = self.fresh("exc");
        let entry = self.scopes.clone();
        let log_start = self.moved_log.len();
        self.exceptions.push(ExceptCtx {
            dispatch,
            exc_name: exc.clone(),
            scope_len: self.scopes.len(),
        });
        let mut reaching: Vec<Vec<Vec<String>>> = Vec::new();
        if !self.lower_block(body, join) {
            reaching.push(self.scopes.clone());
        }
        self.exceptions.pop();
        // l'exception peut surgir n'importe où dans le corps : les
        // gestionnaires voient l'union de l'état d'entrée et de fin de corps,
        // et toute liaison déplacée dans le corps porte un flag
        let body_end = self.scopes.clone();
        let mut handler_entry = self.merge_branch_scopes(&entry, &[entry.clone(), body_end]);
        let moved: Vec<String> = self.moved_log[log_start..].to_vec();
        for name in moved {
            if handler_entry.iter().any(|s| s.contains(&name)) {
                self.mark_flagged(&name);
            }
        }
        handler_entry.truncate(entry.len());
        self.scopes = handler_entry.clone();

        // dispatch : SwitchType sur __exc, gestionnaires dans l'ordre
        self.current = dispatch;
        let handler_blocks: Vec<usize> = handlers.iter().map(|_| self.new_block()).collect();
        let arms: Vec<(Option<Type>, usize)> = handlers
            .iter()
            .zip(handler_blocks.iter())
            .map(|(h, target)| (h.ty.clone(), *target))
            .collect();
        self.seal(Terminator::SwitchType {
            subject: exc.clone(),
            arms,
            otherwise: propagate,
        });
        // non apparié → propagation vers l'appelant
        self.current = propagate;
        if let Some(parent) = self.exceptions.last() {
            let (dispatch, name, scope_len) =
                (parent.dispatch, parent.exc_name.clone(), parent.scope_len);
            self.emit(MirStatement::LetExc {
                name,
                value: Box::new(path_expr(&exc, span)),
            });
            // sortie divergente : détruire sans dépiler (les gestionnaires
            // qui suivent voient encore ces portées)
            self.drop_scopes_to(scope_len);
            self.seal(Terminator::Goto(dispatch));
        } else {
            // sortie de la fonction : les locaux d'avant le `try` aussi
            self.drop_scopes_to(0);
            self.seal(Terminator::Raise {
                value: path_expr(&exc, span),
            });
        }
        for (handler, target) in handlers.iter().zip(handler_blocks.iter()) {
            self.current = *target;
            let pre = handler
                .binding
                .as_ref()
                .map(|b| {
                    vec![MirStatement::Let {
                        name: b.name.clone(),
                        value: Box::new(path_expr(&exc, b.span)),
                    }]
                })
                .unwrap_or_default();
            self.scopes = handler_entry.clone();
            if !self.lower_block_with_pre(&handler.body, join, pre, Vec::new()) {
                reaching.push(self.scopes.clone());
            }
        }
        self.scopes = self.merge_branch_scopes(&entry, &reaching);
        self.current = join;
    }
}

/// Accès à un champ : `variante[indice]` d'un enum ou champ nommé d'une
/// structure.
#[derive(Clone, Debug)]
enum FieldAccessKind {
    Variant(String, usize),
    Field(String),
}

/// Champ d'une décomposition possédée : accès, motif cité (aucun pour un
/// champ omis par `..`), type.
type OwnedChild = (FieldAccessKind, Option<Pattern>, Option<crate::types::Ty>);

/// Champ à tester dans `lower_pattern_test`.
struct ChildPattern {
    access: FieldAccessKind,
    pattern: Pattern,
    ty: Option<crate::types::Ty>,
}

fn last_segment(path: &Path) -> String {
    path.segments
        .last()
        .map(|s| s.name.clone())
        .unwrap_or_default()
}

fn borrow_expr(expr: Expr, span: Span) -> Expr {
    Expr {
        span,
        kind: ExprKind::Borrow {
            mutable: false,
            expr: Box::new(expr),
            amp_span: span,
        },
    }
}

fn deref_expr_of(expr: Expr, span: Span) -> Expr {
    Expr {
        span,
        kind: ExprKind::Unary {
            op: crate::ast::UnaryOp::Deref,
            op_span: span,
            expr: Box::new(expr),
        },
    }
}

fn deref_expr(name: &str, span: Span) -> Expr {
    deref_expr_of(path_expr(name, span), span)
}

fn field_expr(base: &str, field: &str, span: Span) -> Expr {
    Expr {
        span,
        kind: ExprKind::FieldAccess {
            base: Box::new(path_expr(base, span)),
            field: crate::ast::Identifier {
                name: field.to_string(),
                span,
            },
        },
    }
}

/// Destination d'un test de motif (voir `lower_pattern_test`).
struct PatternTest<'a> {
    subject: &'a str,
    sty: Option<&'a crate::types::Ty>,
    /// le sujet est une référence vers l'enum filtré
    subject_is_ref: bool,
    success: usize,
    fail: usize,
}

/// Motif de champ qui accepte toute valeur : liaison ou `_`.
fn is_irrefutable_leaf(pattern: &Pattern) -> bool {
    matches!(pattern, Pattern::Binding { .. } | Pattern::Wildcard { .. })
}

/// Variante dont un champ porte lui-même un motif à tester.
fn is_nested_pattern(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::TupleVariant { args, .. } => !args.iter().all(is_irrefutable_leaf),
        Pattern::Struct { .. } => true,
        _ => false,
    }
}

/// Le niveau supérieur d'un motif, ses champs imbriqués remplacés par `_` :
/// ce que teste un `Switch`.
fn flat_pattern(pattern: &Pattern) -> Pattern {
    match pattern {
        Pattern::TupleVariant { path, args, span } => Pattern::TupleVariant {
            path: path.clone(),
            span: *span,
            args: args
                .iter()
                .map(|a| {
                    if is_irrefutable_leaf(a) {
                        a.clone()
                    } else {
                        Pattern::Wildcard { span: a.span() }
                    }
                })
                .collect(),
        },
        other => other.clone(),
    }
}

fn path_expr(name: &str, span: Span) -> Expr {
    Expr {
        span,
        kind: ExprKind::Path(Path {
            segments: vec![PathSegment {
                name: name.to_string(),
                span,
            }],
            span,
        }),
    }
}

/// `==`, `!=`, `<`, `<=`, `>`, `>=` : opérandes lus, jamais déplacés.
pub(crate) fn is_comparison(op: crate::ast::BinaryOp) -> bool {
    use crate::ast::BinaryOp::*;
    matches!(op, Eq | NotEq | Less | LessEq | Greater | GreaterEq)
}

/// `true` si l'appel est un builtin qui emprunte ses arguments
/// (`print`, `String.from`, `mem.str_ptr`, `mem.str_len`) : pas de
/// déplacement des `Path` directs.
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
