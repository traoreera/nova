//! Tests d'exécution de `std::process` : chaque programme est compilé par le
//! vrai binaire `nova`, exécuté dans un répertoire temporaire qui lui est
//! propre (`{DIR}` dans la source), et sa sortie standard est vérifiée. Les
//! commandes lancées (`sh`, `echo`) sont celles de POSIX.
//!
//! `print` écrit chaque argument suivi d'un espace puis `\n` ; `lignes`
//! retire ces espaces finaux.

use std::fs;
use std::path::PathBuf;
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
        let dir = std::env::temp_dir().join(format!("nova_proc_{nonce}_{numero}"));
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

/// Comme `executer`, avec `entree` sur l'entrée standard du programme.
fn executer_avec_entree(bac: &Bac, source: &str, entree: &str) -> Execution {
    use std::io::Write;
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
        "la compilation devrait réussir\nstderr: {}",
        String::from_utf8_lossy(&build.stderr),
    );
    let mut child = Command::new(&binaire)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("exécution du binaire de test");
    child
        .stdin
        .take()
        .expect("entrée du fils")
        .write_all(entree.as_bytes())
        .expect("écriture de l'entrée");
    let run = child.wait_with_output().expect("fin du binaire de test");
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
fn status_rend_le_code_de_sortie_et_herite_des_sorties() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    print("avant")
    let mut echo = Command::new("echo")
    echo.arg("bonjour")
    echo.arg("deux mots")
    print("echo", echo.status().unwrap())
    let mut fail = Command::new("sh")
    fail.arg("-c")
    fail.arg("exit 7")
    print("sh", fail.status().unwrap())
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    // le tampon de `print` est vidé avant le lancement : l'ordre est gardé
    assert_eq!(
        run.lignes(),
        vec!["avant", "bonjour deux mots", "echo 0", "sh 7"]
    );
}

#[test]
fn output_capture_les_deux_sorties() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    let mut sh = Command::new("sh")
    sh.arg("-c")
    sh.arg("printf 'sortie'; printf 'erreur' >&2; exit 3")
    let out = sh.output().unwrap()
    print("code", out.code, out.success())
    print("stdout", out.stdout)
    print("stderr", out.stderr)
    let mut quiet = Command::new("true")
    let none = quiet.output().unwrap()
    print("vide", none.success(), mem.str_len(none.stdout), mem.str_len(none.stderr))
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(
        run.lignes(),
        vec![
            "code 3 false",
            "stdout sortie",
            "stderr erreur",
            "vide true 0 0"
        ]
    );
}

#[test]
fn grosses_sorties_capturees_sans_interblocage() {
    // bien plus qu'un tampon de tube (64 Kio) sur chacun des deux flux
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    let mut sh = Command::new("sh")
    sh.arg("-c")
    sh.arg("i=0; while [ $i -lt 20000 ]; do echo ligne-de-sortie-$i; echo ligne-d-erreur-$i >&2; i=$((i+1)); done")
    let out = sh.output().unwrap()
    print(out.code, mem.str_len(out.stdout), mem.str_len(out.stderr))
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    let attendu =
        |prefixe: &str| -> usize { (0..20000).map(|i| format!("{prefixe}{i}\n").len()).sum() };
    assert_eq!(
        run.lignes(),
        vec![format!(
            "0 {} {}",
            attendu("ligne-de-sortie-"),
            attendu("ligne-d-erreur-")
        )]
    );
}

#[test]
fn programme_introuvable_et_signal() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    let absent = Command::new("nova-programme-qui-n-existe-pas")
    match absent.status() {
        Ok(code) => { print("lancé", code) },
        Err(e) => { print("introuvable", e.code()) },
    }
    let mut killed = Command::new("sh")
    killed.arg("-c")
    killed.arg("kill -9 $$")
    print("signal", killed.status().unwrap())
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(run.lignes(), vec!["introuvable 2", "signal 137"]);
}

