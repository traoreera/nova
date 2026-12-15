//! Chaque exemple de `examples/*.nova` doit compiler et s'exécuter avec le
//! code de sortie 0 (c'est ce que lance `make demo`). Les exemples FFI de
//! `examples/ffi/` sont liés à leur unité C ou passés à `nova header`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sortie_temporaire(nom: &str) -> PathBuf {
    std::env::temp_dir().join(format!("nova_exemple_{}_{nom}", std::process::id()))
}

fn construire_et_executer(source: &Path, liens: &[PathBuf]) {
    let nom = source.file_stem().unwrap().to_string_lossy().into_owned();
    let binaire = sortie_temporaire(&nom);
    let mut build = Command::new(env!("CARGO_BIN_EXE_nova"));
    build.arg("build").arg(source).arg("-o").arg(&binaire);
    for lien in liens {
        build.arg("--link").arg(lien);
    }
    let build = build.output().expect("lancement de nova build");
    assert!(
        build.status.success(),
        "{} ne compile pas\nstdout: {}\nstderr: {}",
        source.display(),
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr),
    );
    let run = Command::new(&binaire)
        .output()
        .expect("exécution de l'exemple");
    let _ = fs::remove_file(&binaire);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{} : sortie\n{}{}",
        source.display(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr),
    );
}

#[test]
fn tous_les_exemples_compilent_et_s_executent() {
    let mut sources: Vec<PathBuf> = fs::read_dir(racine().join("examples"))
        .expect("dossier examples")
        .map(|e| e.expect("entrée").path())
        .filter(|p| p.extension().is_some_and(|e| e == "nova"))
        .collect();
    sources.sort();
    assert!(!sources.is_empty());
    for source in &sources {
        construire_et_executer(source, &[]);
    }
}

#[test]
fn exemple_ffi_lie_une_unite_c() {
    let dossier = racine().join("examples/ffi");
    construire_et_executer(&dossier.join("with_c.nova"), &[dossier.join("support.c")]);
}

#[test]
fn exemple_ffi_produit_un_en_tete_c() {
    let entete = sortie_temporaire("library.h");
    let sortie = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(racine().join("examples/ffi/library.nova"))
        .arg("-o")
        .arg(&entete)
        .output()
        .expect("lancement de nova header");
    assert!(
        sortie.status.success(),
        "{}",
        String::from_utf8_lossy(&sortie.stderr)
    );
    let texte = fs::read_to_string(&entete).expect("en-tête généré");
    let _ = fs::remove_file(&entete);
    assert!(
        texte.contains("int32_t nova_double(int32_t value);"),
        "{texte}"
    );
    assert!(texte.contains("struct Point {"), "{texte}");
}
