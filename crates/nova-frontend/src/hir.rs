//! HIR v0.1 : AST normalisé, sans résolution de noms ni typage.
//!
//! Les expressions sont reprises telles quelles (`ast::Expr`) ; le
//! désucrage du `for` est fait au niveau MIR (cibles de `continue`).

use crate::ast::{
    AssignmentOp, AstFile, Block, ElseBranch, Expr, FunctionDecl, Identifier, Statement,
    TopLevelItem, Type,
};
use crate::source::Span;

#[derive(Clone, Debug)]
pub struct HirFile {
    pub functions: Vec<HirFunction>,
}

#[derive(Clone, Debug)]
pub struct HirFunction {
    pub name: String,
    pub span: Span,
    pub params: Vec<HirParam>,
    pub body: Option<HirBlock>,
}

#[derive(Clone, Debug)]
pub struct HirParam {
    pub name: String,
    pub mutable_receiver: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct HirBlock {
    pub span: Span,
    pub statements: Vec<HirStmt>,
}

#[derive(Clone, Debug)]
pub enum HirStmt {
    Let {
        mutable: bool,
        name: Identifier,
        value: Expr,
    },
    Assign {
        target: Expr,
        op: Option<AssignmentOp>,
        value: Expr,
    },
    If {
        condition: Expr,
        then_branch: HirBlock,
        else_branch: Option<HirElse>,
    },
    While {
        condition: Expr,
        body: HirBlock,
    },
    For {
        name: Identifier,
        iterable: Expr,
        end: Expr,
        body: HirBlock,
    },
    Match {
        scrutinee: Expr,
        arms: Vec<HirMatchArm>,
    },
    Try {
        body: HirBlock,
        handlers: Vec<HirTryHandler>,
    },
    Return {
        value: Option<Expr>,
    },
    Expr(Expr),
    Break,
    Continue,
    Raise {
        value: Expr,
    },
    Unsafe(HirBlock),
}

#[derive(Clone, Debug)]
pub enum HirElse {
    Block(HirBlock),
    If(Box<HirStmt>),
}

#[derive(Clone, Debug)]
pub struct HirMatchArm {
    pub pattern: crate::ast::Pattern,
    pub guard: Option<Expr>,
    pub body: HirArmBody,
}

#[derive(Clone, Debug)]
pub enum HirArmBody {
    Block(HirBlock),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub struct HirTryHandler {
    pub ty: Option<Type>,
    pub binding: Option<Identifier>,
    pub body: HirBlock,
}

pub fn lower(file: &AstFile) -> HirFile {
    let mut functions = Vec::new();
    for item in &file.items {
        match item {
            TopLevelItem::Function(function) => functions.push(function_hir(function, None)),
            TopLevelItem::Impl(imp) => {
                let type_name = crate::types::impl_type_name(&imp.ty);
                for method in &imp.methods {
                    // nom MIR `Type::slot` : `nom` (inhérente) ou `nom@Interface`
                    let slot = crate::resolve::impl_method_slot(imp, &method.name.name);
                    functions.push(function_hir_named(method, format!("{type_name}::{slot}")));
                }
            }
            _ => {}
        }
    }
    HirFile { functions }
}

fn function_hir(function: &FunctionDecl, qualifier: Option<&str>) -> HirFunction {
    function_hir_named(
        function,
        qualifier
            .map(|q| format!("{q}::{}", function.name.name))
            .unwrap_or_else(|| function.name.name.clone()),
    )
}

fn function_hir_named(function: &FunctionDecl, name: String) -> HirFunction {
    let params = function
        .params
        .iter()
        .map(|param| match &param.kind {
            crate::ast::ParamKind::Receiver(receiver) => HirParam {
                name: "self".to_string(),
                mutable_receiver: matches!(
                    receiver.kind,
                    crate::ast::ReceiverKind::Ref { mutable: true }
                ),
                span: receiver.span,
            },
            crate::ast::ParamKind::Named { name, .. } => HirParam {
                name: name.name.clone(),
                mutable_receiver: false,
                span: name.span,
            },
        })
        .collect();
    HirFunction {
        name,
        span: function.name.span,
        params,
        body: function.body.as_ref().map(block_hir),
    }
}

fn block_hir(block: &Block) -> HirBlock {
    HirBlock {
        span: block.span,
        statements: statements_hir(&block.statements),
    }
}

fn statements_hir(statements: &[Statement]) -> Vec<HirStmt> {
    let mut out = Vec::new();
    for statement in statements {
        statement_hir(statement, &mut out);
    }
    out
}

fn statement_hir(statement: &Statement, out: &mut Vec<HirStmt>) {
    match &statement.kind {
        crate::ast::StatementKind::Let {
            mutable,
            name,
            value,
            ..
        } => out.push(HirStmt::Let {
            mutable: *mutable,
            name: name.clone(),
            value: value.clone(),
        }),
        crate::ast::StatementKind::Assignment {
            target, op, value, ..
        } => out.push(HirStmt::Assign {
            target: target.clone(),
            op: if matches!(op, AssignmentOp::Assign) {
                None
            } else {
                Some(*op)
            },
            value: value.clone(),
        }),
        crate::ast::StatementKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let else_branch = match else_branch {
                Some(ElseBranch::Block(block)) => Some(HirElse::Block(block_hir(block))),
                Some(ElseBranch::If(nested)) => {
                    let mut tmp = Vec::new();
                    statement_hir(nested, &mut tmp);
                    tmp.into_iter().next().map(|s| HirElse::If(Box::new(s)))
                }
                None => None,
            };
            out.push(HirStmt::If {
                condition: condition.clone(),
                then_branch: block_hir(then_branch),
                else_branch,
            });
        }
        crate::ast::StatementKind::While { condition, body } => out.push(HirStmt::While {
            condition: condition.clone(),
            body: block_hir(body),
        }),
        crate::ast::StatementKind::For {
            name,
            iterable,
            end,
            body,
        } => out.push(HirStmt::For {
            name: name.clone(),
            iterable: iterable.clone(),
            end: end.clone(),
            body: block_hir(body),
        }),
        crate::ast::StatementKind::Match { scrutinee, arms } => out.push(HirStmt::Match {
            scrutinee: scrutinee.clone(),
            arms: arms
                .iter()
                .map(|arm| HirMatchArm {
                    pattern: arm.pattern.clone(),
                    guard: arm.guard.clone(),
                    body: match &arm.body {
                        crate::ast::MatchArmBody::Block(block) => {
                            HirArmBody::Block(block_hir(block))
                        }
                        crate::ast::MatchArmBody::Expr(expr) => HirArmBody::Expr(expr.clone()),
                    },
                })
                .collect(),
        }),
        crate::ast::StatementKind::Try { body, handlers } => out.push(HirStmt::Try {
            body: block_hir(body),
            handlers: handlers
                .iter()
                .map(|handler| HirTryHandler {
                    ty: handler.ty.clone(),
                    binding: handler.binding.clone(),
                    body: block_hir(&handler.body),
                })
                .collect(),
        }),
        crate::ast::StatementKind::Return { value } => out.push(HirStmt::Return {
            value: value.clone(),
        }),
        crate::ast::StatementKind::Expr(expr) => out.push(HirStmt::Expr(expr.clone())),
        crate::ast::StatementKind::Break => out.push(HirStmt::Break),
        crate::ast::StatementKind::Continue => out.push(HirStmt::Continue),
        crate::ast::StatementKind::Raise { value } => out.push(HirStmt::Raise {
            value: value.clone(),
        }),
        crate::ast::StatementKind::UnsafeBlock(block) => {
            out.push(HirStmt::Unsafe(block_hir(block)));
        }
    }
}
