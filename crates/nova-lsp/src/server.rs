//! Boucle principale du serveur LSP `novalsp` : trames stdio,
//! synchronisation des documents, analyse du projet et publication des
//! diagnostics.
//!
//! Modèle v1 : synchronisation « full » (le client renvoie le document
//! entier à chaque modification ; les `contentChanges` avec `range`
//! sont tout de même acceptés). Le projet analysé pour un fichier est
//! sa racine devinée : le `mod.nx` ancêtre le plus haut s'il existe,
//! sinon le fichier lui-même. Chaque racine distincte est analysée une
//! fois par modification ; lorsqu'un fichier appartient à plusieurs
//! analyses (par ex. `main.nx` et `util.nx` ouverts), ses diagnostics
//! viennent de l'analyse où son `module_path` est le plus profond — la
//! qualification la plus canonique.

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nova_frontend::project::ProjectFile;

use crate::analyze::Analysis;
use crate::ide;
use crate::json::{self, Json};
use crate::lsp::{self, PositionEncoding};

const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

struct Document {
    path: PathBuf,
    text: String,
    version: i64,
}

pub struct Server {
    encoding: PositionEncoding,
    workspace_root: Option<PathBuf>,
    docs: HashMap<PathBuf, Document>,
    /// analyses par racine, reconstruites quand `dirty`
    analyses: HashMap<PathBuf, Analysis>,
    dirty: bool,
    /// uri → dernière charge utile publiée (détection des changements)
    published: HashMap<String, String>,
}

impl Server {
    fn new() -> Self {
        Self {
            encoding: PositionEncoding::Utf16,
            workspace_root: None,
            docs: HashMap::new(),
            analyses: HashMap::new(),
            dirty: false,
            published: HashMap::new(),
        }
    }

    /// Tampons non enregistrés, indexés par chemin canonique (la clé
    /// attendue par `project::load_with_overrides`).
    fn overrides(&self) -> HashMap<PathBuf, String> {
        self.docs
            .values()
            .map(|doc| {
                let key = std::fs::canonicalize(&doc.path).unwrap_or_else(|_| doc.path.clone());
                (key, doc.text.clone())
            })
            .collect()
    }

    /// Racine de projet d'un fichier : le `mod.nx` ancêtre le plus haut
    /// sans dépasser la racine LSP, sinon le fichier lui-même.
    fn project_root(&self, path: &Path) -> PathBuf {
        let mut best: Option<PathBuf> = None;
        let mut dir = path.parent();
        while let Some(current) = dir {
            let candidate = current.join("mod.nx");
            if candidate.is_file() {
                best = Some(candidate);
            }
            if self.workspace_root.as_deref() == Some(current) {
                break;
            }
            dir = current.parent();
        }
        best.unwrap_or_else(|| path.to_path_buf())
    }

