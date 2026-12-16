//! Tests d'exécution de `mem.*`, `std::collections::vec::Vec` et
//! `std::text::StringBuilder` : chaque programme est compilé par le vrai
//! binaire `nova` puis exécuté, et sa sortie standard est vérifiée.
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

fn doit_etre_refuse(source: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
    let fichier = std::env::temp_dir().join(format!("nova_coll_refus_{nonce}_{numero}.nx"));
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

/// Type à destructeur bavard, partagé par plusieurs programmes.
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

// ----------------------------------------------------------------------
// mem.* : API mémoire brute
// ----------------------------------------------------------------------

#[test]
fn mem_alloc_realloc_lecture_ecriture_et_liberation() {
    let run = compiler_et_executer(
        r#"
fn main() -> i32 {
    let mut total: i64 = 0
    unsafe {
        let raw = mem.alloc(mem.size_of<i64>() * 4)
        let p = mem.cast<i64>(raw)
        mem.write(p, 0, 10i64)
        mem.write(p, 1, 20i64)
        mem.write(p, 2, 30i64)
        total = mem.read<i64>(p, 0) + mem.read<i64>(p, 2)
        let grown = mem.realloc(raw, mem.size_of<i64>() * 8)
        let q = mem.cast<i64>(grown)
        total = total + mem.read<i64>(q, 1)
        mem.free(grown)
    }
    print(total)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    assert_eq!(run.lignes(), vec!["60"]);
}

#[test]
fn mem_write_deplace_la_valeur_et_la_lecture_la_rend_a_un_proprietaire() {
    // `write` déplace `r` dans le tampon (pas de destruction), `read` la
    // ressort vers `back` : un seul `drop`, en fin de bloc
    let run = compiler_et_executer(&format!(
        r#"{RES}
fn main() -> i32 {{
    unsafe {{
        let raw = mem.alloc(mem.size_of<Res>() * 2)
        let p = mem.cast<Res>(raw)
        let r = Res {{ id: 7 }}
        mem.write(p, 0, r)
        print("after write")
        let back: Res = mem.read<Res>(p, 0)
        print("after read", back.id)
        mem.free(raw)
    }}
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.lignes(),
        vec!["after write", "after read 7", "drop 7", "end"]
    );
}

#[test]
fn mem_drop_in_place_detruit_exactement_une_fois() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
fn main() -> i32 {{
    unsafe {{
        let raw = mem.alloc(mem.size_of<Res>() * 2)
        let p = mem.cast<Res>(raw)
        mem.write(p, 0, Res {{ id: 1 }})
        mem.drop_in_place<Res>(p, 0)
        mem.free(raw)
    }}
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0));
    assert_eq!(run.lignes(), vec!["drop 1", "end"]);
}

#[test]
fn mem_str_ponts_longueur_vue_et_copie() {
    let run = compiler_et_executer(
        r#"
fn main() -> i32 {
    let text: &str = "héllo"
    print(mem.str_len(text))
    unsafe {
        let view: &str = mem.str_from_raw(mem.str_ptr(text), 3)
        print(view)
        let owned: string = mem.string_from_raw(mem.str_ptr(text), mem.str_len(text))
        print(owned)
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    // « é » occupe 2 octets : 1 + 2 + 3 = 6 octets ; la vue des 3 premiers
    // octets est « hé »
    assert_eq!(run.lignes(), vec!["6", "hé", "héllo"]);
}

// ----------------------------------------------------------------------
// Vec<T>
// ----------------------------------------------------------------------

#[test]
fn vec_push_get_set_pop_et_len() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    print("empty", v.is_empty(), v.len())
    v.push(10)
    v.push(20)
    v.push(30)
    print("len", v.len())
    print("get1", *v.get(1))
    v.set(1, 99)
    print("set", *v.get(1))
    let last = v.pop()
    print("pop", last.unwrap_or(0))
    print("len", v.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.lignes(),
        vec![
            "empty true 0",
            "len 3",
            "get1 20",
            "set 99",
            "pop 30",
            "len 2"
        ]
    );
}

#[test]
fn vec_pop_sur_un_vecteur_vide_retourne_none() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    let nothing = v.pop()
    print(nothing.unwrap_or(-1))
    v.push(5)
    let one = v.pop()
    print(one.unwrap_or(-1))
    let again = v.pop()
    print(again.unwrap_or(-1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    assert_eq!(run.lignes(), vec!["-1", "5", "-1"]);
}

#[test]
fn vec_grandit_par_doublement_et_conserve_ses_elements() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    let mut i: i64 = 0
    while i < 100 {
        v.push(i * i)
        i += 1
    }
    print("len", v.len())
    print("last", *v.get(99))
    print("first", *v.get(0))
    print("cap", v.capacity())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    // capacité : 4, 8, 16, 32, 64, 128
    assert_eq!(
        run.lignes(),
        vec!["len 100", "last 9801", "first 0", "cap 128"]
    );
}

#[test]
fn vec_with_capacity_reserve_sans_realloquer() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::with_capacity(16)
    print("cap", v.capacity(), "len", v.len())
    let mut i: i64 = 0
    while i < 16 {
        v.push(i)
        i += 1
    }
    print("cap", v.capacity(), "len", v.len())
    v.push(16)
    print("cap", v.capacity())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.lignes(),
        vec!["cap 16 len 0", "cap 16 len 16", "cap 32"]
    );
}

#[test]
fn vec_detruit_chaque_element_une_fois_et_dans_l_ordre() {
    // push 1,2,3 ; set(0) détruit 1 ; pop sort 3 (détruit en fin de
    // portée, avant le vecteur) ; clear détruit 100 et 2 ; le vecteur
    // détruit 7
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec::Vec;

fn main() -> i32 {{
    let mut r: Vec<Res> = Vec::new()
    r.push(Res {{ id: 1 }})
    r.push(Res {{ id: 2 }})
    r.push(Res {{ id: 3 }})
    r.set(0, Res {{ id: 100 }})
    print("after set")
    let popped = r.pop()
    print("popped")
    r.clear()
    print("cleared", r.len())
    r.push(Res {{ id: 7 }})
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.lignes(),
        vec![
            "drop 1",
            "after set",
            "popped",
            "drop 100",
            "drop 2",
            "cleared 0",
            "end",
            "drop 3",
            "drop 7",
        ]
    );
}

#[test]
fn vec_get_hors_bornes_panique_apres_avoir_detruit_les_elements() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec::Vec;

fn main() -> i32 {{
    let mut v: Vec<Res> = Vec::new()
    v.push(Res {{ id: 1 }})
    v.push(Res {{ id: 2 }})
    print("before")
    let r = v.get(5)
    print("unreachable")
    return 0
}}
"#
    ));
    assert_ne!(run.code, Some(0), "un panic ne doit pas finir en succès");
    let sortie = run.sortie();
    assert!(sortie.contains("before"), "{sortie}");
    assert!(
        sortie.contains("NOVA panic: Vec::get : indice hors bornes"),
        "{sortie}"
    );
    assert!(!sortie.contains("unreachable"), "{sortie}");
    // les destructeurs du chemin s'exécutent avant l'abandon
    assert!(
        sortie.contains("drop 1") && sortie.contains("drop 2"),
        "{sortie}"
    );
}

#[test]
fn vec_replace_rend_l_ancien_element_sans_le_detruire() {
    // `Vec::replace` : l'ancien élément est rendu (possédé), pas détruit
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<string> = Vec::new()
    v.push(String.from("a"))
    v.push(String.from("b"))
    let old = v.replace(1, String.from("c"))
    print("old", old)
    print("new", *v.get(1), v.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0));
    assert_eq!(run.lignes(), vec!["old b", "new c 2"]);
}

#[test]
fn vec_set_hors_bornes_panique() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    v.set(0, 1)
    return 0
}
"#,
    );
    assert_ne!(run.code, Some(0));
    assert!(
        run.sortie()
            .contains("NOVA panic: Vec::set : indice hors bornes"),
        "{}",
        run.sortie()
    );
}

#[test]
fn vec_new_infere_son_type_depuis_le_retour_et_les_champs() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

struct Bag {
    items: Vec<i32>,
}

fn make() -> Vec<i32> {
    return Vec::new()
}

fn make_bag() -> Bag {
    return Bag { items: Vec::new() }
}

fn total(v: Vec<i32>) -> usize {
    return v.len()
}

