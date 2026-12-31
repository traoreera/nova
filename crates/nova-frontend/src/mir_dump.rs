//! Sérialisation textuelle du HIR et du MIR d'un fichier (`nova mir`).
//!
//! C'est la référence de `selfhost/hir.nx` et `selfhost/mir.nx` : les deux
//! écrivent le même texte, comparé octet pour octet par
//! `nova-cli/tests/selfhost.rs`.
//!
//! Format, une fonction après l'autre :
//!
//! ```text
//! fn nom début:fin                  (nom MIR, étendue du nom HIR)
//!   param nom début:fin[ mut]       (paramètres HIR, ` mut` = `&mut self`)
//!   flags a b                       (liaisons à drop flag)
//!   bb0[ mort]
//!     ~ drops | cible indice | return_drops    (contexte d'unwind)
//!     let nom                       (puis l'expression, indentée)
//!     -> goto 3                     (terminateur)
//!     ~> …                          (son contexte d'unwind)
//! ```
//!
//! Les expressions, motifs et types sont écrits comme par `nova ast`
//! (`ast_dump`), un niveau sous leur instruction ; une option vide est `_`.

use crate::ast_dump::{dump_expr, dump_pattern, dump_type};
use crate::hir::HirFile;
use crate::mir::{MirModule, MirStatement, Terminator, UnwindContext};

/// Texte du MIR de `module`, abaissé depuis `hir` (même ordre de fonctions).
pub fn dump(hir: &HirFile, module: &MirModule) -> String {
    let mut out = String::new();
    for (hf, mf) in hir.functions.iter().zip(&module.functions) {
        out.push_str(&format!(
            "fn {} {}:{}\n",
            mf.name, hf.span.start, hf.span.end
        ));
        for p in &hf.params {
            out.push_str(&format!(
                "  param {} {}:{}{}\n",
                p.name,
                p.span.start,
                p.span.end,
                if p.mutable_receiver { " mut" } else { "" }
            ));
        }
        out.push_str("  flags");
        for name in &mf.drop_flags {
            out.push(' ');
            out.push_str(name);
        }
        out.push('\n');
        for (index, block) in mf.blocks.iter().enumerate() {
            out.push_str(&format!(
                "  bb{index}{}\n",
                if block.alive { "" } else { " mort" }
            ));
            for stmt in &block.statements {
                statement(&mut out, stmt);
            }
            terminator(&mut out, &block.terminator);
            unwind(&mut out, "~>", &block.terminator_unwind);
        }
    }
    out
}

fn unwind(out: &mut String, mark: &str, context: &UnwindContext) {
    out.push_str("    ");
    out.push_str(mark);
    for name in &context.drops {
        out.push(' ');
        out.push_str(name);
    }
    out.push_str(" |");
    match &context.target {
        Some((name, block)) => out.push_str(&format!(" {name} {block}")),
        None => out.push_str(" _"),
    }
    out.push_str(" |");
    for name in &context.return_drops {
        out.push(' ');
        out.push_str(name);
    }
    out.push('\n');
}

fn statement(out: &mut String, stmt: &MirStatement) {
    match stmt {
        MirStatement::UnwindContext(context) => unwind(out, "~", context),
        MirStatement::Let { name, value } => {
            out.push_str(&format!("    let {name}\n"));
            out.push_str(&dump_expr(value, 3));
        }
        MirStatement::Assign { target, value } => {
            out.push_str("    assign\n");
            out.push_str(&dump_expr(target, 3));
            out.push_str(&dump_expr(value, 3));
        }
        MirStatement::Eval(expr) => {
            out.push_str("    eval\n");
            out.push_str(&dump_expr(expr, 3));
        }
        MirStatement::Drop { name } => out.push_str(&format!("    drop {name}\n")),
        MirStatement::LetExc { name, value } => {
            out.push_str(&format!("    letexc {name}\n"));
            out.push_str(&dump_expr(value, 3));
        }
        MirStatement::LetVariant {
            name,
            subject,
            variant,
            field,
        } => out.push_str(&format!(
            "    letvariant {name} {subject} {variant} {field}\n"
        )),
        MirStatement::LetVariantRef {
            name,
            subject,
            variant,
            field,
        } => out.push_str(&format!(
            "    letvariantref {name} {subject} {variant} {field}\n"
        )),
        MirStatement::ForgetVariant { subject } => {
            out.push_str(&format!("    forget {subject}\n"));
        }
        MirStatement::LetReturn { name, value } => {
            out.push_str(&format!("    letreturn {name}\n"));
            out.push_str(&dump_expr(value, 3));
        }
        MirStatement::SetDropFlag { name, value } => {
            out.push_str(&format!("    flag {name} {value}\n"));
        }
    }
}

fn terminator(out: &mut String, term: &Terminator) {
    match term {
        Terminator::Goto(target) => out.push_str(&format!("    -> goto {target}\n")),
        Terminator::Branch {
            condition,
            then_block,
            else_block,
        } => {
            out.push_str(&format!("    -> branch {then_block} {else_block}\n"));
            out.push_str(&dump_expr(condition, 3));
        }
        Terminator::Return { value } => {
            out.push_str("    -> return\n");
            match value {
                Some(value) => out.push_str(&dump_expr(value, 3)),
                None => out.push_str("      _\n"),
            }
        }
        Terminator::Raise { value } => {
            out.push_str("    -> raise\n");
            out.push_str(&dump_expr(value, 3));
        }
        Terminator::Switch {
            subject,
            arms,
            otherwise,
        } => {
            out.push_str(&format!("    -> switch {subject} {otherwise}\n"));
            for (pattern, target) in arms {
                out.push_str(&format!("      arm {target}\n"));
                out.push_str(&dump_pattern(pattern, 4));
            }
        }
        Terminator::SwitchType {
            subject,
            arms,
            otherwise,
        } => {
            out.push_str(&format!("    -> switchtype {subject} {otherwise}\n"));
            for (ty, target) in arms {
                out.push_str(&format!("      arm {target}\n"));
                match ty {
                    Some(ty) => out.push_str(&dump_type(ty, 4)),
                    None => out.push_str("        _\n"),
                }
            }
        }
        Terminator::Panic { msg } => {
            out.push_str("    -> panic\n");
            match msg {
                Some(msg) => out.push_str(&dump_expr(msg, 3)),
                None => out.push_str("      _\n"),
            }
        }
        Terminator::Unreachable => out.push_str("    -> unreachable\n"),
    }
}
