//! Tests d'exécution de `std::filesystem` et `std::env` : chaque programme
//! est compilé par le vrai binaire `nova`, exécuté avec des arguments dans un
//! répertoire temporaire qui lui est propre (`{DIR}` dans la source), et sa
//! sortie standard est vérifiée.
//!
//! `print` écrit chaque argument suivi d'un espace puis `\n` ; `lignes`
//! retire ces espaces finaux.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COMPTEUR: AtomicUsize = AtomicUsize::new(0);

struct Execution {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Execution {
    fn lignes(&self) -> Vec<String> {
        self.stdout
            .lines()
            .map(|l| l.trim_end().to_string())
            .collect()
    }
}

/// Répertoire de travail d'un test, supprimé même si le test échoue.
struct Bac(PathBuf);

impl Bac {
    fn nouveau() -> Bac {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("horloge postérieure à l'epoch")
            .as_nanos();
        let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("nova_fs_{nonce}_{numero}"));
        fs::create_dir_all(&dir).expect("création du répertoire de test");
        Bac(dir)
    }

    fn chemin(&self, nom: &str) -> PathBuf {
        self.0.join(nom)
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Compile `source` (où `{DIR}` désigne le répertoire du test) dans `bac`,
/// puis exécute le binaire avec `args`.
fn executer(bac: &Bac, source: &str, args: &[&str]) -> Execution {
    let dir = bac.0.to_str().expect("chemin temporaire UTF-8");
    let source = source.replace("{DIR}", dir);
    let fichier = bac.chemin("prog.nx");
    let binaire = bac.chemin("prog");
    fs::write(&fichier, &source).expect("écriture de la source de test");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&fichier)
        .arg("-o")
        .arg(&binaire)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "la compilation devrait réussir\nstdout: {}\nstderr: {}\nsource:\n{source}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr),
    );
    // le programme ne doit voir que ses propres fichiers
    fs::remove_file(&fichier).expect("suppression de la source");
    let run = Command::new(&binaire)
        .args(args)
        .output()
        .expect("exécution du binaire de test");
    fs::remove_file(&binaire).expect("suppression du binaire");
    Execution {
        code: run.status.code(),
        stdout: String::from_utf8_lossy(&run.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
    }
}

fn reussit(run: &Execution) {
    assert_eq!(
        run.code,
        Some(0),
        "stdout: {}\nstderr: {}",
        run.stdout,
        run.stderr
    );
}

#[test]
fn arguments_de_la_ligne_de_commande() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::env;

fn main() -> i32 {
    let args = env::args()
    print("nombre", args.len())
    let mut i: usize = 1
    while i < args.len() {
        print("arg", *args.get(i))
        i += 1
    }
    return 0
}
"#,
        &["un", "deux mots", ""],
    );
    reussit(&run);
    assert_eq!(
        run.lignes(),
        vec!["nombre 4", "arg un", "arg deux mots", "arg"]
    );
}

#[test]
fn le_nom_du_programme_est_le_premier_argument() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::env;

fn main() -> i32 {
    let args = env::args()
    print(*args.get(0))
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    let attendu = bac.chemin("prog");
    assert_eq!(run.lignes(), vec![attendu.to_str().unwrap().to_string()]);
}

#[test]
fn ecrire_ajouter_puis_relire_un_fichier() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::filesystem;

fn main() -> i32 {
    let written = filesystem::write("{DIR}/notes.txt", "bonjour\n").unwrap()
    let added = filesystem::append("{DIR}/notes.txt", "monde\n").unwrap()
    print("octets", written, added)
    print(filesystem::read_to_string("{DIR}/notes.txt").unwrap())
    let bytes = filesystem::read_bytes("{DIR}/notes.txt").unwrap()
    print("lus", bytes.len(), *bytes.get(0))
    print("fichier", filesystem::is_file("{DIR}/notes.txt"), filesystem::is_dir("{DIR}/notes.txt"))
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(
        run.lignes(),
        vec![
            "octets 8 6",
            "bonjour",
            "monde",
            "",
            "lus 14 98",
            "fichier true false"
        ]
    );
    assert_eq!(
        fs::read_to_string(bac.chemin("notes.txt")).unwrap(),
        "bonjour\nmonde\n"
    );
}

