//! Tests d'exécution des pointeurs de fonction (`fn(A) -> R`) : fonctions
//! utilisées comme valeurs, appels indirects, combinateurs de `Option`/
//! `Result`, opérations de collections (`map`, `fold`, `retain`, `sort_by`…).
//! Chaque programme est compilé par le vrai binaire `nova` puis exécuté.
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
// Fonctions comme valeurs et appels indirects
// ----------------------------------------------------------------------

#[test]
fn fonction_nommee_comme_valeur_argument_retour_champ_et_tableau() {
    let run = compiler_et_executer(
        r#"
fn double(x: i64) -> i64 {
    return x * 2
}

fn square(x: i64) -> i64 {
    return x * x
}

fn greet(name: &str) {
    print("hello", name)
}

fn apply(f: fn(i64) -> i64, x: i64) -> i64 {
    return f(x)
}

fn twice(f: fn(i64) -> i64, x: i64) -> i64 {
    return f(f(x))
}

struct Op {
    name: &str,
    run: fn(i64) -> i64,
}

fn pick(flag: bool) -> fn(i64) -> i64 {
    if flag {
        return double
    }
    return square
}

fn main() -> i32 {
    let f: fn(i64) -> i64 = double
    print("direct", f(21))
    print("apply", apply(square, 7))
    print("twice", twice(double, 5))
    let g = pick(false)
    print("pick", g(9), pick(true)(9))
    let op = Op { name: "doubler", run: double }
    print(op.name, (op.run)(8))
    let say: fn(&str) = greet
    say("monde")
    let table = [double, square, double]
    let mut i: usize = 0
    while i < 3 {
        print("table", i, table[i](6))
        i += 1
    }
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "direct 42",
            "apply 49",
            "twice 20",
            "pick 81 18",
            "doubler 16",
            "hello monde",
            "table 0 12",
            "table 1 36",
            "table 2 12",
        ]
    );
}

#[test]
fn fonction_qualifiee_d_un_module_comme_valeur() {
    let run = compiler_et_executer(
        r#"
use std::math::abs;

fn apply(f: fn(f64) -> f64, x: f64) -> f64 {
    return f(x)
}

fn main() -> i32 {
    print(apply(abs, -2.5))
    print(apply(std::math::abs, -4.0))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["2.5", "4"]);
}

#[test]
fn fonctions_generiques_avec_deux_pointeurs_et_struct_generique() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn inc(x: i64) -> i64 {
    return x + 1
}

fn to_big(x: i64) -> bool {
    return x > 5
}

fn compose<A, B, C>(f: fn(A) -> B, g: fn(B) -> C, x: A) -> C {
    return g(f(x))
}

struct Handler<T> {
    run: fn(T) -> T,
    calls: i64,
}

impl<T> Handler<T> {
    fn fire(&mut self, v: T) -> T {
        self.calls += 1
        return (self.run)(v)
    }
}

fn main() -> i32 {
    print("compose", compose(inc, to_big, 4), compose(inc, to_big, 9))
    let mut h: Handler<i64> = Handler { run: inc, calls: 0 }
    let a = h.fire(10)
    let b = h.fire(20)
    print("handler", a, b, h.calls)
    let mut ops: Vec<fn(i64) -> i64> = Vec::new()
    ops.push(inc)
    print("vec of fn", (*ops.get(0))(1), ops.len())
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec!["compose false true", "handler 11 21 2", "vec of fn 2 1"]
    );
}

