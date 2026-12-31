//! Sérialisation textuelle de la table des symboles d'un fichier
//! (`nova resolve`).
//!
//! C'est la référence de `selfhost/resolve.nx` (étape 4 de
//! `docs/auto-hebergement.md`) : les deux écrivent le même texte pour le
//! `Program` que `resolve::collect` construit sur l'AST brut d'un fichier
//! (`parser::parse_raw`, sans renommage des liaisons ni expansion des
//! méthodes par défaut des interfaces). Les résumés d'origine des références
//! (`call_origins`) relèvent de l'ownership et ne sont pas écrits.
//!
//! Format, chaque table triée par clé (ordre des octets) :
//!
//! ```text
//! struct Nom [T, U] repr_c align N|_
//!   field nom: type
//! enum Nom [T]
//!   variant Nom (type, type)
//! interface Nom [P] @ début:fin
//!   method nom default|required <signature>
//! impl Interface [args] for cible params [T] bounds {…} slot id @ début:fin
//! fn nom <signature>
//! method Type::slot <signature> @ début:fin
//! index Type::nom = slot slot
//! ```
//!
//! puis les diagnostics (`! début fin cause|attendu|trouvé|aide`). Un fichier
//! dont l'analyse syntaxique échoue n'écrit que ses diagnostics.

use crate::resolve::{BoundRef, FnSig, Program};
use crate::types::Ty;

/// Texte de la table `program`, suivi des `diagnostics`.
pub fn dump(program: &Program, diagnostics: &[crate::diagnostic::Diagnostic]) -> String {
    let mut out = String::new();

    let mut structs: Vec<_> = program.structs.values().collect();
    structs.sort_by(|a, b| a.name.cmp(&b.name));
    for info in structs {
        out.push_str(&format!(
            "struct {} {}{} align {}\n",
            info.name,
            names(&info.type_params),
            if info.repr_c { " repr_c" } else { "" },
            info.align.map_or("_".to_string(), |a| a.to_string())
        ));
        for (name, ty) in &info.fields {
            out.push_str(&format!("  field {}: {}\n", name, ty.display()));
        }
    }

    let mut enums: Vec<_> = program.enums.values().collect();
    enums.sort_by(|a, b| a.name.cmp(&b.name));
    for info in enums {
        out.push_str(&format!(
            "enum {} {}\n",
            info.name,
            names(&info.type_params)
        ));
        for (name, payload) in &info.variants {
            out.push_str(&format!("  variant {} ({})\n", name, tys(payload)));
        }
    }

    let mut interfaces: Vec<_> = program.interfaces.values().collect();
    interfaces.sort_by(|a, b| a.name.cmp(&b.name));
    for info in interfaces {
        out.push_str(&format!(
            "interface {} {}{}\n",
            info.name,
            names(&info.type_params),
            span(program.interface_spans.get(&info.name))
        ));
        for (name, sig, default) in &info.methods {
            out.push_str(&format!(
                "  method {} {} {}\n",
                name,
                if *default { "default" } else { "required" },
                signature(sig)
            ));
        }
    }

    for imp in &program.impls {
        out.push_str(&format!(
            "impl {} [{}] for {} params {} bounds {} slot {} @ {}:{}\n",
            imp.interface,
            tys(&imp.interface_args),
            imp.target.display(),
            names(&imp.impl_params),
            bounds(&imp.bounds),
            imp.slot_id,
            imp.span.start,
            imp.span.end
        ));
    }

    let mut functions: Vec<_> = program.functions.iter().collect();
    functions.sort_by(|a, b| a.0.cmp(b.0));
    for (name, sig) in functions {
        out.push_str(&format!("fn {} {}\n", name, signature(sig)));
    }

    let mut methods: Vec<_> = program.methods.iter().collect();
    methods.sort_by(|a, b| a.0.cmp(b.0));
    for (key, sig) in methods {
        out.push_str(&format!(
            "method {}::{} {}{}\n",
            key.0,
            key.1,
            signature(sig),
            span(program.method_spans.get(key))
        ));
    }

    let mut index: Vec<_> = program.method_index.iter().collect();
    index.sort_by(|a, b| a.0.cmp(b.0));
    for (key, slots) in index {
        out.push_str(&format!(
            "index {}::{} = {}\n",
            key.0,
            key.1,
            slots.join(" ")
        ));
    }

    for diagnostic in diagnostics {
        out.push_str(&crate::ast_dump::dump_diagnostic(diagnostic));
    }
    out
}

fn span(span: Option<&crate::source::Span>) -> String {
    span.map_or(String::new(), |s| format!(" @ {}:{}", s.start, s.end))
}

fn names(list: &[String]) -> String {
    format!("[{}]", list.join(", "))
}

fn tys(list: &[Ty]) -> String {
    list.iter().map(Ty::display).collect::<Vec<_>>().join(", ")
}

fn bound(b: &BoundRef) -> String {
    if b.args.is_empty() {
        b.interface.clone()
    } else {
        format!("{}<{}>", b.interface, tys(&b.args))
    }
}

fn bounds(list: &[(String, Vec<BoundRef>)]) -> String {
    let parts: Vec<String> = list
        .iter()
        .map(|(param, bs)| {
            format!(
                "{}: {}",
                param,
                bs.iter().map(bound).collect::<Vec<_>>().join(" + ")
            )
        })
        .collect();
    format!("{{{}}}", parts.join("; "))
}

/// `(A, B) -> R` suivi des attributs de la signature.
fn signature(sig: &FnSig) -> String {
    let mut flags = String::new();
    for (on, name) in [
        (sig.is_async, " async"),
        (sig.is_extern, " extern"),
        (sig.is_export, " export"),
        (sig.is_unsafe, " unsafe"),
        (sig.has_body, " body"),
        (sig.is_static, " static"),
    ] {
        if on {
            flags.push_str(name);
        }
    }
    let receiver = match sig.self_ref {
        None => "value",
        Some(false) => "ref",
        Some(true) => "refmut",
    };
    format!(
        "({}) -> {}{} tparams {} impl {} self {} form {} bounds {} iface {}",
        tys(&sig.params),
        sig.ret.display(),
        flags,
        names(&sig.type_params),
        sig.impl_param_count,
        receiver,
        sig.self_form.as_ref().map_or("_".to_string(), Ty::display),
        bounds(&sig.bounds),
        sig.interface.as_deref().unwrap_or("_")
    )
}
