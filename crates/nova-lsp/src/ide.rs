//! Surlignage sémantique : hover, définition et complétion, calculés sur
//! l'AST analysé (noms déjà qualifiés par `project::resolve_imports`),
//! le `Program` (signatures) et le `TypeEnv` (types des liaisons).
//!
//! Limites assumées de la v1 : la portée des liaisons locales est
//! approximée par le span du bloc englobant (pas de vraie analyse de
//! portée), et seuls les identifiants sont surlignés.

use std::collections::HashSet;

use nova_frontend::ast::{
    self, AstFile, Expr, ExprKind, FunctionDecl, Pattern, Statement, StatementKind, TopLevelItem,
    Type,
};
use nova_frontend::project::{LoadedProject, ProjectFile};
use nova_frontend::resolve::{self, Program};
use nova_frontend::source::Span;
use nova_frontend::types::{self, Ty, TypeEnv};
use nova_frontend::unique::strip_marks;

use crate::analyze::Analysis;
use crate::json::{self, Json};
use crate::lsp::{self, Position, PositionEncoding, Range};

// kinds CompletionItemKind (LSP)
const KIND_METHOD: u32 = 2;
const KIND_FUNCTION: u32 = 3;
const KIND_FIELD: u32 = 5;
const KIND_VARIABLE: u32 = 6;
const KIND_INTERFACE: u32 = 8;
const KIND_MODULE: u32 = 9;
const KIND_ENUM: u32 = 13;
const KIND_KEYWORD: u32 = 14;
const KIND_ENUM_MEMBER: u32 = 20;
const KIND_STRUCT: u32 = 22;

// ---------------------------------------------------------------------------
// collecte des points d'intérêt dans l'AST
// ---------------------------------------------------------------------------

struct Collector<'a> {
    paths: Vec<&'a ast::Path>,
    field_accesses: Vec<FieldHit<'a>>,
    struct_fields: Vec<StructFieldHit<'a>>,
}

struct FieldHit<'a> {
    base: &'a Expr,
    field: &'a ast::Identifier,
    method_call: bool,
}

struct StructFieldHit<'a> {
    path: &'a ast::Path,
    field: &'a ast::Identifier,
}

/// Déclaration de liaison locale : `scope` est le span du bloc où elle
/// est visible.
struct BindingDecl<'a> {
    name: &'a ast::Identifier,
    scope: Span,
}

impl<'a> Collector<'a> {
    fn new() -> Self {
        Self {
            paths: Vec::new(),
            field_accesses: Vec::new(),
            struct_fields: Vec::new(),
        }
    }

    fn path(&mut self, path: &'a ast::Path) {
        self.paths.push(path);
    }

    fn ty(&mut self, ty: &'a Type) {
        match ty {
            Type::Path { path, type_args } => {
                self.path(path);
                for arg in type_args {
                    if let ast::TypeArg::Type(inner) = arg {
                        self.ty(inner);
                    }
                }
            }
            Type::Ref { inner, .. }
            | Type::RawPtr { inner, .. }
            | Type::Dyn {
                interface: inner, ..
            } => self.ty(inner),
            Type::Array { elem, .. } => self.ty(elem),
            Type::FnPtr { params, ret, .. } => {
                for param in params {
                    self.ty(param);
                }
                if let Some(ret) = ret {
                    self.ty(ret);
                }
            }
            _ => {}
        }
    }

    fn pattern(&mut self, pattern: &'a Pattern) {
        match pattern {
            Pattern::Path(path) => self.path(path),
            Pattern::TupleVariant { path, args, .. } => {
                self.path(path);
                for arg in args {
                    self.pattern(arg);
                }
            }
            Pattern::Struct { path, fields, .. } => {
                self.path(path);
                for field in fields {
                    self.pattern(&field.pattern);
                }
            }
            _ => {}
        }
    }