fn main() -> i32 {
    let mut a = make()
    a.push(5)
    a.push(6)
    print("a", a.len())

    let mut bag = make_bag()
    bag.items.push(1)
    print("bag", bag.items.len())

    print("arg", total(Vec::new()))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["a 2", "bag 1", "arg 0"]);
}

#[test]
fn vec_de_string_possede_ses_elements() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut names: Vec<string> = Vec::new()
    names.push(String.from("alpha"))
    names.push(String.from("beta"))
    names.push(String.from("gamma"))
    print(names.len())
    print(*names.get(1))
    names.set(1, String.from("BETA"))
    print(*names.get(1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["3", "beta", "BETA"]);
}

#[test]
fn vec_de_option_et_de_vec_sont_detruits_recursivement() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec::Vec;

fn main() -> i32 {{
    let mut outer: Vec<Vec<Res>> = Vec::new()
    let mut first: Vec<Res> = Vec::new()
    first.push(Res {{ id: 1 }})
    first.push(Res {{ id: 2 }})
    outer.push(first)
    let mut second: Vec<Res> = Vec::new()
    second.push(Res {{ id: 3 }})
    outer.push(second)
    print("outer", outer.len())

    let mut maybe: Vec<Option<Res>> = Vec::new()
    maybe.push(Some(Res {{ id: 10 }}))
    maybe.push(None)
    print("maybe", maybe.len())
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    let lignes = run.lignes();
    assert_eq!(&lignes[..3], ["outer 2", "maybe 2", "end"]);
    // 4 destructions exactement (1, 2, 3, 10), aucune en double
    let mut ids: Vec<&str> = lignes[3..].iter().map(String::as_str).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["drop 1", "drop 10", "drop 2", "drop 3"], "{lignes:?}");
}

#[test]
fn vec_sans_type_attendu_est_refuse_avec_un_diagnostic_clair() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let v = Vec::new()
    return 0
}
"#,
    );
    assert!(erreur.contains("non inféré"), "{erreur}");
    assert!(erreur.contains("annoter le type attendu"), "{erreur}");
}

// ----------------------------------------------------------------------
// StringBuilder
// ----------------------------------------------------------------------

#[test]
fn string_builder_concatene_et_expose_une_vue_et_une_copie() {
    let run = compiler_et_executer(
        r#"
use std::text::StringBuilder;

fn main() -> i32 {
    let mut b = StringBuilder::new()
    b.push_str("bonjour")
    b.push_str(", ")
    b.push_str("monde")
    b.push_code_point(33)
    print(b.as_str())
    print("len", b.len())

    let owned = b.to_string()
    b.clear()
    print("cleared", b.len(), b.is_empty())
    print(owned)

    b.push_str("again")
    print(b.as_str())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "bonjour, monde!",
            "len 15",
            "cleared 0 true",
            "bonjour, monde!",
            "again",
        ]
    );
}