#[test]
fn les_arguments_ne_passent_pas_par_un_shell() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    let mut sh = Command::new("sh")
    sh.arg("-c")
    sh.arg("printf '%s|' \"$@\"")
    sh.arg("zéro")
    sh.arg("un deux")
    sh.arg("$HOME; *")
    sh.arg("")
    let out = sh.output().unwrap()
    print(out.stdout)
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    // `$0` vaut « zéro », les suivants arrivent intacts, vide compris
    assert_eq!(run.lignes(), vec!["un deux|$HOME; *||"]);
}

#[test]
fn exit_termine_avec_le_code_donne() {
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process;

fn main() -> i32 {
    print("avant exit")
    process::exit(42)
    print("jamais")
    return 0
}
"#,
        &[],
    );
    assert_eq!(run.code, Some(42), "{}", run.stderr);
    assert_eq!(run.lignes(), vec!["avant exit"]);
}

#[test]
fn compiler_un_fichier_c_avec_cc() {
    // l'usage visé : la CLI d'un compilateur écrit en NOVA appelle `cc`
    let bac = Bac::nouveau();
    fs::write(bac.chemin("lib.c"), "int f(void) { return 1; }\n").unwrap();
    fs::write(bac.chemin("faux.c"), "int f(void) { return }\n").unwrap();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    let mut ok = Command::new("cc")
    ok.arg("-c")
    ok.arg("{DIR}/lib.c")
    ok.arg("-o")
    ok.arg("{DIR}/lib.o")
    let good = ok.output().unwrap()
    print("lib", good.success())
    let mut bad = Command::new("cc")
    bad.arg("-c")
    bad.arg("{DIR}/faux.c")
    bad.arg("-o")
    bad.arg("{DIR}/faux.o")
    let broken = bad.output().unwrap()
    print("faux", broken.success(), mem.str_len(broken.stderr) > 0)
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(run.lignes(), vec!["lib true", "faux false true"]);
    assert!(bac.chemin("lib.o").exists());
}

#[test]
fn repertoire_et_environnement_du_processus() {
    let bac = Bac::nouveau();
    fs::create_dir(bac.chemin("sous")).unwrap();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    let mut sh = Command::new("sh")
    sh.arg("-c")
    sh.arg("pwd; echo A=$A B=$B HOME=${HOME-absent}")
    sh.current_dir("{DIR}/sous")
    sh.env("A", "un")
    sh.env("B", "x")
    sh.env("B", "deux")
    sh.env_remove("HOME")
    print(sh.output().unwrap().stdout)
    let mut clean = Command::new("env")
    clean.env_clear()
    clean.env("SEUL", "oui")
    print(clean.output().unwrap().stdout)
    let mut lost = Command::new("true")
    lost.current_dir("{DIR}/absent")
    match lost.status() {
        Ok(code) => { print("lancé", code) },
        Err(e) => { print("répertoire", e.code()) },
    }
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    let sous = bac.chemin("sous");
    assert_eq!(
        run.lignes(),
        vec![
            sous.to_str().unwrap().to_string(),
            "A=un B=deux HOME=absent".to_string(),
            String::new(),
            "SEUL=oui".to_string(),
            String::new(),
            "répertoire 2".to_string(),
        ]
    );
}

#[test]
fn commande_lancee_sans_liaison() {
    // `&self` sur une valeur temporaire : `status` rend un `Result<i32, _>`
    let bac = Bac::nouveau();
    let run = executer(
        &bac,
        r#"
use std::process::Command;

fn main() -> i32 {
    print("true", Command::new("true").status().unwrap())
    print("false", Command::new("false").status().unwrap())
    print("sortie", Command::new("pwd").output().unwrap().success())
    return 0
}
"#,
        &[],
    );
    reussit(&run);
    assert_eq!(run.lignes(), vec!["true 0", "false 1", "sortie true"]);
}

const LECTEUR: &str = r#"
use std::io;

fn main() -> i32 {
    print("invite")
    let mut count: i64 = 0
    let mut done = false
    while !done && count < 2 {
        match io::read_line() {
            Ok(next) => {
                match next {
                    Some(line) => {
                        count += 1
                        print("lu", line, line == "fin")
                    },
                    None => { done = true },
                }
            },
            Err(e) => {
                print("erreur", e.code())
                done = true
            },
        }
    }
    print("lignes", count)
    print("reste", io::read_all().unwrap())
    return 0
}
"#;

