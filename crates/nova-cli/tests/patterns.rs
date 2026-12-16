//! Motifs de `match` exécutés : plages (nova.md §23.18), littéraux
//! négatifs, et plusieurs chaînes de comparaisons dans une même fonction.

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COMPTEUR: AtomicUsize = AtomicUsize::new(0);

/// Compile et exécute `source` ; rend la sortie standard.
fn compiler_et_executer(nom: &str, source: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge après l'époque UNIX")
        .as_nanos();
    let rang = COMPTEUR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir();
    let fichier = dir.join(format!("nova_motifs_{nom}_{nonce}_{rang}.nx"));
    let binaire = dir.join(format!("nova_motifs_{nom}_{nonce}_{rang}"));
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
        "nova build :\n{}{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binaire).output().expect("exécution");
    assert!(run.status.success(), "exécution : {:?}", run.status);
    let _ = fs::remove_file(&fichier);
    let _ = fs::remove_file(&binaire);
    String::from_utf8(run.stdout).expect("sortie UTF-8")
}

#[test]
fn plages_entieres_char_imbriquees_et_empruntees() {
    let sortie = compiler_et_executer(
        "plages",
        r#"fn classe(n: i64) -> i64 {
    match n {
        -100..0 => { return -1 }
        0 => { return 0 }
        1..=9 => { return 1 }
        10..100 => { return 2 }
        _ => { return 3 }
    }
}
fn lettre(c: char) -> i64 {
    match c {
        'a'..='z' => { return 1 }
        'A'..='Z' => { return 2 }
        '0'..='9' => { return 3 }
        _ => { return 0 }
    }
}
fn octet(b: u8) -> i64 {
    match b {
        0..128 => { return 0 }
        128..=255 => { return 1 }
        _ => { return 2 }
    }
}
fn opt(o: Option<i64>) -> i64 {
    match o {
        Some(0..10) => { return 1 }
        Some(-1) => { return -1 }
        Some(_) => { return 2 }
        None => { return 0 }
    }
}
fn par_ref(n: &i64) -> i64 {
    match n {
        1..5 => { return 1 }
        _ => { return 0 }
    }
}
fn main() -> i32 {
    print(classe(-5), classe(0), classe(1), classe(9), classe(10), classe(99), classe(100), classe(-100), classe(-101))
    print(lettre('q'), lettre('Q'), lettre('7'), lettre('!'))
    print(octet(5), octet(200), octet(127), octet(128))
    print(opt(Some(3)), opt(Some(10)), opt(Some(-1)), opt(None))
    let k: i64 = 4
    print(par_ref(&k), par_ref(&k))
    return 0
}
"#,
    );
    assert_eq!(
        sortie,
        "-1 0 1 1 2 2 3 -1 3 \n1 2 3 0 \n0 1 0 1 \n1 2 -1 0 \n1 1 \n"
    );
}

#[test]
fn deux_chaines_de_comparaisons_dans_une_fonction() {
    // flottants, littéraux négatifs et plage : chaque chaîne nomme ses
    // valeurs à part (deux `%mld_0` rendaient l'IR invalide)
    let sortie = compiler_et_executer(
        "chaines",
        r#"fn f(x: f64, n: i64) -> i64 {
    let mut r: i64 = 0
    match x {
        -2.5 => { r = 1 }
        _ => { r = 2 }
    }
    match x {
        1.0 => { r = r + 10 }
        _ => { r = r + 20 }
    }
    match n {
        -3 => { r = r + 100 }
        _ => { }
    }
    match n {
        -5..=-3 => { r = r + 1000 }
        _ => { }
    }
    return r
}
fn main() -> i32 {
    print(f(-2.5, -3), f(1.0, 7))
    return 0
}
"#,
    );
    assert_eq!(sortie, "1121 12 \n");
}

#[test]
fn deux_except_types_dans_une_fonction() {
    let sortie = compiler_et_executer(
        "except",
        r#"fn deux(x: i64) -> i64 {
    let mut r: i64 = 0
    try {
        if x > 1 {
            raise 7i64
        }
    }
    except i64 as e {
        r = e
    }
    try {
        if x > 2 {
            raise 5i64
        }
    }
    except i64 as e {
        r = r + e
    }
    return r
}
fn main() -> void {
    print(deux(0), deux(2), deux(3))
}
"#,
    );
    assert_eq!(sortie, "0 7 12 \n");
}