#[test]
fn texte_octet_sous_chaine_et_push_byte() {
    let run = compiler_et_executer(
        r#"
use std::text;
use std::text::StringBuilder;

fn main() -> i32 {
    let s: string = String.from("héllo")
    print(text::byte_at(&s, 0), text::byte_at(&s, 1), text::byte_at("abc", 2))
    let sub = text::substring(&s, 1, 3)
    print(sub, mem.str_len(&sub), text::substring("abcdef", 2, 5))
    let mut b = StringBuilder::new()
    b.push_byte(195)
    b.push_byte(169)
    print(b.as_str())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["104 195 99", "é 2 cde", "é"]);
}

#[test]
fn texte_octet_hors_limites_panique() {
    let run = compiler_et_executer(
        r#"
use std::text;

fn main() -> i32 {
    print(text::byte_at("abc", 3))
    return 0
}
"#,
    );
    assert_ne!(run.code, Some(0), "{}", run.sortie());
}

#[test]
fn string_builder_from_et_with_capacity() {
    let run = compiler_et_executer(
        r#"
use std::text::StringBuilder;

fn main() -> i32 {
    let mut a = StringBuilder::from("abc")
    a.push_str("def")
    print(a.as_str())

    let mut b = StringBuilder::with_capacity(64)
    print(b.is_empty())
    b.push_str("x")
    print(b.as_str(), b.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["abcdef", "true", "x 1"]);
}

#[test]
fn string_builder_encode_l_utf8_sur_1_a_4_octets() {
    let run = compiler_et_executer(
        r#"
use std::text::StringBuilder;

fn main() -> i32 {
    let mut b = StringBuilder::new()
    b.push_code_point(65)
    print(b.as_str(), b.len())
    b.clear()
    b.push_code_point(233)
    print(b.as_str(), b.len())
    b.clear()
    b.push_code_point(8364)
    print(b.as_str(), b.len())
    b.clear()
    b.push_code_point(128512)
    print(b.as_str(), b.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["A 1", "é 2", "€ 3", "😀 4"]);
}

#[test]
fn string_builder_refuse_un_point_de_code_invalide() {
    for (code, nom) in [
        (1114112u32, "au-delà de U+10FFFF"),
        (55296, "substitut UTF-16"),
    ] {
        let run = compiler_et_executer(&format!(
            r#"
use std::text::StringBuilder;

fn main() -> i32 {{
    let mut b = StringBuilder::new()
    b.push_code_point({code})
    return 0
}}
"#
        ));
        assert_ne!(run.code, Some(0), "{nom} doit paniquer");
        assert!(
            run.sortie()
                .contains("NOVA panic: StringBuilder::push_code_point"),
            "{nom} : {}",
            run.sortie()
        );
    }
}

#[test]
fn string_builder_grandit_au_dela_de_sa_capacite_initiale() {
    let run = compiler_et_executer(
        r#"
use std::text::StringBuilder;

fn main() -> i32 {
    let mut b = StringBuilder::new()
    let mut i: i64 = 0
    while i < 500 {
        b.push_str("ab")
        i += 1
    }
    print(b.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1000"]);
}

// ----------------------------------------------------------------------
// Régressions du codegen mises au jour par Vec/StringBuilder
// ----------------------------------------------------------------------

#[test]
fn enum_none_n_execute_pas_le_destructeur_de_son_payload() {
    // `None` laisse la case du payload à zéro : détruire l'enum ne doit
    // appeler `Res::drop` que pour la variante active (jamais « drop 0 »)
    let run = compiler_et_executer(&format!(
        r#"{RES}
struct Holder {{
    slot: Option<Res>,
}}

fn main() -> i32 {{
    let empty = Holder {{ slot: None }}
    let full = Holder {{ slot: Some(Res {{ id: 9 }}) }}
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["end", "drop 9"]);
}

#[test]
fn print_d_une_vue_str_respecte_sa_longueur() {
    // la vue ne couvre que 2 octets d'un tampon plus long : `print` ne doit
    // pas lire au-delà (le tampon n'est pas NUL-terminé à `len`)
    let run = compiler_et_executer(
        r#"
use std::text::StringBuilder;

fn main() -> i32 {
    let mut b = StringBuilder::from("abcdef")
    b.clear()
    b.push_str("xy")
    print(b.as_str())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["xy"]);
}

// ----------------------------------------------------------------------
// Appels de méthode sur un champ, un indice ou un résultat d'appel
// ----------------------------------------------------------------------

#[test]
fn methode_sur_un_champ_et_un_champ_imbrique() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

struct Inner {
    items: Vec<i64>,
}

struct Outer {
    inner: Inner,
    names: Vec<string>,
}

impl Outer {
    fn add(&mut self, x: i64) {
        self.inner.items.push(x)
    }

    fn count(&self) -> usize {
        return self.inner.items.len()
    }
}

fn fill(o: &mut Outer, n: i64) {
    let mut i: i64 = 0
    while i < n {
        o.inner.items.push(i)
        i += 1
    }
}

fn total(o: &Outer) -> i64 {
    let mut sum: i64 = 0
    let mut i: usize = 0
    while i < o.inner.items.len() {
        sum += *o.inner.items.get(i)
        i += 1
    }
    return sum
}

fn main() -> i32 {
    let mut o = Outer { inner: Inner { items: Vec::new() }, names: Vec::new() }
    fill(&mut o, 5)
    o.add(100)
    print("total", total(&o), "count", o.count())
    o.names.push(String.from("a"))
    o.names.push(String.from("b"))
    print("names", o.names.len(), *o.names.get(1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["total 110 count 6", "names 2 b"]);
}

#[test]
fn methode_sur_le_resultat_d_un_appel_par_valeur_et_par_reference_retournee() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn make() -> Option<i64> {
    return Some(42)
}

fn main() -> i32 {
    // `self` par valeur sur un résultat d'appel
    print("make", make().unwrap_or(0))
    let mut v: Vec<i64> = Vec::new()
    print("empty", v.pop().unwrap_or(-7))
    v.push(9)
    print("pop", v.pop().unwrap_or(-7))

    // le receveur est une référence retournée par `get` / `get_mut`
    let mut grid: Vec<Vec<i64>> = Vec::new()
    let mut row: Vec<i64> = Vec::new()
    row.push(1)
    grid.push(row)
    grid.get_mut(0).push(2)
    grid.get_mut(0).push(3)
    print("row", grid.get(0).len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["make 42", "empty -7", "pop 9", "row 3"]);
}

#[test]
fn condition_de_boucle_sur_un_champ_puis_mutation_du_meme_champ() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

struct Stack {
    items: Vec<i64>,
}

fn main() -> i32 {
    let mut s = Stack { items: Vec::new() }
    s.items.push(1)
    s.items.push(2)
    s.items.push(3)
    while s.items.len() > 0 {
        let top = s.items.pop()
        print("popped", top.unwrap_or(-1))
    }
    print("empty", s.items.is_empty())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["popped 3", "popped 2", "popped 1", "empty true"]
    );
}

#[test]
fn methode_sur_un_champ_detruit_les_elements_au_clear() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec::Vec;

struct Pool {{
    live: Vec<Res>,
}}

fn main() -> i32 {{
    let mut p = Pool {{ live: Vec::new() }}
    p.live.push(Res {{ id: 1 }})
    p.live.push(Res {{ id: 2 }})
    p.live.clear()
    print("cleared")
    p.live.push(Res {{ id: 3 }})
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["drop 1", "drop 2", "cleared", "end", "drop 3"]
    );
}

#[test]
fn methode_sur_un_champ_non_mutable_est_refusee_a_la_compilation() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;

struct Bag {
    items: Vec<i64>,
}

fn main() -> i32 {
    let bag = Bag { items: Vec::new() }
    bag.items.push(1)
    return 0
}
"#,
    );
    assert!(erreur.contains("non mutable"), "{erreur}");
}

// ----------------------------------------------------------------------
// mem.hash / mem.equal : hachage et égalité structurels
// ----------------------------------------------------------------------

#[test]
fn mem_hash_et_equal_sur_entiers_chaines_structures_enums_et_tableaux() {
    let run = compiler_et_executer(
        r#"
struct Pt {
    x: i32,
    y: i32,
    tag: &str,
}

enum Shape {
    Dot,
    Circle(i64),
}

fn main() -> i32 {
    let a: i64 = 42
    let b: i64 = 42
    let c: i64 = 43
    print("int", mem.equal<i64>(&a, &b), mem.equal<i64>(&a, &c))
    print("int hash", mem.hash<i64>(&a) == mem.hash<i64>(&b), mem.hash<i64>(&a) == mem.hash<i64>(&c))

    let s1: string = String.from("hello")
    let s2: string = String.from("hello")
    let s3: string = String.from("help")
    print("str", mem.equal<string>(&s1, &s2), mem.equal<string>(&s1, &s3))
    print("str hash", mem.hash<string>(&s1) == mem.hash<string>(&s2), mem.hash<string>(&s1) == mem.hash<string>(&s3))

    let p1 = Pt { x: 1, y: 2, tag: "a" }
    let p2 = Pt { x: 1, y: 2, tag: "a" }
    let p3 = Pt { x: 1, y: 2, tag: "b" }
    print("struct", mem.equal<Pt>(&p1, &p2), mem.equal<Pt>(&p1, &p3))
    print("struct hash", mem.hash<Pt>(&p1) == mem.hash<Pt>(&p2), mem.hash<Pt>(&p1) == mem.hash<Pt>(&p3))

    let e1: Shape = Shape::Circle(5)
    let e2: Shape = Shape::Circle(5)
    let e3: Shape = Shape::Circle(6)
    let e4: Shape = Shape::Dot
    print("enum", mem.equal<Shape>(&e1, &e2), mem.equal<Shape>(&e1, &e3), mem.equal<Shape>(&e1, &e4))

    let t1 = [1i32, 2, 3]
    let t2 = [1i32, 2, 3]
    let t3 = [1i32, 2, 4]
    print("array", mem.equal<[i32; 3]>(&t1, &t2), mem.equal<[i32; 3]>(&t1, &t3))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "int true false",
            "int hash true false",
            "str true false",
            "str hash true false",
            "struct true false",
            "struct hash true false",
            "enum true false false",
            "array true false",
        ]
    );
}

#[test]
fn emprunt_d_un_litteral_prend_la_largeur_du_type_attendu() {
    // `&2` doit stocker 8 octets quand la clé est un `i64` : une adresse est
    // opaque et relue avec la largeur du type attendu
    let run = compiler_et_executer(
        r#"
fn main() -> i32 {
    let k: i64 = 2
    print(mem.hash<i64>(&k) == mem.hash<i64>(&2))
    print(mem.equal<i64>(&k, &2))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["true", "true"]);
}

#[test]
fn cle_flottante_est_refusee_a_la_compilation() {
    let erreur = doit_etre_refuse(
        r#"
fn main() -> i32 {
    let f: f64 = 1.5
    print(mem.hash<f64>(&f))
    return 0
}
"#,
    );
    assert!(erreur.contains("n'est pas hachable"), "{erreur}");
}

// ----------------------------------------------------------------------
// HashMap<K, V>
// ----------------------------------------------------------------------

#[test]
fn hashmap_insert_get_contains_remove() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<i64, i64> = HashMap::new()
    print("empty", m.is_empty(), m.len(), m.contains_key(&1))
    m.insert(1, 10)
    m.insert(2, 20)
    m.insert(3, 30)
    print("len", m.len())
    print("has", m.contains_key(&2), m.contains_key(&9))
    let found = m.get(&2)
    match found {
        Some(v) => { print("get 2 =", *v) },
        None => { print("missing") },
    }
    let absent = m.get(&9)
    match absent {
        Some(v) => { print("unexpected") },
        None => { print("9 absent") },
    }
    let old = m.insert(2, 200)
    print("replaced", old.unwrap_or(-1), "len", m.len())
    let gone = m.remove(&1)
    print("removed", gone.unwrap_or(-1), "len", m.len(), "has1", m.contains_key(&1))
    let none = m.remove(&1)
    print("again", none.unwrap_or(-1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "empty true 0 false",
            "len 3",
            "has true false",
            "get 2 = 20",
            "9 absent",
            "replaced 20 len 3",
            "removed 10 len 2 has1 false",
            "again -1",
        ]
    );
}

#[test]
fn hashmap_grandit_supprime_et_reinsere_sur_mille_entrees() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<i64, i64> = HashMap::new()
    let mut i: i64 = 0
    while i < 1000 {
        m.insert(i * 7919, i)
        i += 1
    }
    print("len", m.len())

    let mut ok: bool = true
    i = 0
    while i < 1000 {
        let r = m.get(&(i * 7919))
        match r {
            Some(v) => { if *v != i { ok = false } },
            None => { ok = false },
        }
        i += 1
    }
    print("all found", ok)

    // supprimer les pairs laisse des pierres tombales : les clés
    // restantes doivent rester atteignables à travers elles
    i = 0
    while i < 1000 {
        if i % 2 == 0 {
            let gone = m.remove(&(i * 7919))
            if gone.unwrap_or(-1) != i { ok = false }
        }
        i += 1
    }
    print("after remove", m.len(), ok)
    let mut odd_ok: bool = true
    i = 1
    while i < 1000 {
        if !m.contains_key(&(i * 7919)) { odd_ok = false }
        i += 2
    }
    print("odds reachable", odd_ok, "evens gone", !m.contains_key(&0))

    i = 0
    while i < 1000 {
        if i % 2 == 0 {
            m.insert(i * 7919, i + 1)
        }
        i += 1
    }
    print("reinserted", m.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "len 1000",
            "all found true",
            "after remove 500 true",
            "odds reachable true evens gone true",
            "reinserted 1000",
        ]
    );
}

#[test]
fn hashmap_get_mut_modifie_la_valeur_en_place() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<i64, i64> = HashMap::new()
    m.insert(1, 10)
    let slot = m.get_mut(&1)
    match slot {
        Some(v) => { *v = 555 },
        None => { print("missing") },
    }
    let read = m.get(&1)
    match read {
        Some(v) => { print(*v) },
        None => { print("missing") },
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["555"]);
}

#[test]
fn hashmap_cles_string_vue_str_et_structure() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

struct Point {
    x: i32,
    y: i32,
}

fn main() -> i32 {
    let mut words: HashMap<string, i64> = HashMap::new()
    words.insert(String.from("alpha"), 1)
    words.insert(String.from("beta"), 2)
    words.insert(String.from("alpha"), 11)
    let probe: string = String.from("alpha")
    let a = words.get(&probe)
    match a {
        Some(v) => { print("alpha", *v, "len", words.len()) },
        None => { print("missing") },
    }

    let mut views: HashMap<&str, i64> = HashMap::new()
    views.insert("x", 1)
    views.insert("y", 2)
    print("views", views.contains_key(&"x"), views.contains_key(&"z"))

    let mut pts: HashMap<Point, i64> = HashMap::new()
    pts.insert(Point { x: 1, y: 2 }, 12)
    pts.insert(Point { x: 2, y: 1 }, 21)
    let q = Point { x: 2, y: 1 }
    let pv = pts.get(&q)
    match pv {
        Some(v) => { print("point", *v) },
        None => { print("missing") },
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["alpha 11 len 2", "views true false", "point 21"]
    );
}

#[test]
fn hashmap_detruit_cles_et_valeurs_exactement_une_fois() {
    // remplacer une clé existante rend l'ancienne valeur (vivante) ; remove
    // la rend aussi ; clear détruit le reste ; la fin de portée détruit dans
    // l'ordre inverse des déclarations
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::hash_map::HashMap;

fn main() -> i32 {{
    let mut m: HashMap<i64, Res> = HashMap::new()
    m.insert(1, Res {{ id: 10 }})
    m.insert(2, Res {{ id: 20 }})
    print("replace")
    let old = m.insert(1, Res {{ id: 11 }})
    print("removing")
    let removed = m.remove(&2)
    print("clear")
    m.clear()
    print("cleared", m.len())
    m.insert(5, Res {{ id: 50 }})
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "replace",
            "removing",
            "clear",
            "drop 11",
            "cleared 0",
            "end",
            // `removed` (20), `old` (10), puis la table (50)
            "drop 20",
            "drop 10",
            "drop 50",
        ]
    );
}

#[test]
fn hashmap_parcours_par_cases_et_valeur_vec() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut counts: HashMap<i64, i64> = HashMap::new()
    counts.insert(10, 1)
    counts.insert(20, 2)
    counts.insert(30, 3)
    let mut keys: i64 = 0
    let mut vals: i64 = 0
    let mut s: usize = 0
    while s < counts.slots() {
        if counts.occupied(s) {
            keys += *counts.key_at(s)
            vals += *counts.value_at(s)
        }
        s += 1
    }
    print("keys", keys, "vals", vals)

    let mut groups: HashMap<i64, Vec<i64>> = HashMap::new()
    let mut first: Vec<i64> = Vec::new()
    first.push(1)
    groups.insert(7, first)
    let entry = groups.get_mut(&7)
    match entry {
        Some(list) => { list.push(2) },
        None => { print("missing") },
    }
    let seen = groups.get(&7)
    match seen {
        Some(shared) => { print("group", shared.len()) },
        None => { print("missing") },
    }

    let big: HashMap<i64, i64> = HashMap::with_capacity(100)
    print("cap", big.capacity() >= 100, big.is_empty())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["keys 60 vals 6", "group 2", "cap true true"]
    );
}

#[test]
fn hashmap_value_at_hors_case_occupee_panique() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let m: HashMap<i64, i64> = HashMap::new()
    let v = m.value_at(0)
    return 0
}
"#,
    );
    assert_ne!(run.code, Some(0));
    assert!(
        run.sortie().contains("NOVA panic: HashMap::value_at"),
        "{}",
        run.sortie()
    );
}

#[test]
fn hashmap_cle_flottante_est_refusee_a_l_instanciation() {
    let erreur_build = {
        let source = r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<f64, i64> = HashMap::new()
    m.insert(1.5, 1)
    return 0
}
"#;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("horloge")
            .as_nanos();
        let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("nova_coll_f64_{nonce}_{numero}"));
        let fichier = base.with_extension("nx");
        let _nettoyage = Nettoyage(vec![
            fichier.clone(),
            base.clone(),
            base.with_extension("ll"),
        ]);
        fs::write(&fichier, source).expect("écriture");
        let build = Command::new(env!("CARGO_BIN_EXE_nova"))
            .arg("build")
            .arg(&fichier)
            .arg("-o")
            .arg(&base)
            .output()
            .expect("nova build");
        assert!(!build.status.success(), "HashMap<f64, _> doit être refusé");
        String::from_utf8_lossy(&build.stderr).into_owned()
    };
    assert!(
        erreur_build.contains("n'est pas hachable"),
        "{erreur_build}"
    );
    assert!(erreur_build.contains("f64"), "{erreur_build}");
}

