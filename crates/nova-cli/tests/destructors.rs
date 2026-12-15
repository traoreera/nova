//! Régressions de la destruction (`drop`) : chaque valeur à destructeur doit
//! être détruite exactement une fois, sur tous les chemins — sortie normale,
//! `return` anticipé, `break`/`continue`, liaisons de motif de `match`,
//! emprunts passés en argument. Chaque programme est compilé par le vrai
//! binaire `nova` puis exécuté, et sa sortie est comparée ligne à ligne.
//!
//! `print` écrit chaque argument suivi d'un espace puis `\n` ; `lignes`
//! retire ces espaces finaux pour comparer des lignes lisibles.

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
    let base = std::env::temp_dir().join(format!("nova_coll_{nonce}_{numero}"));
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

/// Type à destructeur bavard : `drop N` à chaque destruction.
const RES: &str = r#"
struct Res {
    id: i64,
}

impl Res {
    fn drop(&mut self) {
        print("drop", self.id)
    }
}
"#;

fn executer(corps: &str) -> Execution {
    let run = compiler_et_executer(&format!("{RES}\n{corps}"));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    run
}

#[test]
fn valeur_empruntee_dans_un_argument_est_detruite_une_fois() {
    // avant : `size(&r)` retirait `r` des destructions, qui n'avaient jamais lieu
    let run = executer(
        r#"
fn size(r: &Res) -> i64 {
    return r.id
}

fn main() -> i32 {
    let r = Res { id: 1 }
    let n = size(&r)
    print("n", n)
    if size(&r) > 0 {
        print("positive")
    }
    print("end")
    return 0
}
"#,
    );
    assert_eq!(run.lignes(), vec!["n 1", "positive", "end", "drop 1"]);
}

#[test]
fn return_anticipe_dans_une_branche_n_oublie_pas_les_locaux_du_chemin_suivant() {
    // avant : le `return` vidait la pile des portées, donc plus rien n'était
    // détruit sur le chemin qui continue
    let run = executer(
        r#"
fn f(c: bool) -> i64 {
    let r = Res { id: 1 }
    if c {
        return 5
    }
    print("continuing")
    return 7
}

fn main() -> i32 {
    print("c=true")
    let a = f(true)
    print("c=false")
    let b = f(false)
    print("end")
    return 0
}
"#,
    );
    assert_eq!(
        run.lignes(),
        vec!["c=true", "drop 1", "c=false", "continuing", "drop 1", "end"]
    );
}

#[test]
fn parametre_est_detruit_sur_le_chemin_normal_apres_un_return_conditionnel() {
    let run = executer(
        r#"
fn consume(r: Res, early: bool) {
    if early {
        return
    }
    print("late")
}

fn main() -> i32 {
    consume(Res { id: 1 }, true)
    print("--")
    consume(Res { id: 2 }, false)
    return 0
}
"#,
    );
    assert_eq!(run.lignes(), vec!["drop 1", "--", "late", "drop 2"]);
}

#[test]
fn liaison_de_motif_est_detruite_a_la_sortie_du_bras() {
    // avant : la valeur liée par `Some(v)` n'était jamais détruite et le
    // sujet du `match` exécutait `Res::drop` sur un champ mis à zéro
    let run = executer(
        r#"
fn plain(o: Option<Res>) {
    match o {
        Some(v) => { print("arm some", v.id) },
        None => { print("arm none") },
    }
    print("after match")
}

fn early(o: Option<Res>, flag: bool) -> i64 {
    match o {
        Some(v) => {
            if flag {
                return v.id
            }
            print("not early")
        },
        None => { print("none") },
    }
    return 0
}

fn main() -> i32 {
    plain(Some(Res { id: 1 }))
    plain(None)
    let a = early(Some(Res { id: 2 }), true)
    let b = early(Some(Res { id: 3 }), false)
    print("end")
    return 0
}
"#,
    );
    assert_eq!(
        run.lignes(),
        vec![
            "arm some 1",
            "drop 1",
            "after match",
            "arm none",
            "after match",
            "drop 2",
            "not early",
            "drop 3",
            "end",
        ]
    );
}

