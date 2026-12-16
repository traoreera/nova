//! Contrat ABI entre le code généré et le runtime C
//! (`crates/nova-cli/runtime/async.c`, lié à chaque binaire) : futures, plus
//! quelques services système (arguments, errno) lus par la std.
//!
//! C'est la seule source, côté Rust, de ce que les deux côtés partagent : les
//! fonctions `nova_rt_*` importées, l'en-tête `{poll, drop}` de toute future
//! (`NovaFuture` en C) et les signatures de ses callbacks. Le test
//! `nova-cli/tests/async_abi.rs` relit `async.c` et échoue s'il diverge.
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
    // système : appelé par le `main` C ; les suivants sont lus par la std
    // (`std::env`, `std::filesystem`) via leurs propres `@extern("C")`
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
    RuntimeImport {
        name: "nova_rt_errno",
        ret: "i32",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_errno_kind",
        ret: "i32",
        params: &["i32"],
    },
    RuntimeImport {
        name: "nova_rt_errno_of_kind",
        ret: "i32",
        params: &["i32"],
    },
    RuntimeImport {
        name: "nova_rt_path_kind",
        ret: "i32",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_dirent_name",
        ret: "ptr",
        params: &["ptr"],
    },
    // processus : lus par `std::process`
    RuntimeImport {
        name: "nova_rt_process_spawn",
        ret: "ptr",
        params: &["ptr", "i64", "i32", "ptr", "ptr", "i64", "i32"],
    },
    RuntimeImport {
        name: "nova_rt_process_wait",
        ret: "i32",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_process_stdout",
        ret: "ptr",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_process_stdout_len",
        ret: "i64",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_process_stderr",
        ret: "ptr",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_process_stderr_len",
        ret: "i64",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_process_free",
        ret: "void",
        params: &["ptr"],
    },
    // entrée standard : lue par `std::io`
    RuntimeImport {
        name: "nova_rt_stdin_line",
        ret: "ptr",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_stdin_all",
        ret: "ptr",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_buffer_data",
        ret: "ptr",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_buffer_len",
        ret: "i64",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_buffer_free",
        ret: "void",
        params: &["ptr"],
    }, // threads système, verrous, conditions et atomiques (`std::threading`)
    RuntimeImport {
        name: "nova_rt_thread_spawn",
        ret: "ptr",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_thread_join",
        ret: "i32",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_available_parallelism",
        ret: "i64",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_sleep_ns",
        ret: "void",
        params: &["i64"],
    },
    RuntimeImport {
        name: "nova_rt_mutex_new",
        ret: "ptr",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_mutex_lock",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_mutex_unlock",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_mutex_free",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_cond_new",
        ret: "ptr",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_cond_wait",
        ret: "void",
        params: &["ptr", "ptr"],
    },
    RuntimeImport {
        name: "nova_rt_cond_signal",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_cond_broadcast",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_cond_free",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_atomic_add",
        ret: "i64",
        params: &["ptr", "i64"],
    },
    RuntimeImport {
        name: "nova_rt_atomic_load",
        ret: "i64",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_atomic_store",
        ret: "void",
        params: &["ptr", "i64"],
    },
    RuntimeImport {
        name: "nova_rt_atomic_compare_swap",
        ret: "i64",
        params: &["ptr", "i64", "i64"],
    },
    // réseau (`std::networking`, nova.md §23.17)
    RuntimeImport {
        name: "nova_rt_addr_new",
        ret: "ptr",
        params: &[],
    },
    RuntimeImport {
        name: "nova_rt_addr_free",
        ret: "void",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_addr_port",
        ret: "i32",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_addr_ip",
        ret: "ptr",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_addr_is_v6",
        ret: "i32",
        params: &["ptr"],
    },
    RuntimeImport {
        name: "nova_rt_tcp_connect",
        ret: "i32",
        params: &["ptr", "i32"],
    },
    RuntimeImport {
        name: "nova_rt_tcp_listen",
        ret: "i32",
        params: &["ptr", "i32", "i32"],
    },
    RuntimeImport {
        name: "nova_rt_udp_bind",
        ret: "i32",
        params: &["ptr", "i32"],
    },
    RuntimeImport {
        name: "nova_rt_tcp_accept",
        ret: "i32",
        params: &["i32", "ptr"],
    },
    RuntimeImport {
        name: "nova_rt_socket_addr",
        ret: "i32",
        params: &["i32", "i32", "ptr"],
    },
    RuntimeImport {
        name: "nova_rt_socket_recv",
        ret: "i64",
        params: &["i32", "ptr", "i64"],
    },
    RuntimeImport {
        name: "nova_rt_socket_send_all",
        ret: "i32",
        params: &["i32", "ptr", "i64"],
    },
    RuntimeImport {
        name: "nova_rt_udp_send_to",
        ret: "i64",
        params: &["i32", "ptr", "i64", "ptr", "i32"],
    },
    RuntimeImport {
        name: "nova_rt_udp_recv_from",
        ret: "i64",
        params: &["i32", "ptr", "i64", "ptr"],
    },
    RuntimeImport {
        name: "nova_rt_socket_timeout",
        ret: "i32",
        params: &["i32", "i32", "i64"],
    },
    RuntimeImport {
        name: "nova_rt_socket_shutdown",
        ret: "i32",
        params: &["i32", "i32"],
    },
    RuntimeImport {
        name: "nova_rt_socket_close",
        ret: "void",
        params: &["i32"],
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