#[test]
fn exception_levee_a_travers_un_appel_indirect_est_rattrapee() {
    let run = compiler_et_executer(
        r#"
fn explode(x: i64) -> i64 {
    if x < 0 {
        raise 99i64
    }
    return x
}

fn call_it(f: fn(i64) -> i64, x: i64) -> i64 {
    try {
        return f(x)
    }
    except i64 as code {
        return 1000 + code
    }
    return 0
}

fn main() -> i32 {
    print(call_it(explode, 5), call_it(explode, -1))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(run.lignes(), vec!["5 1099"]);
}

#[test]
fn panic_dans_une_fonction_appelee_par_pointeur_detruit_les_valeurs_du_chemin() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
fn boom(x: i64) -> i64 {{
    panic("par pointeur")
}}

fn run(f: fn(i64) -> i64) -> i64 {{
    let guard = Res {{ id: 1 }}
    return f(0)
}}

fn main() -> i32 {{
    print("start")
    let r = run(boom)
    print("unreachable")
    return 0
}}
"#
    ));
    assert_ne!(run.code, Some(0));
    let sortie = run.sortie();
    assert!(
        sortie.contains("start") && sortie.contains("drop 1"),
        "{sortie}"
    );
    assert!(sortie.contains("NOVA panic: par pointeur"), "{sortie}");
    assert!(!sortie.contains("unreachable"), "{sortie}");
}

// ----------------------------------------------------------------------
// Combinateurs d'Option et de Result
// ----------------------------------------------------------------------

#[test]
fn combinateurs_d_option_et_de_result() {
    let run = compiler_et_executer(
        r#"
fn double(x: i64) -> i64 {
    return x * 2
}

fn halve(x: i64) -> Option<i64> {
    if x % 2 == 0 {
        return Some(x / 2)
    }
    return None
}

fn is_positive(x: &i64) -> bool {
    return *x > 0
}

fn fallback() -> i64 {
    return -1
}

fn over_ten(x: i64) -> bool {
    return x > 10
}

fn parse(x: i64) -> Result<i64, i64> {
    if x < 0 {
        return Err(x)
    }
    return Ok(x)
}

fn code_of(e: i64) -> i64 {
    return e * 100
}

fn main() -> i32 {
    let a: Option<i64> = Some(21)
    print("map", a.map(double).unwrap_or(0))
    let n: Option<i64> = None
    print("map none", n.map(double).unwrap_or(0))
    let b: Option<i64> = Some(8)
    print("and_then", b.and_then(halve).unwrap_or(0))
    let c: Option<i64> = Some(7)
    print("and_then odd", c.and_then(halve).unwrap_or(-9))
    let d: Option<i64> = Some(5)
    print("filter", d.filter(is_positive).unwrap_or(0))
    let e: Option<i64> = Some(-5)
    print("filter out", e.filter(is_positive).unwrap_or(0))
    let g: Option<i64> = None
    print("unwrap_or_else", g.unwrap_or_else(fallback))
    let h: Option<i64> = Some(30)
    print("map_or", h.map_or(false, over_ten))

    let ok: Result<i64, i64> = Ok(4)
    print("r.map", ok.map(double).unwrap_or(0))
    let bad: Result<i64, i64> = Err(-3)
    print("r.map_err", bad.map_err(code_of).unwrap_or(0))
    let chained: Result<i64, i64> = parse(10)
    print("r.and_then", chained.and_then(parse).unwrap_or(0))
    let failing: Result<i64, i64> = Err(-7)
    print("r.unwrap_or_else", failing.unwrap_or_else(code_of))
    let missing: Option<i64> = None
    let res = missing.ok_or(42)
    print("ok_or", res.unwrap_or(0))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "map 42",
            "map none 0",
            "and_then 4",
            "and_then odd -9",
            "filter 5",
            "filter out 0",
            "unwrap_or_else -1",
            "map_or true",
            "r.map 8",
            "r.map_err 0",
            "r.and_then 10",
            "r.unwrap_or_else -700",
            "ok_or 0",
        ]
    );
}

#[test]
fn combinateur_option_filter_detruit_le_contenu_rejete_une_fois() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
fn keep_big(r: &Res) -> bool {{
    return r.id > 10
}}

