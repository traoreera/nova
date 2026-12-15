//! Méthodes par défaut des interfaces.
//!
//! `interface Iterator<T> { fn next(&mut self) -> Option<T>  fn count(&mut self) -> usize { … } }`
//! — `count` a un corps : tout `impl Iterator<A> for X` qui ne la redéfinit
//! pas la reçoit. Plutôt que de la vérifier une fois, génériquement, contre
//! l'interface, on la **recopie dans chaque `impl`** (paramètres de
//! l'interface remplacés par les arguments de l'`impl`) : son corps est alors
//! typé, vérifié et monomorphisé dans le contexte du type concret, où `Self`
//! et les autres méthodes de l'`impl` existent. Le dispatch reste statique.
//!
//! La passe tourne en fin de `parser::parse` (interface et `impl` dans le même
//! fichier) puis dans `project::resolve_imports`, après la normalisation des
//! noms (interface et `impl` dans des fichiers différents, la std par
//! exemple). Elle est idempotente.

use std::collections::HashMap;

use crate::ast::{
    AstFile, Block, ElseBranch, Expr, ExprKind, FunctionDecl, InterfaceDecl, MatchArmBody,
    ParamKind, Statement, StatementKind, TopLevelItem, Type, TypeArg, TypeParam,
};

/// Développe les méthodes par défaut dans tous les `impl Interface for Type`
/// des fichiers donnés (les interfaces peuvent venir de n'importe lequel).
pub fn expand_defaults(files: &mut [&mut AstFile]) {
    let mut interfaces: HashMap<String, InterfaceDecl> = HashMap::new();
    for file in files.iter() {
        for item in &file.items {
            if let TopLevelItem::Interface(decl) = item {
                interfaces.insert(decl.name.name.clone(), decl.clone());
            }
        }
    }
    if interfaces.is_empty() {
        return;
    }
    for file in files.iter_mut() {
        for item in &mut file.items {
            let TopLevelItem::Impl(imp) = item else {
                continue;
            };
            let Some(Type::Path { path, type_args }) = &imp.interface else {
                continue;
            };
            let Some(name) = path.segments.last().map(|s| s.name.as_str()) else {
                continue;
            };
            let Some(decl) = interfaces.get(name) else {
                continue;
            };
            // paramètres de l'interface → arguments donnés par l'`impl`
            let params = interface_param_names(&decl.type_params);
            let args: Vec<Type> = type_args
                .iter()
                .filter_map(|arg| match arg {
                    TypeArg::Type(ty) => Some(ty.clone()),
                    TypeArg::Lifetime(_) => None,
                })
                .collect();
            if params.len() != args.len() {
                continue; // l'erreur d'arité est signalée par le vérificateur
            }
            let map: HashMap<String, Type> = params.into_iter().zip(args).collect();
            for method in &decl.methods {
                if method.body.is_none()
                    || imp.methods.iter().any(|m| m.name.name == method.name.name)
                {
                    continue;
                }
                let mut copy = method.clone();
                substitute_in_function(&mut copy, &map);
                qualify_self_calls(&mut copy, decl);
                imp.methods.push(copy);
            }
        }
        // après l'expansion : les copies de méthodes par défaut sont aussi
        // réécrites (leur corps peut contenir des appels `Interface::m(x)`)
        qualify_interface_calls(file, &interfaces);
    }
}

fn interface_param_names(params: &[TypeParam]) -> Vec<String> {
    params
        .iter()
        .filter_map(|p| match p {
            TypeParam::Ident(name, _) => Some(name.name.clone()),
            TypeParam::Lifetime(_) => None,
        })
        .collect()
}

fn substitute_in_function(function: &mut FunctionDecl, map: &HashMap<String, Type>) {
    for param in &mut function.type_params {
        if let TypeParam::Ident(_, bounds) = param {
            for bound in bounds {
                substitute_type(bound, map);
            }
        }
    }
    for param in &mut function.params {
        if let ParamKind::Named { ty, .. } = &mut param.kind {
            substitute_type(ty, map);
        }
    }
    if let Some(ret) = &mut function.return_type {
        substitute_type(ret, map);
    }
    if let Some(body) = &mut function.body {
        substitute_in_block(body, map);
    }
}