// ----------------------------------------------------------------------
// Les références retenues par un conteneur interdisent sa mutation
// ----------------------------------------------------------------------

#[test]
fn reference_vers_un_element_de_vec_n_survit_pas_a_un_push() {
    // `push` peut réallouer le tampon : `r` pendrait (use-after-free)
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    v.push(1)
    let r = v.get(0)
    v.push(2)
    print(*r)
    return 0
}
"#,
    );
    assert!(erreur.contains("déjà emprunté"), "{erreur}");
}

#[test]
fn reference_vers_une_valeur_de_hashmap_n_survit_pas_a_un_insert() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<i64, i64> = HashMap::new()
    m.insert(1, 10)
    let r = m.get(&1)
    m.insert(2, 20)
    match r {
        Some(v) => { print(*v) },
        None => { print("none") },
    }
    return 0
}
"#,
    );
    assert!(erreur.contains("déjà emprunté"), "{erreur}");
}

#[test]
fn reference_vers_un_element_morte_avant_la_mutation_est_acceptee() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    v.push(1)
    let r = v.get(0)
    print(*r)
    v.push(2)

    let mut m: HashMap<i64, i64> = HashMap::new()
    m.insert(1, 10)
    let found = m.get(&1)
    match found {
        Some(x) => { print(*x) },
        None => { print("none") },
    }
    m.insert(2, 20)
    print(v.len(), m.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1", "10", "2 2"]);
}

#[test]
fn hashmap_get_or_insert_est_l_idiome_du_compteur() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut counts: HashMap<i64, i64> = HashMap::new()
    let mut i: i64 = 0
    while i < 10 {
        let slot = counts.get_or_insert(i % 3, 0)
        *slot += 1
        i += 1
    }
    let c0 = counts.get(&0)
    print("c0", *c0.unwrap_or(&-1))
    let c1 = counts.get(&1)
    print("c1", *c1.unwrap_or(&-1))
    let c2 = counts.get(&2)
    print("c2", *c2.unwrap_or(&-1))
    print("len", counts.len())

    let text = ["le", "chat", "le", "chien", "le"]
    let mut freq: HashMap<&str, i64> = HashMap::new()
    let mut j: usize = 0
    while j < 5 {
        let slot = freq.get_or_insert(text[j], 0)
        *slot += 1
        j += 1
    }
    print("le", *freq.get(&"le").unwrap_or(&0), "distincts", freq.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["c0 4", "c1 3", "c2 3", "len 3", "le 3 distincts 3"]
    );
}

#[test]
fn hashmap_get_or_insert_detruit_le_defaut_inutilise_une_fois() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::hash_map::HashMap;