#[test]
fn valeur_rejetee_par_un_retour_anticipe_est_detruite_et_la_conservee_ne_l_est_pas() {
    let run = executer(
        r#"
fn big(r: &Res) -> bool {
    return r.id > 10
}

fn keep(o: Option<Res>) -> Option<Res> {
    match o {
        Some(v) => {
            if big(&v) {
                return Some(v)
            }
            return None
        },
        None => { return None },
    }
}

fn main() -> i32 {
    print("small")
    let a = keep(Some(Res { id: 3 }))
    print("after small", a.is_some())
    print("big")
    let b = keep(Some(Res { id: 30 }))
    print("after big")
    return 0
}
"#,
    );
    // 3 est rejeté : détruit dans `keep` ; 30 est rendu : détruit une fois,
    // à la fin de `main` (jamais « drop 0 »)
    let lignes = run.lignes();
    assert!(!lignes.iter().any(|l| l == "drop 0"), "{lignes:?}");
    assert_eq!(
        lignes,
        vec![
            "small",
            "drop 3",
            "after small false",
            "big",
            "after big",
            "drop 30"
        ]
    );
}

#[test]
fn motif_a_joker_detruit_aussi_le_champ_non_lie() {
    let run = executer(
        r#"
enum Pair {
    Two(Res, Res),
    Empty,
}

fn first_only(p: Pair) {
    match p {
        Two(a, _) => { print("got", a.id) },
        Empty => { print("empty") },
    }
    print("done")
}

fn main() -> i32 {
    first_only(Pair::Two(Res { id: 1 }, Res { id: 2 }))
    first_only(Pair::Empty)
    return 0
}
"#,
    );
    let lignes = run.lignes();
    assert_eq!(lignes[0], "got 1");
    // `a` (1) et le champ ignoré (2) sont détruits en sortie de bras, une fois
    let mut drops: Vec<&str> = lignes[1..3].iter().map(String::as_str).collect();
    drops.sort_unstable();
    assert_eq!(drops, ["drop 1", "drop 2"], "{lignes:?}");
    assert_eq!(&lignes[3..], ["done", "empty", "done"]);
}

#[test]
fn break_et_continue_detruisent_les_locaux_de_l_iteration() {
    let run = executer(
        r#"
fn main() -> i32 {
    let mut i: i64 = 0
    while i < 4 {
        let r = Res { id: i }
        i += 1
        if r.id == 1 {
            continue
        }
        if r.id == 3 {
            break
        }
        print("body", r.id)
    }
    print("end")
    return 0
}
"#,
    );
    assert_eq!(
        run.lignes(),
        vec![
            "body 0", "drop 0", // itération 0 : fin normale
            "drop 1", // itération 1 : continue
            "body 2", "drop 2", // itération 2 : fin normale
            "drop 3", // itération 3 : break
            "end",
        ]
    );
}

#[test]
fn combinateurs_d_option_sur_des_valeurs_a_destructeur() {
    let run = executer(
        r#"
fn consume(r: Res) -> i64 {
    return r.id * 10
}

fn main() -> i32 {
    let a: Option<Res> = Some(Res { id: 4 })
    let mapped = a.map(consume)
    print("mapped", mapped.unwrap_or(0))
    let none: Option<Res> = None
    print("none", none.map(consume).unwrap_or(-1))
    return 0
}
"#,
    );
    // `consume` détruit son paramètre ; aucune destruction en trop
    assert_eq!(run.lignes(), vec!["drop 4", "mapped 40", "none -1"]);
}

