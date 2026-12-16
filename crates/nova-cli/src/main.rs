use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

use nova_frontend::ast::{
    AstFile, AttributeArg, FunctionDecl, ParamKind, ReceiverKind, TopLevelItem, Type,
};
use nova_frontend::codegen;
use nova_frontend::diagnostic::{Diagnostic, DiagnosticPhase};
use nova_frontend::hir;
use nova_frontend::mir;
use nova_frontend::ownership;
use nova_frontend::project::{self, LocatedDiagnostic};
use nova_frontend::resolve;
use nova_frontend::source::{Position, SourceFile, Span};
use nova_frontend::types;

const ASYNC_RUNTIME: &str = include_str!("../runtime/async.c");

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().collect();
    let command = args.get(1).and_then(|arg| arg.to_str()).unwrap_or("--help");
    let Some(path) = args.get(2) else {
        usage();
        return ExitCode::from(2);
    };
    let path = Path::new(path);
    match command {
        "check" => check(path),
        "build" => build(
            path,
            output_arg(&args),
            &link_inputs(&args),
            target_arg(&args),
            cc_arg(&args),
        ),
        "header" => header(path, output_arg(&args)),
        "tokens" => tokens(path),
        "ast" => ast(path),
        "parsed" => parsed(path),
        "resolve" => resolve_symbols(path),
        "project" => project_dump(path),
        "decls" => declarations_dump(path),
        "typed" => typed_dump(path),
        "owned" => owned_dump(path),
        "mir" => mir_dump(path),
        "ir" => ir_dump(path),
        _ => {
            usage();
            ExitCode::from(2)
        }
    }
}

fn usage() {
    eprintln!("usage: nova <check|build|header> <fichier.nx> [-o sortie]");
    eprintln!("  check  vérifie le programme (lexique → syntaxe → sémantique)");
    eprintln!("  build  vérifie puis émet le LLVM IR (.ll)");
    eprintln!("         --target <triple>  cible LLVM/liaison 64 bits (défaut: hôte)");
    eprintln!("         --cc <commande>    compilateur C/linker (défaut: cc)");
    eprintln!("         pour un exécutable, --link accepte des sources C, objets ou archives");
    eprintln!("  header génère les déclarations C des fonctions exportées");
    eprintln!("  tokens imprime les tokens et diagnostics lexicaux (référence du lexer NOVA)");
    eprintln!("  ast    imprime l'AST brut et les diagnostics (référence du parseur NOVA)");
    eprintln!("  parsed imprime l'AST après renommage des liaisons et méthodes par défaut");
    eprintln!("  resolve imprime la table des symboles du fichier (référence de resolve NOVA)");
    eprintln!(
        "  project imprime les fichiers chargés, chemins qualifiés (référence de project NOVA)"
    );
    eprintln!("  decls  imprime le programme fusionné et les diagnostics des déclarations");
    eprintln!("  owned  imprime résumés d'origine, destructions et diagnostics d'ownership");
    eprintln!("  mir    imprime le HIR/MIR de chaque fonction hors std (ou les diagnostics)");
    eprintln!("  ir     imprime l'IR LLVM du projet (ou les diagnostics, au format des vidages)");
    eprintln!("  typed  imprime les types des liaisons de chaque corps et ses diagnostics");
}

fn analyze_project(
    path: &Path,
) -> Result<(project::LoadedProject, resolve::Program, types::TypeEnv), Vec<LocatedDiagnostic>> {
    let mut project = project::load(path).map_err(|message| {
        let source = SourceFile::new(path.to_path_buf(), "");
        let span = Span {
            start: 0,
            end: 0,
            start_position: Position { line: 1, column: 1 },
            end_position: Position { line: 1, column: 1 },
        };
        vec![LocatedDiagnostic {
            source,
            diagnostic: Diagnostic::new(DiagnosticPhase::Semantic, span, message),
        }]
    })?;
    if !project.diagnostics.is_empty() {
        return Err(project.diagnostics);
    }

    let import_diagnostics = project::resolve_imports(&mut project);
    if !import_diagnostics.is_empty() {
        return Err(import_diagnostics);
    }

    let mut program = resolve::Program::default();
    let mut resolve_diagnostics = Vec::new();
    for file in &project.files {
        let (module_program, diagnostics) = resolve::collect(&file.ast);
        resolve_diagnostics.extend(diagnostics.into_iter().map(|diagnostic| LocatedDiagnostic {
            source: file.source.clone(),
            diagnostic,
        }));
        resolve_diagnostics.extend(program.merge_file(module_program).into_iter().map(
            |diagnostic| LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            },
        ));
    }
    if !resolve_diagnostics.is_empty() {
        return Err(resolve_diagnostics);
    }

    let mut env = types::TypeEnv::new();
    let mut type_diagnostics = Vec::new();
    for file in &project.files {
        let (diagnostics, module_env) = types::check_typed(&file.ast, &program);
        type_diagnostics.extend(diagnostics.into_iter().map(|diagnostic| LocatedDiagnostic {
            source: file.source.clone(),
            diagnostic,
        }));
        env.extend(module_env);
    }
    if !type_diagnostics.is_empty() {
        return Err(type_diagnostics);
    }

    let mut ownership_diagnostics = Vec::new();
    for file in &project.files {
        let report = ownership::analyze(&file.source, &file.ast, Some(&env), Some(&program));
        ownership_diagnostics.extend(report.diagnostics.into_iter().map(|diagnostic| {
            LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            }
        }));
    }
    if !ownership_diagnostics.is_empty() {
        return Err(ownership_diagnostics);
    }

    Ok((project, program, env))
}

