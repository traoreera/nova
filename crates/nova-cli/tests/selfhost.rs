//! Auto-hébergement, étape 2 (`docs/auto-hebergement.md`) : le lexer écrit
//! en NOVA (`selfhost/lexer.nx`) doit produire exactement les mêmes tokens et
//! les mêmes diagnostics que `lexer.rs`.
//!
//! Le programme `selfhost/main.nx` est compilé par le vrai binaire `nova`,
//! puis exécuté sur chaque fichier `.nx` de `std/`, `examples/` et
//! `selfhost/`, ainsi que sur des sources d'erreur écrites ici. Sa sortie est
//! comparée octet pour octet à celle de `nova tokens`, qui imprime le résultat
//! du lexer Rust dans le même format.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("racine du dépôt")
}

/// Répertoire de travail du test, supprimé même si le test échoue.
struct Bac(PathBuf);

impl Bac {
    fn nouveau() -> Bac {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("horloge postérieure à l'epoch")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("nova_selfhost_{}_{}", std::process::id(), nonce));
        fs::create_dir_all(&dir).expect("création du répertoire temporaire");
        Bac(dir)
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fichiers_nx(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entrees: Vec<_> = fs::read_dir(dir)
        .expect("lecture du répertoire")
        .map(|e| e.expect("entrée").path())
        .collect();
    entrees.sort();
    for chemin in entrees {
        if chemin.is_dir() {
            fichiers_nx(&chemin, out);
        } else if chemin.extension().is_some_and(|e| e == "nx") {
            out.push(chemin);
        }
    }
}

/// Sources qui exercent les diagnostics du lexer.
const CAS_D_ERREUR: &[(&str, &str)] = &[
    ("vide", ""),
    ("guillemet_seul", "\""),
    ("apostrophe_seule", "'"),
    ("barre_finale", "\"\\"),
    ("hexa_vide", "0x"),
    ("crlf", "x\r\ny\r\n"),
    (
        "melange",
        "let a = \"x\\q y\"\n\
         let b = \"non fermée\n\
         let c = 'ab'\n\
         let d = 'a\n\
         fn f<'a>(x: &'a i64)\n\
         let e = 12u7 + 3i64 + 0x1F + 0b102 + 1e + 2.5e+ + 1.0f32\n\
         $ é ~ @ # \\\n\
         let g = c\"a\\0b\"\n\
         let h = '\\u{41}' + '\\u{110000}' + \"\\u{zz}\"\r\n\
         let i = 1_000 + 1__0 + 1_\n\
         ( a\n b )\n[ c\n ]\n\
         // commentaire\n\
         /* bloc */ x /* non fermé",
    ),
];

#[test]
fn lexer_nova_identique_au_lexer_rust() {
    let nova = env!("CARGO_BIN_EXE_nova");
    let racine = racine();
    let bac = Bac::nouveau();
    let lexer = bac.0.join("lexer");

    let build = Command::new(nova)
        .current_dir(&racine)
        .arg("build")
        .arg(racine.join("selfhost/main.nx"))
        .arg("-o")
        .arg(&lexer)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "compilation de selfhost/main.nx :\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let mut sources = Vec::new();
    for dir in ["std", "examples", "selfhost"] {
        fichiers_nx(&racine.join(dir), &mut sources);
    }
    assert!(sources.len() > 30, "sources trouvées : {}", sources.len());
    for (nom, texte) in CAS_D_ERREUR {
        let chemin = bac.0.join(format!("{nom}.nx"));
        fs::write(&chemin, texte).expect("écriture du cas d'erreur");
        sources.push(chemin);
    }

    let sortie = bac.0.join("tokens.txt");
    let mut differences = Vec::new();
    for source in &sources {
        let reference = Command::new(nova)
            .arg("tokens")
            .arg(source)
            .output()
            .expect("lancement de nova tokens");
        assert!(reference.status.success(), "nova tokens {source:?}");
        let _ = fs::remove_file(&sortie);
        let execution = Command::new(&lexer)
            .arg(source)
            .arg(&sortie)
            .output()
            .expect("lancement du lexer NOVA");
        assert!(
            execution.status.success(),
            "lexer NOVA sur {source:?} : {:?}\n{}",
            execution.status,
            String::from_utf8_lossy(&execution.stderr)
        );
        let obtenu = fs::read(&sortie).expect("lecture de la sortie du lexer NOVA");
        if obtenu != reference.stdout {
            differences.push(source.display().to_string());
        }
    }
    assert!(
        differences.is_empty(),
        "le lexer NOVA diffère du lexer Rust sur : {differences:#?}"
    );
}