/// `T` → l'argument donné, partout où `T` est un type isolé.
fn substitute_type(ty: &mut Type, map: &HashMap<String, Type>) {
    match ty {
        Type::Path { path, type_args } => {
            if type_args.is_empty() && path.segments.len() == 1 {
                if let Some(replacement) = map.get(&path.segments[0].name) {
                    *ty = replacement.clone();
                    return;
                }
            }
            for arg in type_args {
                if let TypeArg::Type(inner) = arg {
                    substitute_type(inner, map);
                }
            }
        }
        Type::Ref { inner, .. } | Type::RawPtr { inner, .. } => substitute_type(inner, map),
        Type::Dyn { interface, .. } => substitute_type(interface, map),
        Type::Array { elem, .. } => substitute_type(elem, map),
        Type::FnPtr { params, ret, .. } => {
            for param in params {
                substitute_type(param, map);
            }
            if let Some(ret) = ret {
                substitute_type(ret, map);
            }
        }
        _ => {}
    }
}

fn substitute_in_block(block: &mut Block, map: &HashMap<String, Type>) {
    for statement in &mut block.statements {
        substitute_in_statement(statement, map);
    }
}

fn substitute_in_statement(statement: &mut Statement, map: &HashMap<String, Type>) {
    match &mut statement.kind {
        StatementKind::Let { ty, value, .. } => {
            if let Some(ty) = ty {
                substitute_type(ty, map);
            }
            substitute_in_expr(value, map);
        }
        StatementKind::Assignment { target, value, .. } => {
            substitute_in_expr(target, map);
            substitute_in_expr(value, map);
        }
        StatementKind::Return { value } => {
            if let Some(value) = value {
                substitute_in_expr(value, map);
            }
        }
        StatementKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            substitute_in_expr(condition, map);
            substitute_in_block(then_branch, map);
            match else_branch {
                Some(ElseBranch::Block(block)) => substitute_in_block(block, map),
                Some(ElseBranch::If(nested)) => substitute_in_statement(nested, map),
                None => {}
            }
        }
        StatementKind::While { condition, body } => {
            substitute_in_expr(condition, map);
            substitute_in_block(body, map);
        }
        StatementKind::For {
            iterable,
            end,
            body,
            ..
        } => {
            substitute_in_expr(iterable, map);
            substitute_in_expr(end, map);
            substitute_in_block(body, map);
        }
        StatementKind::Match { scrutinee, arms } => {
            substitute_in_expr(scrutinee, map);
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    substitute_in_expr(guard, map);
                }
                match &mut arm.body {
                    MatchArmBody::Block(block) => substitute_in_block(block, map),
                    MatchArmBody::Expr(expr) => substitute_in_expr(expr, map),
                }
            }
        }
        StatementKind::UnsafeBlock(block) => substitute_in_block(block, map),
        StatementKind::Try { body, handlers } => {
            substitute_in_block(body, map);
            for handler in handlers {
                if let Some(ty) = &mut handler.ty {
                    substitute_type(ty, map);
                }
                substitute_in_block(&mut handler.body, map);
            }
        }
        StatementKind::Raise { value } | StatementKind::Expr(value) => {
            substitute_in_expr(value, map)
        }
        StatementKind::Break | StatementKind::Continue => {}
    }
}

