//! Réacteur d'entrées-sorties du runtime (`std/mod.c`, nova.md §23.52) : une
//! tâche qui attend un descripteur, une minuterie ou un jeton d'annulation est
//! *garée* (son worker ne la remet pas en file) puis réveillée par le fil
//! réacteur. Comme `async_runtime.rs`, le test compile le runtime avec un
//! harnais C (`support/reactor_harness.c`, installé à côté) qui joue le rôle du
//! code généré : réveil par descripteur, ordre des minuteries, 3 000 dormeurs sur
//! quatre fils, délai d'un descripteur, annulation, tâche abandonnée, jointure
//! sans boucle active, attentes depuis un fil ordinaire, erreurs (`EPERM`,
//! `EEXIST`), 1 500 descripteurs à la fois, arrêt qui ne bloque pas. Le
//! harnais affiche « tout passe » et rend 0.
//!
//! NB : écrit sans pouvoir lancer `cargo` ; la commande exacte
//! (`cat std/mod.c support/reactor_harness.c | cc -pthread`) a été exécutée à la
//! main, aussi sous `-fsanitize=address,undefined` (aucun rapport, aucune fuite).

use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn reacteur_garde_les_taches_et_s_arrete_proprement() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_reactor_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_reactor_{nonce}"));
    fs::write(
        &source,
        format!(
            "{}\n{}",
            include_str!("../../../std/mod.c"),
            include_str!("support/reactor_harness.c")
        ),
    )
    .expect("écriture du harnais du réacteur");

    let compile = Command::new("cc")
        .arg("-pthread")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("compilation du harnais du réacteur");
    if !compile.status.success() {
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&binary);
        panic!(
            "le harnais du réacteur doit compiler\nstderr: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
    }

    let run = Command::new(&binary)
        .output()
        .expect("exécution du harnais du réacteur");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert!(
        run.status.success(),
        "harnais du réacteur : {}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(String::from_utf8_lossy(&run.stdout).contains("tout passe"));
}