fn main() -> i32 {{
    let mut m: HashMap<i64, Res> = HashMap::new()
    print("first")
    let a = m.get_or_insert(1, Res {{ id: 100 }})
    print("a", a.id)
    print("second")
    let b = m.get_or_insert(1, Res {{ id: 200 }})
    print("b", b.id)
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    // le défaut 200 est détruit dès que la clé existe ; 100 vit dans la table
    assert_eq!(
        run.lignes(),
        vec!["first", "a 100", "second", "drop 200", "b 100", "end", "drop 100"]
    );
}

// ----------------------------------------------------------------------
// Limites levées : noms uniques, arithmétique littérale, &&T, match,
// conteneurs de références
// ----------------------------------------------------------------------

#[test]
fn liaisons_masquees_de_types_differents_dans_une_meme_fonction() {
    // avant : le TypeEnv plat gardait un seul type par nom → IR faux
    let run = compiler_et_executer(
        r#"
fn main() -> i32 {
    let x = 1
    print(x)
    if x == 1 {
        let x = String.from("inner")
        print(x)
    }
    let x = 2.5
    print(x)
    match Some(7) {
        Some(x) => { print(x) },
        None => { print("none") },
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1", "inner", "2.5", "7"]);
}

#[test]
fn arithmetique_litterale_se_calcule_a_la_largeur_attendue() {
    // 3000000000 * 2 déborde `i32` : doit être évalué en `i64`
    let run = compiler_et_executer(
        r#"
fn peek(x: &i64) -> i64 {
    return *x
}

fn main() -> i32 {
    let big: i64 = 3000000000 * 2
    print(big)
    let shifted: u64 = 1 << 40
    print(shifted)
    print(peek(&(4 * 7919)))
    let n: i64 = 5
    let r: &&i64 = &&n
    print(**r)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["6000000000", "1099511627776", "31676", "5"]
    );
}

#[test]
fn litteraux_prefixes_hexadecimal_octal_binaire() {
    // nova.md §23.22 : base, séparateurs, suffixe, signe, type attendu, plage
    let run = compiler_et_executer(
        r#"
fn classe(octet: u8) -> i64 {
    match octet {
        0x00..0x80 => { return 1 }
        0b1000_0000..=0xBF => { return 2 }
        _ => { return 3 }
    }
}

fn main() -> i32 {
    let a: u32 = 0x428a2f98
    let b = 0xFFu8
    let c: u64 = 0xFFFF_FFFF_FFFF_FFFF
    let d = 0b1010_1010
    let e = 0o777i64
    let f = -0x10
    let g: i64 = 0x7fff_ffff * 2
    print(a, b, c, d, e, f, g)
    print(classe(0x41), classe(0x9a), classe(0xe9))
    print(0xff == 255, 0o17 + 0b1 == 0x10)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "1116352408 255 18446744073709551615 170 511 -16 4294967294",
            "1 2 3",
            "true true",
        ]
    );
}

#[test]
fn match_sur_get_mut_permet_d_inserer_dans_le_bras_none() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<i64, i64> = HashMap::new()
    let mut i: i64 = 0
    while i < 6 {
        let k = i % 3
        match m.get_mut(&k) {
            Some(count) => { *count += 1 },
            None => { m.insert(k, 1) },
        }
        i += 1
    }
    let r = m.get(&0)
    match r {
        Some(v) => { print("0 ->", *v) },
        None => { m.insert(0, 99) },
    }
    print("len", m.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["0 -> 2", "len 3"]);
}

#[test]
fn match_garde_l_emprunt_tant_que_la_reference_du_bras_est_utilisee() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let mut m: HashMap<i64, i64> = HashMap::new()
    m.insert(1, 10)
    match m.get_mut(&1) {
        Some(v) => {
            m.insert(2, 20)
            *v += 1
        },
        None => { },
    }
    return 0
}
"#,
    );
    assert!(erreur.contains("déjà emprunté"), "{erreur}");
}

#[test]
fn vec_de_vues_str_se_relit_sans_provenance_inconnue() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let text = ["le", "chat", "le"]
    let mut words: Vec<&str> = Vec::new()
    let mut i: usize = 0
    while i < 3 {
        words.push(text[i])
        i += 1
    }
    let mut j: usize = 0
    while j < words.len() {
        let w: &str = *words.get(j)
        print(w)
        j += 1
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["le", "chat", "le"]);
}

#[test]
fn vec_de_references_lie_la_duree_de_vie_de_ses_referents() {
    // un `&inner` rangé dans un `Vec` plus ancien pendrait à la sortie du `if`
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<&i64> = Vec::new()
    if v.len() == 0 {
        let inner: i64 = 5
        v.push(&inner)
    }
    print(v.len())
    return 0
}
"#,
    );
    assert!(
        erreur.contains("sort de sa portée propriétaire"),
        "{erreur}"
    );
}

#[test]
fn vec_de_references_interdit_de_modifier_le_referent() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut v: Vec<&i64> = Vec::new()
    let mut a: i64 = 1
    v.push(&a)
    a = 5
    print(v.len())
    return 0
}
"#,
    );
    assert!(erreur.contains("pendant qu'il est emprunté"), "{erreur}");
}

#[test]
fn hashmap_de_references_fonctionne_quand_les_referents_vivent_assez() {
    let run = compiler_et_executer(
        r#"
use std::collections::hash_map::HashMap;

fn main() -> i32 {
    let x: i64 = 7
    let y: i64 = 8
    let mut m: HashMap<i64, &i64> = HashMap::new()
    m.insert(1, &x)
    m.insert(2, &y)
    let r = m.get(&2)
    match r {
        Some(v) => { print(**v) },
        None => { print(0) },
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["8"]);
}

// ----------------------------------------------------------------------
// VecDeque<T>
// ----------------------------------------------------------------------

#[test]
fn vec_deque_ajout_et_retrait_aux_deux_extremites() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    print("empty", q.is_empty(), q.len(), q.capacity())
    q.push_back(2)
    q.push_back(3)
    q.push_front(1)
    q.push_front(0)
    print("len", q.len())
    let mut i: usize = 0
    while i < q.len() {
        print("q", i, *q.get(i))
        i += 1
    }
    print("pops", q.pop_front().unwrap_or(-1), q.pop_back().unwrap_or(-1))
    print("rest", q.len(), *q.get(0), *q.get(1))
    let a = q.pop_front()
    let b = q.pop_front()
    let none = q.pop_front()
    let none_back = q.pop_back()
    print("drained", a.unwrap_or(-1), b.unwrap_or(-1), none.unwrap_or(-9), none_back.unwrap_or(-9))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "empty true 0 0",
            "len 4",
            "q 0 0",
            "q 1 1",
            "q 2 2",
            "q 3 3",
            "pops 0 3",
            "rest 2 1 2",
            "drained 1 2 -9 -9",
        ]
    );
}

#[test]
fn vec_deque_grandit_sans_perdre_l_ordre_quand_le_tampon_boucle() {
    // on fait tourner la tête (pop_front puis push_back) pour que les
    // éléments chevauchent la fin du tampon AVANT la croissance : la
    // réallocation doit les remettre dans l'ordre logique
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    let mut next: i64 = 0
    while next < 4 {
        q.push_back(next)
        next += 1
    }
    // tampon plein (cap 4) : fait avancer la tête de 3 cases
    let mut turn: i64 = 0
    while turn < 3 {
        let moved = q.pop_front()
        q.push_back(next)
        next += 1
        turn += 1
    }
    // contenu logique : 3 4 5 6 — stocké en deux morceaux
    print("before", q.len(), q.capacity())
    q.push_back(7)
    q.push_front(2)
    print("after", q.len(), q.capacity())
    let mut ok: bool = true
    let mut expected: i64 = 2
    let mut i: usize = 0
    while i < q.len() {
        if *q.get(i) != expected { ok = false }
        expected += 1
        i += 1
    }
    print("ordered", ok, *q.get(0), *q.get(q.len() - 1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["before 4 4", "after 6 8", "ordered true 2 7"]
    );
}

#[test]
fn vec_deque_simule_une_file_fifo_de_mille_elements() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    let mut produced: i64 = 0
    let mut consumed: i64 = 0
    let mut ok: bool = true
    // production par rafales de 3, consommation par rafales de 2 : la file
    // grossit lentement et la tête fait de nombreux tours
    while produced < 1000 {
        let mut b: i64 = 0
        while b < 3 {
            q.push_back(produced)
            produced += 1
            b += 1
        }
        let mut c: i64 = 0
        while c < 2 {
            let front = q.pop_front()
            if front.unwrap_or(-1) != consumed { ok = false }
            consumed += 1
            c += 1
        }
    }
    while !q.is_empty() {
        let front = q.pop_front()
        if front.unwrap_or(-1) != consumed { ok = false }
        consumed += 1
    }
    print("fifo", ok, "consumed", consumed)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    // 334 rafales de 3 produisent 1002 éléments, tous consommés dans l'ordre
    assert_eq!(run.lignes(), vec!["fifo true consumed 1002"]);
}