fn main() -> i32 {{
    let small: Option<Res> = Some(Res {{ id: 3 }})
    print("filtering small")
    let none = small.filter(keep_big)
    print("filtered")
    let big: Option<Res> = Some(Res {{ id: 30 }})
    let kept = big.filter(keep_big)
    let is_kept = kept.is_some()
    print("kept", is_kept)
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    // 3 est rejeté (détruit dans `filter`) ; 30 est conservé, `is_some`
    // l'emprunte sans le consommer, et il est détruit une seule fois, à la
    // fin de `main`
    assert_eq!(
        run.lignes(),
        vec![
            "filtering small",
            "drop 3",
            "filtered",
            "kept true",
            "drop 30"
        ]
    );
}

// ----------------------------------------------------------------------
// Collections et pointeurs de fonction
// ----------------------------------------------------------------------

#[test]
fn vec_for_each_map_fold_any_all_position() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

fn show(x: &i64) {
    print("  item", *x)
}

fn square(x: &i64) -> i64 {
    return *x * *x
}

fn add(acc: i64, x: &i64) -> i64 {
    return acc + *x
}

fn is_even(x: &i64) -> bool {
    return *x % 2 == 0
}

fn big(x: &i64) -> bool {
    return *x > 100
}

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    let mut i: i64 = 1
    while i <= 6 {
        v.push(i * 3 % 7)
        i += 1
    }
    print("for_each :")
    v.for_each(show)
    let sq = v.map(square)
    print("map", sq.len(), *sq.get(1))
    print("fold", v.fold(0, add))
    print("any/all", v.any(is_even), v.all(is_even), v.any(big))
    print("position", v.position(is_even).unwrap_or(99), v.position(big).unwrap_or(99))
    let empty: Vec<i64> = Vec::new()
    print("empty all", empty.all(is_even), "empty any", empty.any(is_even))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "for_each :",
            "  item 3",
            "  item 6",
            "  item 2",
            "  item 5",
            "  item 1",
            "  item 4",
            "map 6 36",
            "fold 21",
            "any/all true false false",
            "position 1 99",
            "empty all true empty any false",
        ]
    );
}

#[test]
fn vec_retain_detruit_les_rejetes_exactement_une_fois_et_garde_l_ordre() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec::Vec;

fn odd_id(r: &Res) -> bool {{
    return r.id % 2 == 1
}}

