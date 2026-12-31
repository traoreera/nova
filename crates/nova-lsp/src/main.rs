//! `novalsp` : serveur de langage LSP pour NOVA (.nx), consommé par
//! Zed via l'extension du dépôt. Communication JSON-RPC sur stdio,
//! sans dépendance externe.

mod analyze;
mod ide;
mod json;
mod lsp;
mod server;

use std::process::ExitCode;

fn main() -> ExitCode {
    server::run()
}