#[test]
fn lire_un_gros_fichier_rend_tous_les_octets() {
    let bac = Bac::nouveau();
    // plusieurs tampons de lecture (4096 octets), dernier incomplet
    let contenu: String = (0..10_000)
        .map(|i| (b'a' + (i % 26) as u8) as char)
        .collect();
    fs::write(bac.chemin("gros.txt"), &contenu).unwrap();
    let run = executer(
        &bac,
        r#"
use std::filesystem;

fn main() -> i32 {
    let text = filesystem::read_to_string("{DIR}/gros.txt").unwrap()
    print(mem.str_len(text))
    let copy = filesystem::write("{DIR}/copie.txt", &text).unwrap()
    print(copy)
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(run.lignes(), vec!["10000", "10000"]);
    assert_eq!(
        fs::read_to_string(bac.chemin("copie.txt")).unwrap(),
        contenu
    );
}

#[test]
fn les_erreurs_sont_rendues_par_result() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::filesystem;
use std::io::IoError;

fn show(label: &str, r: Result<string, IoError>) {
    match r {
        Ok(text) => { print(label, "ok", text) },
        Err(e) => { print(label, e.code(), e.message()) },
    }
}

fn first_line(path: &str) -> Result<usize, IoError> {
    let text = filesystem::read_to_string(path)?
    return Ok(mem.str_len(text))
}

fn main() -> i32 {
    show("absent", filesystem::read_to_string("{DIR}/absent.txt"))
    show("dossier", filesystem::read_to_string("{DIR}"))
    match first_line("{DIR}/absent.txt") {
        Ok(n) => { print("propage", n) },
        Err(e) => { print("propage", e.code()) },
    }
    print("existe", filesystem::exists("{DIR}/absent.txt"), filesystem::exists("{DIR}"))
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(
        run.lignes(),
        vec![
            "absent 2 fichier ou répertoire introuvable",
            "dossier 21 est un répertoire",
            "propage 2",
            "existe false true"
        ]
    );
}

#[test]
fn creer_lister_renommer_et_supprimer() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::filesystem;
use std::io::IoError;
use std::io::Done;

fn show(label: &str, r: Result<Done, IoError>) {
    match r {
        Ok(d) => { print(label, "ok") },
        Err(e) => { print(label, e.code()) },
    }
}

fn main() -> i32 {
    show("mkdir", filesystem::create_dir("{DIR}/d"))
    show("mkdir encore", filesystem::create_dir("{DIR}/d"))
    let b = filesystem::write("{DIR}/d/b.txt", "b").unwrap()
    let z = filesystem::write("{DIR}/d/Z.txt", "z").unwrap()
    let a = filesystem::write("{DIR}/d/a.txt", "a").unwrap()
    show("mkdir sous", filesystem::create_dir("{DIR}/d/sous"))
    show("rename", filesystem::rename("{DIR}/d/b.txt", "{DIR}/d/c.txt"))
    let names = filesystem::read_dir("{DIR}/d").unwrap()
    let mut i: usize = 0
    while i < names.len() {
        print("entrée", *names.get(i))
        i += 1
    }
    show("rmdir plein", filesystem::remove_dir("{DIR}/d"))
    show("rm dossier", filesystem::remove_file("{DIR}/d/sous"))
    show("rm a", filesystem::remove_file("{DIR}/d/a.txt"))
    show("rm a encore", filesystem::remove_file("{DIR}/d/a.txt"))
    show("rm c", filesystem::remove_file("{DIR}/d/c.txt"))
    show("rm Z", filesystem::remove_file("{DIR}/d/Z.txt"))
    show("rmdir sous", filesystem::remove_dir("{DIR}/d/sous"))
    show("rmdir", filesystem::remove_dir("{DIR}/d"))
    print("existe", filesystem::exists("{DIR}/d"))
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(
        run.lignes(),
        vec![
            "mkdir ok",
            "mkdir encore 17",
            "mkdir sous ok",
            "rename ok",
            // tri par octets : majuscules avant minuscules
            "entrée Z.txt",
            "entrée a.txt",
            "entrée c.txt",
            "entrée sous",
            "rmdir plein 39",
            "rm dossier 21",
            "rm a ok",
            "rm a encore 2",
            "rm c ok",
            "rm Z ok",
            "rmdir sous ok",
            "rmdir ok",
            "existe false"
        ]
    );
    assert!(!Path::new(&bac.chemin("d")).exists());
}

#[test]
fn std_et_programme_peuvent_importer_la_meme_fonction_c() {
    // `strlen` est déclarée par le préambule du codegen, par `std::env::sys`,
    // par `std::filesystem::sys` et
    // par le programme : une seule déclaration LLVM doit subsister
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::env;

@extern("C")
fn strlen(text: *mut u8) -> u64

fn main() -> i32 {
    let args = env::args()
    let mut n: u64 = 0
    unsafe { n = strlen(mem.cast<u8>(c"abcd")) }
    print(n, args.len())
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(run.lignes(), vec!["4 1"]);
}

#[test]
fn variables_d_environnement() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::env;

fn main() -> i32 {
    match env::var("PATH") {
        Some(v) => print("PATH", v)
        None => print("PATH absente")
    }
    match env::var("NOVA_VARIABLE_QUI_N_EXISTE_PAS") {
        Some(v) => print("inattendu", v)
        None => print("absente")
    }
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    let attendu = match std::env::var("PATH") {
        Ok(path) => format!("PATH {path}"),
        Err(_) => "PATH absente".to_string(),
    };
    assert_eq!(run.lignes(), vec![attendu, "absente".to_string()]);
}

#[test]
fn chemin_canonique() {
    let bac = Bac::nouveau();
    fs::create_dir_all(bac.chemin("a/b")).expect("création des répertoires");
    fs::write(bac.chemin("a/f.txt"), "x").expect("écriture");
    let run = executer(
        &bac,
        r#"
use std::filesystem;

fn main() -> i32 {
    match filesystem::canonicalize("{DIR}/a/b/../f.txt") {
        Ok(p) => print(p)
        Err(e) => print("erreur", e.message())
    }
    match filesystem::canonicalize("{DIR}/a/absent") {
        Ok(p) => print(p)
        Err(e) => print("erreur", e.message())
    }
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    let canonique = fs::canonicalize(bac.chemin("a/f.txt")).expect("canonicalize");
    assert_eq!(
        run.lignes(),
        vec![
            canonique.display().to_string(),
            "erreur fichier ou répertoire introuvable".to_string()
        ]
    );
}
