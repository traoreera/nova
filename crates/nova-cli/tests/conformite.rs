//! Corpus de conformité (`conformite/`) : un programme par fichier `.nx`,
//! classé par version puis par chantier.
//!
//! - `ok_*.nx` est compilé par `nova build`, puis exécuté dans un répertoire
//!   temporaire vide avec les arguments `arg1 arg2`. Les lignes
//!   `// sortie: …` donnent sa sortie standard attendue, ligne à ligne
//!   (espaces finaux ignorés, `// sortie:` seul = ligne vide) ; `// code: N`
//!   son code de sortie (0 par défaut, 128 + n pour un signal n : 134 après
//!   un `panic`).
//! - `ko_*.nx` doit être rejeté par `nova build -o x.ll` (frontend complet,
//!   codegen compris, sans la chaîne LLVM) ; chaque ligne `// erreur: …` est
//!   un extrait que les diagnostics doivent contenir.
//!
//! Chaque fichier commence par un commentaire qui cite le chantier
//! (`V0.2.md`) ou la section de `nova.md` qu'il couvre. Les mêmes sources
//! sont comparées entre le compilateur Rust et `selfhost/` par
//! `tests/selfhost.rs`.

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Durée maximale d'exécution d'un programme `ok_` (threads, réseau).
const DELAI: Duration = Duration::from_secs(60);

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("racine du dépôt")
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

/// Valeurs des commentaires `// <cle>: …` (ou `// <cle>:` seul → "").
fn directives(source: &str, cle: &str) -> Vec<String> {
    let entete = format!("// {cle}:");
    source
        .lines()
        .filter_map(|l| l.strip_prefix(&entete))
        .map(|v| v.strip_prefix(' ').unwrap_or(v).to_string())
        .collect()
}

/// Répertoire temporaire supprimé même si le cas échoue.
struct Bac(PathBuf);