#[test]
fn vec_deque_front_back_et_leurs_variantes_mutables() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    let empty_front = q.front()
    print("empty", empty_front.is_none())
    q.push_back(10)
    q.push_back(20)
    q.push_back(30)
    let f = q.front()
    match f {
        Some(v) => { print("front", *v) },
        None => { print("none") },
    }
    let b = q.back()
    match b {
        Some(v) => { print("back", *v) },
        None => { print("none") },
    }
    let fm = q.front_mut()
    match fm {
        Some(v) => { *v = 11 },
        None => { },
    }
    let bm = q.back_mut()
    match bm {
        Some(v) => { *v += 5 },
        None => { },
    }
    print("now", *q.get(0), *q.get(1), *q.get(2))
    q.set(1, 99)
    print("set", *q.get(1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "empty true",
            "front 10",
            "back 30",
            "now 11 20 35",
            "set 99"
        ]
    );
}

#[test]
fn vec_deque_detruit_chaque_element_une_fois_de_front_vers_back() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {{
    let mut q: VecDeque<Res> = VecDeque::new()
    q.push_back(Res {{ id: 2 }})
    q.push_back(Res {{ id: 3 }})
    q.push_front(Res {{ id: 1 }})
    print("set 1 :")
    q.set(1, Res {{ id: 20 }})
    let popped = q.pop_back()
    print("popped back (alive)")
    print("clear :")
    q.clear()
    q.push_back(Res {{ id: 7 }})
    q.push_front(Res {{ id: 6 }})
    print("end")
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "set 1 :",
            // l'ancien élément 1 (valeur 2) est détruit par `set`
            "drop 2",
            "popped back (alive)",
            "clear :",
            // contenu logique avant clear : 1, 20 — de front vers back
            "drop 1",
            "drop 20",
            "end",
            // fin de portée : `popped` (3) puis la file (6, 7 de front à back)
            "drop 3",
            "drop 6",
            "drop 7",
        ]
    );
}

#[test]
fn vec_deque_de_string_et_de_vec_possede_ses_elements() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;
use std::collections::vec::Vec;

fn main() -> i32 {
    let mut names: VecDeque<string> = VecDeque::new()
    names.push_back(String.from("beta"))
    names.push_front(String.from("alpha"))
    names.push_back(String.from("gamma"))
    print(names.len(), *names.get(0), *names.get(2))
    let first = names.pop_front()
    print(first.unwrap_or(String.from("none")))

    let mut rows: VecDeque<Vec<i64>> = VecDeque::new()
    let mut a: Vec<i64> = Vec::new()
    a.push(1)
    a.push(2)
    rows.push_back(a)
    rows.get_mut(0).push(3)
    print("row", rows.get(0).len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["3 alpha gamma", "alpha", "row 3"]);
}

#[test]
fn vec_deque_with_capacity_et_hors_bornes() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let q: VecDeque<i64> = VecDeque::with_capacity(10)
    print("cap", q.capacity() >= 10, q.is_empty())
    let r = q.get(0)
    return 0
}
"#,
    );
    assert_ne!(run.code, Some(0));
    let sortie = run.sortie();
    assert!(sortie.contains("cap true true"), "{sortie}");
    assert!(
        sortie.contains("NOVA panic: VecDeque::get : indice hors bornes"),
        "{sortie}"
    );
}

#[test]
fn vec_deque_de_references_retient_ses_referents() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<&i64> = VecDeque::new()
    if q.len() == 0 {
        let inner: i64 = 5
        q.push_back(&inner)
    }
    print(q.len())
    return 0
}
"#,
    );
    assert!(
        erreur.contains("sort de sa portée propriétaire"),
        "{erreur}"
    );
}

#[test]
fn vec_deque_reference_morte_avant_la_mutation_est_acceptee_et_vive_refusee() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    q.push_back(1)
    let r = q.get(0)
    q.push_back(2)
    print(*r)
    return 0
}
"#,
    );
    assert!(erreur.contains("déjà emprunté"), "{erreur}");

    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    q.push_back(1)
    let r = q.get(0)
    print(*r)
    q.push_back(2)
    print(q.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1", "2"]);
}

#[test]
fn vec_et_hashmap_acceptent_les_types_de_taille_nulle() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;
use std::collections::vec_deque::VecDeque;
use std::collections::hash_map::HashMap;

struct Marker { }
impl Marker {
    fn drop(&mut self) {
        print("drop marker")
    }
}

