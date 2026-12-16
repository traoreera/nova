//! Contrat ABI entre le code généré et le runtime C
//! (`std/mod.c`, compagnon de `std/mod.nx` lié à chaque binaire) : futures et
//! arguments de la ligne de commande. Les autres services système vivent dans
//! les unités C compagnons de la std (`std/<module>/mod.c`, nova.md §23.20),
//! déclarées côté NOVA par les `@extern("C")` du module qui les possède.
//!
//! C'est la seule source, côté Rust, de ce que les deux côtés partagent : les
//! fonctions `nova_rt_*` importées, l'en-tête `{poll, drop}` de toute future
//! (`NovaFuture` en C) et les signatures de ses callbacks. Le test
//! `nova-cli/tests/async_abi.rs` relit `std/mod.c` et échoue s'il diverge.
//! Le reste de l'état d'une future (fibre, `done`, slot d'exception,
//! arguments, résultat) n'appartient qu'au codegen.

/// Fonction du runtime C appelée par le code généré.
pub struct RuntimeImport {
    pub name: &'static str,
    /// type LLVM du retour (`void`, `ptr`, `i1`…)
    pub ret: &'static str,
    /// types LLVM des paramètres
    pub params: &'static [&'static str],
}

pub const ASYNC_RUNTIME_IMPORTS: &[RuntimeImport] = &[
    RuntimeImport {
        name: "nova_rt_fiber_create",
        ret: "ptr",
        params: &["ptr", "ptr"],
    },
    RuntimeImport {
        name: "nova_rt_fiber_resume",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_fiber_yield",
        ret: "void",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_fiber_destroy",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_spawn",
        ret: "ptr",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_shutdown",
        ret: "void",
        params: &[],
    },
    // arguments : `set_args` est appelé par le `main` C ; les deux suivants
    // sont lus par `std::env` via ses propres `@extern("C")`
    RuntimeImport {
        name: "nova_rt_set_args",
        ret: "void",
        params: &["i32", "ptr"],
    },
    RuntimeImport {
        name: "nova_rt_arg_count",
        ret: "i64",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_arg",
        ret: "ptr",
        params: &["i64"],
    },
];

/// Indice du callback `poll` dans l'en-tête d'une future.
pub const FUTURE_POLL_SLOT: usize = 0;
/// Indice du callback `drop` dans l'en-tête d'une future.
pub const FUTURE_DROP_SLOT: usize = 1;
/// `poll(future, out, exception_out) -> prête ?`
pub const FUTURE_POLL_SIG: (&str, &[&str]) = ("i1", &["ptr", "ptr", "ptr"]);
/// `drop(future)`
pub const FUTURE_DROP_SIG: (&str, &[&str]) = ("void", &["ptr"]);

/// Lignes `declare` des fonctions du runtime.
pub(super) fn emit_runtime_declarations(out: &mut String) {
    for import in ASYNC_RUNTIME_IMPORTS {
        out.push_str(&format!(
            "declare {} @{}({})\n",
            import.ret,
            import.name,
            import.params.join(", ")
        ));
    }
}