    fn block(&mut self, block: &'a ast::Block) {
        for statement in &block.statements {
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &'a Statement) {
        match &statement.kind {
            StatementKind::Let { ty, value, .. } => {
                if let Some(ty) = ty {
                    self.ty(ty);
                }
                self.expr(value);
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
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition);
                self.block(then_branch);
                if let Some(branch) = else_branch {
                    match branch {
                        ast::ElseBranch::Block(block) => self.block(block),
                        ast::ElseBranch::If(inner) => self.statement(inner),
                    }
                }
            }
            StatementKind::While { condition, body } => {
                self.expr(condition);
                self.block(body);
            }
            StatementKind::For {
                iterable,
                end,
                body,
                ..
            } => {
                self.expr(iterable);
                self.expr(end);
                self.block(body);
            }
            StatementKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for arm in arms {
                    self.pattern(&arm.pattern);
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    match &arm.body {
                        ast::MatchArmBody::Block(block) => self.block(block),
                        ast::MatchArmBody::Expr(expr) => self.expr(expr),
                    }
                }
            }
            StatementKind::UnsafeBlock(block) => self.block(block),
            StatementKind::Try { body, handlers } => {
                self.block(body);
                for handler in handlers {
                    if let Some(ty) = &handler.ty {
                        self.ty(ty);
                    }
                    self.block(&handler.body);
                }
            }
            StatementKind::Raise { value } | StatementKind::Expr(value) => self.expr(value),
            StatementKind::Break | StatementKind::Continue => {}
        }
    }

    fn expr(&mut self, expr: &'a Expr) {
        match &expr.kind {
            ExprKind::Path(path) => self.path(path),
            ExprKind::Call {
                callee,
                type_args,
                args,
            } => {
                // `base.m(..)` : le FieldAccess du calle est un appel de
                // méthode, pas un accès de champ
                if let ExprKind::FieldAccess { base, field } = &callee.kind {
                    self.field_accesses.push(FieldHit {
                        base,
                        field,
                        method_call: true,
                    });
                    self.expr(base);
                } else {
                    self.expr(callee);
                }
                for arg in type_args {
                    if let ast::TypeArg::Type(ty) = arg {
                        self.ty(ty);
                    }
                }
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::FieldAccess { base, field } => {
                self.field_accesses.push(FieldHit {
                    base,
                    field,
                    method_call: false,
                });
                self.expr(base);
            }
            ExprKind::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Try { expr, .. }
            | ExprKind::Await { expr, .. }
            | ExprKind::Unary { expr, .. }
            | ExprKind::Borrow { expr, .. } => self.expr(expr),
            ExprKind::Binary { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            ExprKind::Cast { expr, ty, .. } => {
                self.expr(expr);
                self.ty(ty);
            }
            ExprKind::StructLiteral { path, fields } => {
                self.path(path);
                for field in fields {
                    self.struct_fields.push(StructFieldHit {
                        path,
                        field: &field.name,
                    });
                    self.expr(&field.value);
                }
            }
            ExprKind::ArrayLiteral { elements } => {
                for element in elements {
                    self.expr(element);
                }
            }
            ExprKind::Paren(inner) => self.expr(inner),
            ExprKind::Literal(_) => {}
        }
    }

    fn type_params(&mut self, params: &'a [ast::TypeParam]) {
        for param in params {
            if let ast::TypeParam::Ident(_, bounds) = param {
                for bound in bounds {
                    self.ty(bound);
                }
            }
        }
    }

    fn function(&mut self, function: &'a FunctionDecl) {
        self.type_params(&function.type_params);
        for param in &function.params {
            if let ast::ParamKind::Named { ty, .. } = &param.kind {
                self.ty(ty);
            }
        }
        if let Some(ret) = &function.return_type {
            self.ty(ret);
        }
        if let Some(body) = &function.body {
            self.block(body);
        }
    }

    fn file(&mut self, file: &'a AstFile) {
        for item in &file.items {
            match item {
                TopLevelItem::Function(function) => self.function(function),
                TopLevelItem::Impl(imp) => {
                    self.type_params(&imp.type_params);
                    self.ty(&imp.ty);
                    if let Some(interface) = &imp.interface {
                        self.ty(interface);
                    }
                    for method in &imp.methods {
                        self.function(method);
                    }
                }
                TopLevelItem::Interface(decl) => {
                    self.type_params(&decl.type_params);
                    for method in &decl.methods {
                        self.function(method);
                    }
                }
                TopLevelItem::Struct(decl) => {
                    self.type_params(&decl.type_params);
                    for field in &decl.fields {
                        self.ty(&field.ty);
                    }
                }
                TopLevelItem::Enum(decl) => {
                    for variant in &decl.variants {
                        if let Some(fields) = &variant.fields {
                            for ty in fields {
                                self.ty(ty);
                            }
                        }
                    }
                }
                TopLevelItem::Mod(_) | TopLevelItem::Use(_) => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// liaisons locales
// ---------------------------------------------------------------------------

/// Toutes les liaisons déclarées dans `function`, avec le span du bloc
/// où chacune est visible (portée approximée : le bloc englobant).
fn collect_bindings<'a>(function: &'a FunctionDecl) -> Vec<BindingDecl<'a>> {
    let mut out = Vec::new();
    let body_scope = function
        .body
        .as_ref()
        .map_or(function.span, |body| body.span);
    for param in &function.params {
        if let ast::ParamKind::Named { name, .. } = &param.kind {
            out.push(BindingDecl {
                name,
                scope: body_scope,
            });
        }
    }
    if let Some(body) = &function.body {
        collect_block_bindings(body, body.span, &mut out);
    }
    out
}

fn collect_block_bindings<'a>(block: &'a ast::Block, scope: Span, out: &mut Vec<BindingDecl<'a>>) {
    for statement in &block.statements {
        collect_statement_bindings(statement, scope, out);
    }
}

fn collect_statement_bindings<'a>(
    statement: &'a Statement,
    scope: Span,
    out: &mut Vec<BindingDecl<'a>>,
) {
    match &statement.kind {
        StatementKind::Let { name, .. } => out.push(BindingDecl { name, scope }),
        StatementKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_block_bindings(then_branch, then_branch.span, out);
            if let Some(branch) = else_branch {
                match branch {
                    ast::ElseBranch::Block(inner) => collect_block_bindings(inner, inner.span, out),
                    ast::ElseBranch::If(inner) => collect_statement_bindings(inner, scope, out),
                }
            }
        }
        StatementKind::While { body, .. } => collect_block_bindings(body, body.span, out),
        StatementKind::For { name, body, .. } => {
            out.push(BindingDecl {
                name,
                scope: body.span,
            });
            collect_block_bindings(body, body.span, out);
        }
        StatementKind::Match { arms, .. } => {
            for arm in arms {
                collect_pattern_bindings(&arm.pattern, arm.span, out);
                if let ast::MatchArmBody::Block(inner) = &arm.body {
                    collect_block_bindings(inner, inner.span, out);
                }
            }
        }
        StatementKind::UnsafeBlock(inner) => collect_block_bindings(inner, inner.span, out),
        StatementKind::Try { body, handlers } => {
            collect_block_bindings(body, body.span, out);
            for handler in handlers {
                if let Some(binding) = &handler.binding {
                    out.push(BindingDecl {
                        name: binding,
                        scope: handler.body.span,
                    });
                }
                collect_block_bindings(&handler.body, handler.body.span, out);
            }
        }
        _ => {}
    }
}

fn collect_pattern_bindings<'a>(pattern: &'a Pattern, scope: Span, out: &mut Vec<BindingDecl<'a>>) {
    match pattern {
        Pattern::Binding { name } => out.push(BindingDecl { name, scope }),
        Pattern::TupleVariant { args, .. } => {
            for arg in args {
                collect_pattern_bindings(arg, scope, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for field in fields {
                collect_pattern_bindings(&field.pattern, scope, out);
            }
        }
        _ => {}
    }
}

/// La déclaration de `name` (nom renommé par `unique`, donc exact)
/// visible à `offset` : portée contenante, déclaration la plus proche
/// qui précède, portée la plus interne en cas d'égalité.
fn local_decl_at<'a>(
    function: &'a FunctionDecl,
    name: &str,
    offset: usize,
) -> Option<BindingDecl<'a>> {
    let mut best: Option<BindingDecl<'a>> = None;
    for decl in collect_bindings(function) {
        if decl.name.name != name
            || decl.name.span.start > offset
            || !(decl.scope.start <= offset && offset <= decl.scope.end)
        {
            continue;
        }
        let better = match &best {
            None => true,
            Some(current) => {
                let inner =
                    decl.scope.end - decl.scope.start < current.scope.end - current.scope.start;
                inner
                    || (decl.scope == current.scope
                        && decl.name.span.start > current.name.span.start)
            }
        };
        if better {
            best = Some(decl);
        }
    }
    best
}