#[test]
fn flottants_s_affichent_correctement_apres_un_appel() {
    // `printf` est variadique : sans signature `(ptr, ...)` à l'appel, `%al`
    // n'est pas renseigné et un `double` s'affiche au hasard
    let run = compiler_et_executer(
        r#"
fn neg(x: f64) -> f64 {
    return 0.0 - x
}

fn main() -> i32 {
    print(neg(3.5))
    print("deux", 2.5, neg(0.5), 4.0)
    let a: f64 = 1.25
    print(a * 2.0)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["-3.5", "deux 2.5 -0.5 4", "2.5"]);
}

// ---------------------------------------------------------------------------
// Drop flags : une valeur déplacée sur certains chemins seulement est
// détruite exactement une fois, au bon endroit, selon le chemin réellement
// pris à l'exécution.
// ---------------------------------------------------------------------------

const CONSUME: &str = r#"
fn consume(r: Res) {
    print("consume", r.id)
}
"#;

fn executer_avec_consume(main: &str) -> Vec<String> {
    executer(&format!("{CONSUME}\n{main}")).lignes()
}

#[test]
fn deplacement_dans_un_if_non_pris_detruit_en_fin_de_portee() {
    // avant : `r` était retiré des destructions dès qu'une branche le
    // déplaçait, d'où une fuite quand la branche n'était pas prise
    let source = |c: &str| {
        format!(
            r#"
fn main() -> i32 {{
    let r = Res {{ id: 1 }}
    let c = {c}
    if c {{
        consume(r)
    }}
    print("fin")
    return 0
}}
"#
        )
    };
    assert_eq!(
        executer_avec_consume(&source("false")),
        vec!["fin", "drop 1"]
    );
    assert_eq!(
        executer_avec_consume(&source("true")),
        vec!["consume 1", "drop 1", "fin"]
    );
}

#[test]
fn deplacement_dans_un_bras_expression_de_match() {
    // avant : un bras `=> consume(r)` ne consommait pas `r`, détruit une
    // seconde fois (sur une valeur mise à zéro) en fin de fonction
    let source = |o: &str| {
        format!(
            r#"
fn main() -> i32 {{
    let r = Res {{ id: 1 }}
    let o: Option<i64> = {o}
    match o {{
        Some(v) => consume(r)
        None => print("rien")
    }}
    print("fin")
    return 0
}}
"#
        )
    };
    assert_eq!(
        executer_avec_consume(&source("Some(3)")),
        vec!["consume 1", "drop 1", "fin"]
    );
    assert_eq!(
        executer_avec_consume(&source("None")),
        vec!["rien", "fin", "drop 1"]
    );
}

#[test]
fn reaffectation_apres_deplacement_ne_detruit_pas_l_ancienne_valeur() {
    // avant : l'affectation détruisait la valeur déplacée (`drop 0`)
    assert_eq!(
        executer_avec_consume(
            r#"
fn main() -> i32 {
    let mut r = Res { id: 1 }
    consume(r)
    r = Res { id: 2 }
    print("fin")
    return 0
}
"#
        ),
        vec!["consume 1", "drop 1", "fin", "drop 2"]
    );
}

#[test]
fn reinitialisation_dans_une_branche_vit_jusqu_a_la_portee_de_declaration() {
    // avant : la nouvelle valeur était détruite à la fin du bloc `if`
    let source = |c: &str| {
        format!(
            r#"
fn main() -> i32 {{
    let mut r = Res {{ id: 1 }}
    let c = {c}
    if c {{
        consume(r)
        r = Res {{ id: 3 }}
    }}
    print("fin")
    return 0
}}
"#
        )
    };
    assert_eq!(
        executer_avec_consume(&source("true")),
        vec!["consume 1", "drop 1", "fin", "drop 3"]
    );
    assert_eq!(
        executer_avec_consume(&source("false")),
        vec!["fin", "drop 1"]
    );
}

#[test]
fn deplacement_avant_break_selon_l_iteration() {
    let source = |k: i64| {
        format!(
            r#"
fn main() -> i32 {{
    let r = Res {{ id: 1 }}
    let mut i: i64 = 0
    while i < 3 {{
        if i == {k} {{
            consume(r)
            break
        }}
        i += 1
    }}
    print("fin")
    return 0
}}
"#
        )
    };
    assert_eq!(
        executer_avec_consume(&source(1)),
        vec!["consume 1", "drop 1", "fin"]
    );
    assert_eq!(executer_avec_consume(&source(5)), vec!["fin", "drop 1"]);
}

#[test]
fn deplacement_dans_un_try_interrompu_par_une_exception() {
    let source = |b: &str| {
        format!(
            r#"
fn boom(b: bool) {{
    if b {{
        raise 7
    }}
}}

fn main() -> i32 {{
    let r = Res {{ id: 1 }}
    try {{
        boom({b})
        consume(r)
    }}
    except {{
        print("attrapé")
    }}
    print("fin")
    return 0
}}
"#
        )
    };
    assert_eq!(
        executer_avec_consume(&source("true")),
        vec!["attrapé", "fin", "drop 1"]
    );
    assert_eq!(
        executer_avec_consume(&source("false")),
        vec!["consume 1", "drop 1", "fin"]
    );
}

// ---------------------------------------------------------------------------
// Motifs empruntés : inspecter un enum par référence ne le déplace pas, et
// ses valeurs à destructeur ne sont détruites qu'une fois, par leur
// propriétaire.
// ---------------------------------------------------------------------------

#[test]
fn motif_emprunte_parcourt_un_arbre_sans_le_detruire() {
    let run = executer(
        r#"
use std::boxed::Box;

enum Node {
    Leaf(Res),
    Pair(Box<Node>, Box<Node>),
}

impl Node {
    fn sum(&self) -> i64 {
        let mut total: i64 = 0
        match self {
            Leaf(r) => { total = r.id }
            Pair(a, b) => { total = a.as_ref().sum() + b.as_ref().sum() }
        }
        return total
    }
}

fn main() -> i32 {
    let tree = Pair(Box::new(Leaf(Res { id: 1 })), Box::new(Leaf(Res { id: 2 })))
    print("somme", tree.sum())
    print("encore", tree.sum())
    print("fin")
    return 0
}
"#,
    );
    let lignes = run.lignes();
    assert_eq!(&lignes[..3], &["somme 3", "encore 3", "fin"], "{lignes:?}");
    // chaque feuille est détruite une fois, après la fin du programme
    let mut drops: Vec<&String> = lignes[3..].iter().collect();
    drops.sort();
    assert_eq!(drops, vec!["drop 1", "drop 2"], "{lignes:?}");
}

#[test]
fn motif_emprunte_mutable_modifie_en_place() {
    let run = executer(
        r#"
enum Slot {
    Full(Res),
    Empty,
}

fn renumber(s: &mut Slot) {
    match s {
        Full(r) => { r.id = r.id + 10 }
        Empty => {}
    }
}

fn main() -> i32 {
    let mut s = Full(Res { id: 1 })
    renumber(&mut s)
    match &s {
        Full(r) => { print("id", r.id) }
        Empty => {}
    }
    print("fin")
    return 0
}
"#,
    );
    assert_eq!(run.lignes(), vec!["id 11", "fin", "drop 11"]);
}

#[test]
fn motif_emprunte_rend_une_reference_vers_un_champ() {
    let run = executer(
        r#"
enum Tok {
    Ident(string),
    Num(i64),
}

impl Tok {
    fn text(&self) -> &string {
        match self {
            Ident(s) => { return s }
            _ => {}
        }
        panic("pas un identifiant")
    }
}

fn main() -> i32 {
    let t = Ident(String.from("abc"))
    print(*t.text())
    print(*t.text())
    return 0
}
"#,
    );
    assert_eq!(run.lignes(), vec!["abc", "abc"]);
}

// ---------------------------------------------------------------------------
// `&self` sur une valeur temporaire : empruntée le temps de l'appel, puis
// détruite une fois, y compris dans une condition et sur une exception.
// ---------------------------------------------------------------------------

#[test]
fn methode_sur_une_valeur_temporaire_la_detruit_apres_l_appel() {
    let run = executer(
        r#"
impl Res {
    fn get(&self) -> i64 {
        return self.id
    }
    fn bump(&mut self) -> i64 {
        self.id = self.id + 10
        return self.id
    }
    fn fail(&self) -> i64 {
        raise 9i64
        return 0
    }
}

fn make(id: i64) -> Res {
    return Res { id: id }
}

fn risky() -> i64 {
    try {
        return make(7).fail()
    }
    except i64 as e {
        return e
    }
}

fn main() -> i32 {
    let a = make(1).get()
    print("get", a)
    let b = make(2).bump()
    print("bump", b)
    let mut i: i64 = 0
    while i < make(2).get() {
        i += 1
    }
    print("tours", i)
    let r = risky()
    print("risky", r)
    return 0
}
"#,
    );
    assert_eq!(
        run.lignes(),
        vec![
            "drop 1", "get 1", "drop 12", "bump 12", "drop 2", "drop 2", "drop 2", "tours 2",
            "drop 7", "risky 9"
        ]
    );
}
