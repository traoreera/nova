//! Tests d'exécution de `std::threading` (nova.md §23.16) : threads
//! système (pthread), `Shared`, `Mutex`/`Guard`, `Condition`, `AtomicI64`,
//! `Channel` et le marqueur `Send`. Chaque programme est compilé par le vrai
//! binaire `nova` puis exécuté.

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

    /// Sortie complète (le message de `panic` va sur stdout ou stderr
    /// selon le runtime).
    fn sortie(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }
}

/// Supprime les fichiers temporaires même si le test échoue.
struct Nettoyage(Vec<PathBuf>);

impl Drop for Nettoyage {
    fn drop(&mut self) {
        for chemin in &self.0 {
            let _ = fs::remove_file(chemin);
        }
    }
}

fn compiler_et_executer(source: &str) -> Execution {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
    let base = std::env::temp_dir().join(format!("nova_thr_{nonce}_{numero}"));
    let fichier = base.with_extension("nx");
    let binaire = base.clone();
    let _nettoyage = Nettoyage(vec![
        fichier.clone(),
        binaire.clone(),
        base.with_extension("ll"),
    ]);

    fs::write(&fichier, source).expect("écriture de la source de test");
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

    let run = Command::new(&binaire)
        .output()
        .expect("exécution du binaire de test");
    Execution {
        code: run.status.code(),
        stdout: String::from_utf8_lossy(&run.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
    }
}

fn doit_etre_refuse(source: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
    let fichier = std::env::temp_dir().join(format!("nova_thr_refus_{nonce}_{numero}.nx"));
    let _nettoyage = Nettoyage(vec![fichier.clone()]);
    fs::write(&fichier, source).expect("écriture de la source de test");
    let check = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&fichier)
        .output()
        .expect("lancement de nova check");
    assert!(
        !check.status.success(),
        "le programme devrait être refusé :\n{source}"
    );
    String::from_utf8_lossy(&check.stderr).into_owned()
}

#[test]
fn threads_compteurs_partages_et_canal() {
    let execution = compiler_et_executer(SMOKE);
    assert_eq!(execution.code, Some(0), "{}", execution.sortie());
    // 4 threads × 1000 incréments ; total = 1000 × (1 + 2 + 3 + 4) ;
    // après les join, seul `main` détient encore le compteur ;
    // deux producteurs de 1..=100
    assert_eq!(
        execution.lignes(),
        vec!["49 monde", "4000 10000 1", "10100 true"]
    );
}

const SMOKE: &str = r#"use std::threading;
use std::threading::Thread;
use std::threading::Shared;
use std::threading::Mutex;
use std::threading::AtomicI64;
use std::threading::Channel;
use std::collections::vec::Vec;

fn carre(x: i64) -> i64 {
    return x * x
}

fn salut(nom: string) -> string {
    return nom
}

struct Travail {
    compteur: Shared<AtomicI64>,
    total: Shared<Mutex<i64>>,
    debut: i64,
}

fn travailler(t: Travail) -> i64 {
    let mut i: i64 = 0
    while i < 1000 {
        t.compteur.get().fetch_add(1)
        let mut g = t.total.get().lock()
        let v = *g.get()
        g.set(v + t.debut)
        i += 1
    }
    return t.debut
}

fn producteur(c: Channel<i64>) -> i64 {
    let mut i: i64 = 1
    while i <= 100 {
        c.send(i)
        i += 1
    }
    return 0
}

fn main() -> i32 {
    let t: Thread<i64> = threading::spawn(carre, 7)
    let u: Thread<string> = threading::spawn(salut, String.from("monde"))
    print(t.join(), u.join())

    let compteur = Shared::new(AtomicI64::new(0))
    let total = Shared::new(Mutex::new(0i64))
    let mut fils: Vec<Thread<i64>> = Vec::new()
    let mut k: i64 = 1
    while k <= 4 {
        fils.push(threading::spawn(travailler, Travail { compteur: compteur.clone(), total: total.clone(), debut: k }))
        k += 1
    }
    while fils.len() > 0 {
        match fils.pop() {
            Some(f) => {
                f.join()
            }
            None => {
            }
        }
    }
    let g = total.get().lock()
    print(compteur.get().load(), *g.get(), compteur.holders())

    let c: Channel<i64> = Channel::new()
    let p1: Thread<i64> = threading::spawn(producteur, c.clone())
    let p2: Thread<i64> = threading::spawn(producteur, c.clone())
    p1.join()
    p2.join()
    c.close()
    let mut somme: i64 = 0
    let mut fini = false
    while !fini {
        match c.recv() {
            Some(v) => {
                somme += v
            }
            None => {
                fini = true
            }
        }
    }
    print(somme, threading::available_parallelism() > 0)
    return 0
}
"#;

#[test]
fn condition_reveille_un_thread_et_thread_abandonne_est_attendu() {
    let execution = compiler_et_executer(
        r#"
use std::threading;
use std::threading::Thread;
use std::threading::Shared;
use std::threading::Mutex;
use std::threading::Condition;

struct Etat {
    pret: Mutex<bool>,
    cond: Condition,
}

fn attendre(e: Shared<Etat>) -> i64 {
    let etat = e.get()
    let mut g = etat.pret.lock()
    while !*g.get() {
        etat.cond.wait(&mut g)
    }
    return 7
}

fn signaler(e: &Etat) {
    let mut g = e.pret.lock()
    g.set(true)
    e.cond.notify_all()
}

fn bavard(x: i64) -> i64 {
    threading::sleep_ms(20)
    print("fils", x)
    return x
}

fn lancer_sans_join() {
    let t: Thread<i64> = threading::spawn(bavard, 3)
}

fn main() -> i32 {
    let e = Shared::new(Etat { pret: Mutex::new(false), cond: Condition::new() })
    let t: Thread<i64> = threading::spawn(attendre, e.clone())
    threading::sleep_ms(10)
    signaler(e.get())
    print("reveil", t.join())
    lancer_sans_join()
    print("apres")
    return 0
}
"#,
    );
    assert_eq!(execution.code, Some(0), "{}", execution.sortie());
    // détruire un `Thread` non joint l'attend : « fils » précède « apres »
    assert_eq!(execution.lignes(), vec!["reveil 7", "fils 3", "apres"]);
}

#[test]
fn panique_dans_un_thread_termine_le_programme() {
    let execution = compiler_et_executer(
        r#"
use std::threading;
use std::threading::Thread;

fn echoue(x: i64) -> i64 {
    if x > 0 {
        panic("boum dans le thread")
    }
    return x
}

fn main() -> i32 {
    let t: Thread<i64> = threading::spawn(echoue, 1)
    print("jamais", t.join())
    return 0
}
"#,
    );
    assert_ne!(execution.code, Some(0), "{}", execution.sortie());
    assert!(
        execution.sortie().contains("boum dans le thread"),
        "{}",
        execution.sortie()
    );
    assert!(
        !execution.stdout.contains("jamais"),
        "{}",
        execution.sortie()
    );
}

#[test]
fn une_reference_ne_traverse_pas_un_thread() {
    let erreurs = doit_etre_refuse(
        r#"
use std::threading;
use std::threading::Thread;

fn lire(r: &i64) -> i64 {
    return *r
}

fn main() -> i32 {
    let x: i64 = 5
    let t: Thread<i64> = threading::spawn(lire, &x)
    return 0
}
"#,
    );
    assert!(
        erreurs.contains("n'implémente pas l'interface 'std::threading::Send'"),
        "{erreurs}"
    );
}