fn main() -> i32 {{
    let mut v: Vec<Res> = Vec::new()
    let mut i: i64 = 1
    while i <= 6 {{
        v.push(Res {{ id: i }})
        i += 1
    }}
    print("retain odd :")
    v.retain(odd_id)
    print("kept", v.len(), v.get(0).id, v.get(1).id, v.get(2).id)
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    let lignes = run.lignes();
    assert_eq!(lignes[0], "retain odd :");
    // 2, 4, 6 détruits dans l'ordre pendant `retain`
    assert_eq!(&lignes[1..4], ["drop 2", "drop 4", "drop 6"]);
    assert_eq!(lignes[4], "kept 3 1 3 5");
    // les survivants 1, 3, 5 sont détruits à la fin, une fois chacun
    assert_eq!(&lignes[5..], ["drop 1", "drop 3", "drop 5"]);
}

#[test]
fn vec_sort_by_trie_et_est_stable() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec::Vec;

struct Entry {
    key: i64,
    tag: i64,
}

fn by_key(a: &Entry, b: &Entry) -> bool {
    return a.key < b.key
}

fn less(a: &i64, b: &i64) -> bool {
    return *a < *b
}

fn greater(a: &i64, b: &i64) -> bool {
    return *a > *b
}

fn main() -> i32 {
    let mut w: Vec<i64> = Vec::new()
    let mut j: i64 = 0
    while j < 40 {
        w.push((j * 7 + 3) % 11)
        j += 1
    }
    w.sort_by(less)
    let mut ascending: bool = true
    let mut k: usize = 1
    while k < w.len() {
        if *w.get(k - 1) > *w.get(k) { ascending = false }
        k += 1
    }
    print("ascending", ascending, *w.get(0), *w.get(39))
    w.sort_by(greater)
    print("descending", *w.get(0), *w.get(39))

    // stabilité : à clé égale, l'ordre d'origine (tag croissant) est conservé
    let mut e: Vec<Entry> = Vec::new()
    let mut t: i64 = 0
    while t < 12 {
        e.push(Entry { key: t % 3, tag: t })
        t += 1
    }
    e.sort_by(by_key)
    let mut stable: bool = true
    let mut m: usize = 1
    while m < e.len() {
        let prev = e.get(m - 1)
        let cur = e.get(m)
        if prev.key == cur.key && prev.tag > cur.tag { stable = false }
        if prev.key > cur.key { stable = false }
        m += 1
    }
    print("stable", stable, e.get(0).tag, e.get(11).tag)

    let mut one: Vec<i64> = Vec::new()
    one.sort_by(less)
    one.push(5)
    one.sort_by(less)
    print("small", one.len(), *one.get(0))
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    assert_eq!(
        run.lignes(),
        vec![
            "ascending true 0 10",
            "descending 10 0",
            "stable true 0 11",
            "small 1 5",
        ]
    );
}

#[test]
fn vec_sort_by_de_valeurs_a_destructeur_ne_detruit_rien_en_trop() {
    let run = compiler_et_executer(&format!(
        r#"{RES}
use std::collections::vec::Vec;

fn by_id(a: &Res, b: &Res) -> bool {{
    return a.id < b.id
}}

fn main() -> i32 {{
    let mut v: Vec<Res> = Vec::new()
    v.push(Res {{ id: 3 }})
    v.push(Res {{ id: 1 }})
    v.push(Res {{ id: 2 }})
    v.sort_by(by_id)
    print("sorted", v.get(0).id, v.get(1).id, v.get(2).id)
    return 0
}}
"#
    ));
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    // le tri déplace, ne copie pas : un seul `drop` par élément, à la fin
    assert_eq!(
        run.lignes(),
        vec!["sorted 1 2 3", "drop 1", "drop 2", "drop 3"]
    );
}

#[test]
fn vec_deque_et_hashmap_for_each() {
    let run = compiler_et_executer(
        r#"
use std::collections::vec_deque::VecDeque;
use std::collections::hash_map::HashMap;

fn show(x: &i64) {
    print("  q", *x)
}

fn show_pair(k: &i64, v: &i64) {
    print("  entry", *k + *v)
}

fn main() -> i32 {
    let mut q: VecDeque<i64> = VecDeque::new()
    q.push_back(2)
    q.push_back(3)
    q.push_front(1)
    q.for_each(show)

    let mut m: HashMap<i64, i64> = HashMap::new()
    m.insert(1, 10)
    m.insert(2, 20)
    print("entries :")
    m.for_each(show_pair)
    return 0
}
"#,
    );
    assert_eq!(run.code, Some(0), "{}", run.sortie());
    let lignes = run.lignes();
    assert_eq!(&lignes[..3], ["  q 1", "  q 2", "  q 3"]);
    assert_eq!(lignes[3], "entries :");
    // l'ordre des cases d'une table n'est pas garanti : on compare ensemble
    let mut entries: Vec<&str> = lignes[4..].iter().map(String::as_str).collect();
    entries.sort_unstable();
    assert_eq!(entries, ["  entry 11", "  entry 22"]);
}

// ----------------------------------------------------------------------
// Refus à la compilation
// ----------------------------------------------------------------------

#[test]
fn fonction_generique_async_ou_unsafe_ne_sont_pas_des_valeurs() {
    let cas = [
        (
            "fn ident<T>(x: T) -> T {\n    return x\n}\nfn main() -> i32 {\n    let f = ident\n    return 0\n}\n",
            "fonction générique",
        ),
        (
            "async fn job() -> i32 {\n    return 1\n}\nfn main() -> i32 {\n    let f = job\n    return 0\n}\n",
            "fonction async",
        ),
        (
            "unsafe fn raw() -> i32 {\n    return 1\n}\nfn main() -> i32 {\n    let f = raw\n    return 0\n}\n",
            "fonction unsafe",
        ),
    ];
    for (source, raison) in cas {
        let erreur = doit_etre_refuse(source);
        assert!(
            erreur.contains("ne peut pas être utilisée comme valeur") && erreur.contains(raison),
            "{raison} : {erreur}"
        );
    }
}

#[test]
fn fonction_extern_est_un_rappel_c_pas_un_pointeur_nova() {
    // la valeur d'une fonction `@extern`/`@export` est un `extern fn`
    // (ABI C, nova.md §23.15), incompatible avec un `fn` NOVA
    let erreur = doit_etre_refuse(
        "@extern(\"C\")\nfn abs(x: i32) -> i32\nfn main() -> i32 {\n    let f: fn(i32) -> i32 = abs\n    return 0\n}\n",
    );
    assert!(erreur.contains("extern fn(i32) -> i32"), "{erreur}");
}

#[test]
fn appel_indirect_verifie_arite_types_et_nature_du_callee() {
    let erreur = doit_etre_refuse(
        r#"
fn inc(x: i64) -> i64 {
    return x + 1
}

fn main() -> i32 {
    let f: fn(i64) -> i64 = inc
    let a = f(1, 2)
    let b = f("text")
    let c: fn(i32) -> i32 = inc
    let d = 5
    let e = d(1)
    return 0
}
"#,
    );
    assert!(
        erreur.contains("attend 1 argument(s), 2 fourni(s)"),
        "{erreur}"
    );
    assert!(erreur.contains("type inattendu pour argument"), "{erreur}");
    assert!(erreur.contains("au lieu de 'fn(i32) -> i32'"), "{erreur}");
    assert!(erreur.contains("n'est pas appelable"), "{erreur}");
}

#[test]
fn pointeurs_de_fonction_sont_refuses_a_la_frontiere_c() {
    // décision v0.2 : pas de callbacks vers C (pas de trampoline)
    let erreur = doit_etre_refuse(
        "@extern(\"C\")\nfn takes(cb: fn(i64) -> i64, x: i64) -> i64\nfn main() -> i32 {\n    return 0\n}\n",
    );
    assert!(erreur.contains("ABI C"), "{erreur}");
    let erreur = doit_etre_refuse(
        "@repr(C)\nstruct S {\n    cb: fn(i64) -> i64,\n}\nfn main() -> i32 {\n    return 0\n}\n",
    );
    assert!(erreur.contains("layout C"), "{erreur}");
}

#[test]
fn comparer_ou_hacher_des_pointeurs_de_fonction_est_refuse() {
    let erreur = doit_etre_refuse(
        r#"
fn inc(x: i64) -> i64 {
    return x + 1
}

fn dec(x: i64) -> i64 {
    return x - 1
}

fn main() -> i32 {
    let f = inc
    let g = dec
    let same = f == g
    return 0
}
"#,
    );
    assert!(erreur.contains("opérandes scalaires"), "{erreur}");
    let erreur = doit_etre_refuse(
        r#"
use std::collections::hash_map::HashMap;

fn inc(x: i64) -> i64 {
    return x + 1
}

fn main() -> i32 {
    let f: fn(i64) -> i64 = inc
    print(mem.hash<fn(i64) -> i64>(&f))
    return 0
}
"#,
    );
    assert!(erreur.contains("n'est pas hachable"), "{erreur}");
}

#[test]
fn appeler_un_champ_fn_comme_une_methode_suggere_les_parentheses() {
    let erreur = doit_etre_refuse(
        r#"
struct Holder {
    op: fn(i64) -> i64,
}

fn inc(x: i64) -> i64 {
    return x + 1
}

fn main() -> i32 {
    let h = Holder { op: inc }
    let r = h.op(3)
    return 0
}
"#,
    );
    assert!(erreur.contains("(valeur.op)"), "{erreur}");
}