impl Bac {
    fn nouveau() -> Bac {
        static COMPTEUR: AtomicUsize = AtomicUsize::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("horloge postérieure à l'epoch")
            .as_nanos();
        let n = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("nova_conformite_{nonce}_{n}"));
        fs::create_dir_all(&dir).expect("création du bac");
        Bac(dir)
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn nova(racine: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_nova"));
    c.env("NOVA_STDLIB", racine.join("std"));
    c
}

/// Vérifie un cas ; `Err` décrit l'écart.
fn verifier_cas(racine: &Path, chemin: &Path) -> Result<(), String> {
    let nom = chemin
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("nom de fichier illisible")?;
    let source = fs::read_to_string(chemin).map_err(|e| e.to_string())?;
    if !source.starts_with("// ") {
        return Err("le fichier doit commencer par un commentaire qui cite ce qu'il couvre".into());
    }
    let bac = Bac::nouveau();
    if nom.starts_with("ko_") {
        let attendus = directives(&source, "erreur");
        if attendus.is_empty() {
            return Err("aucune ligne `// erreur:`".into());
        }
        let sortie = nova(racine)
            .arg("build")
            .arg(chemin)
            .arg("-o")
            .arg(bac.0.join("x.ll"))
            .output()
            .map_err(|e| e.to_string())?;
        let texte = format!(
            "{}{}",
            String::from_utf8_lossy(&sortie.stdout),
            String::from_utf8_lossy(&sortie.stderr)
        );
        if sortie.status.success() {
            return Err(format!("accepté alors qu'il doit être rejeté\n{texte}"));
        }
        if texte.contains("panicked") {
            return Err(format!("le compilateur a paniqué\n{texte}"));
        }
        for attendu in &attendus {
            if !texte.contains(attendu.as_str()) {
                return Err(format!("diagnostic attendu absent : {attendu}\n{texte}"));
            }
        }
        return Ok(());
    }
    if !nom.starts_with("ok_") {
        return Err("le nom doit commencer par `ok_` ou `ko_`".into());
    }
    let binaire = bac.0.join(nom);
    let construction = nova(racine)
        .arg("build")
        .arg(chemin)
        .arg("-o")
        .arg(&binaire)
        .output()
        .map_err(|e| e.to_string())?;
    if !construction.status.success() {
        return Err(format!(
            "compilation refusée\n{}{}",
            String::from_utf8_lossy(&construction.stdout),
            String::from_utf8_lossy(&construction.stderr)
        ));
    }
    let journal = bac.0.join("sortie.txt");
    let erreurs = bac.0.join("erreurs.txt");
    let mut enfant = Command::new(&binaire)
        .args(["arg1", "arg2"])
        .current_dir(&bac.0)
        .stdin(Stdio::null())
        .stdout(fs::File::create(&journal).map_err(|e| e.to_string())?)
        .stderr(fs::File::create(&erreurs).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| e.to_string())?;
    let debut = Instant::now();
    let statut = loop {
        if let Some(s) = enfant.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if debut.elapsed() > DELAI {
            let _ = enfant.kill();
            let _ = enfant.wait();
            return Err(format!("délai de {} s dépassé", DELAI.as_secs()));
        }
        thread::sleep(Duration::from_millis(20));
    };
    let code = match (statut.code(), statut.signal()) {
        (Some(c), _) => c,
        (None, Some(s)) => 128 + s,
        _ => -1,
    };
    let obtenu: Vec<String> = fs::read_to_string(&journal)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect();
    let attendu = directives(&source, "sortie");
    let code_attendu: i32 = match directives(&source, "code").first() {
        Some(c) => c.trim().parse().map_err(|_| "`// code:` illisible")?,
        None => 0,
    };
    if obtenu != attendu || code != code_attendu {
        return Err(format!(
            "code {code} (attendu {code_attendu})\n--- sortie obtenue\n{}\n--- attendue\n{}\n--- stderr\n{}",
            obtenu.join("\n"),
            attendu.join("\n"),
            fs::read_to_string(&erreurs).unwrap_or_default()
        ));
    }
    Ok(())
}

#[test]
fn corpus_de_conformite() {
    let racine = racine();
    let mut cas = Vec::new();
    fichiers_nx(&racine.join("conformite"), &mut cas);
    assert!(cas.len() >= 50, "cas trouvés : {}", cas.len());
    for chantier in [
        "v2_1_ownership",
        "v2_2_collections",
        "v2_3_panic",
        "v2_4_systeme",
        "v2_5_fonctions",
        "v2_6_threading",
        "v2_7_interfaces",
        "v2_8_math_crypto",
    ] {
        let dir = racine.join("conformite/v0.2").join(chantier);
        for genre in ["ok_", "ko_"] {
            assert!(
                cas.iter().any(|c| c.starts_with(&dir)
                    && c.file_name().unwrap().to_string_lossy().starts_with(genre)),
                "{chantier} n'a aucun cas {genre}"
            );
        }
    }

    let file = Mutex::new(cas.clone());
    let echecs = Mutex::new(Vec::new());
    let ouvriers = thread::available_parallelism().map_or(4, |n| n.get());
    thread::scope(|s| {
        for _ in 0..ouvriers {
            s.spawn(|| loop {
                let Some(chemin) = file.lock().unwrap().pop() else {
                    break;
                };
                if let Err(ecart) = verifier_cas(&racine, &chemin) {
                    let relatif = chemin.strip_prefix(&racine).unwrap_or(&chemin);
                    echecs
                        .lock()
                        .unwrap()
                        .push(format!("{}: {ecart}", relatif.display()));
                }
            });
        }
    });
    let mut echecs = echecs.into_inner().unwrap();
    echecs.sort();
    assert!(
        echecs.is_empty(),
        "{} cas sur {} en écart :\n\n{}",
        echecs.len(),
        cas.len(),
        echecs.join("\n\n")
    );
}