#[test]
fn lire_l_entree_standard_ligne_a_ligne_puis_le_reste() {
    let bac = Bac::nouveau();
    // `\r\n` retiré, deux lignes lues, le reste d'un bloc
    let run = executer_avec_entree(&bac, LECTEUR, "un\r\nfin\nencore\nfini");
    reussit(&run);
    assert_eq!(
        run.lignes(),
        vec![
            "invite",
            "lu un false",
            "lu fin true",
            "lignes 2",
            "reste encore",
            "fini"
        ]
    );
}

#[test]
fn entree_standard_vide_ou_sans_fin_de_ligne() {
    let bac = Bac::nouveau();
    let vide = executer_avec_entree(&bac, LECTEUR, "");
    reussit(&vide);
    assert_eq!(vide.lignes(), vec!["invite", "lignes 0", "reste"]);
    let bac = Bac::nouveau();
    let seule = executer_avec_entree(&bac, LECTEUR, "\nderniere");
    reussit(&seule);
    assert_eq!(
        seule.lignes(),
        vec![
            "invite",
            "lu  false",
            "lu derniere false",
            "lignes 2",
            "reste"
        ]
    );
}

#[test]
fn std_systeme_avec_musl_si_disponible() {
    // seconde libc : le code système (fichiers, processus, environnement,
    // errno) ne doit dépendre que de POSIX. Le runtime async utilise
    // `ucontext`, absent de musl : une bouchée le remplace, jamais appelée ici.
    let present = Command::new("musl-gcc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !present {
        eprintln!("musl-gcc absent : vérification musl non exécutée");
        return;
    }
    let bac = Bac::nouveau();
    let cc = bac.chemin("musl-static");
    fs::write(&cc, "#!/bin/sh\nexec musl-gcc -static \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
    let stub = bac.chemin("ucontext.c");
    fs::write(
        &stub,
        "#include <stdlib.h>\n#include <ucontext.h>\n\
         int getcontext(ucontext_t *u) { (void)u; abort(); }\n\
         int setcontext(const ucontext_t *u) { (void)u; abort(); }\n\
         void makecontext(ucontext_t *u, void (*f)(void), int n, ...) { (void)u; (void)f; (void)n; abort(); }\n\
         int swapcontext(ucontext_t *a, const ucontext_t *b) { (void)a; (void)b; abort(); }\n",
    )
    .unwrap();
    let source = r#"
use std::filesystem;
use std::io::IoError;
use std::process::Command;

fn main() -> i32 {
    let w = filesystem::write("{DIR}/f.txt", "abc").unwrap()
    print("lu", filesystem::read_to_string("{DIR}/f.txt").unwrap() == "abc")
    match filesystem::create_dir("{DIR}") {
        Ok(d) => { print("créé") },
        Err(e) => { print("existe", e.code() == 17) },
    }
    let mut sh = Command::new("sh")
    sh.arg("-c")
    sh.arg("echo $A; exit 4")
    sh.env("A", "valeur")
    let out = sh.output().unwrap()
    print("sh", out.code, out.stdout)
    let absent = Command::new("nova-absent-xyz")
    match absent.status() {
        Ok(c) => { print("lancé", c) },
        Err(e) => { print("absent", e.code()) },
    }
    return 0
}
"#
    .replace("{DIR}", bac.0.to_str().unwrap());
    let fichier = bac.chemin("prog.nx");
    let binaire = bac.chemin("prog");
    fs::write(&fichier, source).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&fichier)
        .arg("-o")
        .arg(&binaire)
        .arg("--cc")
        .arg(&cc)
        .arg("--link")
        .arg(&stub)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binaire).output().unwrap();
    let lignes: Vec<String> = String::from_utf8_lossy(&run.stdout)
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect();
    assert_eq!(
        lignes,
        vec!["lu true", "existe true", "sh 4 valeur", "", "absent 2"]
    );
}