/// Pipeline de 22.8 : chargement des modules → lexique → syntaxe → noms →
/// types → ownership. Retourne l'IR uniquement si tout le projet est valide.
/// Bibliothèques C nommées par `@link("…")` sur les fonctions `@extern` du
/// projet (std comprise), sans doublon, dans l'ordre de déclaration :
/// passées à l'éditeur de liens en `-l<nom>`.
fn link_libraries(project: &project::LoadedProject) -> Vec<String> {
    let mut libraries: Vec<String> = Vec::new();
    let mut add = |function: &nova_frontend::ast::FunctionDecl| {
        for attribute in &function.attributes {
            if attribute.name.name != "link" {
                continue;
            }
            if let [nova_frontend::ast::AttributeArg::StringLiteral(
                nova_frontend::ast::Literal::String { text, .. },
            )] = attribute.args.as_slice()
            {
                if !libraries.contains(text) {
                    libraries.push(text.clone());
                }
            }
        }
    };
    for file in &project.files {
        for item in &file.ast.items {
            match item {
                nova_frontend::ast::TopLevelItem::Function(function) => add(function),
                nova_frontend::ast::TopLevelItem::Impl(decl) => {
                    decl.methods.iter().for_each(&mut add)
                }
                _ => {}
            }
        }
    }
    libraries
}

/// IR LLVM du projet et bibliothèques C à lier (`@link`).
/// Ce qu'une édition de liens ajoute à l'IR : bibliothèques `@link` et
/// unités C compagnons des modules (`nova.md` §23.20).
#[derive(Default)]
struct LinkExtras {
    libraries: Vec<String>,
    c_companions: Vec<PathBuf>,
}

fn frontend_ir(
    path: &Path,
    emit_ir: bool,
    target: Option<&str>,
) -> Result<(String, LinkExtras), Vec<LocatedDiagnostic>> {
    let (project, program, env) = analyze_project(path)?;
    if !emit_ir {
        return Ok((String::new(), LinkExtras::default()));
    }
    let extras = LinkExtras {
        libraries: link_libraries(&project),
        c_companions: project::c_companions(&project),
    };

    let mut hir_file = hir::HirFile {
        functions: Vec::new(),
    };
    for file in &project.files {
        hir_file.functions.extend(hir::lower(&file.ast).functions);
    }
    let module = mir::lower(&hir_file, &env, &program);
    let options = codegen::CodegenOptions {
        target_triple: target.map(ToOwned::to_owned),
        data_layout: target.and_then(default_data_layout).map(ToOwned::to_owned),
    };
    match codegen::generate_with_options(&module, &program, &env, &options) {
        Ok(ir) => Ok((ir, extras)),
        Err(error) => {
            let source = project.files[0].source.clone();
            let span = Span {
                start: 0,
                end: 0,
                start_position: Position { line: 1, column: 1 },
                end_position: Position { line: 1, column: 1 },
            };
            Err(vec![LocatedDiagnostic {
                source,
                diagnostic: Diagnostic::new(DiagnosticPhase::Semantic, span, error.message),
            }])
        }
    }
}

fn check(path: &Path) -> ExitCode {
    match frontend_ir(path, false, None) {
        Ok(_) => {
            println!("{} : ok", path.display());
            ExitCode::SUCCESS
        }
        Err(diagnostics) => {
            for located in &diagnostics {
                eprintln!("{}", located.diagnostic.render(&located.source));
            }
            ExitCode::from(1)
        }
    }
}

/// AST brut du parseur, avant `unique` (`ast_dump`), puis ses diagnostics.
fn ast(path: &Path) -> ExitCode {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{} : {error}", path.display());
            return ExitCode::from(1);
        }
    };
    let source = SourceFile::new(path.display().to_string(), text);
    let output = nova_frontend::parser::parse_raw(&source);
    print!(
        "{}",
        nova_frontend::ast_dump::dump(&output.file, &output.diagnostics)
    );
    ExitCode::SUCCESS
}

/// AST d'un fichier seul tel que le rend `parser::parse` : liaisons
/// renommées (`unique`) et méthodes par défaut des interfaces recopiées
/// (`interfaces`) ; référence de `selfhost/unique.nx` et `interfaces.nx`.
fn parsed(path: &Path) -> ExitCode {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{} : {error}", path.display());
            return ExitCode::from(1);
        }
    };
    let source = SourceFile::new(path.display().to_string(), text);
    let output = nova_frontend::parser::parse(&source);
    print!(
        "{}",
        nova_frontend::ast_dump::dump(&output.file, &output.diagnostics)
    );
    ExitCode::SUCCESS
}

/// Projet chargé (`project::load`) puis normalisé (`resolve_imports`) :
/// pour chaque fichier, son chemin et son module, l'AST aux chemins
/// qualifiés et les interfaces visibles (triées) ; puis les diagnostics du
/// chargement et des imports, précédés du fichier qui les porte.
fn project_dump(path: &Path) -> ExitCode {
    let mut loaded = match project::load(path) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    let mut diagnostics = loaded.diagnostics.clone();
    diagnostics.extend(project::resolve_imports(&mut loaded));
    let mut out = String::new();
    for file in &loaded.files {
        out.push_str(&format!(
            "= {} [{}]\n",
            file.source.path().display(),
            file.module_path.join("::")
        ));
        out.push_str(&nova_frontend::ast_dump::dump(&file.ast, &[]));
        let mut visible: Vec<&String> = file.ast.visible_interfaces.iter().flatten().collect();
        visible.sort();
        out.push_str("visible");
        for name in visible {
            out.push(' ');
            out.push_str(name);
        }
        out.push('\n');
    }
    for located in &diagnostics {
        out.push_str(&format!(
            "! {} {}",
            located.source.path().display(),
            &nova_frontend::ast_dump::dump_diagnostic(&located.diagnostic)[2..]
        ));
    }
    print!("{out}");
    ExitCode::SUCCESS
}

/// Diagnostics d'un fichier du projet, précédés de son chemin.
fn located_lines(out: &mut String, diagnostics: &[LocatedDiagnostic]) {
    for located in diagnostics {
        out.push_str(&format!(
            "! {} {}",
            located.source.path().display(),
            &nova_frontend::ast_dump::dump_diagnostic(&located.diagnostic)[2..]
        ));
    }
}