fn substitute_in_expr(expr: &mut Expr, map: &HashMap<String, Type>) {
    match &mut expr.kind {
        ExprKind::Literal(_) | ExprKind::Path(_) => {}
        ExprKind::Call {
            callee,
            type_args,
            args,
        } => {
            substitute_in_expr(callee, map);
            for arg in type_args {
                if let TypeArg::Type(ty) = arg {
                    substitute_type(ty, map);
                }
            }
            for arg in args {
                substitute_in_expr(arg, map);
            }
        }
        ExprKind::FieldAccess { base, .. } => substitute_in_expr(base, map),
        ExprKind::Index { base, index } => {
            substitute_in_expr(base, map);
            substitute_in_expr(index, map);
        }
        ExprKind::Try { expr: inner, .. }
        | ExprKind::Await { expr: inner, .. }
        | ExprKind::Unary { expr: inner, .. }
        | ExprKind::Borrow { expr: inner, .. }
        | ExprKind::Paren(inner) => substitute_in_expr(inner, map),
        ExprKind::Cast {
            expr: inner, ty, ..
        } => {
            substitute_in_expr(inner, map);
            substitute_type(ty, map);
        }
        ExprKind::Binary { left, right, .. } => {
            substitute_in_expr(left, map);
            substitute_in_expr(right, map);
        }
        ExprKind::StructLiteral { fields, .. } => {
            for field in fields {
                substitute_in_expr(&mut field.value, map);
            }
        }
        ExprKind::ArrayLiteral { elements } => {
            for element in elements {
                substitute_in_expr(element, map);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Appels qualifiés `Interface::méthode(x, …)` et appels sur `Self`
// ---------------------------------------------------------------------------

/// Visite chaque expression du bloc, sous-expressions d'abord.
fn visit_block(block: &mut Block, f: &mut dyn FnMut(&mut Expr)) {
    for statement in &mut block.statements {
        visit_statement(statement, f);
    }
}

fn visit_statement(statement: &mut Statement, f: &mut dyn FnMut(&mut Expr)) {
    match &mut statement.kind {
        StatementKind::Let { value, .. } => visit_expr(value, f),
        StatementKind::Assignment { target, value, .. } => {
            visit_expr(target, f);
            visit_expr(value, f);
        }
        StatementKind::Return { value } => {
            if let Some(value) = value {
                visit_expr(value, f);
            }
        }
        StatementKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            visit_expr(condition, f);
            visit_block(then_branch, f);
            match else_branch {
                Some(ElseBranch::Block(block)) => visit_block(block, f),
                Some(ElseBranch::If(nested)) => visit_statement(nested, f),
                None => {}
            }
        }
        StatementKind::While { condition, body } => {
            visit_expr(condition, f);
            visit_block(body, f);
        }
        StatementKind::For {
            iterable,
            end,
            body,
            ..
        } => {
            visit_expr(iterable, f);
            visit_expr(end, f);
            visit_block(body, f);
        }
        StatementKind::Match { scrutinee, arms } => {
            visit_expr(scrutinee, f);
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    visit_expr(guard, f);
                }
                match &mut arm.body {
                    MatchArmBody::Block(block) => visit_block(block, f),
                    MatchArmBody::Expr(expr) => visit_expr(expr, f),
                }
            }
        }
        StatementKind::UnsafeBlock(block) => visit_block(block, f),
        StatementKind::Try { body, handlers } => {
            visit_block(body, f);
            for handler in handlers {
                visit_block(&mut handler.body, f);
            }
        }
        StatementKind::Raise { value } | StatementKind::Expr(value) => visit_expr(value, f),
        StatementKind::Break | StatementKind::Continue => {}
    }
}

fn visit_expr(expr: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut expr.kind {
        ExprKind::Literal(_) | ExprKind::Path(_) => {}
        ExprKind::Call { callee, args, .. } => {
            visit_expr(callee, f);
            for arg in args {
                visit_expr(arg, f);
            }
        }
        ExprKind::FieldAccess { base, .. } => visit_expr(base, f),
        ExprKind::Index { base, index } => {
            visit_expr(base, f);
            visit_expr(index, f);
        }
        ExprKind::Try { expr: inner, .. }
        | ExprKind::Await { expr: inner, .. }
        | ExprKind::Unary { expr: inner, .. }
        | ExprKind::Borrow { expr: inner, .. }
        | ExprKind::Cast { expr: inner, .. }
        | ExprKind::Paren(inner) => visit_expr(inner, f),
        ExprKind::Binary { left, right, .. } => {
            visit_expr(left, f);
            visit_expr(right, f);
        }
        ExprKind::StructLiteral { fields, .. } => {
            for field in fields {
                visit_expr(&mut field.value, f);
            }
        }
        ExprKind::ArrayLiteral { elements } => {
            for element in elements {
                visit_expr(element, f);
            }
        }
    }
    f(expr);
}

/// `Interface::méthode(x, a)` devient l'appel de méthode `x.méthode@Interface(a)` :
/// même résolution que `x.méthode(a)`, mais l'interface est imposée, ce qui lève
/// l'ambiguïté quand deux interfaces fournissent le même nom au type de `x`.
/// Le receveur est le premier argument (`x`, `&x`, `&mut x`, une expression).
fn qualify_interface_calls(file: &mut AstFile, interfaces: &HashMap<String, InterfaceDecl>) {
    let mut rewrite = |expr: &mut Expr| {
        let ExprKind::Call {
            callee,
            type_args: _,
            args,
        } = &mut expr.kind
        else {
            return;
        };
        let ExprKind::Path(path) = &callee.kind else {
            return;
        };
        let Some((method, prefix)) = path.segments.split_last() else {
            return;
        };
        if prefix.is_empty() || args.is_empty() {
            return;
        }
        let interface = prefix
            .iter()
            .map(|segment| segment.name.as_str())
            .collect::<Vec<_>>()
            .join("::");
        let Some(decl) = interfaces.get(&interface) else {
            return;
        };
        if !decl.methods.iter().any(|m| m.name.name == method.name) {
            return;
        }
        let id = crate::resolve::interface_slot_id(&decl.name.name, &[]);
        let receiver = args.remove(0);
        let field = crate::ast::Identifier {
            name: crate::resolve::method_slot(&method.name, Some(&id)),
            span: method.span,
        };
        let callee_span = callee.span;
        **callee = Expr {
            span: callee_span,
            kind: ExprKind::FieldAccess {
                base: Box::new(receiver),
                field,
            },
        };
    };
    for item in &mut file.items {
        match item {
            TopLevelItem::Function(function) => {
                if let Some(body) = &mut function.body {
                    visit_block(body, &mut rewrite);
                }
            }
            TopLevelItem::Impl(imp) => {
                for method in &mut imp.methods {
                    if let Some(body) = &mut method.body {
                        visit_block(body, &mut rewrite);
                    }
                }
            }
            TopLevelItem::Interface(decl) => {
                for method in &mut decl.methods {
                    if let Some(body) = &mut method.body {
                        visit_block(body, &mut rewrite);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Dans une méthode par défaut recopiée, un appel `self.m(..)` ou `other.m(..)`
/// (receveur de type `Self`) à une méthode `m` de la même interface vise
/// cette interface, pas une autre qui fournirait aussi `m` au type concret
/// (`Display::fmt` contre `Debug::fmt`) : l'interface est imposée.
fn qualify_self_calls(function: &mut FunctionDecl, decl: &InterfaceDecl) {
    // receveurs de type `Self` : `self` et les paramètres `Self`/`&Self`/`&mut Self`
    let mut selfish: Vec<String> = Vec::new();
    for param in &function.params {
        match &param.kind {
            ParamKind::Receiver(_) => selfish.push("self".to_string()),
            ParamKind::Named { name, ty } => {
                let mut inner = ty;
                while let Type::Ref { inner: next, .. } = inner {
                    inner = next;
                }
                if matches!(inner, Type::SelfType { .. }) {
                    selfish.push(name.name.clone());
                }
            }
        }
    }
    let id = crate::resolve::interface_slot_id(&decl.name.name, &[]);
    let mut rewrite = |expr: &mut Expr| {
        let ExprKind::Call { callee, .. } = &mut expr.kind else {
            return;
        };
        let target = match &mut callee.kind {
            // `self.m(..)` : chemin `[receveur, méthode]`
            ExprKind::Path(path) if path.segments.len() == 2 => {
                if !selfish.contains(&path.segments[0].name) {
                    return;
                }
                &mut path.segments[1].name
            }
            ExprKind::FieldAccess { base, field } => {
                let ExprKind::Path(path) = &base.kind else {
                    return;
                };
                if path.segments.len() != 1 || !selfish.contains(&path.segments[0].name) {
                    return;
                }
                &mut field.name
            }
            _ => return,
        };
        if !target.contains('@') && decl.methods.iter().any(|m| &m.name.name == target) {
            *target = crate::resolve::method_slot(target, Some(&id));
        }
    };
    if let Some(body) = &mut function.body {
        visit_block(body, &mut rewrite);
    }
}
