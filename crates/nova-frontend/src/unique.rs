//! Noms de liaisons uniques par fonction.
//!
//! Le `TypeEnv`, l'analyse d'ownership et le codegen indexent les liaisons
//! d'une fonction **par nom** : deux liaisons de même nom (un `let x` masqué,
//! la même variable de motif dans deux bras de `match`, `list` réutilisé dans
//! deux blocs) se confondaient — la dernière déclaration gagnait, avec des
//! types faux à la clé. Cette passe, appelée en fin de `parser::parse`,
//! renomme chaque déclaration redondante (`x`, puis `x·2`, `x·3`…) et résout
//! chaque usage vers la déclaration visible. Elle ne touche ni les champs, ni
//! les noms de méthodes, ni les chemins qui ne désignent pas une liaison.
//!
//! Le suffixe `·N` n'est jamais écrit par l'utilisateur (`·` n'est pas un
//! caractère d'identifiant) ; `diagnostic` le retire des messages.

use std::collections::HashMap;

use crate::ast::{
    AstFile, Block, ElseBranch, Expr, ExprKind, FunctionDecl, Identifier, MatchArmBody, ParamKind,
    Pattern, Statement, StatementKind, TopLevelItem,
};

/// Séparateur entre le nom d'origine et le numéro de déclaration.
pub const MARK: char = '·';

/// Retire les suffixes `·N` d'un texte destiné à l'utilisateur.
pub fn strip_marks(text: &str) -> String {
    if !text.contains(MARK) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == MARK && chars.peek().is_some_and(|d| d.is_ascii_digit()) {
            while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Noms (après renommage) de toutes les liaisons déclarées dans une
/// fonction : paramètres, `let`, variables de `for`, de motif et de
/// gestionnaire. Sert à ne pas confondre une variable avec une fonction de
/// même nom lors de la résolution des chemins.
pub fn declared_names(function: &FunctionDecl) -> std::collections::HashSet<String> {
    fn pattern(p: &Pattern, out: &mut std::collections::HashSet<String>) {
        match p {
            Pattern::Binding { name } if !name.name.starts_with(|c: char| c.is_uppercase()) => {
                out.insert(name.name.clone());
            }
            Pattern::TupleVariant { args, .. } => args.iter().for_each(|a| pattern(a, out)),
            Pattern::Struct { fields, .. } => fields.iter().for_each(|f| pattern(&f.pattern, out)),
            _ => {}
        }
    }
    fn block(b: &Block, out: &mut std::collections::HashSet<String>) {
        for statement in &b.statements {
            stmt(statement, out);
        }
    }
    fn stmt(s: &Statement, out: &mut std::collections::HashSet<String>) {
        match &s.kind {
            StatementKind::Let { name, .. } => {
                out.insert(name.name.clone());
            }
            StatementKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                block(then_branch, out);
                match else_branch {
                    Some(ElseBranch::Block(b)) => block(b, out),
                    Some(ElseBranch::If(nested)) => stmt(nested, out),
                    None => {}
                }
            }
            StatementKind::While { body, .. } => block(body, out),
            StatementKind::For { name, body, .. } => {
                out.insert(name.name.clone());
                block(body, out);
            }
            StatementKind::Match { arms, .. } => {
                for arm in arms {
                    pattern(&arm.pattern, out);
                    if let MatchArmBody::Block(b) = &arm.body {
                        block(b, out);
                    }
                }
            }
            StatementKind::UnsafeBlock(b) => block(b, out),
            StatementKind::Try { body, handlers } => {
                block(body, out);
                for handler in handlers {
                    if let Some(binding) = &handler.binding {
                        out.insert(binding.name.clone());
                    }
                    block(&handler.body, out);
                }
            }
            _ => {}
        }
    }
    let mut out = std::collections::HashSet::new();
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(_) => {
                out.insert("self".to_string());
            }
            ParamKind::Named { name, .. } => {
                out.insert(name.name.clone());
            }
        }
    }
    if let Some(body) = &function.body {
        block(body, &mut out);
    }
    out
}

pub fn uniquify_file(file: &mut AstFile) {
    for item in &mut file.items {
        match item {
            TopLevelItem::Function(function) => uniquify_function(function),
            TopLevelItem::Impl(implementation) => {
                for method in &mut implementation.methods {
                    uniquify_function(method);
                }
            }
            _ => {}
        }
    }
}

fn uniquify_function(function: &mut FunctionDecl) {
    let mut renamer = Renamer {
        scopes: vec![HashMap::new()],
        declared: HashMap::new(),
    };
    for param in &mut function.params {
        match &mut param.kind {
            ParamKind::Receiver(_) => {
                renamer.declare_name("self");
            }
            ParamKind::Named { name, .. } => renamer.declare(name),
        }
    }
    if let Some(body) = &mut function.body {
        renamer.block(body);
    }
}