fn main() -> i32 {
    let mut v: Vec<Marker> = Vec::new()
    v.push(Marker { })
    v.push(Marker { })
    let mut q: VecDeque<Marker> = VecDeque::new()
    q.push_back(Marker { })
    let mut m: HashMap<i64, Marker> = HashMap::new()
    m.insert(1, Marker { })
    print("lens", v.len(), q.len(), m.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    let lignes = run.lignes();
    assert_eq!(lignes[0], "lens 2 1 1");
    // 4 marqueurs, chacun détruit une fois
    assert_eq!(
        lignes
            .iter()
            .filter(|l| l.as_str() == "drop marker")
            .count(),
        4,
        "{lignes:?}"
    );
}

// Grâce aux motifs empruntés, interroger une option ou un résultat ne le
// consomme plus : la valeur reste utilisable et n'est détruite qu'une fois.
#[test]
fn option_et_resultat_s_interrogent_par_emprunt() {
    let run = compiler_et_executer(
        r#"
struct Marker {
    id: i64,
}

impl Marker {
    fn drop(&mut self) {
        print("drop", self.id)
    }
}

fn main() -> i32 {
    let mut o: Option<Marker> = Some(Marker { id: 1 })
    if o.is_some() {
        print("some", o.is_none())
    }
    match o.as_mut() {
        Some(m) => { m.id = 7 },
        None => {},
    }
    match o.as_ref() {
        Some(m) => { print("id", m.id) },
        None => {},
    }
    let r: Result<Marker, i64> = Ok(Marker { id: 2 })
    print("ok", r.is_ok(), r.is_err())
    let v: Marker = r.unwrap_or(Marker { id: 3 })
    print("v", v.id)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "some false",
            "id 7",
            "ok true false",
            "drop 3",
            "v 2",
            "drop 2",
            "drop 7"
        ]
    );
}

// Comparaison de textes (ordre des octets) et vue `&string` → `&str`.
#[test]
fn textes_compares_et_vus_comme_str() {
    let run = compiler_et_executer(
        r#"
use std::text::StringBuilder;

fn make(t: &str) -> string {
    return String.from(t)
}

fn count(text: &str) -> usize {
    return mem.str_len(text)
}

fn main() -> i32 {
    let a: string = String.from("abc")
    let b: string = String.from("abd")
    print(a == "abc", a != "abc", a == b, a < b, b > a, a <= a)
    print("ab" < "abc", "" < "a", "b" > "abc", "é" > "z")
    print(make("x") == "x", make("y") < a)
    let built = StringBuilder::from("ab").to_string()
    print(built == "ab", count(&built), count(&a))
    let view: &str = &a
    print(view == a, view)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "true false false true true true",
            "true true true true",
            "true false",
            "true 2 3",
            "true abc"
        ]
    );
}

// Motifs imbriqués : tests en cascade, littéraux dans les champs, champs
// non copiables déplacés puis détruits une seule fois, sujet emprunté.
#[test]
fn motifs_imbriques_filtrent_et_detruisent_une_fois() {
    let run = compiler_et_executer(
        r#"
struct Res { id: i64 }
impl Res {
    fn drop(&mut self) {
        print("drop", self.id)
    }
}
enum Paire { Deux(Option<Res>, Option<string>) }

fn lire(r: Result<Option<string>, i64>) {
    match r {
        Ok(Some(s)) => print("ligne", s)
        Ok(None) => print("fin")
        Err(5) => print("cinq")
        Err(e) => print("erreur", e)
    }
}

fn paire(p: Paire) {
    match p {
        Deux(Some(r), Some("x")) => print("r et x", r.id)
        Deux(Some(r), _) => print("r seul", r.id)
        Deux(None, Some(t)) => print("texte", t)
        Deux(None, None) => print("rien")
    }
}

fn incr(o: &mut Option<Option<i64>>) {
    match o {
        Some(Some(n)) => {
            *n = *n + 10
        }
        _ => {}
    }
}

fn main() -> i32 {
    lire(Ok(Some(String.from("abc"))))
    lire(Ok(None))
    lire(Err(5))
    lire(Err(7))
    paire(Deux(Some(Res { id: 1 }), Some(String.from("x"))))
    paire(Deux(Some(Res { id: 2 }), Some(String.from("y"))))
    paire(Deux(None, Some(String.from("z"))))
    paire(Deux(None, None))
    let mut o: Option<Option<i64>> = Some(Some(5))
    incr(&mut o)
    match o {
        Some(Some(n)) => print(n)
        _ => print(0)
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "ligne abc",
            "fin",
            "cinq",
            "erreur 7",
            "r et x 1",
            "drop 1",
            "r seul 2",
            "drop 2",
            "texte z",
            "rien",
            "15"
        ]
    );
}

// Motifs de structure, gardes et filtrage à travers une référence : les
// champs possédés passent une fois aux liaisons, la garde ne déplace rien.
#[test]
fn motifs_de_structure_gardes_et_references() {
    let run = compiler_et_executer(
        r#"
struct Point { x: i64, y: i64 }
struct Res { id: i64 }
impl Res {
    fn drop(&mut self) {
        print("drop", self.id)
    }
}
struct Paquet { r: Res, etiquette: string, n: i64 }
enum Forme { Cercle(Point, i64), Rien }

fn quadrant(p: Point) -> i64 {
    match p {
        Point { x: 0, y: 0 } => {
            return 0
        }
        Point { x, y } if x > 0 && y > 0 => {
            return 1
        }
        Point { .. } => {
            return 2
        }
    }
}

fn paquet(p: Paquet) {
    match p {
        Paquet { r, etiquette, n } if n > 1 => print("gros", r.id, etiquette)
        Paquet { r, .. } => print("petit", r.id)
    }
    print("apres")
}

fn forme(f: &Forme) {
    match f {
        Cercle(Point { x, y }, r) if *r > 5 => print("grand", *x, *y)
        Cercle(Point { x, .. }, _) => print("cercle", *x)
        Rien => print("rien")
    }
}

fn texte(o: Option<string>) {
    match o {
        Some(s) if s == "secret" => print("chut")
        Some(s) => print("dit", s)
        None => print("muet")
    }
}

fn reference(o: Option<&Option<i64>>) {
    match o {
        Some(Some(7)) => print("sept")
        Some(Some(n)) => print("n", *n)
        Some(None) => print("vide")
        None => print("rien")
    }
}

fn main() -> i32 {
    print(quadrant(Point { x: 0, y: 0 }), quadrant(Point { x: 2, y: 3 }), quadrant(Point { x: -1, y: 3 }))
    paquet(Paquet { r: Res { id: 1 }, etiquette: String.from("e1"), n: 2 })
    paquet(Paquet { r: Res { id: 2 }, etiquette: String.from("e2"), n: 1 })
    let f1 = Cercle(Point { x: 1, y: 2 }, 9)
    let f2 = Cercle(Point { x: 3, y: 4 }, 1)
    forme(&f1)
    forme(&f2)
    texte(Some(String.from("secret")))
    texte(Some(String.from("bonjour")))
    let a: Option<i64> = Some(7)
    let b: Option<i64> = Some(3)
    let c: Option<i64> = None
    reference(Some(&a))
    reference(Some(&b))
    reference(Some(&c))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "0 1 2",
            "gros 1 e1",
            "drop 1",
            "apres",
            "petit 2",
            "drop 2",
            "apres",
            "grand 1 2",
            "cercle 3",
            "chut",
            "dit bonjour",
            "sept",
            "n 3",
            "vide"
        ]
    );
}

// ----------------------------------------------------------------------
// Réemprunt implicite d'un `&mut` (§23.9)
// ----------------------------------------------------------------------

#[test]
fn reference_mutable_reempruntee_reste_utilisable_apres_l_appel() {
    let run = compiler_et_executer(
        r#"
struct Acc {
    n: i64
}

enum K {
    A(i64)
    B
}

fn add(a: &mut Acc, k: &i64) {
    a.n = a.n + *k
}

fn go(a: &mut Acc, k: &K) {
    match k {
        A(v) => {
            a.n = a.n + 1
            add(a, v)
            a.n = a.n + 100
        }
        B => {
            a.n = a.n + 1000
        }
    }
    add(a, &10)
}

fn main() -> i32 {
    let mut acc = Acc { n: 0 }
    let k = K::A(5)
    go(&mut acc, &k)
    let b = K::B
    go(&mut acc, &b)
    print(acc.n)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1126"]);
}

#[test]
fn motif_de_structure_sur_sujet_temporaire_generique() {
    // `v.pop()` rend `Option<T>` : le MIR doit instancier `T` par le
    // receveur pour extraire les champs du motif de structure
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

struct Coupure {
    index: usize,
    original: string,
}

struct Etat {
    coupures: Vec<Coupure>,
}

impl Etat {
    fn vider(&mut self) -> usize {
        let mut total: usize = 0
        while self.coupures.len() > 0 {
            match self.coupures.pop() {
                Some(Coupure { index, original }) => {
                    print(index, original)
                    total = total + index
                }
                None => {}
            }
        }
        return total
    }
}

fn main() -> i32 {
    let mut v: Vec<Coupure> = Vec::new()
    v.push(Coupure { index: 7, original: String.from("a") })
    match v.pop() {
        Some(Coupure { index, original }) => print(index, original)
        None => print("vide")
    }
    let mut e = Etat { coupures: Vec::new() }
    e.coupures.push(Coupure { index: 1, original: String.from("b") })
    e.coupures.push(Coupure { index: 2, original: String.from("c") })
    print(e.vider())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["7 a", "2 c", "1 b", "3"]);
}

#[test]
fn string_from_sur_une_reference_de_string() {
    let run = compiler_et_executer(
        r#"
struct Mot {
    texte: string,
}

fn copier(r: &string) -> string {
    return String.from(r)
}

fn main() -> i32 {
    let s: string = String.from("abc")
    let m = Mot { texte: String.from("déf") }
    let r = &m
    print(copier(&s), String.from(&r.texte), String.from(&s))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["abc déf abc"]);
}

#[test]
fn liaison_affectee_dans_un_bras_survit_au_bras() {
    let run = compiler_et_executer(
        r#"
fn choisir(n: i32) -> Option<string> {
    let mut out: Option<string> = None
    match n {
        1 => {
            out = Some(String.from("un"))
        }
        _ => {}
    }
    return out
}

fn main() -> i32 {
    print(choisir(1).unwrap_or(String.from("?")), choisir(2).unwrap_or(String.from("?")))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["un ?"]);
}

#[test]
fn retour_anticipe_par_question_detruit_les_locales() {
    let run = compiler_et_executer(
        r#"
struct Trace {
    nom: string,
}

impl Trace {
    fn drop(&mut self) {
        print("drop", self.nom)
    }
}

fn etape(n: i32) -> Option<i32> {
    let t = Trace { nom: String.from("t") }
    let x = if_positif(n)?
    print("suite", x)
    return Some(x)
}

fn if_positif(n: i32) -> Option<i32> {
    if n > 0 {
        return Some(n)
    }
    return None
}

fn main() -> i32 {
    let a = etape(-1)
    print(a.is_none())
    let b = etape(4)
    print(b.is_some())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["drop t", "true", "suite 4", "drop t", "true"]
    );
}

#[test]
fn print_evalue_tous_ses_arguments_avant_d_afficher() {
    let run = compiler_et_executer(
        r#"
fn bruit() -> i32 {
    print("dedans")
    return 3
}

fn main() -> i32 {
    print("avant", bruit())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["dedans", "avant 3"]);
}

#[test]
fn comparaison_de_champs_texte_ne_les_libere_pas() {
    // `x.a` arrive comme un chemin à deux segments : c'est un champ, pas un
    // temporaire à détruire après la comparaison
    let run = compiler_et_executer(
        r#"
struct Cle {
    a: string,
}

fn avant(x: &Cle, y: &Cle) -> bool {
    return x.a < y.a
}

fn main() -> i32 {
    let p = Cle { a: String.from("b") }
    let q = Cle { a: String.from("c") }
    print(avant(&p, &q), avant(&q, &p), p.a == "b", p.a < q.a)
    print(p.a, q.a)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["true false true true", "b c"]);
}

#[test]
fn comparaison_de_champs_texte_lus_par_reference_ne_les_libere_pas() {
    // `v.get(i).nom` emprunte le texte rangé dans `v` : la comparaison ne
    // doit pas le détruire (double libération sinon)
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

struct Entree {
    nom: string,
}

fn main() -> i32 {
    let mut v: Vec<Entree> = Vec::new()
    v.push(Entree { nom: String.from("b") })
    v.push(Entree { nom: String.from("a") })
    let mut n: i64 = 0
    let mut i: usize = 0
    while i < 3 {
        if v.get(1).nom < v.get(0).nom {
            n += 1
        }
        i += 1
    }
    print(n, v.get(0).nom == "b", v.get(1).nom)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["3 true a"]);
}

#[test]
fn et_ou_logiques_court_circuitent_l_operande_droit() {
    // `&&`/`||` n'évaluent pas leur droite quand la gauche suffit
    // (nova.md §22) : sinon `i < n && byte_at(s, i)` lit hors du texte
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn trace(nom: &str, v: bool) -> bool {
    print(nom)
    return v
}

fn lit(v: &Vec<i64>, i: usize) -> bool {
    return i < v.len() && *v.get(i) == 7
}

fn echoue(x: i64) -> bool {
    if x > 0 {
        raise 3
    }
    return true
}

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    v.push(7)
    let a = trace("a", false) && trace("b", true) && trace("c", true)
    let o = trace("d", true) || trace("e", false)
    let m = trace("f", false) || trace("g", true) && trace("h", false)
    print(a, o, m, lit(&v, 0), lit(&v, 5))
    try {
        let r = false && echoue(1)
        let s = true && echoue(1)
        print(r, s)
    }
    except i32 as e {
        print("exception")
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "a",
            "d",
            "f",
            "g",
            "h",
            "false true false true false",
            "exception"
        ]
    );
}

#[test]
fn resultat_possede_ignore_est_detruit_a_la_fin_de_l_instruction() {
    // `f()` en instruction, `f` rendant une valeur possédée : le résultat
    // ignoré est détruit tout de suite (il fuyait)
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;
struct Bruit {
    n: i64,
}
impl Bruit {
    fn drop(&mut self) {
        print("drop", self.n)
    }
}
fn fabrique(n: i64) -> Bruit {
    return Bruit { n: n }
}
fn texte() -> string {
    return String.from("abc")
}
fn main() -> i32 {
    let mut v: Vec<string> = Vec::new()
    v.push(String.from("x"))
    v.push(texte())
    v.pop()
    fabrique(1)
    print("milieu")
    let mut w: Vec<Bruit> = Vec::new()
    w.push(fabrique(2))
    w.pop()
    print("fin", v.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["drop 1", "milieu", "drop 2", "fin 1"]);
}

#[test]
fn valeur_sans_reference_sortie_d_un_conteneur_peut_etre_rangee_ailleurs() {
    // `Some(info)` ← `pending.pop()` : `Info` ne peut contenir aucune
    // référence, `info` n'hérite donc pas de la provenance de `pending`
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;
struct Info {
    name: string,
}
struct Table {
    items: Vec<Info>,
}
impl Table {
    fn absorb(&mut self, extra: Vec<Info>) {
        let mut pending = extra
        let mut going = true
        while going {
            match pending.pop() {
                Some(info) => self.items.push(info)
                None => {
                    going = false
                }
            }
        }
    }
}
fn main() -> i32 {
    let mut t = Table { items: Vec::new() }
    let mut v: Vec<Info> = Vec::new()
    v.push(Info { name: String.from("a") })
    t.absorb(v)
    print(t.items.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1"]);
}

#[test]
fn reference_sortie_d_un_conteneur_local_ne_peut_pas_s_echapper() {
    // le contraire reste refusé : une valeur qui porte une référence
    // garde la provenance du conteneur
    let message = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;

fn garde(sortie: &mut Vec<&string>) {
    let s = String.from("x")
    let mut locale: Vec<&string> = Vec::new()
    locale.push(&s)
    match locale.pop() {
        Some(r) => sortie.push(r)
        None => {}
    }
}

fn main() -> i32 {
    let mut v: Vec<&string> = Vec::new()
    garde(&mut v)
    return 0
}
"#,
    );
    assert!(
        message.contains("sort de sa portée") || message.contains("vit moins"),
        "{message}"
    );
}

#[test]
fn sujet_de_match_sans_reference_libere_ses_emprunts_avant_les_bras() {
    // `find(&items, &info.name)` rend `Option<usize>` : les bras peuvent
    // déplacer `info` et modifier `items`
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;
struct Info {
    name: string,
}
fn find(items: &Vec<Info>, name: &string) -> Option<usize> {
    let mut i: usize = 0
    while i < items.len() {
        if items.get(i).name == *name {
            return Some(i)
        }
        i += 1
    }
    return None
}
fn main() -> i32 {
    let mut items: Vec<Info> = Vec::new()
    let info = Info { name: String.from("a") }
    match find(&items, &info.name) {
        Some(k) => items.set(k, info)
        None => items.push(info)
    }
    print(items.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["1"]);
}

#[test]
fn fonction_homonyme_d_un_symbole_c_ne_heurte_pas_la_libc() {
    // `strlen`, `abs`, `free` : noms de la libc, déclarés par la std ;
    // les fonctions NOVA vivent dans l'espace `nova.` du code généré.
    let run = compiler_et_executer(
        r#"
use std::env;

fn strlen(x: i64) -> i64 {
    return x + 1
}
fn free(x: u64) -> u64 {
    return x * 2
}
fn main() -> i32 {
    let args = env::args()
    print(strlen(41), free(args.len()))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["42 2"]);
}

#[test]
fn std_math_s_appuie_sur_la_libm() {
    // `std::math::sys` déclare la libm avec `@link("m")` : `-lm` est passé à cc.
    let run = compiler_et_executer(
        r#"
use std::math;

fn main() -> i32 {
    print(math::sqrt(2.0), math::sin(math::pi() / 2.0), math::cos(0.0))
    print(math::ln(math::e()), math::log2(8.0), math::log10(1000.0), math::exp(0.0))
    print(math::pow(2.0, 10.0), math::hypot(3.0, 4.0), math::atan2(1.0, 1.0) * 4.0)
    print(math::floor(-2.5), math::ceil(-2.5), math::round(-2.5), math::trunc(-2.7), math::fmod(-7.0, 3.0))
    print(math::is_nan(math::sqrt(-1.0)), math::is_finite(1.0), math::is_finite(math::ln(0.0)), math::cbrt(-27.0))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "1.41421 1 1",
            "1 3 3 1",
            "1024 5 3.14159",
            "-3 -2 -3 -2 -1",
            "true true false -3"
        ]
    );
}

#[test]
fn mem_write_d_un_litteral_prend_le_type_pointe() {
    // `mem.write(p: *mut i64, 0, 42)` écrit 8 octets : sans cela le littéral
    // (i32) ne remplissait que la moitié de l'élément
    let run = compiler_et_executer(
        r#"
fn main() -> i32 {
    unsafe {
        let p = mem.cast<i64>(mem.alloc(16))
        mem.write(p, 0, -1)
        mem.write(p, 1, 0)
        mem.write(p, 0, 42)
        let q = mem.cast<f32>(mem.alloc(8))
        mem.write(q, 0, 0.5)
        mem.write(q, 1, 2.0)
        print(mem.read<i64>(p, 0), mem.read<i64>(p, 1), mem.read<f32>(q, 0) + mem.read<f32>(q, 1))
        mem.free(mem.cast<u8>(p))
        mem.free(mem.cast<u8>(q))
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["42 0 2.5"]);
}

#[test]
fn champ_copiable_lu_sur_un_temporaire_le_detruit() {
    // `f().n` et `g()?.n` : le champ est copié, le reste du temporaire est
    // détruit aussitôt (une fois), et non plus refusé comme déplacement partiel
    let execution = compiler_et_executer(&format!(
        r#"{RES}
struct Paire {{
    res: Res,
    n: i64,
}}

fn faire(id: i64) -> Paire {{
    return Paire {{ res: Res {{ id: id }}, n: id * 10 }}
}}

fn essayer(id: i64) -> Result<Paire, i64> {{
    return Ok(faire(id))
}}

fn lire(id: i64) -> Result<i64, i64> {{
    let n = essayer(id)?.n
    print("lu", n)
    return Ok(n)
}}

fn main() -> i32 {{
    let a = faire(1).n
    print("a", a)
    let b = lire(2)
    if faire(3).n == 30 {{
        print("egal")
    }}
    return 0
}}
"#
    ));
    assert_eq!(execution.code, Some(0), "{}", execution.sortie());
    assert_eq!(
        execution.lignes(),
        vec!["drop 1", "a 10", "drop 2", "lu 20", "drop 3", "egal"]
    );
}
