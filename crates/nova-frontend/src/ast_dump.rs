//! Sérialisation textuelle de l'AST brut du parseur (`nova ast`).
//!
//! C'est la référence du parseur écrit en NOVA (`selfhost/parser.nx`, étape 3
//! de `docs/auto-hebergement.md`) : les deux écrivent le même texte, comparé
//! octet pour octet par `nova-cli/tests/selfhost.rs`.
//!
//! Format : un nœud par ligne, indenté de deux espaces par niveau. La ligne
//! d'un nœud est `Nom début:fin attributs…` (le span en octets, absent pour
//! les nœuds qui n'en ont pas) ; ses enfants suivent, un niveau plus bas.
//! Une liste est un nœud `*` dont les enfants sont les éléments ; une option
//! vide est `_`. Les textes sont entre guillemets, `\\`, `"`, `\n`, `\r`,
//! `\t` et `\0` échappés. Suivent les diagnostics du lexer puis du parseur,
//! `! début fin cause|attendu|trouvé|aide`, comme `nova tokens`.

use crate::ast::{
    AssignmentOp, AstFile, Attribute, AttributeArg, BinaryOp, Block, ElseBranch, Expr, ExprKind,
    FunctionDecl, Identifier, Lifetime, Literal, MatchArmBody, Param, ParamKind, Path, Pattern,
    ReceiverKind, Statement, StatementKind, TopLevelItem, Type, TypeArg, TypeParam, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::source::Span;

/// Texte de l'AST `file`, suivi des `diagnostics`.
pub fn dump(file: &AstFile, diagnostics: &[Diagnostic]) -> String {
    let mut w = Writer {
        out: String::new(),
        depth: 0,
    };
    w.open("File", Some(file.span), "");
    for item in &file.items {
        w.item(item);
    }
    w.close();
    for diagnostic in diagnostics {
        w.out.push_str(&dump_diagnostic(diagnostic));
    }
    w.out
}

/// Texte d'une expression seule, indentée de `depth` niveaux (vidage MIR).
pub fn dump_expr(expr: &Expr, depth: usize) -> String {
    let mut w = Writer {
        out: String::new(),
        depth,
    };
    w.expr(expr);
    w.out
}

/// Texte d'un motif seul, indenté de `depth` niveaux (vidage MIR).
pub fn dump_pattern(pattern: &Pattern, depth: usize) -> String {
    let mut w = Writer {
        out: String::new(),
        depth,
    };
    w.pattern(pattern);
    w.out
}

/// Texte d'un type syntaxique seul, indenté de `depth` niveaux (vidage MIR).
pub fn dump_type(ty: &Type, depth: usize) -> String {
    let mut w = Writer {
        out: String::new(),
        depth,
    };
    w.ty(ty);
    w.out
}

/// Ligne `! début fin cause|attendu|trouvé|aide` d'un diagnostic.
pub fn dump_diagnostic(d: &Diagnostic) -> String {
    format!(
        "! {} {} {}|{}|{}|{}\n",
        d.span.start,
        d.span.end,
        d.cause,
        d.expected.as_deref().unwrap_or(""),
        d.found.as_deref().unwrap_or(""),
        d.help.as_deref().unwrap_or("")
    )
}

fn quote(text: &str) -> String {
    let mut out = String::from(" \"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn span_text(span: Span) -> String {
    format!(" {}:{}", span.start, span.end)
}

struct Writer {
    out: String,
    depth: usize,
}

impl Writer {
    fn line(&mut self, text: &str) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn open(&mut self, name: &str, span: Option<Span>, atoms: &str) {
        let mut head = name.to_string();
        if let Some(span) = span {
            head.push_str(&span_text(span));
        }
        head.push_str(atoms);
        self.line(&head);
        self.depth += 1;
    }

    fn close(&mut self) {
        self.depth -= 1;
    }

    fn leaf(&mut self, name: &str, span: Option<Span>, atoms: &str) {
        self.open(name, span, atoms);
        self.close();
    }

    fn none(&mut self) {
        self.line("_");
    }

    fn list<T>(&mut self, items: &[T], each: impl Fn(&mut Self, &T)) {
        self.open("*", None, "");
        for item in items {
            each(self, item);
        }
        self.close();
    }

    fn option<T>(&mut self, value: Option<&T>, each: impl Fn(&mut Self, &T)) {
        match value {
            Some(value) => each(self, value),
            None => self.none(),
        }
    }

    fn ident(&mut self, ident: &Identifier) {
        self.leaf("Ident", Some(ident.span), &quote(&ident.name));
    }

    fn lifetime(&mut self, lifetime: &Lifetime) {
        self.leaf("Lifetime", Some(lifetime.span), &quote(&lifetime.name));
    }

    fn path(&mut self, path: &Path) {
        self.open("Path", Some(path.span), "");
        for segment in &path.segments {
            self.leaf("Seg", Some(segment.span), &quote(&segment.name));
        }
        self.close();
    }

    fn item(&mut self, item: &TopLevelItem) {
        match item {
            TopLevelItem::Mod(decl) => {
                self.open("Mod", Some(decl.span), "");
                self.ident(&decl.name);
                self.close();
            }
            TopLevelItem::Use(decl) => {
                self.open("Use", Some(decl.span), "");
                self.path(&decl.path);
                self.option(decl.alias.as_ref(), Self::ident);
                self.close();
            }
            TopLevelItem::Struct(decl) => {
                self.open("Struct", Some(decl.span), "");
                self.list(&decl.attributes, Self::attribute);
                self.ident(&decl.name);
                self.list(&decl.type_params, Self::type_param);
                self.list(&decl.fields, |w, field| {
                    w.open("Field", Some(field.span), "");
                    w.ident(&field.name);
                    w.ty(&field.ty);
                    w.close();
                });
                self.close();
            }
            TopLevelItem::Enum(decl) => {
                self.open("Enum", Some(decl.span), "");
                self.ident(&decl.name);
                self.list(&decl.type_params, Self::type_param);
                self.list(&decl.variants, |w, variant| {
                    w.open("Variant", Some(variant.span), "");
                    w.ident(&variant.name);
                    w.option(variant.fields.as_ref(), |w, fields| {
                        w.list(fields, Self::ty)
                    });
                    w.close();
                });
                self.close();
            }
            TopLevelItem::Interface(decl) => {
                self.open("Interface", Some(decl.span), "");
                self.ident(&decl.name);
                self.list(&decl.type_params, Self::type_param);
                self.list(&decl.methods, Self::function);
                self.close();
            }
            TopLevelItem::Impl(decl) => {
                self.open("Impl", Some(decl.span), "");
                self.list(&decl.type_params, Self::type_param);
                self.option(decl.interface.as_ref(), Self::ty);
                self.ty(&decl.ty);
                self.list(&decl.methods, Self::function);
                self.close();
            }
            TopLevelItem::Function(decl) => self.function(decl),
        }
    }

    fn attribute(&mut self, attribute: &Attribute) {
        self.open("Attr", Some(attribute.span), "");
        self.ident(&attribute.name);
        self.list(&attribute.args, |w, arg| match arg {
            AttributeArg::Identifier(ident) => w.ident(ident),
            AttributeArg::IntegerLiteral(literal) | AttributeArg::StringLiteral(literal) => {
                w.literal(literal)
            }
        });
        self.close();
    }

    fn function(&mut self, decl: &FunctionDecl) {
        let mut atoms = String::new();
        if decl.is_async {
            atoms.push_str(" async");
        }
        if decl.is_unsafe {
            atoms.push_str(" unsafe");
        }
        self.open("Fn", Some(decl.span), &atoms);
        self.list(&decl.attributes, Self::attribute);
        self.ident(&decl.name);
        self.list(&decl.type_params, Self::type_param);
        self.list(&decl.params, Self::param);
        self.option(decl.return_type.as_ref(), Self::ty);
        self.option(decl.body.as_ref(), Self::block);
        self.close();
    }

    fn param(&mut self, param: &Param) {
        self.open("Param", Some(param.span), "");
        match &param.kind {
            ParamKind::Receiver(receiver) => {
                let kind = match receiver.kind {
                    ReceiverKind::Value => " value",
                    ReceiverKind::Ref { mutable: false } => " ref",
                    ReceiverKind::Ref { mutable: true } => " refmut",
                };
                self.open("Receiver", Some(receiver.span), kind);
                self.option(receiver.lifetime.as_ref(), Self::lifetime);
                self.close();
            }
            ParamKind::Named { name, ty } => {
                self.ident(name);
                self.ty(ty);
            }
        }
        self.close();
    }

    fn type_param(&mut self, param: &TypeParam) {
        match param {
            TypeParam::Lifetime(lifetime) => self.lifetime(lifetime),
            TypeParam::Ident(name, bounds) => {
                self.open("TParam", None, "");
                self.ident(name);
                self.list(bounds, Self::ty);
                self.close();
            }
        }
    }

    fn type_arg(&mut self, arg: &TypeArg) {
        match arg {
            TypeArg::Lifetime(lifetime) => self.lifetime(lifetime),
            TypeArg::Type(ty) => self.ty(ty),
        }
    }

    fn ty(&mut self, ty: &Type) {
        match ty {
            Type::Void { span } => self.leaf("Void", Some(*span), ""),
            Type::Bool { span } => self.leaf("Bool", Some(*span), ""),
            Type::Char { span } => self.leaf("Char", Some(*span), ""),
            Type::Int { name, span } => self.leaf("Int", Some(*span), &quote(name)),
            Type::Float { name, span } => self.leaf("Float", Some(*span), &quote(name)),
            Type::String { span } => self.leaf("String", Some(*span), ""),
            Type::Str { span } => self.leaf("Str", Some(*span), ""),
            Type::SelfType { span } => self.leaf("SelfType", Some(*span), ""),
            Type::Path { path, type_args } => {
                self.open("TPath", None, "");
                self.path(path);
                self.list(type_args, Self::type_arg);
                self.close();
            }
            Type::Ref {
                lifetime,
                mutable,
                inner,
                span,
            } => {
                self.open("Ref", Some(*span), if *mutable { " mut" } else { "" });
                self.option(lifetime.as_ref(), Self::lifetime);
                self.ty(inner);
                self.close();
            }
            Type::RawPtr {
                mutable,
                inner,
                span,
            } => {
                self.open(
                    "RawPtr",
                    Some(*span),
                    if *mutable { " mut" } else { " const" },
                );
                self.ty(inner);
                self.close();
            }
            Type::Array {
                elem,
                len,
                len_span,
                span,
            } => {
                let atoms = format!("{}{}", quote(len), span_text(*len_span));
                self.open("Array", Some(*span), &atoms);
                self.ty(elem);
                self.close();
            }
            Type::FnPtr {
                params,
                ret,
                c_abi,
                span,
            } => {
                self.open("FnPtr", Some(*span), if *c_abi { " extern" } else { "" });
                self.list(params, Self::ty);
                self.option(ret.as_deref(), Self::ty);
                self.close();
            }
            Type::Dyn { interface, span } => {
                self.open("Dyn", Some(*span), "");
                self.ty(interface);
                self.close();
            }
        }
    }

    fn block(&mut self, block: &Block) {
        self.open("Block", Some(block.span), "");
        for statement in &block.statements {
            self.statement(statement);
        }
        self.close();
    }

    fn statement(&mut self, statement: &Statement) {
        let span = Some(statement.span);
        match &statement.kind {
            StatementKind::Let {
                mutable,
                name,
                ty,
                value,
            } => {
                self.open("Let", span, if *mutable { " mut" } else { "" });
                self.ident(name);
                self.option(ty.as_ref(), Self::ty);
                self.expr(value);
                self.close();
            }
            StatementKind::Assignment {
                target,
                op,
                op_span,
                value,
            } => {
                let op = match op {
                    AssignmentOp::Assign => "Assign",
                    AssignmentOp::Add => "Add",
                    AssignmentOp::Sub => "Sub",
                    AssignmentOp::Mul => "Mul",
                    AssignmentOp::Div => "Div",
                    AssignmentOp::Rem => "Rem",
                };
                self.open("Assign", span, &format!(" {op}{}", span_text(*op_span)));
                self.expr(target);
                self.expr(value);
                self.close();
            }
            StatementKind::Return { value } => {
                self.open("Return", span, "");
                self.option(value.as_ref(), Self::expr);
                self.close();
            }
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.open("If", span, "");
                self.expr(condition);
                self.block(then_branch);
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(nested)) => self.statement(nested),
                    None => self.none(),
                }
                self.close();
            }
            StatementKind::While { condition, body } => {
                self.open("While", span, "");
                self.expr(condition);
                self.block(body);
                self.close();
            }
            StatementKind::For {
                name,
                iterable,
                end,
                body,
            } => {
                self.open("For", span, "");
                self.ident(name);
                self.expr(iterable);
                self.expr(end);
                self.block(body);
                self.close();
            }
            StatementKind::Match { scrutinee, arms } => {
                self.open("Match", span, "");
                self.expr(scrutinee);
                self.list(arms, |w, arm| {
                    w.open("Arm", Some(arm.span), "");
                    w.pattern(&arm.pattern);
                    w.option(arm.guard.as_ref(), Self::expr);
                    match &arm.body {
                        MatchArmBody::Block(block) => w.block(block),
                        MatchArmBody::Expr(expr) => w.expr(expr),
                    }
                    w.close();
                });
                self.close();
            }
            StatementKind::Break => self.leaf("Break", span, ""),
            StatementKind::Continue => self.leaf("Continue", span, ""),
            StatementKind::UnsafeBlock(block) => {
                self.open("Unsafe", span, "");
                self.block(block);
                self.close();
            }
            StatementKind::Try { body, handlers } => {
                self.open("Try", span, "");
                self.block(body);
                self.list(handlers, |w, handler| {
                    w.open("Except", Some(handler.span), "");
                    w.option(handler.ty.as_ref(), Self::ty);
                    w.option(handler.binding.as_ref(), Self::ident);
                    w.block(&handler.body);
                    w.close();
                });
                self.close();
            }
            StatementKind::Raise { value } => {
                self.open("Raise", span, "");
                self.expr(value);
                self.close();
            }
            StatementKind::Expr(expr) => {
                self.open("ExprStmt", span, "");
                self.expr(expr);
                self.close();
            }
        }
    }

    fn pattern(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Wildcard { span } => self.leaf("PWild", Some(*span), ""),
            Pattern::Literal { literal, span } => {
                self.open("PLit", Some(*span), "");
                self.literal(literal);
                self.close();
            }
            Pattern::Binding { name } => {
                self.open("PBind", None, "");
                self.ident(name);
                self.close();
            }
            Pattern::Path(path) => {
                self.open("PPath", None, "");
                self.path(path);
                self.close();
            }
            Pattern::TupleVariant { path, args, span } => {
                self.open("PTuple", Some(*span), "");
                self.path(path);
                self.list(args, Self::pattern);
                self.close();
            }
            Pattern::Struct {
                path,
                fields,
                rest,
                span,
            } => {
                self.open("PStruct", Some(*span), if *rest { " rest" } else { "" });
                self.path(path);
                self.list(fields, |w, field| {
                    w.open("PField", None, "");
                    w.ident(&field.name);
                    w.pattern(&field.pattern);
                    w.close();
                });
                self.close();
            }
            Pattern::Range {
                start,
                end,
                inclusive,
                span,
            } => {
                self.open("PRange", Some(*span), if *inclusive { " incl" } else { "" });
                self.literal(start);
                self.literal(end);
                self.close();
            }
        }
    }

    fn literal(&mut self, literal: &Literal) {
        match literal {
            Literal::Bool { value, span } => self.leaf(
                "LBool",
                Some(*span),
                if *value { " true" } else { " false" },
            ),
            Literal::Integer { text, span } => self.leaf("LInt", Some(*span), &quote(text)),
            Literal::Float { text, span } => self.leaf("LFloat", Some(*span), &quote(text)),
            Literal::Char { text, span } => self.leaf("LChar", Some(*span), &quote(text)),
            Literal::String { text, span } => self.leaf("LStr", Some(*span), &quote(text)),
            Literal::CString { text, span } => self.leaf("LCStr", Some(*span), &quote(text)),
        }
    }

    fn expr(&mut self, expr: &Expr) {
        let span = Some(expr.span);
        match &expr.kind {
            ExprKind::Literal(literal) => {
                self.open("Lit", span, "");
                self.literal(literal);
                self.close();
            }
            ExprKind::Path(path) => {
                self.open("EPath", span, "");
                self.path(path);
                self.close();
            }
            ExprKind::Call {
                callee,
                type_args,
                args,
            } => {
                self.open("Call", span, "");
                self.expr(callee);
                self.list(type_args, Self::type_arg);
                self.list(args, Self::expr);
                self.close();
            }
            ExprKind::FieldAccess { base, field } => {
                self.open("Member", span, "");
                self.expr(base);
                self.ident(field);
                self.close();
            }
            ExprKind::Index { base, index } => {
                self.open("Index", span, "");
                self.expr(base);
                self.expr(index);
                self.close();
            }
            ExprKind::Try {
                expr,
                question_span,
            } => {
                self.open("Question", span, &span_text(*question_span));
                self.expr(expr);
                self.close();
            }
            ExprKind::Await { expr, await_span } => {
                self.open("Await", span, &span_text(*await_span));
                self.expr(expr);
                self.close();
            }
            ExprKind::Unary { op, op_span, expr } => {
                let op = match op {
                    UnaryOp::Not => "Not",
                    UnaryOp::Neg => "Neg",
                    UnaryOp::BitNot => "BitNot",
                    UnaryOp::Deref => "Deref",
                };
                self.open("Unary", span, &format!(" {op}{}", span_text(*op_span)));
                self.expr(expr);
                self.close();
            }
            ExprKind::Borrow {
                mutable,
                expr,
                amp_span,
            } => {
                let atoms = format!(
                    "{}{}",
                    if *mutable { " mut" } else { "" },
                    span_text(*amp_span)
                );
                self.open("Borrow", span, &atoms);
                self.expr(expr);
                self.close();
            }
            ExprKind::Binary {
                op,
                op_span,
                left,
                right,
            } => {
                self.open(
                    "Binary",
                    span,
                    &format!(" {}{}", binary_name(*op), span_text(*op_span)),
                );
                self.expr(left);
                self.expr(right);
                self.close();
            }
            ExprKind::Cast { expr, ty, as_span } => {
                self.open("Cast", span, &span_text(*as_span));
                self.expr(expr);
                self.ty(ty);
                self.close();
            }
            ExprKind::StructLiteral { path, fields } => {
                self.open("StructLit", span, "");
                self.path(path);
                self.list(fields, |w, field| {
                    w.open("FieldInit", Some(field.span), "");
                    w.ident(&field.name);
                    w.expr(&field.value);
                    w.close();
                });
                self.close();
            }
            ExprKind::ArrayLiteral { elements } => {
                self.open("ArrayLit", span, "");
                self.list(elements, Self::expr);
                self.close();
            }
            ExprKind::Paren(inner) => {
                self.open("Paren", span, "");
                self.expr(inner);
                self.close();
            }
        }
    }
}

fn binary_name(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Or => "Or",
        BinaryOp::And => "And",
        BinaryOp::Eq => "Eq",
        BinaryOp::NotEq => "NotEq",
        BinaryOp::Less => "Less",
        BinaryOp::LessEq => "LessEq",
        BinaryOp::Greater => "Greater",
        BinaryOp::GreaterEq => "GreaterEq",
        BinaryOp::BitOr => "BitOr",
        BinaryOp::BitXor => "BitXor",
        BinaryOp::BitAnd => "BitAnd",
        BinaryOp::Shl => "Shl",
        BinaryOp::Shr => "Shr",
        BinaryOp::Add => "Add",
        BinaryOp::Sub => "Sub",
        BinaryOp::Mul => "Mul",
        BinaryOp::Div => "Div",
        BinaryOp::Rem => "Rem",
    }
}
