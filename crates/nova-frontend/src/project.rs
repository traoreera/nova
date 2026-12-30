use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{
    AstFile, Block, ElseBranch, Expr, ExprKind, FunctionDecl, MatchArmBody, ModDecl, Pattern,
    Statement, StatementKind, TopLevelItem, Type, TypeArg,
};
use crate::diagnostic::{Diagnostic, DiagnosticPhase};
use crate::parser;
use crate::source::{SourceFile, Span};

/// Extension des fichiers source NOVA : `mod foo;` charge `foo.nx` ou
/// `foo/mod.nx`, et la bibliothèque standard commence à `std/mod.nx`.
pub const SOURCE_EXTENSION: &str = "nx";

/// Ancienne extension (`.nova`) : plus chargée, seulement signalée pour
/// guider la migration d'un projet existant.
const LEGACY_EXTENSION: &str = "nova";

/// `mod.nx` : fichier racine d'un module répertoire.
fn module_index() -> String {
    format!("mod.{SOURCE_EXTENSION}")
}

#[derive(Clone, Debug)]
pub struct ProjectFile {
    pub source: SourceFile,
    pub ast: AstFile,
    pub module_path: Vec<String>,
    /// Unité C compagnon (`nova.md` §23.20) : `x.c` à côté de `x.nx`
    /// (`foo/mod.c` pour `foo/mod.nx`), compilée et liée par `nova build`.
    pub c_companion: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct LocatedDiagnostic {
    pub source: SourceFile,
    pub diagnostic: Diagnostic,
}

#[derive(Clone, Debug)]
pub struct LoadedProject {
    pub files: Vec<ProjectFile>,
    pub diagnostics: Vec<LocatedDiagnostic>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SymbolKind {
    Module,
    Function,
    Type,
    Variant,
    Method,
}

#[derive(Default)]
struct Catalog {
    modules: HashSet<String>,
    symbols: HashMap<String, SymbolKind>,
    /// noms des liaisons locales de la fonction en cours de normalisation :
    /// un nom de variable masque une fonction de même nom en position de
    /// valeur
    locals: std::cell::RefCell<HashSet<String>>,
    /// noms qualifiés des interfaces déclarées dans le projet
    interfaces: HashSet<String>,
    /// variantes nues visibles dans le module qui déclare leur enum :
    /// `module::Variante` → `module::Enum::Variante`. Une variante nommée
    /// par deux enums du même module n'y figure pas (elle reste ambiguë).
    local_variants: HashMap<String, String>,
}

pub fn load(root: &Path) -> Result<LoadedProject, String> {
    let mut project = load_with_overrides(root, &HashMap::new())?;
    prune_std(&mut project);
    Ok(project)
}

/// `load` avec des textes qui remplacent ceux du disque, indexés par le
/// chemin canonique du fichier : utilisé par le serveur de langage pour
/// analyser les tampons non enregistrés. Un fichier sans `mod` déclaré
/// est quand même chargé ; les textes des fichiers non surchargés sont
/// lus normalement. Contrairement à `load`, toute la std reste chargée
/// (complétion de `use std::…`, survol) : `prune_std` ne sert qu'à la
/// compilation.
pub fn load_with_overrides(
    root: &Path,
    overrides: &HashMap<PathBuf, String>,
) -> Result<LoadedProject, String> {
    let text = read_source(root, overrides)
        .map_err(|error| format!("lecture de {} : {error}", root.display()))?;
    let root_dir = root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let mut project = LoadedProject {
        files: Vec::new(),
        diagnostics: Vec::new(),
    };
    let mut visited = HashSet::new();
    load_file(
        root.to_path_buf(),
        text,
        Vec::new(),
        root_dir,
        None,
        overrides,
        &mut visited,
        &mut project,
    );
    load_std(overrides, &mut visited, &mut project);
    Ok(project)
}

/// Modules de la std chargés pour tout programme : ceux que le compilateur
/// nomme lui-même (`Option`/`Result`, `Ord`, `Box`, `Vec`, `Iterator` pour `for x in it`, les erreurs d'E/S,
/// `StringBuilder`). Les autres ne le sont que si le programme les cite.
const STD_BASE_MODULES: [&str; 7] = ["core", "cmp", "boxed", "collections", "iter", "io", "text"];

/// Les `m` des occurrences `std::m` d'un texte source (commentaires et
/// chaînes comprises : une sur-approximation charge un module de trop, jamais
/// un de moins).
fn std_references(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i + 5 <= bytes.len() {
        if &bytes[i..i + 5] == b"std::" {
            let mut j = i + 5;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j > i + 5 {
                found.push(text[i + 5..j].to_string());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    // `format(…)` est réécrit par le parseur en appels à `std::fmt` (§23.48)
    if text.contains("format(") {
        found.push("fmt".to_string());
    }
    found
}

/// Retire du projet les modules de la std que ni le programme ni un module
/// retenu ne cite (`std::nom`, transitivement) : leur IR, leurs unités C
/// compagnons et leurs bibliothèques `@link` ne pèsent alors pas sur un
/// programme qui ne s'en sert pas (`nova.md` §23.46). `std/mod.nx` reste.
fn prune_std(project: &mut LoadedProject) {
    let top = |file: &ProjectFile| -> Option<String> {
        match file.module_path.as_slice() {
            [root, name, ..] if root == "std" => Some(name.clone()),
            _ => None,
        }
    };
    let declared: HashSet<String> = project
        .files
        .iter()
        .filter_map(|file| match file.module_path.as_slice() {
            [root, name] if root == "std" => Some(name.clone()),
            _ => None,
        })
        .collect();
    let mut kept: HashSet<String> = STD_BASE_MODULES
        .iter()
        .filter(|name| declared.contains(**name))
        .map(|name| name.to_string())
        .collect();
    loop {
        let mut grew = false;
        for file in &project.files {
            let reads = match top(file) {
                Some(name) => kept.contains(&name),
                None => file.module_path.first().map(String::as_str) != Some("std"),
            };
            if !reads {
                continue;
            }
            for name in std_references(file.source.text()) {
                if declared.contains(&name) && kept.insert(name) {
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    let mut removed: HashSet<PathBuf> = HashSet::new();
    project.files.retain(|file| match top(file) {
        Some(name) if !kept.contains(&name) => {
            removed.insert(file.source.path().to_path_buf());
            false
        }
        _ => true,
    });
    project
        .diagnostics
        .retain(|located| !removed.contains(located.source.path()));
}

/// Texte d'un fichier source : surcharge du tampon si présente, sinon
/// le disque. La clé est le chemin canonique (comme `visited`).
fn read_source(path: &Path, overrides: &HashMap<PathBuf, String>) -> std::io::Result<String> {
    let identity = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(text) = overrides.get(&identity) {
        return Ok(text.clone());
    }
    fs::read_to_string(path)
}

/// Unité C compagnon d'un fichier de module : même chemin, extension `.c`,
/// si ce fichier existe (`nova.md` §23.20).
pub fn c_companion(path: &Path) -> Option<PathBuf> {
    let companion = path.with_extension("c");
    companion.is_file().then_some(companion)
}

/// Unités C compagnons du projet, dans l'ordre de chargement des modules.
pub fn c_companions(project: &LoadedProject) -> Vec<PathBuf> {
    project
        .files
        .iter()
        .filter_map(|file| file.c_companion.clone())
        .collect()
}

/// Répertoire de la bibliothèque standard : variable `NOVA_STDLIB`,
/// puis `std/` sous le répertoire courant, puis à côté de
/// l'exécutable (pour les layouts `target/<profile>/nova`).
fn std_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("NOVA_STDLIB") {
        let path = PathBuf::from(dir);
        if path.join(module_index()).is_file() {
            return Some(path);
        }
    }
    let mut candidates = vec![PathBuf::from("std")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("std"));
            candidates.push(dir.join("../std"));
            candidates.push(dir.join("../../std"));
        }
    }
    candidates
        .into_iter()
        .find(|dir| dir.join(module_index()).is_file())
}

/// Charge `std/mod.nx` comme module `std` : ses déclarations `mod`
/// tirent le reste de la bibliothèque. Les `impl` de la std sont
/// enregistrés globalement — leurs méthodes sont disponibles dans tout
/// programme sans `use` (effet prélude) ; les fonctions et types libres
/// s'importent par `use std::<module>` ou chemins qualifiés.
fn load_std(
    overrides: &HashMap<PathBuf, String>,
    visited: &mut HashSet<PathBuf>,
    project: &mut LoadedProject,
) {
    let Some(std) = std_dir() else {
        return;
    };
    let entry = std.join(module_index());
    let Ok(text) = read_source(&entry, overrides) else {
        return;
    };
    load_file(
        entry,
        text,
        vec!["std".to_string()],
        std,
        None,
        overrides,
        visited,
        project,
    );
}

#[allow(clippy::too_many_arguments)]
fn load_file(
    path: PathBuf,
    text: String,
    module_path: Vec<String>,
    module_dir: PathBuf,
    declared_at: Option<(SourceFile, Span, String)>,
    overrides: &HashMap<PathBuf, String>,
    visited: &mut HashSet<PathBuf>,
    project: &mut LoadedProject,
) {
    let identity = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if !visited.insert(identity) {
        if let Some((source, span, name)) = declared_at {
            project.diagnostics.push(LocatedDiagnostic {
                source,
                diagnostic: Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    span,
                    format!("le module '{name}' référence un fichier déjà chargé"),
                ),
            });
        }
        return;
    }

    let source = SourceFile::new(path.clone(), text);
    let parsed = parser::parse_unexpanded(&source);
    project
        .diagnostics
        .extend(
            parsed
                .diagnostics
                .into_iter()
                .map(|diagnostic| LocatedDiagnostic {
                    source: source.clone(),
                    diagnostic,
                }),
        );
    let child_declarations: Vec<ModDecl> = parsed
        .file
        .items
        .iter()
        .filter_map(|item| match item {
            TopLevelItem::Mod(decl) => Some(decl.clone()),
            _ => None,
        })
        .collect();
    project.files.push(ProjectFile {
        source: source.clone(),
        ast: parsed.file,
        module_path: module_path.clone(),
        c_companion: c_companion(&path),
    });

    let mut declared_names = HashSet::new();
    for declaration in child_declarations {
        if !declared_names.insert(declaration.name.name.clone()) {
            project.diagnostics.push(LocatedDiagnostic {
                source: source.clone(),
                diagnostic: Diagnostic::new(
                    DiagnosticPhase::Semantic,
                    declaration.name.span,
                    format!("module '{}' déclaré plusieurs fois", declaration.name.name),
                ),
            });
            continue;
        }

        let child_path = match module_file(&module_dir, &declaration) {
            Ok(path) => path,
            Err(diagnostic) => {
                project.diagnostics.push(LocatedDiagnostic {
                    source: source.clone(),
                    diagnostic: *diagnostic,
                });
                continue;
            }
        };
        let child_text = match read_source(&child_path, overrides) {
            Ok(text) => text,
            Err(error) => {
                project.diagnostics.push(LocatedDiagnostic {
                    source: source.clone(),
                    diagnostic: Diagnostic::new(
                        DiagnosticPhase::Semantic,
                        declaration.span,
                        format!("lecture de {} : {error}", child_path.display()),
                    ),
                });
                continue;
            }
        };
        let mut child_module_path = module_path.clone();
        child_module_path.push(declaration.name.name.clone());
        let child_module_dir = module_dir.join(&declaration.name.name);
        load_file(
            child_path,
            child_text,
            child_module_path,
            child_module_dir,
            Some((source.clone(), declaration.span, declaration.name.name)),
            overrides,
            visited,
            project,
        );
    }
}

/// Fichier d'un module déclaré par `mod foo;` dans `module_dir` :
/// `foo.nx` ou `foo/mod.nx`, l'un des deux exactement. Sinon, le diagnostic
/// (ambiguïté, ou fichier introuvable avec une aide si un `foo.nova` de
/// l'ancienne extension existe).
fn module_file(module_dir: &Path, declaration: &ModDecl) -> Result<PathBuf, Box<Diagnostic>> {
    let name = &declaration.name.name;
    let flat_path = module_dir.join(format!("{name}.{SOURCE_EXTENSION}"));
    let directory_path = module_dir.join(name).join(module_index());
    match (flat_path.is_file(), directory_path.is_file()) {
        (true, true) => Err(Box::new(Diagnostic::new(
            DiagnosticPhase::Semantic,
            declaration.span,
            format!(
                "module '{name}' est ambigu : {} et {} existent",
                flat_path.display(),
                directory_path.display()
            ),
        ))),
        (true, false) => Ok(flat_path),
        (false, true) => Ok(directory_path),
        (false, false) => {
            let mut diagnostic = Diagnostic::new(
                DiagnosticPhase::Semantic,
                declaration.span,
                format!(
                    "fichier du module '{name}' introuvable (attendu {} ou {})",
                    flat_path.display(),
                    directory_path.display()
                ),
            );
            // un fichier à l'ancienne extension : indiquer le renommage
            let legacy = [
                flat_path.with_extension(LEGACY_EXTENSION),
                directory_path.with_extension(LEGACY_EXTENSION),
            ];
            if let Some(old) = legacy.iter().find(|p| p.is_file()) {
                diagnostic = diagnostic.with_help(format!(
                    "{} existe : les sources NOVA portent désormais l'extension .{SOURCE_EXTENSION}",
                    old.display()
                ));
            }
            Err(Box::new(diagnostic))
        }
    }
}

pub fn resolve_imports(project: &mut LoadedProject) -> Vec<LocatedDiagnostic> {
    let mut catalog = build_catalog(&project.files);
    let mut diagnostics = Vec::new();
    let mut aliases_by_file = Vec::with_capacity(project.files.len());
    let mut unresolved_imports = Vec::new();

    for (file_index, file) in project.files.iter().enumerate() {
        let current = &file.module_path;
        let current_name = join_path(current);
        let mut aliases = HashMap::new();
        for module in &catalog.modules {
            if parent_path(module).as_deref() == Some(current_name.as_str()) {
                if let Some(name) = module.rsplit("::").next() {
                    aliases.insert(name.to_string(), module.clone());
                }
            }
        }

        for item in &file.ast.items {
            let TopLevelItem::Use(declaration) = item else {
                continue;
            };
            let Some(target) = resolve_import_path(&declaration.path, current, &aliases, &catalog)
            else {
                unresolved_imports.push((file_index, declaration.clone()));
                continue;
            };
            if let Err(diagnostic) = bind_import(
                &file.source,
                declaration,
                current,
                target,
                &mut aliases,
                &catalog,
            ) {
                diagnostics.push(*diagnostic);
            }
        }
        aliases_by_file.push(aliases);
    }

    register_methods(&project.files, &aliases_by_file, &mut catalog);
    while !unresolved_imports.is_empty() {
        let previous_count = unresolved_imports.len();
        let mut next_unresolved = Vec::new();
        for (file_index, declaration) in std::mem::take(&mut unresolved_imports) {
            let file = &project.files[file_index];
            let aliases = &mut aliases_by_file[file_index];
            if let Some(target) =
                resolve_import_path(&declaration.path, &file.module_path, aliases, &catalog)
            {
                if let Err(diagnostic) = bind_import(
                    &file.source,
                    &declaration,
                    &file.module_path,
                    target,
                    aliases,
                    &catalog,
                ) {
                    diagnostics.push(*diagnostic);
                }
            } else {
                next_unresolved.push((file_index, declaration));
            }
        }
        if next_unresolved.len() == previous_count {
            for (file_index, declaration) in next_unresolved {
                let file = &project.files[file_index];
                diagnostics.push(LocatedDiagnostic {
                    source: file.source.clone(),
                    diagnostic: Diagnostic::new(
                        DiagnosticPhase::Semantic,
                        declaration.path.span,
                        format!(
                            "élément importé '{}' introuvable",
                            display_path(&declaration.path)
                        ),
                    ),
                });
            }
            break;
        }
        unresolved_imports = next_unresolved;
        register_methods(&project.files, &aliases_by_file, &mut catalog);
    }

    for (file, aliases) in project.files.iter_mut().zip(&aliases_by_file) {
        normalize_file(file, aliases, &catalog);
        file.ast.visible_interfaces = Some(visible_interfaces(file, aliases, &catalog));
    }
    // méthodes par défaut des interfaces (std comprise), une fois les noms
    // d'interfaces qualifiés
    let mut asts: Vec<&mut crate::ast::AstFile> =
        project.files.iter_mut().map(|file| &mut file.ast).collect();
    crate::interfaces::expand_defaults(&mut asts);
    diagnostics
}

fn bind_import(
    source: &SourceFile,
    declaration: &crate::ast::UseDecl,
    current: &[String],
    target: String,
    aliases: &mut HashMap<String, String>,
    catalog: &Catalog,
) -> Result<(), Box<LocatedDiagnostic>> {
    let alias = declaration
        .alias
        .as_ref()
        .map(|alias| alias.name.clone())
        .or_else(|| {
            declaration
                .path
                .segments
                .last()
                .map(|segment| segment.name.clone())
        })
        .unwrap_or_default();
    let local_name = qualify(current, &alias);
    if aliases.contains_key(&alias) || catalog.kind(&local_name).is_some() {
        return Err(Box::new(LocatedDiagnostic {
            source: source.clone(),
            diagnostic: Diagnostic::new(
                DiagnosticPhase::Semantic,
                declaration
                    .alias
                    .as_ref()
                    .map_or(declaration.span, |alias| alias.span),
                format!("le nom importé '{alias}' est déjà défini dans ce module"),
            ),
        }));
    }
    aliases.insert(alias, target);
    Ok(())
}

fn build_catalog(files: &[ProjectFile]) -> Catalog {
    let mut catalog = Catalog::default();
    catalog.modules.insert(String::new());
    catalog.modules.insert("core".to_string());
    catalog.modules.insert("core::ffi".to_string());
    for builtin in ["Option", "Result", "ConversionError", "String", "Future"] {
        catalog
            .symbols
            .insert(builtin.to_string(), SymbolKind::Type);
    }
    for name in [
        "c_void",
        "c_schar",
        "c_char",
        "c_uchar",
        "c_u8",
        "c_short",
        "c_ushort",
        "c_int",
        "c_uint",
        "c_long",
        "c_longlong",
        "c_ulong",
        "c_ulonglong",
        "c_size",
        "c_float",
        "c_double",
    ] {
        catalog
            .symbols
            .insert(format!("core::ffi::{name}"), SymbolKind::Type);
    }

    let mut ambiguous_locals: HashSet<String> = HashSet::new();
    for file in files {
        let module = join_path(&file.module_path);
        catalog.modules.insert(module.clone());
        for item in &file.ast.items {
            match item {
                TopLevelItem::Struct(decl) => {
                    catalog.symbols.insert(
                        qualify(&file.module_path, &decl.name.name),
                        SymbolKind::Type,
                    );
                }
                TopLevelItem::Enum(decl) => {
                    let enum_path = qualify(&file.module_path, &decl.name.name);
                    catalog.symbols.insert(enum_path.clone(), SymbolKind::Type);
                    for variant in &decl.variants {
                        let full = format!("{enum_path}::{}", variant.name.name);
                        catalog.symbols.insert(full.clone(), SymbolKind::Variant);
                        let local = qualify(&file.module_path, &variant.name.name);
                        match catalog.local_variants.entry(local) {
                            std::collections::hash_map::Entry::Occupied(taken) => {
                                ambiguous_locals.insert(taken.key().clone());
                            }
                            std::collections::hash_map::Entry::Vacant(free) => {
                                free.insert(full);
                            }
                        }
                    }
                }
                TopLevelItem::Interface(decl) => {
                    // une interface se nomme comme un type (`use std::iter::Iterator`)
                    let qualified = qualify(&file.module_path, &decl.name.name);
                    // ses méthodes se nomment aussi `Interface::méthode(x, …)`
                    // (appel qualifié, qui lève une ambiguïté de méthode)
                    for method in &decl.methods {
                        catalog.symbols.insert(
                            format!("{qualified}::{}", method.name.name),
                            SymbolKind::Method,
                        );
                    }
                    catalog.interfaces.insert(qualified.clone());
                    catalog.symbols.insert(qualified, SymbolKind::Type);
                }
                TopLevelItem::Function(function) => {
                    catalog.symbols.insert(
                        qualify(&file.module_path, &function.name.name),
                        SymbolKind::Function,
                    );
                }
                _ => {}
            }
        }
    }
    for name in ambiguous_locals {
        catalog.local_variants.remove(&name);
    }
    catalog
}

fn register_methods(
    files: &[ProjectFile],
    aliases: &[HashMap<String, String>],
    catalog: &mut Catalog,
) {
    for (file, imports) in files.iter().zip(aliases) {
        for item in &file.ast.items {
            let TopLevelItem::Impl(implementation) = item else {
                continue;
            };
            let Some((type_name, _)) =
                resolve_type_path(&implementation.ty, &file.module_path, imports, catalog)
            else {
                continue;
            };
            for method in &implementation.methods {
                catalog.symbols.insert(
                    format!("{type_name}::{}", method.name.name),
                    SymbolKind::Method,
                );
            }
        }
    }
}

fn resolve_import_path(
    path: &crate::ast::Path,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) -> Option<String> {
    resolve_reference(path, current, aliases, catalog).map(|(full, _)| full)
}

fn resolve_reference(
    path: &crate::ast::Path,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) -> Option<(String, SymbolKind)> {
    let segments: Vec<String> = path
        .segments
        .iter()
        .map(|segment| segment.name.clone())
        .collect();
    let first = segments.first()?;
    let (mut full, rest) = match first.as_str() {
        "crate" => (String::new(), &segments[1..]),
        "self" => (join_path(current), &segments[1..]),
        "super" => {
            let parent = &current[..current.len().saturating_sub(1)];
            (join_path(parent), &segments[1..])
        }
        _ if aliases.contains_key(first) => (aliases[first].clone(), &segments[1..]),
        _ => {
            let local = qualify(current, first);
            if catalog.kind(&local).is_some() || catalog.modules.contains(&local) {
                (local, &segments[1..])
            } else if catalog.kind(first).is_some() || catalog.modules.contains(first) {
                (first.clone(), &segments[1..])
            } else if let Some(variant) = catalog
                .local_variants
                .get(&local)
                .filter(|_| segments.len() == 1)
            {
                // variante nue d'un enum du module courant : elle prime sur
                // celle, de même nom, d'un autre module (`Other` et `std::io`)
                return Some((variant.clone(), SymbolKind::Variant));
            } else {
                return None;
            }
        }
    };
    for segment in rest {
        if full.is_empty() {
            full.push_str(segment);
        } else {
            full.push_str("::");
            full.push_str(segment);
        }
    }
    catalog.kind(&full).map(|kind| (full, kind))
}

fn resolve_type_path(
    ty: &Type,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) -> Option<(String, SymbolKind)> {
    let Type::Path { path, .. } = ty else {
        return None;
    };
    resolve_reference(path, current, aliases, catalog)
}

fn normalize_file(file: &mut ProjectFile, aliases: &HashMap<String, String>, catalog: &Catalog) {
    let module_path = file.module_path.clone();
    for item in &mut file.ast.items {
        match item {
            TopLevelItem::Struct(declaration) => {
                declaration.name.name = qualify(&module_path, &declaration.name.name);
                for field in &mut declaration.fields {
                    normalize_type(&mut field.ty, &module_path, aliases, catalog);
                }
            }
            TopLevelItem::Enum(declaration) => {
                declaration.name.name = qualify(&module_path, &declaration.name.name);
                for variant in &mut declaration.variants {
                    if let Some(fields) = &mut variant.fields {
                        for ty in fields {
                            normalize_type(ty, &module_path, aliases, catalog);
                        }
                    }
                }
            }
            TopLevelItem::Function(function) => {
                function.name.name = qualify(&module_path, &function.name.name);
                normalize_function(function, &module_path, aliases, catalog);
            }
            TopLevelItem::Interface(declaration) => {
                declaration.name.name = qualify(&module_path, &declaration.name.name);
                normalize_type_params(&mut declaration.type_params, &module_path, aliases, catalog);
                for method in &mut declaration.methods {
                    normalize_function(method, &module_path, aliases, catalog);
                }
            }
            TopLevelItem::Impl(implementation) => {
                normalize_type_params(
                    &mut implementation.type_params,
                    &module_path,
                    aliases,
                    catalog,
                );
                if let Some(interface) = &mut implementation.interface {
                    normalize_type(interface, &module_path, aliases, catalog);
                }
                normalize_type(&mut implementation.ty, &module_path, aliases, catalog);
                for method in &mut implementation.methods {
                    normalize_function(method, &module_path, aliases, catalog);
                }
            }
            TopLevelItem::Mod(_) | TopLevelItem::Use(_) => {}
        }
    }
}

/// Interfaces dont les méthodes s'appellent directement (`x.m()`) dans ce
/// fichier : celles qu'il déclare (noms déjà qualifiés) et celles qu'il
/// importe par `use`. La portée évite qu'une interface de la std (`Ord`)
/// qui fournit `less` à `i64` masque ou heurte la méthode `less` d'une
/// interface du programme.
fn visible_interfaces(
    file: &ProjectFile,
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) -> HashSet<String> {
    let mut visible: HashSet<String> = aliases
        .values()
        .filter(|full| catalog.interfaces.contains(*full))
        .cloned()
        .collect();
    for item in &file.ast.items {
        if let TopLevelItem::Interface(declaration) = item {
            visible.insert(declaration.name.name.clone());
        }
    }
    visible
}

/// Les bornes d'un paramètre de type (`T: Interface<A>`) nomment des types.
fn normalize_type_params(
    params: &mut [crate::ast::TypeParam],
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    for param in params {
        if let crate::ast::TypeParam::Ident(_, bounds) = param {
            for bound in bounds {
                normalize_type(bound, current, aliases, catalog);
            }
        }
    }
}

fn normalize_function(
    function: &mut FunctionDecl,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    normalize_type_params(&mut function.type_params, current, aliases, catalog);
    for param in &mut function.params {
        if let crate::ast::ParamKind::Named { ty, .. } = &mut param.kind {
            normalize_type(ty, current, aliases, catalog);
        }
    }
    if let Some(return_type) = &mut function.return_type {
        normalize_type(return_type, current, aliases, catalog);
    }
    *catalog.locals.borrow_mut() = crate::unique::declared_names(function);
    if let Some(body) = &mut function.body {
        normalize_block(body, current, aliases, catalog);
    }
    catalog.locals.borrow_mut().clear();
}

fn normalize_type(
    ty: &mut Type,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    match ty {
        Type::Path { path, type_args } => {
            for arg in type_args {
                if let TypeArg::Type(inner) = arg {
                    normalize_type(inner, current, aliases, catalog);
                }
            }
            if let Some((resolved, kind)) = resolve_reference(path, current, aliases, catalog) {
                if kind == SymbolKind::Type {
                    let name = if resolved.starts_with("core::ffi::") {
                        resolved
                            .rsplit("::")
                            .next()
                            .unwrap_or(&resolved)
                            .to_string()
                    } else {
                        resolved
                    };
                    replace_path(path, &[name]);
                }
            }
        }
        Type::Ref { inner, .. } | Type::RawPtr { inner, .. } => {
            normalize_type(inner, current, aliases, catalog);
        }
        Type::Dyn { interface, .. } => normalize_type(interface, current, aliases, catalog),
        Type::Array { elem, .. } => normalize_type(elem, current, aliases, catalog),
        Type::FnPtr { params, ret, .. } => {
            for param in params {
                normalize_type(param, current, aliases, catalog);
            }
            if let Some(ret) = ret {
                normalize_type(ret, current, aliases, catalog);
            }
        }
        Type::Void { .. }
        | Type::Bool { .. }
        | Type::Char { .. }
        | Type::Int { .. }
        | Type::Float { .. }
        | Type::String { .. }
        | Type::Str { .. }
        | Type::SelfType { .. } => {}
    }
}

fn normalize_block(
    block: &mut Block,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    for statement in &mut block.statements {
        normalize_statement(statement, current, aliases, catalog);
    }
}

fn normalize_statement(
    statement: &mut Statement,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    match &mut statement.kind {
        StatementKind::Let { ty, value, .. } => {
            if let Some(ty) = ty {
                normalize_type(ty, current, aliases, catalog);
            }
            normalize_expr(value, current, aliases, catalog);
        }
        StatementKind::Assignment { target, value, .. } => {
            normalize_expr(target, current, aliases, catalog);
            normalize_expr(value, current, aliases, catalog);
        }
        StatementKind::Return { value } => {
            if let Some(value) = value {
                normalize_expr(value, current, aliases, catalog);
            }
        }
        StatementKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            normalize_expr(condition, current, aliases, catalog);
            normalize_block(then_branch, current, aliases, catalog);
            if let Some(branch) = else_branch {
                match branch {
                    ElseBranch::Block(block) => normalize_block(block, current, aliases, catalog),
                    ElseBranch::If(statement) => {
                        normalize_statement(statement, current, aliases, catalog)
                    }
                }
            }
        }
        StatementKind::While { condition, body } => {
            normalize_expr(condition, current, aliases, catalog);
            normalize_block(body, current, aliases, catalog);
        }
        StatementKind::For {
            iterable,
            end,
            body,
            ..
        } => {
            normalize_expr(iterable, current, aliases, catalog);
            normalize_expr(end, current, aliases, catalog);
            normalize_block(body, current, aliases, catalog);
        }
        StatementKind::Match { scrutinee, arms } => {
            normalize_expr(scrutinee, current, aliases, catalog);
            for arm in arms {
                normalize_pattern(&mut arm.pattern, current, aliases, catalog);
                if let Some(guard) = &mut arm.guard {
                    normalize_expr(guard, current, aliases, catalog);
                }
                match &mut arm.body {
                    MatchArmBody::Block(block) => normalize_block(block, current, aliases, catalog),
                    MatchArmBody::Expr(expr) => normalize_expr(expr, current, aliases, catalog),
                }
            }
        }
        StatementKind::UnsafeBlock(block) => normalize_block(block, current, aliases, catalog),
        StatementKind::Try { body, handlers } => {
            normalize_block(body, current, aliases, catalog);
            for handler in handlers {
                if let Some(ty) = &mut handler.ty {
                    normalize_type(ty, current, aliases, catalog);
                }
                normalize_block(&mut handler.body, current, aliases, catalog);
            }
        }
        StatementKind::Raise { value } | StatementKind::Expr(value) => {
            normalize_expr(value, current, aliases, catalog)
        }
        StatementKind::Break | StatementKind::Continue => {}
    }
}

fn normalize_expr(
    expr: &mut Expr,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    match &mut expr.kind {
        ExprKind::Path(path) => {
            normalize_variant_path(path, current, aliases, catalog);
            normalize_function_value(path, current, aliases, catalog);
        }
        ExprKind::Call {
            callee,
            type_args,
            args,
        } => {
            if let ExprKind::Path(path) = &mut callee.kind {
                normalize_call_path(path, current, aliases, catalog);
            } else {
                normalize_expr(callee, current, aliases, catalog);
            }
            for arg in type_args {
                if let TypeArg::Type(ty) = arg {
                    normalize_type(ty, current, aliases, catalog);
                }
            }
            for arg in args {
                normalize_expr(arg, current, aliases, catalog);
            }
        }
        ExprKind::FieldAccess { base, .. } => normalize_expr(base, current, aliases, catalog),
        ExprKind::Index { base, index } => {
            normalize_expr(base, current, aliases, catalog);
            normalize_expr(index, current, aliases, catalog);
        }
        ExprKind::Try { expr, .. }
        | ExprKind::Await { expr, .. }
        | ExprKind::Unary { expr, .. }
        | ExprKind::Borrow { expr, .. } => normalize_expr(expr, current, aliases, catalog),
        ExprKind::Binary { left, right, .. } => {
            normalize_expr(left, current, aliases, catalog);
            normalize_expr(right, current, aliases, catalog);
        }
        ExprKind::Cast { expr, ty, .. } => {
            normalize_expr(expr, current, aliases, catalog);
            normalize_type(ty, current, aliases, catalog);
        }
        ExprKind::StructLiteral { path, fields } => {
            if let Some((resolved, SymbolKind::Type)) =
                resolve_reference(path, current, aliases, catalog)
            {
                replace_path(path, &[resolved]);
            }
            for field in fields {
                normalize_expr(&mut field.value, current, aliases, catalog);
            }
        }
        ExprKind::ArrayLiteral { elements } => {
            for element in elements {
                normalize_expr(element, current, aliases, catalog);
            }
        }
        ExprKind::Paren(inner) => normalize_expr(inner, current, aliases, catalog),
        ExprKind::Literal(_) => {}
    }
}

/// `x.m(..)` arrive comme le chemin `[x, m]`, que rien ne distingue de
/// `x::m(..)` dans l'AST. Quand `x` est une liaison locale (ou `self`) et que
/// les deux segments sont séparés par un seul caractère (le `.`, pas `::`),
/// c'est un appel de méthode : le requalifier en fonction libre de même nom
/// (`self.int(5)` → `int(5)`) changerait le programme sans le dire.
fn is_receiver_call_path(path: &crate::ast::Path, catalog: &Catalog) -> bool {
    let [first, second] = path.segments.as_slice() else {
        return false;
    };
    second.span.start == first.span.end + 1 && catalog.locals.borrow().contains(&first.name)
}

fn normalize_call_path(
    path: &mut crate::ast::Path,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    if is_receiver_call_path(path, catalog) {
        return;
    }
    let Some((resolved, kind)) = resolve_reference(path, current, aliases, catalog) else {
        return;
    };
    match kind {
        SymbolKind::Function => replace_path(path, &[resolved]),
        SymbolKind::Variant => {
            if let Some((enum_path, variant)) = resolved.rsplit_once("::") {
                replace_path(path, &[enum_path.to_string(), variant.to_string()]);
            }
        }
        SymbolKind::Method => {
            if let Some((type_name, method)) = resolved.rsplit_once("::") {
                replace_path(path, &[type_name.to_string(), method.to_string()]);
            }
        }
        SymbolKind::Module | SymbolKind::Type => {}
    }
}

/// Fonction nommée utilisée comme VALEUR (`apply(abs, x)`, `let f = double`) :
/// son chemin devient le chemin qualifié (`std::math::abs`), sauf si une
/// liaison locale de la fonction porte ce nom.
fn normalize_function_value(
    path: &mut crate::ast::Path,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    let Some(first) = path.segments.first() else {
        return;
    };
    if catalog.locals.borrow().contains(&first.name) {
        return;
    }
    if let Some((resolved, SymbolKind::Function)) =
        resolve_reference(path, current, aliases, catalog)
    {
        replace_path(path, &[resolved]);
    }
}

fn normalize_variant_path(
    path: &mut crate::ast::Path,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    if let Some((resolved, SymbolKind::Variant)) =
        resolve_reference(path, current, aliases, catalog)
    {
        if let Some((enum_path, variant)) = resolved.rsplit_once("::") {
            replace_path(path, &[enum_path.to_string(), variant.to_string()]);
        }
    }
}

fn normalize_pattern(
    pattern: &mut Pattern,
    current: &[String],
    aliases: &HashMap<String, String>,
    catalog: &Catalog,
) {
    match pattern {
        Pattern::Path(path) => normalize_variant_path(path, current, aliases, catalog),
        Pattern::TupleVariant { path, args, .. } => {
            normalize_variant_path(path, current, aliases, catalog);
            for arg in args {
                normalize_pattern(arg, current, aliases, catalog);
            }
        }
        Pattern::Struct { path, fields, .. } => {
            if let Some((resolved, SymbolKind::Type)) =
                resolve_reference(path, current, aliases, catalog)
            {
                replace_path(path, &[resolved]);
            }
            for field in fields {
                normalize_pattern(&mut field.pattern, current, aliases, catalog);
            }
        }
        Pattern::Wildcard { .. }
        | Pattern::Literal { .. }
        | Pattern::Range { .. }
        | Pattern::Binding { .. } => {}
    }
}

fn replace_path(path: &mut crate::ast::Path, names: &[String]) {
    let old_segments = std::mem::take(&mut path.segments);
    path.segments = names
        .iter()
        .enumerate()
        .map(|(index, name)| crate::ast::PathSegment {
            name: name.clone(),
            span: old_segments
                .get(index)
                .or_else(|| old_segments.last())
                .map_or(path.span, |segment| segment.span),
        })
        .collect();
}

fn qualify(module: &[String], name: &str) -> String {
    if module.is_empty() {
        name.to_string()
    } else {
        format!("{}::{name}", join_path(module))
    }
}

fn join_path(segments: &[String]) -> String {
    segments.join("::")
}

fn parent_path(path: &str) -> Option<String> {
    if path.is_empty() {
        None
    } else {
        Some(
            path.rsplit_once("::")
                .map_or_else(String::new, |(parent, _)| parent.to_string()),
        )
    }
}

fn display_path(path: &crate::ast::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.name.as_str())
        .collect::<Vec<_>>()
        .join("::")
}

impl Catalog {
    fn kind(&self, path: &str) -> Option<SymbolKind> {
        self.symbols
            .get(path)
            .copied()
            .or_else(|| self.modules.contains(path).then_some(SymbolKind::Module))
    }
}