struct Renamer {
    /// nom d'origine → nom unique, un niveau par portée lexicale
    scopes: Vec<HashMap<String, String>>,
    /// nombre de déclarations déjà vues par nom d'origine
    declared: HashMap<String, usize>,
}

impl Renamer {
    fn declare_name(&mut self, original: &str) -> String {
        let count = self.declared.entry(original.to_string()).or_insert(0);
        *count += 1;
        let unique = if *count == 1 {
            original.to_string()
        } else {
            format!("{original}{MARK}{count}")
        };
        self.scopes
            .last_mut()
            .expect("portée courante")
            .insert(original.to_string(), unique.clone());
        unique
    }

    fn declare(&mut self, name: &mut Identifier) {
        name.name = self.declare_name(&name.name.clone());
    }

    fn resolve(&self, original: &str) -> Option<&String> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(original))
    }

    fn scoped(&mut self, f: impl FnOnce(&mut Self)) {
        self.scopes.push(HashMap::new());
        f(self);
        self.scopes.pop();
    }

    fn block(&mut self, block: &mut Block) {
        self.scoped(|this| {
            for statement in &mut block.statements {
                this.statement(statement);
            }
        });
    }

    fn statement(&mut self, statement: &mut Statement) {
        match &mut statement.kind {
            StatementKind::Let { name, value, .. } => {
                // l'initialiseur voit la liaison précédente de même nom
                self.expr(value);
                self.declare(name);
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
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(nested)) => self.statement(nested),
                    None => {}
                }
            }
            StatementKind::While { condition, body } => {
                self.expr(condition);
                self.block(body);
            }
            StatementKind::For {
                name,
                iterable,
                end,
                body,
            } => {
                self.expr(iterable);
                self.expr(end);
                self.scoped(|this| {
                    this.declare(name);
                    this.block(body);
                });
            }
            StatementKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for arm in arms {
                    self.scoped(|this| {
                        this.pattern(&mut arm.pattern);
                        if let Some(guard) = &mut arm.guard {
                            this.expr(guard);
                        }
                        match &mut arm.body {
                            MatchArmBody::Block(block) => this.block(block),
                            MatchArmBody::Expr(expr) => this.expr(expr),
                        }
                    });
                }
            }
            StatementKind::UnsafeBlock(block) => self.block(block),
            StatementKind::Try { body, handlers } => {
                self.block(body);
                for handler in handlers {
                    self.scoped(|this| {
                        if let Some(binding) = &mut handler.binding {
                            this.declare(binding);
                        }
                        this.block(&mut handler.body);
                    });
                }
            }
            StatementKind::Raise { value } => self.expr(value),
            StatementKind::Expr(expr) => self.expr(expr),
            StatementKind::Break | StatementKind::Continue => {}
        }
    }

    /// Un motif `Binding` à initiale majuscule désigne une variante sans
    /// charge utile (`None`) et non une liaison : on n'y touche pas.
    fn pattern(&mut self, pattern: &mut Pattern) {
        match pattern {
            Pattern::Binding { name } => {
                if !name.name.starts_with(|c: char| c.is_uppercase()) {
                    self.declare(name);
                }
            }
            Pattern::TupleVariant { args, .. } => {
                for arg in args {
                    self.pattern(arg);
                }
            }
            Pattern::Struct { fields, .. } => {
                for field in fields {
                    self.pattern(&mut field.pattern);
                }
            }
            Pattern::Wildcard { .. }
            | Pattern::Literal { .. }
            | Pattern::Range { .. }
            | Pattern::Path(_) => {}
        }
    }

    fn expr(&mut self, expr: &mut Expr) {
        match &mut expr.kind {
            ExprKind::Literal(_) => {}
            ExprKind::Path(path) => {
                if let Some(first) = path.segments.first_mut() {
                    if let Some(unique) = self.resolve(&first.name) {
                        first.name = unique.clone();
                    }
                }
            }
            ExprKind::Call { callee, args, .. } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::FieldAccess { base, .. } => self.expr(base),
            ExprKind::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Try { expr: inner, .. }
            | ExprKind::Await { expr: inner, .. }
            | ExprKind::Unary { expr: inner, .. }
            | ExprKind::Borrow { expr: inner, .. }
            | ExprKind::Cast { expr: inner, .. }
            | ExprKind::Paren(inner) => self.expr(inner),
            ExprKind::Binary { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            ExprKind::StructLiteral { fields, .. } => {
                for field in fields {
                    self.expr(&mut field.value);
                }
            }
            ExprKind::ArrayLiteral { elements } => {
                for element in elements {
                    self.expr(element);
                }
            }
        }
    }
}