/// Charge le projet et fusionne ses tables (`nova decls`, `nova typed`) ; `None`
/// si une étape a produit des diagnostics, alors écrits dans `out`.
fn merged_program(
    path: &Path,
    out: &mut String,
) -> Result<Option<(project::LoadedProject, resolve::Program)>, String> {
    let mut loaded = project::load(path)?;
    if !loaded.diagnostics.is_empty() {
        located_lines(out, &loaded.diagnostics);
        return Ok(None);
    }
    let imports = project::resolve_imports(&mut loaded);
    if !imports.is_empty() {
        located_lines(out, &imports);
        return Ok(None);
    }
    let mut program = resolve::Program::default();
    let mut resolve_diagnostics = Vec::new();
    for file in &loaded.files {
        let (module_program, diagnostics) = resolve::collect(&file.ast);
        for diagnostic in diagnostics
            .into_iter()
            .chain(program.merge_file(module_program))
        {
            resolve_diagnostics.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    if !resolve_diagnostics.is_empty() {
        located_lines(out, &resolve_diagnostics);
        return Ok(None);
    }
    Ok(Some((loaded, program)))
}

/// Programme fusionné de tous les fichiers du projet puis diagnostics des
/// déclarations (`types::check_declarations`), sans les corps : référence de
/// `selfhost/types.nx`. Comme `analyze_project`, s'arrête à la première
/// étape (chargement, imports, table des symboles) qui signale une erreur.
fn declarations_dump(path: &Path) -> ExitCode {
    let mut out = String::new();
    let (loaded, program) = match merged_program(path, &mut out) {
        Ok(Some(merged)) => merged,
        Ok(None) => {
            print!("{out}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    out.push_str(&nova_frontend::resolve_dump::dump(&program, &[]));
    let mut checks = Vec::new();
    for file in &loaded.files {
        for diagnostic in types::check_declarations(&file.ast, &program) {
            checks.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    located_lines(&mut out, &checks);
    print!("{out}");
    ExitCode::SUCCESS
}

/// Vérification des corps (`types::check_typed`) des fichiers du projet hors
/// `std` : pour chaque fonction (clé du `TypeEnv`, triée), ses liaisons et
/// enregistrements `@…` triés, `  nom : type` ; puis les diagnostics.
/// Référence de `selfhost/check.nx`.
fn typed_dump(path: &Path) -> ExitCode {
    let mut out = String::new();
    let (loaded, program) = match merged_program(path, &mut out) {
        Ok(Some(merged)) => merged,
        Ok(None) => {
            print!("{out}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    let mut checks = Vec::new();
    for file in &loaded.files {
        if file.module_path.first().is_some_and(|m| m == "std") {
            continue;
        }
        let (diagnostics, env) = types::check_typed(&file.ast, &program);
        let mut functions: Vec<_> = env.iter().collect();
        functions.sort_by(|a, b| a.0.cmp(b.0));
        for (function, bindings) in functions {
            out.push_str(&format!("fn {function}\n"));
            let mut entries: Vec<_> = bindings.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (name, ty) in entries {
                out.push_str(&format!("  {name} : {}\n", ty.display()));
            }
        }
        for diagnostic in diagnostics {
            checks.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    located_lines(&mut out, &checks);
    print!("{out}");
    ExitCode::SUCCESS
}

/// Ownership de chaque fichier hors `std` (référence de
/// `selfhost/ownership.nx`) : résumés d'origine d'appel du fichier triés
/// (`origine clé connu|inconnu statique|- args[..] stockés[..]`), sites de
/// destruction (`drop début fin noms…`), puis diagnostics. Si le typage
/// d'un fichier échoue, seuls les diagnostics de types sont écrits, comme
/// `analyze_project` qui s'arrête à cette étape.
fn owned_dump(path: &Path) -> ExitCode {
    let mut out = String::new();
    let (loaded, program) = match merged_program(path, &mut out) {
        Ok(Some(merged)) => merged,
        Ok(None) => {
            print!("{out}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    let mut type_diagnostics = Vec::new();
    let mut env = types::TypeEnv::new();
    for file in &loaded.files {
        if file.module_path.first().is_some_and(|m| m == "std") {
            continue;
        }
        let (diagnostics, module_env) = types::check_typed(&file.ast, &program);
        env.extend(module_env);
        for diagnostic in diagnostics {
            type_diagnostics.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    if !type_diagnostics.is_empty() {
        located_lines(&mut out, &type_diagnostics);
        print!("{out}");
        return ExitCode::SUCCESS;
    }
    let mut checks = Vec::new();
    for file in &loaded.files {
        if file.module_path.first().is_some_and(|m| m == "std") {
            continue;
        }
        let mut summaries: Vec<_> = ownership::collect_call_origin_summaries(&file.ast)
            .into_iter()
            .collect();
        summaries.sort_by(|a, b| a.0.cmp(&b.0));
        for (key, summary) in summaries {
            out.push_str(&format!("origine {key} {}\n", summary.describe()));
        }
        let report = ownership::analyze(&file.source, &file.ast, Some(&env), Some(&program));
        for drop in &report.drops {
            out.push_str(&format!(
                "drop {} {} {}\n",
                drop.span.start,
                drop.span.end,
                drop.names.join(" ")
            ));
        }
        for diagnostic in report.diagnostics {
            checks.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    located_lines(&mut out, &checks);
    print!("{out}");
    ExitCode::SUCCESS
}

/// IR LLVM de tout le projet, comme `nova build x.ll` sans cible, ou ses
/// diagnostics au format des autres vidages : référence de
/// `selfhost/codegen.nx`.
fn ir_dump(path: &Path) -> ExitCode {
    let mut out = String::new();
    match frontend_ir(path, true, None) {
        Ok((ir, _)) => out.push_str(&ir),
        Err(diagnostics) => located_lines(&mut out, &diagnostics),
    }
    print!("{out}");
    ExitCode::SUCCESS
}

/// HIR et MIR de chaque fichier hors `std` (`mir_dump`), référence de
/// `selfhost/mir.nx`. Si le typage ou l'ownership échoue, seuls leurs
/// diagnostics sont écrits : le pipeline s'arrêterait là.
fn mir_dump(path: &Path) -> ExitCode {
    let mut out = String::new();
    let (loaded, program) = match merged_program(path, &mut out) {
        Ok(Some(merged)) => merged,
        Ok(None) => {
            print!("{out}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    let mut type_diagnostics = Vec::new();
    let mut env = types::TypeEnv::new();
    for file in &loaded.files {
        if file.module_path.first().is_some_and(|m| m == "std") {
            continue;
        }
        let (diagnostics, module_env) = types::check_typed(&file.ast, &program);
        env.extend(module_env);
        for diagnostic in diagnostics {
            type_diagnostics.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    if !type_diagnostics.is_empty() {
        located_lines(&mut out, &type_diagnostics);
        print!("{out}");
        return ExitCode::SUCCESS;
    }
    let mut checks = Vec::new();
    for file in &loaded.files {
        if file.module_path.first().is_some_and(|m| m == "std") {
            continue;
        }
        let report = ownership::analyze(&file.source, &file.ast, Some(&env), Some(&program));
        for diagnostic in report.diagnostics {
            checks.push(LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            });
        }
    }
    if !checks.is_empty() {
        located_lines(&mut out, &checks);
        print!("{out}");
        return ExitCode::SUCCESS;
    }
    for file in &loaded.files {
        if file.module_path.first().is_some_and(|m| m == "std") {
            continue;
        }
        let hir_file = hir::lower(&file.ast);
        let module = mir::lower(&hir_file, &env, &program);
        out.push_str(&nova_frontend::mir_dump::dump(&hir_file, &module));
    }
    print!("{out}");
    ExitCode::SUCCESS
}

/// Table des symboles d'un fichier seul (`resolve::collect` sur l'AST brut),
/// comparée à celle de `selfhost/` ; sans elle, si l'analyse syntaxique a
/// échoué, seuls ses diagnostics sont écrits.
fn resolve_symbols(path: &Path) -> ExitCode {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{} : {error}", path.display());
            return ExitCode::from(1);
        }
    };
    let source = SourceFile::new(path.display().to_string(), text);
    let output = nova_frontend::parser::parse_raw(&source);
    if !output.diagnostics.is_empty() {
        for diagnostic in &output.diagnostics {
            print!("{}", nova_frontend::ast_dump::dump_diagnostic(diagnostic));
        }
        return ExitCode::SUCCESS;
    }
    let (program, diagnostics) = resolve::collect(&output.file);
    print!(
        "{}",
        nova_frontend::resolve_dump::dump(&program, &diagnostics)
    );
    ExitCode::SUCCESS
}

/// Sortie de référence du lexer, comparée à celle de `selfhost/` : une ligne
/// `Genre début fin` par token (octets), puis une ligne
/// `! début fin cause|attendu|trouvé|aide` par diagnostic.
fn tokens(path: &Path) -> ExitCode {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{} : {error}", path.display());
            return ExitCode::from(1);
        }
    };
    let source = SourceFile::new(path.display().to_string(), text);
    let (tokens, diagnostics) = nova_frontend::lexer::lex(&source);
    let mut out = String::new();
    for token in &tokens {
        out.push_str(&format!(
            "{:?} {} {}\n",
            token.kind, token.span.start, token.span.end
        ));
    }
    for d in &diagnostics {
        out.push_str(&format!(
            "! {} {} {}|{}|{}|{}\n",
            d.span.start,
            d.span.end,
            d.cause,
            d.expected.as_deref().unwrap_or(""),
            d.found.as_deref().unwrap_or(""),
            d.help.as_deref().unwrap_or("")
        ));
    }
    print!("{out}");
    ExitCode::SUCCESS
}

fn header(path: &Path, output_arg: Option<&OsStr>) -> ExitCode {
    let (project, program, _) = match analyze_project(path) {
        Ok(analysis) => analysis,
        Err(diagnostics) => {
            for located in &diagnostics {
                eprintln!("{}", located.diagnostic.render(&located.source));
            }
            return ExitCode::from(1);
        }
    };
    let file = AstFile {
        span: project.files[0].ast.span,
        items: project
            .files
            .iter()
            .flat_map(|file| file.ast.items.iter().cloned())
            .collect(),
        visible_interfaces: None,
    };
    let declarations = match generate_c_header(&file, &program) {
        Ok(declarations) => declarations,
        Err(error) => {
            eprintln!("erreur d’en-tête C : {error}");
            return ExitCode::from(1);
        }
    };
    let output_path = output_arg
        .map(PathBuf::from)
        .unwrap_or_else(|| path.with_extension("h"));
    match fs::write(&output_path, declarations) {
        Ok(()) => {
            println!("déclarations C → {}", output_path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("erreur d’écriture {} : {error}", output_path.display());
            ExitCode::from(1)
        }
    }
}

fn generate_c_header(file: &AstFile, program: &resolve::Program) -> Result<String, String> {
    let mut output = String::from(
        "#ifndef NOVA_GENERATED_H\n#define NOVA_GENERATED_H\n\n#include <stdbool.h>\n#include <stdint.h>\n\n#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n",
    );
    let c_structs = c_struct_order(file)?;
    let mut exported_struct_names = std::collections::HashSet::new();
    for structure in &c_structs {
        let name = c_name(&structure.name.name);
        if !exported_struct_names.insert(name) {
            return Err(format!(
                "plusieurs structures @repr(C) ont le même nom C '{name}'"
            ));
        }
        output.push_str(&format!("struct {name};\n"));
    }
    if !c_structs.is_empty() {
        output.push('\n');
    }
    for structure in c_structs {
        emit_c_struct(structure, file, program, &mut output)?;
    }
    let mut exported_function_names = std::collections::HashSet::new();
    for item in &file.items {
        match item {
            TopLevelItem::Function(function) if is_c_export(function) => {
                let name = c_name(&function.name.name).to_string();
                if !exported_function_names.insert(name.clone()) {
                    return Err(format!("plusieurs exports ont le même nom C '{name}'"));
                }
                emit_c_declaration(function, None, None, &name, file, &mut output)?;
            }
            TopLevelItem::Impl(implementation) => {
                for method in &implementation.methods {
                    if is_c_export(method) {
                        let owner = impl_owner_name(&implementation.ty)?;
                        let name = format!("{}_{}", c_name(owner), c_name(&method.name.name));
                        if !exported_function_names.insert(name.clone()) {
                            return Err(format!("plusieurs exports ont le même nom C '{name}'"));
                        }
                        emit_c_declaration(
                            method,
                            Some(owner),
                            Some(&implementation.ty),
                            &name,
                            file,
                            &mut output,
                        )?;
                    }
                }
            }
            _ => {}
        }
    }
    output.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n#endif /* NOVA_GENERATED_H */\n");
    Ok(output)
}

fn is_c_export(function: &FunctionDecl) -> bool {
    function.attributes.iter().any(|attribute| {
        attribute.name.name == "export"
            && matches!(
                attribute.args.as_slice(),
                [AttributeArg::StringLiteral(nova_frontend::ast::Literal::String { text, .. })]
                    if text == "C"
            )
    })
}

fn is_c_repr_struct(structure: &nova_frontend::ast::StructDecl) -> bool {
    structure.attributes.iter().any(|attribute| {
        attribute.name.name == "repr"
            && matches!(
                attribute.args.as_slice(),
                [AttributeArg::Identifier(identifier)] if identifier.name == "C"
            )
    })
}

fn c_struct_order(file: &AstFile) -> Result<Vec<&nova_frontend::ast::StructDecl>, String> {
    use std::collections::{HashMap, HashSet};

    fn visit<'a>(
        name: &str,
        structures: &HashMap<&'a str, &'a nova_frontend::ast::StructDecl>,
        visiting: &mut HashSet<String>,
        visited: &mut HashSet<String>,
        ordered: &mut Vec<&'a nova_frontend::ast::StructDecl>,
    ) -> Result<(), String> {
        if visited.contains(name) {
            return Ok(());
        }
        if !visiting.insert(name.to_string()) {
            return Err(format!(
                "la structure C '{}' contient une dépendance récursive par valeur",
                name
            ));
        }
        let structure = structures[name];
        for field in &structure.fields {
            if let Type::Path { path, type_args } = &field.ty {
                if type_args.is_empty() {
                    if let Some(dependency) =
                        path.segments.last().map(|segment| segment.name.as_str())
                    {
                        if structures.contains_key(dependency) {
                            visit(dependency, structures, visiting, visited, ordered)?;
                        }
                    }
                }
            }
        }
        visiting.remove(name);
        visited.insert(name.to_string());
        ordered.push(structure);
        Ok(())
    }

    let structures: HashMap<_, _> = file
        .items
        .iter()
        .filter_map(|item| match item {
            TopLevelItem::Struct(structure) if is_c_repr_struct(structure) => {
                Some((structure.name.name.as_str(), structure))
            }
            _ => None,
        })
        .collect();
    let names_in_source_order: Vec<_> = file
        .items
        .iter()
        .filter_map(|item| match item {
            TopLevelItem::Struct(structure) if is_c_repr_struct(structure) => {
                Some(structure.name.name.as_str())
            }
            _ => None,
        })
        .collect();
    let mut ordered = Vec::with_capacity(structures.len());
    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    for name in names_in_source_order {
        visit(name, &structures, &mut visiting, &mut visited, &mut ordered)?;
    }
    Ok(ordered)
}

fn emit_c_struct(
    structure: &nova_frontend::ast::StructDecl,
    file: &AstFile,
    program: &resolve::Program,
    output: &mut String,
) -> Result<(), String> {
    if !structure.type_params.is_empty() {
        return Err(format!(
            "la structure générique '{}' ne peut pas être exportée en C",
            structure.name.name
        ));
    }
    output.push_str(&format!("struct {} {{\n", c_name(&structure.name.name)));
    for field in &structure.fields {
        output.push_str(&format!(
            "    {};\n",
            c_declarator(&field.ty, &field.name.name, file)?
        ));
    }
    let align = program
        .structs
        .get(&structure.name.name)
        .and_then(|info| info.align);
    if let Some(align) = align {
        output.push_str(&format!("}} __attribute__((aligned({align})));\n\n"));
    } else {
        output.push_str("};\n\n");
    }
    Ok(())
}

fn impl_owner_name(ty: &Type) -> Result<&str, String> {
    let Type::Path { path, type_args } = ty else {
        return Err("le receveur d’une méthode exportée doit être un type nommé".to_string());
    };
    if !type_args.is_empty() {
        return Err("le receveur générique d’une méthode n’est pas exportable en C".to_string());
    }
    path.segments
        .last()
        .map(|segment| c_name(&segment.name))
        .ok_or_else(|| "chemin de receveur vide".to_string())
}

fn c_receiver_type(
    owner_ty: &Type,
    receiver: &nova_frontend::ast::Receiver,
    file: &AstFile,
) -> Result<String, String> {
    let base = c_type(owner_ty, file)?;
    Ok(match receiver.kind {
        ReceiverKind::Value => base,
        ReceiverKind::Ref { mutable } => {
            if mutable {
                format!("{base} *")
            } else {
                format!("const {base} *")
            }
        }
    })
}

fn emit_c_declaration(
    function: &FunctionDecl,
    owner: Option<&str>,
    owner_ty: Option<&Type>,
    exported_name: &str,
    file: &AstFile,
    output: &mut String,
) -> Result<(), String> {
    if !function.type_params.is_empty() {
        return Err(format!(
            "l’export générique '{}' n’est pas représentable dans un en-tête C",
            function.name.name
        ));
    }
    let return_type = function
        .return_type
        .as_ref()
        .map(|ty| c_type(ty, file))
        .transpose()?
        .unwrap_or_else(|| "void".to_string());
    let mut params = Vec::with_capacity(function.params.len());
    for param in &function.params {
        match &param.kind {
            ParamKind::Named { name, ty } => {
                params.push(c_declarator(ty, &name.name, file)?);
            }
            ParamKind::Receiver(receiver) => {
                let (Some(_owner), Some(owner_ty)) = (owner, owner_ty) else {
                    return Err(format!(
                        "l’export '{}' contient un receveur de méthode",
                        function.name.name
                    ));
                };
                params.push(format!(
                    "{} self",
                    c_receiver_type(owner_ty, receiver, file)?
                ));
            }
        }
    }
    if params.is_empty() {
        params.push("void".to_string());
    }
    output.push_str(&format!(
        "{return_type} {}({});\n",
        exported_name,
        params.join(", ")
    ));
    Ok(())
}

/// Déclaration C d'un paramètre ou d'un champ `name` de type `ty` : `T name`,
/// ou `R (*name)(A, B)` pour un rappel `extern fn(A, B) -> R` (`name` vide :
/// déclarateur abstrait, pour un rappel en paramètre d'un autre rappel).
fn c_declarator(ty: &Type, name: &str, file: &AstFile) -> Result<String, String> {
    match ty {
        Type::FnPtr {
            params,
            ret,
            c_abi: true,
            ..
        } => {
            let ret = match ret.as_deref() {
                Some(ret) => c_type(ret, file)?,
                None => "void".to_string(),
            };
            let params = params
                .iter()
                .map(|param| c_declarator(param, "", file))
                .collect::<Result<Vec<_>, _>>()?;
            let params = if params.is_empty() {
                "void".to_string()
            } else {
                params.join(", ")
            };
            Ok(format!("{ret} (*{name})({params})"))
        }
        _ if name.is_empty() => c_type(ty, file),
        _ => Ok(format!("{} {name}", c_type(ty, file)?)),
    }
}

fn c_type(ty: &Type, file: &AstFile) -> Result<String, String> {
    match ty {
        Type::Void { .. } => Ok("void".to_string()),
        Type::Bool { .. } => Ok("bool".to_string()),
        Type::Int { name, .. } => match name.as_str() {
            "i8" => Ok("int8_t".to_string()),
            "i16" => Ok("int16_t".to_string()),
            "i32" => Ok("int32_t".to_string()),
            "i64" => Ok("int64_t".to_string()),
            "u8" => Ok("uint8_t".to_string()),
            "u16" => Ok("uint16_t".to_string()),
            "u32" => Ok("uint32_t".to_string()),
            "u64" => Ok("uint64_t".to_string()),
            "isize" => Ok("intptr_t".to_string()),
            "usize" => Ok("uintptr_t".to_string()),
            _ => Err(format!(
                "le type entier '{name}' n’a pas d’équivalent C standard"
            )),
        },
        Type::Float { name, .. } => match name.as_str() {
            "f32" => Ok("float".to_string()),
            "f64" => Ok("double".to_string()),
            _ => Err(format!("le type flottant '{name}' n’a pas d’équivalent C")),
        },
        Type::RawPtr { mutable, inner, .. } => {
            let pointee = c_type(inner, file)?;
            let qualifier = if *mutable { "" } else { "const " };
            Ok(format!("{qualifier}{pointee} *"))
        }
        Type::Path { path, type_args } => {
            if !type_args.is_empty() {
                return Err("les types C génériques ne sont pas représentables".to_string());
            }
            let Some(path_name) = path.segments.last().map(|segment| segment.name.as_str()) else {
                return Err("chemin de type vide dans la signature C".to_string());
            };
            let name = path_name.rsplit("::").next().unwrap_or(path_name);
            let c_alias = match name {
                "c_void" => Some("void"),
                "c_char" | "c_schar" => Some("int8_t"),
                "c_uchar" | "c_u8" => Some("uint8_t"),
                "c_short" => Some("int16_t"),
                "c_ushort" => Some("uint16_t"),
                "c_int" => Some("int32_t"),
                "c_uint" => Some("uint32_t"),
                "c_long" | "c_longlong" => Some("int64_t"),
                "c_ulong" | "c_ulonglong" | "c_size" => Some("uint64_t"),
                "c_float" => Some("float"),
                "c_double" => Some("double"),
                _ => None,
            };
            if let Some(c_alias) = c_alias {
                Ok(c_alias.to_string())
            } else if file.items.iter().any(|item| {
                matches!(item, TopLevelItem::Struct(structure)
                    if c_name(&structure.name.name) == name && is_c_repr_struct(structure))
            }) {
                Ok(format!("struct {name}"))
            } else {
                Err(format!(
                    "le type '{}' n’est pas une structure @repr(C) connue",
                    path.segments
                        .iter()
                        .map(|segment| segment.name.as_str())
                        .collect::<Vec<_>>()
                        .join("::")
                ))
            }
        }
        _ => Err(format!(
            "le type '{}' n’est pas encore représentable dans un en-tête C",
            types::ty_of(ty).display()
        )),
    }
}

fn c_name(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

/// Extrait la valeur de `-o <fichier>` s'il est présent.
fn output_arg(args: &[OsString]) -> Option<&OsStr> {
    args.iter()
        .position(|a| a == OsStr::new("-o"))
        .and_then(|i| args.get(i + 1))
        .map(OsStr::new)
}

fn link_inputs(args: &[OsString]) -> Vec<PathBuf> {
    args.windows(2)
        .filter(|pair| pair[0] == OsStr::new("--link"))
        .map(|pair| PathBuf::from(&pair[1]))
        .collect()
}

fn target_arg(args: &[OsString]) -> Option<String> {
    args.iter()
        .position(|a| a == OsStr::new("--target"))
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.to_str())
        .map(ToOwned::to_owned)
}

fn cc_arg(args: &[OsString]) -> String {
    args.iter()
        .position(|a| a == OsStr::new("--cc"))
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| "cc".to_string())
}

/// Architectures 64 bits reconnues pour `--target`. En v0.1,
/// `usize`/`isize`, les longueurs de `string`/`&str` et les tags
/// d'enum sont codés sur 64 bits : les cibles 32 bits (et les cibles
/// inconnues, par prudence) sont rejetées explicitement.
const TARGET_ARCH64: &[&str] = &[
    "x86_64",
    "amd64",
    "aarch64",
    "arm64",
    "riscv64",
    "wasm64",
    "ppc64",
    "s390x",
    "mips64",
    "sparc64",
    "sparcv9",
    "loongarch64",
    "alpha",
    "nvptx64",
];

fn validate_target(target: &str) -> Result<(), String> {
    let arch = target.split('-').next().unwrap_or(target);
    if TARGET_ARCH64.iter().any(|a| arch.starts_with(a)) {
        Ok(())
    } else {
        Err(format!(
            "cible '{target}' non supportée : seules les architectures 64 bits sont \
             disponibles en v0.1 (usize/isize et les longueurs sont codés sur 64 bits)"
        ))
    }
}

/// `--target` n'est compris que par clang ; gcc et les autres
/// compilateurs utilisent le préfixe de l'outilchaîne
/// (`aarch64-linux-gnu-gcc`) pour choisir leur cible.
fn cc_accepts_target_flag(cc: &str) -> bool {
    let Ok(output) = std::process::Command::new(cc).arg("--version").output() else {
        return false;
    };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    text.to_lowercase().contains("clang")
}

fn build(
    path: &Path,
    output_arg: Option<&OsStr>,
    link_inputs: &[PathBuf],
    target: Option<String>,
    cc: String,
) -> ExitCode {
    if let Some(target) = &target {
        if let Err(message) = validate_target(target) {
            eprintln!("nova: {message}");
            return ExitCode::from(2);
        }
    }
    match frontend_ir(path, true, target.as_deref()) {
        Ok((ir, extras)) => {
            let out_path: PathBuf = output_arg.map(PathBuf::from).unwrap_or_else(|| {
                if path.extension() == Some(OsStr::new(project::SOURCE_EXTENSION)) {
                    path.with_extension("ll")
                } else {
                    let mut output = path.as_os_str().to_os_string();
                    output.push(".ll");
                    PathBuf::from(output)
                }
            });
            if out_path.extension().is_some_and(|e| e == "ll") {
                return write_ir(&out_path, &ir);
            }
            // sortie binaire : .ll → .bc → .o → exécutable via cc
            // compagnons C des modules (std comprise), puis entrées `--link` ;
            // un `--link` qui désigne déjà un compagnon n'est lié qu'une fois
            let mut inputs = extras.c_companions;
            for input in link_inputs {
                let same = |known: &PathBuf| match (known.canonicalize(), input.canonicalize()) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                };
                if !inputs.iter().any(same) {
                    inputs.push(input.clone());
                }
            }
            let plan = LinkPlan::new(
                &out_path,
                &inputs,
                &extras.libraries,
                target.as_deref(),
                &cc,
            );
            link_binary(path, &ir, &out_path, &plan)
        }
        Err(diagnostics) => {
            for located in &diagnostics {
                eprintln!("{}", located.diagnostic.render(&located.source));
            }
            ExitCode::from(1)
        }
    }
}

fn write_ir(out_path: &Path, ir: &str) -> ExitCode {
    match fs::write(out_path, ir) {
        Ok(()) => {
            println!("IR → {}", out_path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("erreur d'écriture {} : {e}", out_path.display());
            ExitCode::from(1)
        }
    }
}

/// Assemble et lie via `llvm-as` → `llc -filetype=obj` → `cc`.
fn default_data_layout(target: &str) -> Option<&'static str> {
    // v0.1 : cibles 64 bits courantes. Le data layout guide llc/ABI.
    let t = target;
    if t.starts_with("x86_64-unknown-linux") || t.starts_with("x86_64-pc-linux") {
        return Some(
            "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128",
        );
    }
    if t.starts_with("aarch64-") || t.starts_with("arm64-") {
        return Some("e-m:e-i8:8:32-i16:16:32-i64:64-i128:128-n32:64-S128");
    }
    if t.starts_with("riscv64") {
        return Some("e-m:e-p:64:64-i64:64-i128:128-n32:64-S128");
    }
    if t.starts_with("wasm64") {
        return Some("e-m:e-p:64:64-i64:64-i128:128-n32:64-S128");
    }
    None
}

/// Lance un outil externe et convertit son échec en message.
fn run_tool(cmd: &str, args: &[OsString]) -> Result<(), String> {
    let status = std::process::Command::new(cmd)
        .args(args)
        .status()
        .map_err(|e| format!("{cmd} introuvable : {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{cmd} a échoué ({status})"))
    }
}

/// Fichiers intermédiaires et options d'une édition de liens :
/// `.ll` → `.bc` (llvm-as) → `.o` (llc), runtime async et unités C
/// compilés par `cc`, puis liaison finale par `cc`.
struct LinkPlan<'a> {
    ll: PathBuf,
    bc: PathBuf,
    obj: PathBuf,
    fiber_obj: PathBuf,
    /// un objet par entrée `--link` (utilisé seulement pour les `.c`)
    c_objects: Vec<PathBuf>,
    link_inputs: &'a [PathBuf],
    /// bibliothèques `@link`, passées en `-l<nom>` après les objets
    libraries: &'a [String],
    target: Option<&'a str>,
    cc: &'a str,
    /// `--target` n'est passé à cc que pour clang ; sinon l'outilchaîne
    /// (préfixe gcc croisé, ex. aarch64-linux-gnu-gcc) fait foi.
    cc_target: Option<&'a str>,
}

impl<'a> LinkPlan<'a> {
    fn new(
        out_path: &Path,
        link_inputs: &'a [PathBuf],
        libraries: &'a [String],
        target: Option<&'a str>,
        cc: &'a str,
    ) -> Self {
        let tmp = env::temp_dir().join(format!(
            "nova_{}_{}",
            std::process::id(),
            out_path.file_name().unwrap_or_default().to_string_lossy()
        ));
        LinkPlan {
            ll: tmp.with_extension("ll"),
            bc: tmp.with_extension("bc"),
            obj: tmp.with_extension("o"),
            fiber_obj: tmp.with_extension("fiber.o"),
            c_objects: (0..link_inputs.len())
                .map(|index| tmp.with_extension(format!("link{index}.o")))
                .collect(),
            link_inputs,
            libraries,
            target,
            cc,
            cc_target: target.filter(|_| cc_accepts_target_flag(cc)),
        }
    }

    /// `-pthread` et, pour clang, `--target <triple>` : préfixe de tout
    /// appel à cc.
    fn cc_base_args(&self) -> Vec<OsString> {
        let mut args = vec![OsString::from("-pthread")];
        if let Some(target) = self.cc_target {
            args.push(OsString::from("--target"));
            args.push(OsString::from(target));
        }
        args
    }

    /// IR textuel → bitcode → objet natif.
    fn assemble(&self, ir: &str) -> Result<(), String> {
        fs::write(&self.ll, ir).map_err(|e| format!("écriture {} : {e}", self.ll.display()))?;
        run_tool(
            "llvm-as",
            &[
                self.ll.as_os_str().to_os_string(),
                OsString::from("-o"),
                self.bc.as_os_str().to_os_string(),
            ],
        )?;
        let mut llc_args: Vec<OsString> = Vec::new();
        if let Some(target) = self.target {
            llc_args.push(OsString::from("-mtriple"));
            llc_args.push(OsString::from(target));
        }
        llc_args.extend([
            OsString::from("-relocation-model=pic"),
            OsString::from("-filetype=obj"),
            self.bc.as_os_str().to_os_string(),
            OsString::from("-o"),
            self.obj.as_os_str().to_os_string(),
        ]);
        run_tool("llc", &llc_args)
    }

    /// Compile le runtime async embarqué (`runtime/async.c`), transmis à cc
    /// sur l'entrée standard.
    fn compile_async_runtime(&self) -> Result<(), String> {
        let mut args = self.cc_base_args();
        args.extend([
            OsString::from("-x"),
            OsString::from("c"),
            OsString::from("-c"),
            OsString::from("-o"),
            self.fiber_obj.as_os_str().to_os_string(),
            OsString::from("-"),
        ]);
        let mut compiler = std::process::Command::new(self.cc)
            .args(args)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{} introuvable : {e}", self.cc))?;
        {
            let mut stdin = compiler
                .stdin
                .take()
                .ok_or_else(|| "entrée du compilateur C indisponible".to_string())?;
            stdin
                .write_all(ASYNC_RUNTIME.as_bytes())
                .map_err(|e| format!("transmission du runtime async à cc : {e}"))?;
        }
        let status = compiler
            .wait()
            .map_err(|e| format!("attente de cc : {e}"))?;
        if !status.success() {
            return Err(format!("compilation du runtime async échouée ({status})"));
        }
        Ok(())
    }

    /// Entrées `--link` : chaque `.c` compilé en objet ; `.o`/`.a` tels quels.
    fn link_objects(&self) -> impl Iterator<Item = (&'a PathBuf, &PathBuf, bool)> {
        self.link_inputs
            .iter()
            .zip(&self.c_objects)
            .map(|(input, object)| (input, object, input.extension() == Some(OsStr::new("c"))))
    }

    fn compile_c_inputs(&self) -> Result<(), String> {
        for (input, c_object, is_c) in self.link_objects() {
            if is_c {
                let mut args = self.cc_base_args();
                args.extend([
                    OsString::from("-c"),
                    input.as_os_str().to_os_string(),
                    OsString::from("-o"),
                    c_object.as_os_str().to_os_string(),
                ]);
                run_tool(self.cc, &args)?;
            }
        }
        Ok(())
    }

    /// Liaison finale : objet NOVA, runtime async, entrées `--link`.
    fn link(&self, out_path: &Path) -> Result<(), String> {
        let mut args = self.cc_base_args();
        args.push(self.obj.as_os_str().to_os_string());
        args.push(self.fiber_obj.as_os_str().to_os_string());
        for (input, c_object, is_c) in self.link_objects() {
            let object = if is_c { c_object } else { input };
            args.push(object.as_os_str().to_os_string());
        }
        args.extend(
            self.libraries
                .iter()
                .map(|name| OsString::from(format!("-l{name}"))),
        );
        args.extend([OsString::from("-o"), out_path.as_os_str().to_os_string()]);
        run_tool(self.cc, &args)
    }

    fn remove_temporaries(&self) {
        for file in [&self.ll, &self.bc, &self.obj, &self.fiber_obj]
            .into_iter()
            .chain(&self.c_objects)
        {
            let _ = fs::remove_file(file);
        }
    }
}

fn link_binary(path: &Path, ir: &str, out_path: &Path, plan: &LinkPlan) -> ExitCode {
    let result = plan
        .assemble(ir)
        .and_then(|()| plan.compile_async_runtime())
        .and_then(|()| plan.compile_c_inputs())
        .and_then(|()| plan.link(out_path));
    plan.remove_temporaries();

    match result {
        Ok(()) => {
            println!("{} → {}", path.display(), out_path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            let fallback = out_path.with_extension("ll");
            eprintln!(
                "liaison impossible ({e}) — IR émis dans {}",
                fallback.display()
            );
            if let Err(e2) = fs::write(&fallback, ir) {
                eprintln!("écriture du .ll de repli impossible : {e2}");
            }
            ExitCode::from(1)
        }
    }
}
