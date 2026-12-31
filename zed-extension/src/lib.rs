//! Extension Zed pour NOVA (.nx).
//!
//! Lance le serveur de langage `novalsp` (crate `nova-lsp` du dépôt) sur
//! stdio. Le binaire doit être dans le `PATH` — par exemple via
//! `cargo install --path crates/nova-lsp` depuis la racine du dépôt.

use zed_extension_api as zed;

struct NovaExtension;

impl zed::Extension for NovaExtension {
    fn new() -> Self {
        NovaExtension
    }

    fn language_server_command(
        &mut self,
        _language_server_id: &zed::LanguageServerId,
        _worktree: &zed::Worktree,
    ) -> zed::Result<zed::Command> {
        Ok(zed::Command {
            command: "novalsp".to_string(),
            args: vec![],
            env: Default::default(),
        })
    }
}

zed::register_extension!(NovaExtension);
