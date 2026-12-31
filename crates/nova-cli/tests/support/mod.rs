//! Aides communes aux tests des modules de la bibliothèque standard : compiler
//! un programme NOVA, l'exécuter avec un délai maximal, et vérifier ses
//! contrôles (`check` affiche `ok …` ou `ECHEC …`, `finish` affiche
//! `tout passe`).

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Répertoire temporaire supprimé à la fin du test.
pub struct Bac(pub PathBuf);

impl Bac {
    pub fn nouveau(nom: &str) -> Bac {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("horloge postérieure à l'epoch")
            .as_nanos();
        let chemin =
            std::env::temp_dir().join(format!("nova_{nom}_{}_{nonce}", std::process::id()));
        fs::create_dir_all(&chemin).expect("répertoire temporaire");
        Bac(chemin)
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Les deux fonctions que tous les programmes de test partagent.
pub const OUTILS: &str = r#"
fn check(failures: &mut i64, ok: bool, what: &str) {
    if ok {
        print("ok", what)
    } else {
        print("ECHEC", what)
        *failures += 1
    }
}

fn finish(failures: i64) -> i32 {
    if failures == 0 {
        print("tout passe")
        return 0
    }
    return 1
}
"#;

/// Compile `source` dans `bac` ; rend le chemin du binaire.
pub fn compiler(bac: &Bac, source: &str) -> PathBuf {
    let fichier = bac.0.join("main.nx");
    let binaire = bac.0.join("programme");
    fs::write(&fichier, source).expect("écriture de la source");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&fichier)
        .arg("-o")
        .arg(&binaire)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "la compilation devrait réussir\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    binaire
}

/// Lit un tube jusqu'à sa fermeture, dans un fil à part : sans cela un
/// programme qui écrit plus que le tampon du tube (64 Kio) reste bloqué en
/// écriture pendant que le test attend sa fin.
fn drainer<R: std::io::Read + Send + 'static>(tube: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut octets = Vec::new();
        if let Some(mut tube) = tube {
            let _ = tube.read_to_end(&mut octets);
        }
        octets
    })
}

/// Attend la fin de `enfant` au plus `delai` ; le tue sinon. Sa sortie et ses
/// erreurs sont lues pendant l'attente.
pub fn attendre(mut enfant: Child, delai: Duration) -> Output {
    let debut = Instant::now();
    let sortie = drainer(enfant.stdout.take());
    let erreurs = drainer(enfant.stderr.take());
    loop {
        match enfant.try_wait().expect("attente du programme") {
            Some(status) => {
                return Output {
                    status,
                    stdout: sortie.join().expect("lecture de la sortie"),
                    stderr: erreurs.join().expect("lecture des erreurs"),
                };
            }
            None if debut.elapsed() > delai => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                let texte = sortie.join().expect("lecture de la sortie");
                panic!(
                    "le programme dépasse {delai:?}\n{}",
                    String::from_utf8_lossy(&texte)
                );
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Compile et exécute `OUTILS` + `programme`, puis exige qu'aucun contrôle
/// n'échoue et que `tout passe` soit affiché.
pub fn verifier(nom: &str, programme: &str) {
    verifier_avec(nom, programme, &[], Duration::from_secs(120));
}

/// Comme `verifier`, avec des variables d'environnement pour le programme
/// (adresses des serveurs de test) et un délai propre. Rend le texte affiché.
pub fn verifier_avec(
    nom: &str,
    programme: &str,
    environnement: &[(String, String)],
    delai: Duration,
) -> String {
    let bac = Bac::nouveau(nom);
    let binaire = compiler(&bac, &format!("{OUTILS}\n{programme}"));
    let enfant = Command::new(&binaire)
        .current_dir(&bac.0)
        .envs(environnement.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("exécution");
    let sortie = attendre(enfant, delai);
    let texte = String::from_utf8_lossy(&sortie.stdout).into_owned();
    let echecs: Vec<&str> = texte.lines().filter(|l| l.starts_with("ECHEC")).collect();
    assert!(
        sortie.status.success() && echecs.is_empty() && texte.contains("tout passe"),
        "contrôles en échec : {echecs:?}\n{texte}\n{}",
        String::from_utf8_lossy(&sortie.stderr)
    );
    texte
}
