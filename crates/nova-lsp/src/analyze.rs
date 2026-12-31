//! Analyse d'un projet NOVA pour le langage : même pipeline que
//! `nova-cli::analyze_project` (chargement → imports → résolution →
//! types → ownership), mais conserve les diagnostics de chaque étape et
//! expose le `Program`/`TypeEnv` pour le surlignage.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nova_frontend::diagnostic::{Diagnostic, DiagnosticPhase};
use nova_frontend::project::{self, LoadedProject, LocatedDiagnostic};
use nova_frontend::resolve::Program;
use nova_frontend::source::{Position, SourceFile, Span};
use nova_frontend::types::{self, TypeEnv};

/// Résultat d'une analyse : les diagnostics de l'étape qui a échoué
/// (comme le compilateur, on s'arrête à la première étape fautive) et,
/// si tout est valide, le projet analysé pour hover/définition/
/// complétion.
pub struct Analysis {
    /// tous les diagnostics localisés produits jusqu'à l'étape fautive
    pub diagnostics: Vec<LocatedDiagnostic>,
    pub project: Option<LoadedProject>,
    pub program: Option<Program>,
    pub env: Option<TypeEnv>,
}

/// Diagnostic unique quand même la lecture du fichier racine échoue
/// (fichier pas encore enregistré, droits…).
fn io_diagnostic(root: &Path, message: String) -> LocatedDiagnostic {
    let source = SourceFile::new(root.to_path_buf(), "");
    let span = Span {
        start: 0,
        end: 0,
        start_position: Position { line: 1, column: 1 },
        end_position: Position { line: 1, column: 1 },
    };
    LocatedDiagnostic {
        source,
        diagnostic: Diagnostic::new(DiagnosticPhase::Semantic, span, message),
    }
}

/// Analyse le projet dont `root` est le fichier d'entrée. `overrides`
/// remplace les textes sur disque (tampons non enregistrés du client).
pub fn analyze(root: &Path, overrides: &HashMap<PathBuf, String>) -> Analysis {
    let mut diagnostics: Vec<LocatedDiagnostic> = Vec::new();

    let mut project = match project::load_with_overrides(root, overrides) {
        Ok(project) => project,
        Err(message) => {
            diagnostics.push(io_diagnostic(root, message));
            return Analysis {
                diagnostics,
                project: None,
                program: None,
                env: None,
            };
        }
    };
    diagnostics.append(&mut project.diagnostics);
    if !diagnostics.is_empty() {
        return Analysis {
            diagnostics,
            project: None,
            program: None,
            env: None,
        };
    }

    let import_diagnostics = project::resolve_imports(&mut project);
    if !import_diagnostics.is_empty() {
        return Analysis {
            diagnostics: import_diagnostics,
            project: None,
            program: None,
            env: None,
        };
    }

    let mut program = Program::default();
    let mut resolve_diagnostics = Vec::new();
    for file in &project.files {
        let (module_program, file_diagnostics) = nova_frontend::resolve::collect(&file.ast);
        resolve_diagnostics.extend(file_diagnostics.into_iter().map(|diagnostic| {
            LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            }
        }));
        resolve_diagnostics.extend(program.merge_file(module_program).into_iter().map(
            |diagnostic| LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            },
        ));
    }
    if !resolve_diagnostics.is_empty() {
        return Analysis {
            diagnostics: resolve_diagnostics,
            project: None,
            program: None,
            env: None,
        };
    }

    let mut env = TypeEnv::new();
    let mut type_diagnostics = Vec::new();
    for file in &project.files {
        let (file_diagnostics, module_env) = types::check_typed(&file.ast, &program);
        type_diagnostics.extend(
            file_diagnostics
                .into_iter()
                .map(|diagnostic| LocatedDiagnostic {
                    source: file.source.clone(),
                    diagnostic,
                }),
        );
        env.extend(module_env);
    }
    if !type_diagnostics.is_empty() {
        return Analysis {
            diagnostics: type_diagnostics,
            project: None,
            program: None,
            env: None,
        };
    }

    let mut ownership_diagnostics = Vec::new();
    for file in &project.files {
        let report =
            nova_frontend::ownership::analyze(&file.source, &file.ast, Some(&env), Some(&program));
        ownership_diagnostics.extend(report.diagnostics.into_iter().map(|diagnostic| {
            LocatedDiagnostic {
                source: file.source.clone(),
                diagnostic,
            }
        }));
    }
    if !ownership_diagnostics.is_empty() {
        return Analysis {
            diagnostics: ownership_diagnostics,
            project: None,
            program: None,
            env: None,
        };
    }

    Analysis {
        diagnostics,
        project: Some(project),
        program: Some(program),
        env: Some(env),
    }
}