// ---------------------------------------------------------------------------
// fonction englobante et clés de types
// ---------------------------------------------------------------------------

struct Enclosing<'a> {
    function: &'a FunctionDecl,
    env_key: String,
}

fn enclosing_function<'a>(file: &'a AstFile, offset: usize) -> Option<Enclosing<'a>> {
    for item in &file.items {
        match item {
            TopLevelItem::Function(function) => {
                if contains(function.span, offset) {
                    return Some(Enclosing {
                        function,
                        env_key: function.name.name.clone(),
                    });
                }
            }
            TopLevelItem::Impl(imp) => {
                for method in &imp.methods {
                    if contains(method.span, offset) {
                        return Some(Enclosing {
                            function: method,
                            env_key: format!(
                                "{}::{}",
                                impl_type_key(&imp.ty),
                                resolve::impl_method_slot(imp, &method.name.name)
                            ),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn contains(span: Span, offset: usize) -> bool {
    span.start <= offset && offset <= span.end
}

/// Clé de la table des méthodes pour le type d'un `impl` — même calcul
/// que `types::impl_type_name` (privé) : dernier segment du chemin, ou
/// nom primitif.
fn impl_type_key(ty: &Type) -> String {
    match ty {
        Type::Path { path, .. } => path
            .segments
            .last()
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        Type::SelfType { .. } => "Self".to_string(),
        Type::Int { .. }
        | Type::Float { .. }
        | Type::Bool { .. }
        | Type::Char { .. }
        | Type::String { .. }
        | Type::Str { .. } => owner_key(&types::ty_of(ty)),
        _ => String::new(),
    }
}

/// Équivalent de `types::method_owner_key` (privé).
fn owner_key(ty: &Ty) -> String {
    match ty {
        Ty::Adt { name, .. } => name.clone(),
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => owner_key(inner),
        Ty::Int { signed, bits } => format!("{}{bits}", if *signed { "i" } else { "u" }),
        Ty::Float { bits } => format!("f{bits}"),
        Ty::Bool => "bool".to_string(),
        Ty::Char => "char".to_string(),
        Ty::String => "string".to_string(),
        Ty::Str => "str".to_string(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------
// symboles
// ---------------------------------------------------------------------------

enum Symbol<'a> {
    Function(String, &'a resolve::FnSig),
    Struct(&'a resolve::StructInfo),
    Enum(&'a resolve::EnumInfo),
    Interface(&'a resolve::InterfaceInfo),
    /// `(type, slot, signature)`
    Method(String, String, &'a resolve::FnSig),
    /// `(enum, variante, payloads)`
    Variant(String, String, Vec<Ty>),
    /// champ de structure : `(type, nom, type du champ)`
    StructField(String, String, Ty),
}

/// Cherche `name` dans le programme : clé exacte (noms qualifiés ou
/// racine de module), puis suffixe `::name`, puis `Type::membre`.
fn lookup<'a>(program: &'a Program, name: &str) -> Vec<Symbol<'a>> {
    let mut out: Vec<Symbol<'a>> = Vec::new();

    if let Some(sig) = program.functions.get(name) {
        out.push(Symbol::Function(name.to_string(), sig));
    }
    if let Some(info) = program.structs.get(name) {
        out.push(Symbol::Struct(info));
    }
    if let Some(info) = program.enums.get(name) {
        out.push(Symbol::Enum(info));
    }
    if let Some(info) = program.interfaces.get(name) {
        out.push(Symbol::Interface(info));
    }
    if let Some((ty, member)) = name.rsplit_once("::") {
        if let Some(info) = program.enums.get(ty) {
            if let Some((_, payloads)) = info.variants.iter().find(|(v, _)| v == member) {
                out.push(Symbol::Variant(
                    ty.to_string(),
                    member.to_string(),
                    payloads.clone(),
                ));
            }
        }
        if let Some((slot, sig)) = program.lookup_method(ty, member) {
            out.push(Symbol::Method(ty.to_string(), slot.clone(), sig));
        }
        // slots de méthode d'interface (`m@Interface<…>`)
        for ((mty, slot), sig) in &program.methods {
            if mty == ty && resolve::plain_method_name(slot) == member {
                out.push(Symbol::Method(mty.clone(), slot.clone(), sig));
            }
        }
    }
    if !out.is_empty() {
        return out;
    }

    // suffixe : `abs` → `std::math::abs`
    let suffix = format!("::{name}");
    for (key, sig) in &program.functions {
        if key.ends_with(&suffix) {
            out.push(Symbol::Function(key.clone(), sig));
        }
    }
    for (key, info) in &program.structs {
        if key.ends_with(&suffix) {
            out.push(Symbol::Struct(info));
        }
    }
    for (key, info) in &program.enums {
        if key.ends_with(&suffix) {
            out.push(Symbol::Enum(info));
        }
    }
    for (key, info) in &program.interfaces {
        if key.ends_with(&suffix) {
            out.push(Symbol::Interface(info));
        }
    }
    for ((ty, slot), sig) in &program.methods {
        if resolve::plain_method_name(slot) == name {
            out.push(Symbol::Method(ty.clone(), slot.clone(), sig));
        }
    }

    // déduplique les méthodes (lookup_method + itération ci-dessus)
    let mut seen = HashSet::new();
    out.retain(|symbol| match symbol {
        Symbol::Method(ty, slot, _) => seen.insert((ty.clone(), slot.clone())),
        _ => true,
    });
    out
}

/// Signature lisible : `fn nom(&self, i64) -> bool`.
fn sig_string(name: &str, sig: &resolve::FnSig) -> String {
    let mut text = String::new();
    if sig.is_async {
        text.push_str("async ");
    }
    if sig.is_extern {
        text.push_str("extern ");
    }
    if sig.is_unsafe {
        text.push_str("unsafe ");
    }
    text.push_str("fn ");
    text.push_str(name);
    if !sig.type_params.is_empty() {
        text.push('<');
        text.push_str(&sig.type_params.join(", "));
        text.push('>');
    }
    text.push('(');
    let mut first = true;
    if let Some(mutable) = sig.self_ref {
        text.push_str(if mutable { "&mut self" } else { "&self" });
        first = false;
    }
    for param in &sig.params {
        if !first {
            text.push_str(", ");
        }
        first = false;
        text.push_str(&param.display());
    }
    text.push(')');
    if !sig.ret.is_void() {
        text.push_str(" -> ");
        text.push_str(&sig.ret.display());
    }
    text
}

fn hover_text(symbol: &Symbol) -> String {
    match symbol {
        Symbol::Function(name, sig) => sig_string(name, sig),
        Symbol::Struct(info) => {
            let mut text = format!("struct {}", info.name);
            if !info.type_params.is_empty() {
                text.push('<');
                text.push_str(&info.type_params.join(", "));
                text.push('>');
            }
            if !info.fields.is_empty() {
                text.push_str(" {\n");
                for (name, ty) in &info.fields {
                    text.push_str(&format!("  {name}: {},\n", ty.display()));
                }
                text.push('}');
            }
            text
        }
        Symbol::Enum(info) => {
            let mut text = format!("enum {}", info.name);
            if !info.type_params.is_empty() {
                text.push('<');
                text.push_str(&info.type_params.join(", "));
                text.push('>');
            }
            text.push_str(" {\n");
            for (index, (variant, payloads)) in info.variants.iter().enumerate() {
                if index > 0 {
                    text.push_str(",\n");
                }
                text.push_str(&format!("  {variant}"));
                if !payloads.is_empty() {
                    text.push('(');
                    text.push_str(
                        &payloads
                            .iter()
                            .map(Ty::display)
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    text.push(')');
                }
            }
            text.push_str("\n}");
            text
        }
        Symbol::Interface(info) => {
            let mut text = format!("interface {}", info.name);
            if !info.type_params.is_empty() {
                text.push('<');
                text.push_str(&info.type_params.join(", "));
                text.push('>');
            }
            text.push_str(" {\n");
            for (index, (name, sig, _)) in info.methods.iter().enumerate() {
                if index > 0 {
                    text.push('\n');
                }
                text.push_str(&format!("  {}", sig_string(name, sig)));
            }
            text.push_str("\n}");
            text
        }
        Symbol::Method(ty, slot, sig) => {
            let plain = resolve::plain_method_name(slot);
            format!("{ty} — {}", sig_string(plain, sig))
        }
        Symbol::Variant(en, var, payloads) => {
            if payloads.is_empty() {
                format!("{en}::{var}")
            } else {
                format!(
                    "{en}::{var}({})",
                    payloads
                        .iter()
                        .map(Ty::display)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Symbol::StructField(owner, name, ty) => format!("{owner}.{name}: {}", ty.display()),
    }
}

// ---------------------------------------------------------------------------
// localisation de la référence sous le curseur
// ---------------------------------------------------------------------------

enum Reference<'a> {
    /// segment de chemin : index du segment sous le curseur
    Path { path: &'a ast::Path, segment: usize },
    /// `base.champ` ou `base.m(..)`
    Field {
        base: &'a Expr,
        name: &'a ast::Identifier,
        method_call: bool,
    },
    /// `Nom { champ: … }`
    StructLitField {
        path: &'a ast::Path,
        name: &'a ast::Identifier,
    },
}

fn span_contains(span: Span, offset: usize) -> bool {
    span.start <= offset && offset <= span.end
}

fn reference_at<'a>(collector: &Collector<'a>, offset: usize) -> Option<Reference<'a>> {
    for path in &collector.paths {
        for (index, segment) in path.segments.iter().enumerate() {
            if span_contains(segment.span, offset) {
                return Some(Reference::Path {
                    path,
                    segment: index,
                });
            }
        }
    }
    for hit in &collector.field_accesses {
        if span_contains(hit.field.span, offset) {
            return Some(Reference::Field {
                base: hit.base,
                name: hit.field,
                method_call: hit.method_call,
            });
        }
    }
    for hit in &collector.struct_fields {
        if span_contains(hit.field.span, offset) {
            return Some(Reference::StructLitField {
                path: hit.path,
                name: hit.field,
            });
        }
    }
    None
}

// ---------------------------------------------------------------------------
// contexte
// ---------------------------------------------------------------------------

struct Ctx<'a> {
    file: &'a ProjectFile,
    analysis: &'a Analysis,
    collector: Collector<'a>,
    offset: usize,
}

impl<'a> Ctx<'a> {
    fn program(&self) -> &'a Program {
        self.analysis.program.as_ref().unwrap()
    }

    fn env(&self) -> &'a TypeEnv {
        self.analysis.env.as_ref().unwrap()
    }

    fn project(&self) -> &'a LoadedProject {
        self.analysis.project.as_ref().unwrap()
    }
}

fn make_ctx<'a>(
    file: &'a ProjectFile,
    analysis: &'a Analysis,
    position: Position,
    encoding: PositionEncoding,
) -> Option<Ctx<'a>> {
    let offset = lsp::offset_of(file.source.text(), position, encoding)?;
    let mut collector = Collector::new();
    collector.file(&file.ast);
    Some(Ctx {
        file,
        analysis,
        collector,
        offset,
    })
}

enum Resolved<'a> {
    Local {
        name: String,
        ty: Ty,
        decl: Option<BindingDecl<'a>>,
    },
    Symbols(Vec<Symbol<'a>>),
}

/// Type d'un receveur simple (`x`, `self`) via le TypeEnv de la fonction
/// englobante.
fn receiver_ty(cx: &Ctx, enclosing: Option<&Enclosing>, base: &Expr) -> Option<Ty> {
    let ExprKind::Path(path) = &base.kind else {
        return None;
    };
    let name = &path.segments.first()?.name;
    let enclosing = enclosing?;
    let bindings = cx.env().get(&enclosing.env_key)?;
    if let Some(ty) = bindings.get(name) {
        return Some(ty.clone());
    }
    let display = strip_marks(name);
    bindings
        .iter()
        .find(|(key, _)| strip_marks(key) == display)
        .map(|(_, ty)| ty.clone())
}

fn resolve_reference<'a>(cx: &Ctx<'a>, reference: Reference<'a>) -> Option<Resolved<'a>> {
    let enclosing = enclosing_function(&cx.file.ast, cx.offset);
    match reference {
        Reference::Path { path, segment } => {
            let segment_name = &path.segments[segment].name;
            // liaisons locales : nom simple présent dans le TypeEnv de la
            // fonction englobante (renommage `unique` déjà appliqué)
            if !segment_name.contains("::") {
                if let Some(enclosing) = &enclosing {
                    if let Some(bindings) = cx.env().get(&enclosing.env_key) {
                        if let Some(ty) = bindings.get(segment_name) {
                            let decl = local_decl_at(enclosing.function, segment_name, cx.offset);
                            return Some(Resolved::Local {
                                name: strip_marks(segment_name),
                                ty: ty.clone(),
                                decl,
                            });
                        }
                    }
                }
            }
            // `base.membre` à deux segments : appel de méthode si le
            // premier segment est une liaison locale (`v.push(..)`,
            // `self.m(..)`), sinon `Type::membre` ou `Enum::Variante`
            if path.segments.len() == 2 && segment == 1 {
                let receiver_name = &path.segments[0].name;
                if !receiver_name.contains("::") {
                    if let Some(enclosing) = &enclosing {
                        if let Some(bindings) = cx.env().get(&enclosing.env_key) {
                            if let Some(ty) = bindings.get(receiver_name) {
                                let owner = owner_key(ty);
                                if !owner.is_empty() {
                                    let plain = path.segments[1].name.clone();
                                    let symbols: Vec<Symbol> = cx
                                        .program()
                                        .method_slots(&owner, &plain)
                                        .iter()
                                        .filter_map(|slot| {
                                            cx.program()
                                                .methods
                                                .get(&(owner.clone(), slot.clone()))
                                                .map(|sig| {
                                                    Symbol::Method(owner.clone(), slot.clone(), sig)
                                                })
                                        })
                                        .collect();
                                    if !symbols.is_empty() {
                                        return Some(Resolved::Symbols(symbols));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // nom à résoudre : segment seul, jointure des segments
            // jusqu'au curseur, ou `Type::membre` complet
            let joined_storage;
            let lookup_name: &str = if path.segments.len() == 2 && segment == 1 {
                joined_storage = format!("{}::{}", path.segments[0].name, path.segments[1].name);
                &joined_storage
            } else if path.segments.len() == 1 {
                segment_name
            } else {
                joined_storage = path.segments[..=segment]
                    .iter()
                    .map(|s| s.name.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                &joined_storage
            };
            let symbols = lookup(cx.program(), lookup_name);
            if symbols.is_empty() {
                return None;
            }
            Some(Resolved::Symbols(symbols))
        }
        Reference::Field {
            base,
            name,
            method_call,
        } => {
            let ty = receiver_ty(cx, enclosing.as_ref(), base)?;
            let key = owner_key(&ty);
            if key.is_empty() {
                return None;
            }
            if method_call {
                let plain = resolve::plain_method_name(&name.name);
                let symbols: Vec<Symbol> = cx
                    .program()
                    .method_slots(&key, plain)
                    .iter()
                    .filter_map(|slot| {
                        cx.program()
                            .methods
                            .get(&(key.clone(), slot.clone()))
                            .map(|sig| Symbol::Method(key.clone(), slot.clone(), sig))
                    })
                    .collect();
                if symbols.is_empty() {
                    return None;
                }
                return Some(Resolved::Symbols(symbols));
            }
            // accès champ : structures seules
            let peeled = peel_refs(&ty);
            if let Ty::Adt { name: adt, .. } = peeled {
                if let Some(info) = cx.program().structs.get(adt) {
                    if let Some((_, fty)) = info.fields.iter().find(|(n, _)| n == &name.name) {
                        return Some(Resolved::Symbols(vec![Symbol::StructField(
                            adt.clone(),
                            name.name.clone(),
                            fty.clone(),
                        )]));
                    }
                }
            }
            None
        }
        Reference::StructLitField { path, name } => {
            let ty_name = path
                .segments
                .last()
                .map(|s| s.name.clone())
                .unwrap_or_default();
            for symbol in lookup(cx.program(), &ty_name) {
                if let Symbol::Struct(info) = symbol {
                    if let Some((_, fty)) = info.fields.iter().find(|(n, _)| n == &name.name) {
                        return Some(Resolved::Symbols(vec![Symbol::StructField(
                            info.name.clone(),
                            name.name.clone(),
                            fty.clone(),
                        )]));
                    }
                }
            }
            None
        }
    }
}

fn peel_refs(ty: &Ty) -> &Ty {
    match ty {
        Ty::Ref { inner, .. } | Ty::RawPtr { inner, .. } => peel_refs(inner),
        _ => ty,
    }
}

// ---------------------------------------------------------------------------
// handlers LSP
// ---------------------------------------------------------------------------

/// `textDocument/hover` → `Hover | null`.
pub fn hover(
    file: &ProjectFile,
    analysis: &Analysis,
    position: Position,
    encoding: PositionEncoding,
) -> Option<Json> {
    let cx = make_ctx(file, analysis, position, encoding)?;
    if analysis.program.is_none() || analysis.env.is_none() {
        return None;
    }
    let reference = reference_at(&cx.collector, cx.offset)?;
    let resolved = resolve_reference(&cx, reference)?;
    let contents = match resolved {
        Resolved::Local { name, ty, .. } => format!("{name}: {}", ty.display()),
        Resolved::Symbols(symbols) => hover_text(symbols.first()?),
    };
    Some(json::object(vec![(
        "contents",
        json::object(vec![
            ("kind", json::string("markdown")),
            ("value", json::string(contents)),
        ]),
    )]))
}

/// `textDocument/definition` → `Location[] | null`.
pub fn definition(
    file: &ProjectFile,
    analysis: &Analysis,
    position: Position,
    encoding: PositionEncoding,
) -> Option<Json> {
    let cx = make_ctx(file, analysis, position, encoding)?;
    if analysis.program.is_none() || analysis.env.is_none() {
        return None;
    }
    let reference = reference_at(&cx.collector, cx.offset)?;
    let resolved = resolve_reference(&cx, reference)?;
    let locations = match resolved {
        Resolved::Local { decl, .. } => {
            let decl = decl?;
            vec![location_json(file, decl.name.span, encoding)]
        }
        Resolved::Symbols(symbols) => find_definitions(&cx, &symbols, encoding),
    };
    if locations.is_empty() {
        return None;
    }
    Some(Json::Array(locations))
}

fn location_json(file: &ProjectFile, span: Span, encoding: PositionEncoding) -> Json {
    let range = lsp::range_of(&file.source, span, encoding).unwrap_or(Range {
        start: Position {
            line: 0,
            character: 0,
        },
        end: Position {
            line: 0,
            character: 0,
        },
    });
    json::object(vec![
        ("uri", json::string(lsp::path_to_uri(file.source.path()))),
        ("range", lsp::range_json(range)),
    ])
}

/// Retrouve les spans de déclaration des symboles dans tous les
/// fichiers du projet.
fn find_definitions(cx: &Ctx, symbols: &[Symbol], encoding: PositionEncoding) -> Vec<Json> {
    let project = cx.project();
    let mut out: Vec<Json> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    macro_rules! push_location {
        ($file:expr, $span:expr) => {{
            let json = location_json($file, $span, encoding);
            let key = json::write(&json);
            if seen.insert(key) {
                out.push(json);
            }
        }};
    }
    for symbol in symbols {
        match symbol {
            Symbol::Function(name, _) => {
                for file in &project.files {
                    for item in &file.ast.items {
                        if let TopLevelItem::Function(f) = item {
                            if &f.name.name == name {
                                push_location!(file, f.name.span);
                            }
                        }
                    }
                }
            }
            Symbol::Struct(info) => {
                for file in &project.files {
                    for item in &file.ast.items {
                        if let TopLevelItem::Struct(s) = item {
                            if s.name.name == info.name {
                                push_location!(file, s.name.span);
                            }
                        }
                    }
                }
            }
            Symbol::Enum(info) => {
                for file in &project.files {
                    for item in &file.ast.items {
                        if let TopLevelItem::Enum(e) = item {
                            if e.name.name == info.name {
                                push_location!(file, e.name.span);
                            }
                        }
                    }
                }
            }
            Symbol::Interface(info) => {
                for file in &project.files {
                    for item in &file.ast.items {
                        if let TopLevelItem::Interface(i) = item {
                            if i.name.name == info.name {
                                push_location!(file, i.name.span);
                            }
                        }
                    }
                }
            }
            Symbol::Variant(en, var, _) => {
                for file in &project.files {
                    for item in &file.ast.items {
                        if let TopLevelItem::Enum(e) = item {
                            if &e.name.name == en {
                                for variant in &e.variants {
                                    if variant.name.name == *var {
                                        push_location!(file, variant.name.span);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Symbol::Method(ty, slot, _) => {
                let plain = resolve::plain_method_name(slot);
                for file in &project.files {
                    for item in &file.ast.items {
                        let TopLevelItem::Impl(imp) = item else {
                            continue;
                        };
                        if impl_type_key(&imp.ty) != *ty {
                            continue;
                        }
                        for method in &imp.methods {
                            if method.name.name == plain {
                                push_location!(file, method.name.span);
                            }
                        }
                    }
                }
            }
            Symbol::StructField(owner, name, _) => {
                for file in &project.files {
                    for item in &file.ast.items {
                        if let TopLevelItem::Struct(s) = item {
                            if &s.name.name == owner {
                                for field in &s.fields {
                                    if field.name.name == *name {
                                        push_location!(file, field.name.span);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// complétion
// ---------------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "bool",
    "break",
    "char",
    "const",
    "continue",
    "dyn",
    "else",
    "enum",
    "except",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "interface",
    "let",
    "match",
    "mod",
    "mut",
    "raise",
    "return",
    "self",
    "static",
    "struct",
    "true",
    "try",
    "type",
    "unsafe",
    "use",
    "void",
    "while",
    "where",
];

fn completion_item(
    label: &str,
    kind: u32,
    detail: Option<String>,
    sort: &str,
    replace: Option<Range>,
    encoding: PositionEncoding,
) -> Json {
    let mut item = json::object(vec![
        ("label", json::string(label)),
        ("kind", Json::Number(kind.to_string())),
        ("sortText", json::string(sort)),
    ]);
    if let Some(detail) = detail {
        item.set("detail", json::string(detail));
    }
    if let Some(range) = replace {
        item.set(
            "textEdit",
            json::object(vec![
                ("range", lsp::range_json(range)),
                ("newText", json::string(label)),
            ]),
        );
        let _ = encoding;
    }
    item
}

/// `textDocument/completion` → `CompletionList`.
pub fn completion(
    file: &ProjectFile,
    analysis: &Analysis,
    position: Position,
    encoding: PositionEncoding,
) -> Option<Json> {
    let offset = lsp::offset_of(file.source.text(), position, encoding)?;
    let text = file.source.text();
    let bytes = text.as_bytes();

    // mot en cours : identifiants NOVA (+ `:` pour les chemins `a::b`)
    let mut word_start = offset;
    while word_start > 0 {
        let b = bytes[word_start - 1];
        if b.is_ascii_alphanumeric() || b == b'_' || b == b':' {
            word_start -= 1;
        } else {
            break;
        }
    }
    let word = &text[word_start..offset];

    // décompose le contexte : `recv.` / `Type::` / `a:b` (ponctuation)
    // ou mot global
    enum Mode<'w> {
        /// `recv.membre` (point simple)
        Dot {
            receiver: &'w str,
            prefix: &'w str,
            prefix_start: usize,
        },
        /// `Type::membre` ou `module::symbole` (double deux-points)
        Colon {
            receiver: &'w str,
            prefix: &'w str,
            prefix_start: usize,
        },
        /// mot global ; `prefix_start` = début du préfixe à remplacer
        Global {
            prefix: &'w str,
            prefix_start: usize,
        },
    }

    let mode = if let Some(idx) = word.rfind("::") {
        Mode::Colon {
            receiver: &word[..idx],
            prefix: &word[idx + 2..],
            prefix_start: offset - (word.len() - idx - 2),
        }
    } else if let Some(idx) = word.rfind(':') {
        // `x:i64` : le `:` seul n'est pas un séparateur de chemin
        Mode::Global {
            prefix: &word[idx + 1..],
            prefix_start: offset - (word.len() - idx - 1),
        }
    } else {
        let before = word_start.checked_sub(1).map(|i| bytes[i]);
        if before == Some(b'.') {
            // receveur : mot juste avant le point
            let mut receiver_start = word_start - 1;
            while receiver_start > 0 {
                let b = bytes[receiver_start - 1];
                if b.is_ascii_alphanumeric() || b == b'_' {
                    receiver_start -= 1;
                } else {
                    break;
                }
            }
            Mode::Dot {
                receiver: text[receiver_start..word_start - 1].trim(),
                prefix: word,
                prefix_start: word_start,
            }
        } else {
            Mode::Global {
                prefix: word,
                prefix_start: word_start,
            }
        }
    };

    let prefix_start = match &mode {
        Mode::Dot { prefix_start, .. }
        | Mode::Colon { prefix_start, .. }
        | Mode::Global { prefix_start, .. } => *prefix_start,
    };
    let replace = lsp::position_of(&file.source, offset, encoding)
        .zip(lsp::position_of(&file.source, prefix_start, encoding))
        .map(|(end, start)| Range { start, end });

    let mut items: Vec<Json> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut filter_prefix: Option<String> = None;
    let mut push = |item: Json, key: &str| {
        if seen.insert(key.to_string()) {
            items.push(item);
        }
    };

    let enclosing = enclosing_function(&file.ast, offset);

    match mode {
        Mode::Dot {
            receiver, prefix, ..
        } => {
            dot_items(
                analysis,
                enclosing.as_ref(),
                receiver,
                prefix,
                replace,
                encoding,
                &mut push,
            );
        }
        Mode::Colon {
            receiver, prefix, ..
        } => {
            colon_items(analysis, receiver, prefix, replace, encoding, &mut push);
        }
        Mode::Global { prefix, .. } => {
            filter_prefix = Some(prefix.to_string());
            // liaisons locales visibles
            if let Some(enclosing) = &enclosing {
                if let Some(bindings) = analysis
                    .env
                    .as_ref()
                    .and_then(|env| env.get(&enclosing.env_key))
                {
                    for decl in collect_bindings(enclosing.function) {
                        if decl.name.span.start > offset
                            || !(decl.scope.start <= offset && offset <= decl.scope.end)
                        {
                            continue;
                        }
                        let label = strip_marks(&decl.name.name);
                        if let Some(ty) = bindings.get(&decl.name.name) {
                            push(
                                completion_item(
                                    &label,
                                    KIND_VARIABLE,
                                    Some(ty.display()),
                                    "1",
                                    replace,
                                    encoding,
                                ),
                                &label,
                            );
                        }
                    }
                }
            }
            if let Some(program) = &analysis.program {
                for (name, sig) in &program.functions {
                    push(
                        completion_item(
                            name,
                            KIND_FUNCTION,
                            Some(sig_string(name, sig)),
                            "2",
                            replace,
                            encoding,
                        ),
                        name,
                    );
                }
                for (name, info) in &program.structs {
                    let detail = format!("struct {}", info.name);
                    push(
                        completion_item(name, KIND_STRUCT, Some(detail), "2", replace, encoding),
                        name,
                    );
                }
                for (name, info) in &program.enums {
                    let detail = format!("enum {}", info.name);
                    push(
                        completion_item(name, KIND_ENUM, Some(detail), "2", replace, encoding),
                        name,
                    );
                }
                for (name, info) in &program.interfaces {
                    let detail = format!("interface {}", info.name);
                    push(
                        completion_item(name, KIND_INTERFACE, Some(detail), "2", replace, encoding),
                        name,
                    );
                }
                // modules de premier niveau (`std`, …)
                let mut modules: HashSet<String> = HashSet::new();
                for file in &analysis.project.as_ref()?.files {
                    if let Some(first) = file.module_path.first() {
                        modules.insert(first.clone());
                    }
                }
                for module in modules {
                    push(
                        completion_item(&module, KIND_MODULE, None, "2", replace, encoding),
                        &module,
                    );
                }
            }
            for kw in KEYWORDS {
                push(
                    completion_item(kw, KIND_KEYWORD, None, "3", replace, encoding),
                    kw,
                );
            }
        }
    }

    // filtre par préfixe en mode global (le client filtre aussi)
    if let Some(prefix) = filter_prefix {
        if !prefix.is_empty() {
            items.retain(|item| {
                item.get("label")
                    .and_then(Json::as_str)
                    .map(|label| label.contains(&prefix))
                    .unwrap_or(true)
            });
        }
    }

    Some(json::object(vec![
        ("isIncomplete", Json::Bool(false)),
        ("items", Json::Array(items)),
    ]))
}

/// `recv.` : champs et méthodes du type du receveur.
fn dot_items(
    analysis: &Analysis,
    enclosing: Option<&Enclosing>,
    receiver: &str,
    prefix: &str,
    replace: Option<Range>,
    encoding: PositionEncoding,
    push: &mut dyn FnMut(Json, &str),
) {
    if receiver.is_empty() {
        return;
    }
    let Some(program) = &analysis.program else {
        return;
    };
    // type du receveur via le TypeEnv
    let mut ty: Option<Ty> = None;
    if let (Some(env), Some(enclosing)) = (&analysis.env, enclosing) {
        if let Some(bindings) = env.get(&enclosing.env_key) {
            for (key, candidate) in bindings {
                if strip_marks(key) == receiver || key == receiver {
                    ty = Some(candidate.clone());
                    break;
                }
            }
        }
    }
    let Some(ty) = ty else { return };
    let owner = owner_key(&ty);
    if owner.is_empty() {
        return;
    }
    member_items(program, &owner, false, prefix, replace, encoding, push);
}

/// `Type::` / `module::` : méthodes associées et variantes du type, ou
/// symboles et sous-modules du module.
fn colon_items(
    analysis: &Analysis,
    receiver: &str,
    prefix: &str,
    replace: Option<Range>,
    encoding: PositionEncoding,
    push: &mut dyn FnMut(Json, &str),
) {
    let Some(program) = &analysis.program else {
        return;
    };
    // `a::b::Type` : le type est le dernier segment ; `Vec` : lui-même
    let last = receiver.rsplit("::").next().unwrap_or(receiver);
    if let Some(owner) =
        resolve_type_key(program, receiver).or_else(|| resolve_type_key(program, last))
    {
        member_items(program, &owner, true, prefix, replace, encoding, push);
        return;
    }
    // module : symboles dont la clé commence par `receiver::` ; un
    // reste contenant `::` désigne un sous-module
    let module_prefix = format!("{receiver}::");
    let mut candidates: Vec<(String, u32, Option<String>)> = Vec::new();
    let mut submodules: HashSet<String> = HashSet::new();
    let mut consider = |key: &str, kind: u32, detail: Option<String>| {
        let Some(rest) = key.strip_prefix(&module_prefix) else {
            return;
        };
        if rest.is_empty() {
            return;
        }
        match rest.split_once("::") {
            Some((first, _)) => {
                submodules.insert(first.to_string());
            }
            None => candidates.push((rest.to_string(), kind, detail)),
        }
    };
    for (key, sig) in &program.functions {
        let leaf = key.rsplit("::").next().unwrap_or(key);
        consider(key, KIND_FUNCTION, Some(sig_string(leaf, sig)));
    }
    for (key, info) in &program.structs {
        consider(key, KIND_STRUCT, Some(format!("struct {}", info.name)));
    }
    for (key, info) in &program.enums {
        consider(key, KIND_ENUM, Some(format!("enum {}", info.name)));
    }
    for (key, info) in &program.interfaces {
        consider(
            key,
            KIND_INTERFACE,
            Some(format!("interface {}", info.name)),
        );
    }
    for (label, kind, detail) in candidates {
        if !prefix.is_empty() && !label.starts_with(prefix) {
            continue;
        }
        push(
            completion_item(&label, kind, detail, "1", replace, encoding),
            &label,
        );
    }
    for sub in submodules {
        if !prefix.is_empty() && !sub.starts_with(prefix) {
            continue;
        }
        push(
            completion_item(&sub, KIND_MODULE, None, "1", replace, encoding),
            &sub,
        );
    }
}

/// Champs + méthodes (éventuellement statiques seules) d'un type.
fn member_items(
    program: &Program,
    owner: &str,
    static_only: bool,
    prefix: &str,
    replace: Option<Range>,
    encoding: PositionEncoding,
    push: &mut dyn FnMut(Json, &str),
) {
    // champs si structure
    if let Some(info) = program.structs.get(owner) {
        for (name, fty) in &info.fields {
            if !prefix.is_empty() && !name.starts_with(prefix) {
                continue;
            }
            push(
                completion_item(
                    name,
                    KIND_FIELD,
                    Some(fty.display()),
                    "1",
                    replace,
                    encoding,
                ),
                name,
            );
        }
    }
    // méthodes
    let mut methods: Vec<(String, &resolve::FnSig)> = Vec::new();
    for ((mty, slot), sig) in &program.methods {
        if mty == owner {
            methods.push((slot.clone(), sig));
        }
    }
    methods.sort_by(|a, b| a.0.cmp(&b.0));
    methods.dedup_by(|a, b| a.0 == b.0);
    for (slot, sig) in methods {
        if static_only && !sig.is_static {
            continue;
        }
        let plain = resolve::plain_method_name(&slot).to_string();
        if !prefix.is_empty() && !plain.starts_with(prefix) {
            continue;
        }
        push(
            completion_item(
                &plain,
                KIND_METHOD,
                Some(sig_string(&plain, sig)),
                "1",
                replace,
                encoding,
            ),
            &plain,
        );
    }
    // variantes si enum
    if let Some(info) = program.enums.get(owner) {
        for (variant, payloads) in &info.variants {
            let plain = variant.clone();
            if !prefix.is_empty() && !plain.starts_with(prefix) {
                continue;
            }
            let detail = if payloads.is_empty() {
                format!("{owner}::{variant}")
            } else {
                format!(
                    "{owner}::{variant}({})",
                    payloads
                        .iter()
                        .map(Ty::display)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            push(
                completion_item(
                    &plain,
                    KIND_ENUM_MEMBER,
                    Some(detail),
                    "1",
                    replace,
                    encoding,
                ),
                &plain,
            );
        }
    }
}

/// `Vec` → `std::collections::vec::Vec` : clé exacte puis suffixe.
fn resolve_type_key(program: &Program, name: &str) -> Option<String> {
    if program.structs.contains_key(name)
        || program.enums.contains_key(name)
        || program.interfaces.contains_key(name)
    {
        return Some(name.to_string());
    }
    let suffix = format!("::{name}");
    program
        .structs
        .keys()
        .chain(program.enums.keys())
        .chain(program.interfaces.keys())
        .find(|key| key.ends_with(&suffix))
        .cloned()
}