    fn roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self
            .docs
            .values()
            .map(|doc| self.project_root(&doc.path))
            .collect();
        roots.sort();
        roots.dedup();
        roots
    }

    /// Reconstruit les analyses de toutes les racines si nécessaire.
    fn ensure_analyses(&mut self) {
        if !self.dirty {
            return;
        }
        let overrides = self.overrides();
        self.analyses.clear();
        for root in self.roots() {
            self.analyses
                .insert(root.clone(), crate::analyze::analyze(&root, &overrides));
        }
        self.dirty = false;
    }

    /// Analyse « propriétaire » d'un fichier : celle dont le
    /// `module_path` est le plus profond (qualification la plus
    /// canonique), à égalité la racine la plus petite pour la
    /// détermination.
    fn owner_of<'a>(&'a self, path: &Path) -> Option<(&'a Analysis, &'a ProjectFile)> {
        let mut best: Option<(&Analysis, &ProjectFile, usize, &Path)> = None;
        for (root, analysis) in &self.analyses {
            let Some(project) = &analysis.project else {
                continue;
            };
            for file in &project.files {
                if file.source.path() != path {
                    continue;
                }
                let depth = file.module_path.len();
                let better = match &best {
                    None => true,
                    Some((_, _, best_depth, best_root)) => {
                        depth > *best_depth || (depth == *best_depth && root.as_path() < *best_root)
                    }
                };
                if better {
                    best = Some((analysis, file, depth, root.as_path()));
                }
            }
        }
        best.map(|(analysis, file, _, _)| (analysis, file))
    }

    /// Publie les diagnostics de toutes les analyses (dédupliqués par
    /// URI, voir `owner_of`).
    fn publish_diagnostics(&mut self, output: &mut impl Write) -> io::Result<()> {
        self.ensure_analyses();
        // uri → (profondeur, racine, diagnostics JSON)
        let mut winners: HashMap<String, (usize, PathBuf, Vec<Json>)> = HashMap::new();
        for (root, analysis) in &self.analyses {
            let Some(project) = &analysis.project else {
                // analyse en échec : ses diagnostics restent valables
                // pour les fichiers qu'elle a pu charger
                for located in &analysis.diagnostics {
                    let uri = lsp::path_to_uri(located.source.path());
                    let payload =
                        lsp::diagnostic_json(&located.source, &located.diagnostic, self.encoding);
                    let entry = winners
                        .entry(uri)
                        .or_insert_with(|| (0, root.clone(), Vec::new()));
                    entry.2.push(payload);
                }
                continue;
            };
            let mut by_file: HashMap<&Path, Vec<Json>> = HashMap::new();
            for located in &analysis.diagnostics {
                by_file
                    .entry(located.source.path())
                    .or_default()
                    .push(lsp::diagnostic_json(
                        &located.source,
                        &located.diagnostic,
                        self.encoding,
                    ));
            }
            for file in &project.files {
                let depth = file.module_path.len();
                let uri = lsp::path_to_uri(file.source.path());
                let diags = by_file.remove(file.source.path()).unwrap_or_default();
                let replace = match winners.get(&uri) {
                    None => true,
                    Some((best_depth, best_root, _)) => {
                        depth > *best_depth
                            || (depth == *best_depth && root.as_path() < best_root.as_path())
                    }
                };
                if replace {
                    winners.insert(uri, (depth, root.clone(), diags));
                }
            }
        }

        let mut uris: Vec<String> = winners.keys().cloned().collect();
        // les URI autrefois publiés sans diagnostic doivent être purgés
        for uri in self.published.keys() {
            uris.push(uri.clone());
        }
        uris.sort();
        uris.dedup();

        for uri in uris {
            let diagnostics = winners
                .get(&uri)
                .map(|(_, _, diags)| diags.clone())
                .unwrap_or_default();
            // rien à publier pour un fichier propre jamais souligné
            if diagnostics.is_empty() && !self.published.contains_key(&uri) {
                continue;
            }
            let payload = json::write(&Json::Array(diagnostics.clone()));
            if self.published.get(&uri) == Some(&payload) {
                continue;
            }
            let is_empty = diagnostics.is_empty();
            let notification = json::object(vec![
                ("jsonrpc", json::string("2.0")),
                ("method", json::string("textDocument/publishDiagnostics")),
                (
                    "params",
                    json::object(vec![
                        ("uri", json::string(&uri)),
                        ("diagnostics", Json::Array(diagnostics)),
                    ]),
                ),
            ]);
            lsp::write_message(output, &notification)?;
            if is_empty {
                self.published.remove(&uri);
            } else {
                self.published.insert(uri, payload);
            }
        }
        Ok(())
    }

    fn respond(&self, output: &mut impl Write, id: &Json, result: Json) -> io::Result<()> {
        let message = json::object(vec![
            ("jsonrpc", json::string("2.0")),
            ("id", id.clone()),
            ("result", result),
        ]);
        lsp::write_message(output, &message)
    }

    fn respond_error(
        &self,
        output: &mut impl Write,
        id: &Json,
        code: i64,
        message: &str,
    ) -> io::Result<()> {
        let reply = json::object(vec![
            ("jsonrpc", json::string("2.0")),
            ("id", id.clone()),
            (
                "error",
                json::object(vec![
                    ("code", Json::Number(code.to_string())),
                    ("message", json::string(message)),
                ]),
            ),
        ]);
        lsp::write_message(output, &reply)
    }

    fn handle_request(
        &mut self,
        output: &mut impl Write,
        id: &Json,
        method: &str,
        params: Option<&Json>,
    ) -> io::Result<()> {
        match method {
            "initialize" => {
                let params = params.cloned().unwrap_or(Json::Null);
                if let Some(root_uri) = params.get("rootUri").and_then(Json::as_str) {
                    self.workspace_root = lsp::uri_to_path(root_uri);
                } else if let Some(root_path) = params.get("rootPath").and_then(Json::as_str) {
                    self.workspace_root = Some(PathBuf::from(root_path));
                }
                if let Some(encodings) = params
                    .get("capabilities")
                    .and_then(|c| c.get("general"))
                    .and_then(|g| g.get("positionEncodings"))
                    .and_then(Json::as_array)
                {
                    for encoding in encodings {
                        match encoding.as_str() {
                            Some("utf-8") => {
                                self.encoding = PositionEncoding::Utf8;
                                break;
                            }
                            Some("utf-32") => {
                                self.encoding = PositionEncoding::Utf32;
                                break;
                            }
                            Some("utf-16") => {
                                self.encoding = PositionEncoding::Utf16;
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                let capabilities = json::object(vec![
                    (
                        "textDocumentSync",
                        json::object(vec![
                            ("openClose", Json::Bool(true)),
                            // 1 = Incremental ; on accepte les deux
                            ("change", Json::Number("1".to_string())),
                        ]),
                    ),
                    ("hoverProvider", Json::Bool(true)),
                    ("definitionProvider", Json::Bool(true)),
                    (
                        "completionProvider",
                        json::object(vec![
                            ("triggerCharacters", Json::Array(vec![json::string(".")])),
                            ("resolveProvider", Json::Bool(false)),
                        ]),
                    ),
                ]);
                self.respond(
                    output,
                    id,
                    json::object(vec![
                        ("capabilities", capabilities),
                        (
                            "serverInfo",
                            json::object(vec![
                                ("name", json::string("novalsp")),
                                ("version", json::string(env!("CARGO_PKG_VERSION"))),
                            ]),
                        ),
                    ]),
                )
            }
            "shutdown" => self.respond(output, id, Json::Null),
            "textDocument/hover" => self.text_document_request(output, id, params, ide::hover),
            "textDocument/definition" => {
                self.text_document_request(output, id, params, ide::definition)
            }
            "textDocument/completion" => {
                self.text_document_request(output, id, params, ide::completion)
            }
            _ => self.respond_error(output, id, METHOD_NOT_FOUND, "méthode inconnue"),
        }
    }

    /// Requête sur un document : résout URI + position, trouve
    /// l'analyse propriétaire et délègue à `ide::*`.
    fn text_document_request(
        &mut self,
        output: &mut impl Write,
        id: &Json,
        params: Option<&Json>,
        handler: fn(&ProjectFile, &Analysis, lsp::Position, PositionEncoding) -> Option<Json>,
    ) -> io::Result<()> {
        let Some(params) = params else {
            return self.respond_error(output, id, INVALID_PARAMS, "params manquants");
        };
        let Some(uri) = params
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(Json::as_str)
        else {
            return self.respond_error(output, id, INVALID_PARAMS, "textDocument.uri manquant");
        };
        let Some(position_json) = params.get("position") else {
            return self.respond_error(output, id, INVALID_PARAMS, "position manquante");
        };
        let position = lsp::Position {
            line: position_json
                .get("line")
                .and_then(Json::as_u64)
                .unwrap_or(0) as u32,
            character: position_json
                .get("character")
                .and_then(Json::as_u64)
                .unwrap_or(0) as u32,
        };
        let Some(path) = lsp::uri_to_path(uri) else {
            return self.respond(output, id, Json::Null);
        };
        self.ensure_analyses();
        let encoding = self.encoding;
        let result = match self.owner_of(&path) {
            Some((analysis, file)) => handler(file, analysis, position, encoding),
            None => None,
        };
        self.respond(output, id, result.unwrap_or(Json::Null))
    }

    fn handle_notification(
        &mut self,
        output: &mut impl Write,
        method: &str,
        params: Option<&Json>,
    ) -> io::Result<()> {
        match method {
            "initialized" | "exit" | "$/cancelRequest" => {}
            "textDocument/didOpen" => {
                let Some(params) = params else { return Ok(()) };
                let Some(td) = params.get("textDocument") else {
                    return Ok(());
                };
                let (Some(uri), Some(text)) = (
                    td.get("uri").and_then(Json::as_str),
                    td.get("text").and_then(Json::as_str),
                ) else {
                    return Ok(());
                };
                let Some(path) = lsp::uri_to_path(uri) else {
                    return Ok(());
                };
                let version = td.get("version").and_then(Json::as_i64).unwrap_or(0);
                self.docs.insert(
                    path.clone(),
                    Document {
                        path,
                        text: text.to_string(),
                        version,
                    },
                );
                self.dirty = true;
                self.publish_diagnostics(output)?;
            }
            "textDocument/didChange" => {
                let Some(params) = params else { return Ok(()) };
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str)
                else {
                    return Ok(());
                };
                let Some(path) = lsp::uri_to_path(uri) else {
                    return Ok(());
                };
                let Some(changes) = params.get("contentChanges").and_then(Json::as_array) else {
                    return Ok(());
                };
                let Some(doc) = self.docs.get_mut(&path) else {
                    return Ok(());
                };
                for change in changes {
                    if let Some(range) = change.get("range") {
                        // changement incrémental
                        let start = range.get("start");
                        let end = range.get("end");
                        let (Some(start), Some(end), Some(text)) = (
                            start.and_then(|p| {
                                Some(lsp::Position {
                                    line: p.get("line")?.as_u64()? as u32,
                                    character: p.get("character")?.as_u64()? as u32,
                                })
                            }),
                            end.and_then(|p| {
                                Some(lsp::Position {
                                    line: p.get("line")?.as_u64()? as u32,
                                    character: p.get("character")?.as_u64()? as u32,
                                })
                            }),
                            change.get("text").and_then(Json::as_str),
                        ) else {
                            continue;
                        };
                        let (Some(from), Some(to)) = (
                            lsp::offset_of(&doc.text, start, self.encoding),
                            lsp::offset_of(&doc.text, end, self.encoding),
                        ) else {
                            continue;
                        };
                        doc.text.replace_range(from..to, text);
                    } else if let Some(text) = change.get("text").and_then(Json::as_str) {
                        doc.text = text.to_string();
                    }
                }
                if let Some(version) = params
                    .get("textDocument")
                    .and_then(|td| td.get("version"))
                    .and_then(Json::as_i64)
                {
                    doc.version = version;
                }
                self.dirty = true;
                self.publish_diagnostics(output)?;
            }
            "textDocument/didClose" => {
                let Some(params) = params else { return Ok(()) };
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|td| td.get("uri"))
                    .and_then(Json::as_str)
                else {
                    return Ok(());
                };
                if let Some(path) = lsp::uri_to_path(uri) {
                    self.docs.remove(&path);
                    self.dirty = true;
                    self.publish_diagnostics(output)?;
                }
            }
            "textDocument/didSave" => {
                self.dirty = true;
                self.publish_diagnostics(output)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn run(&mut self) -> io::Result<ExitCode> {
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let stdout = io::stdout();
        let mut output = stdout.lock();

        while let Some(body) = lsp::read_message(&mut input)? {
            let message = match json::parse(&body) {
                Ok(message) => message,
                Err(_) => continue,
            };
            let method = message.get("method").and_then(Json::as_str);
            let id = message.get("id").cloned();
            let params = message.get("params");

            match (method, id) {
                (Some(method), Some(id)) => {
                    if method == "exit" {
                        return Ok(ExitCode::SUCCESS);
                    }
                    self.handle_request(&mut output, &id, method, params)?;
                }
                (Some(method), None) => {
                    if method == "exit" {
                        return Ok(ExitCode::SUCCESS);
                    }
                    self.handle_notification(&mut output, method, params)?;
                }
                (None, Some(id)) => {
                    // réponse à une requête serveur→client : ignorée
                    let _ = id;
                }
                (None, None) => {}
            }
        }
        Ok(ExitCode::SUCCESS)
    }
}

pub fn run() -> ExitCode {
    let mut server = Server::new();
    match server.run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("novalsp : erreur d'E/S : {error}");
            ExitCode::FAILURE
        }
    }
}
