//! Tests d'exécution des interfaces (V2.7) : dispatch statique par
//! monomorphisation, bornes `T: Interface`, méthodes par défaut,
//! `impl` pour types primitifs et génériques, destructeurs, panic, et
//! interface déclarée dans un autre fichier. Chaque programme est compilé par
//! le vrai binaire `nova` puis exécuté.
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
    let base = std::env::temp_dir().join(format!("nova_iface_{nonce}_{numero}"));
    let fichier = base.with_extension("nova");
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
    let fichier = std::env::temp_dir().join(format!("nova_iface_refus_{nonce}_{numero}.nova"));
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

fn lignes_de(source: &str) -> Vec<String> {
    let run = compiler_et_executer(source);
    assert_eq!(run.code, Some(0), "sortie : {}", run.sortie());
    run.lignes()
}

#[test]
fn dispatch_statique_sur_deux_types() {
    let lignes = lignes_de(
        r#"
interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
}

struct Circle { r: f64 }
struct Square { s: f64 }

impl Shape for Circle {
    fn area(&self) -> f64 { return self.r * self.r * 3.0 }
    fn scale(&mut self, k: f64) { self.r = self.r * k }
}

impl Shape for Square {
    fn area(&self) -> f64 { return self.s * self.s }
    fn scale(&mut self, k: f64) { self.s = self.s * k }
}

fn total<T: Shape>(a: &T, b: &T) -> f64 { return a.area() + b.area() }
fn grow<T: Shape>(x: &mut T) { x.scale(2.0) }

fn main() -> i32 {
    let mut c = Circle { r: 1.0 }
    let d = Circle { r: 2.0 }
    let mut sq = Square { s: 3.0 }
    print("circles", total(&c, &d))
    grow(&mut c)
    grow(&mut sq)
    print("grown", c.area(), sq.area())
    return 0
}
"#,
    );
    assert_eq!(lignes, ["circles 15", "grown 12 36"]);
}

#[test]
fn interface_implementee_par_des_primitifs() {
    let lignes = lignes_de(
        r#"
interface Order {
    fn before(&self, other: &Self) -> bool
}

impl Order for i64 {
    fn before(&self, other: &i64) -> bool { return *self < *other }
}

impl Order for f64 {
    fn before(&self, other: &f64) -> bool { return *self < *other }
}

fn smaller<T: Order>(a: &T, b: &T) -> bool { return a.before(b) }

fn main() -> i32 {
    let x: i64 = 3
    let y: i64 = 5
    print("ints", smaller(&x, &y), smaller(&y, &x))
    let a: f64 = 2.5
    let b: f64 = 1.5
    print("floats", smaller(&a, &b), smaller(&b, &a))
    print("direct", x.before(&y))
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        ["ints true false", "floats false true", "direct true"]
    );
}

#[test]
fn methodes_par_defaut_et_redefinition() {
    let lignes = lignes_de(
        r#"
interface Order {
    fn before(&self, other: &Self) -> bool

    fn after(&self, other: &Self) -> bool {
        return other.before(self)
    }

    fn first_of(self, other: Self) -> Self {
        if other.before(&self) {
            return other
        }
        return self
    }
}

impl Order for i64 {
    fn before(&self, other: &i64) -> bool { return *self < *other }
}

struct Version { major: i64, minor: i64 }

impl Order for Version {
    fn before(&self, other: &Version) -> bool {
        if self.major != other.major {
            return self.major < other.major
        }
        return self.minor < other.minor
    }

    // redéfinition : remplace la méthode par défaut
    fn after(&self, other: &Version) -> bool { return false }
}

fn largest<T: Order>(a: &T, b: &T) -> bool { return a.after(b) }

fn main() -> i32 {
    let a: i64 = 4
    let b: i64 = 9
    print("i64", a.after(&b), b.after(&a), largest(&b, &a))
    let v1 = Version { major: 1, minor: 2 }
    let v2 = Version { major: 1, minor: 5 }
    print("version", v1.before(&v2), largest(&v2, &v1))
    let m: i64 = a.first_of(b)
    print("min", m)
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        ["i64 false true true", "version true false", "min 4"]
    );
}

#[test]
fn impl_generique_conditionnel_et_borne_sur_impl() {
    let lignes = lignes_de(
        r#"
interface Score {
    fn score(&self) -> i64
}

struct Unit { v: i64 }

impl Score for Unit {
    fn score(&self) -> i64 { return self.v }
}

struct Pair<T> { a: T, b: T }

impl<T: Score> Score for Pair<T> {
    fn score(&self) -> i64 { return self.a.score() * 10 + self.b.score() }
}

struct Holder<T> { item: T }

impl<T: Score> Holder<T> {
    fn doubled(&self) -> i64 { return self.item.score() * 2 }
}

fn show<T: Score>(x: &T) -> i64 { return x.score() }

fn main() -> i32 {
    let p = Pair { a: Unit { v: 3 }, b: Unit { v: 4 } }
    print("pair", show(&p))
    let nested = Pair { a: Pair { a: Unit { v: 1 }, b: Unit { v: 2 } }, b: Pair { a: Unit { v: 3 }, b: Unit { v: 4 } } }
    print("nested", show(&nested))
    let h = Holder { item: Unit { v: 21 } }
    print("holder", h.doubled())
    return 0
}
"#,
    );
    assert_eq!(lignes, ["pair 34", "nested 154", "holder 42"]);
}

#[test]
fn bornes_multiples_et_methode_generique_d_interface() {
    let lignes = lignes_de(
        r#"
interface Named {
    fn id(&self) -> i64
    fn tag<U>(&self, other: U) -> U { return other }
}

interface Priced {
    fn price(&self) -> i64
}

struct Item { n: i64, p: i64 }

impl Named for Item {
    fn id(&self) -> i64 { return self.n }
}

impl Priced for Item {
    fn price(&self) -> i64 { return self.p }
}

fn label<T: Named + Priced>(x: &T) -> i64 { return x.id() * 1000 + x.price() }

fn main() -> i32 {
    let it = Item { n: 7, p: 250 }
    print("label", label(&it))
    let k: i64 = 77
    let t: i64 = it.tag(k)
    print("tag", t)
    return 0
}
"#,
    );
    assert_eq!(lignes, ["label 7250", "tag 77"]);
}

#[test]
fn interface_generique_avec_argument_de_type() {
    let lignes = lignes_de(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}

struct Meters { v: i64 }

impl Convert<i64> for Meters {
    fn convert(&self) -> i64 { return self.v * 100 }
}

fn cm<T: Convert<i64>>(x: &T) -> i64 { return x.convert() }

fn main() -> i32 {
    let m = Meters { v: 3 }
    print("cm", cm(&m))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["cm 300"]);
}

#[test]
fn destructeurs_executes_une_fois_a_travers_les_generiques() {
    let lignes = lignes_de(
        r#"
interface Named {
    fn name(&self) -> i64
}

struct Res { id: i64 }

impl Res {
    fn drop(&mut self) { print("drop", self.id) }
}

impl Named for Res {
    fn name(&self) -> i64 { return self.id }
}

fn consume<T: Named>(x: T) -> i64 {
    let n: i64 = x.name()
    print("consume", n)
    return n
}

fn peek<T: Named>(x: &T) -> i64 { return x.name() + 100 }

fn main() -> i32 {
    let r1 = Res { id: 1 }
    let r2 = Res { id: 2 }
    print("peek", peek(&r1))
    let n = consume(r2)
    print("after", n)
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        ["peek 101", "consume 2", "drop 2", "after 2", "drop 1"]
    );
}

#[test]
fn panic_dans_une_methode_d_interface_traverse_l_appel_generique() {
    let run = compiler_et_executer(
        r#"
interface Checker {
    fn check(&self, n: i64) -> i64
}

struct Strict { limit: i64 }

impl Checker for Strict {
    fn check(&self, n: i64) -> i64 {
        if n > self.limit {
            panic("limite dépassée")
        }
        return n
    }
}

fn run<T: Checker>(c: &T, n: i64) -> i64 { return c.check(n) }

fn main() -> i32 {
    let s = Strict { limit: 10 }
    let first: i64 = run(&s, 5)
    print("ok", first)
    let second: i64 = run(&s, 50)
    print("jamais", second)
    return 0
}
"#,
    );
    assert_ne!(run.code, Some(0));
    assert!(run.stdout.contains("ok 5"), "{}", run.sortie());
    assert!(run.sortie().contains("limite dépassée"), "{}", run.sortie());
    assert!(!run.stdout.contains("jamais"), "{}", run.sortie());
}

#[test]
fn interface_et_methodes_par_defaut_venues_d_un_autre_fichier() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let projet = std::env::temp_dir().join(format!("nova_iface_modules_{nonce}"));
    fs::create_dir_all(&projet).expect("création du projet");
    let racine = projet.join("main.nova");
    let binaire = projet.join("programme");
    fs::write(
        &racine,
        r#"mod ordering;
use ordering::Ord;

struct Version { n: i64 }

impl Ord for Version {
    fn less(&self, other: &Version) -> bool { return self.n < other.n }
}

fn pick<T: Ord>(a: &T, b: &T) -> bool { return a.greater(b) }

fn main() -> i32 {
    let a = Version { n: 5 }
    let b = Version { n: 2 }
    print("pick", pick(&a, &b), a.greater(&b), b.greater(&a))
    return 0
}
"#,
    )
    .expect("écriture de main.nova");
    fs::write(
        projet.join("ordering.nova"),
        r#"interface Ord {
    fn less(&self, other: &Self) -> bool

    fn greater(&self, other: &Self) -> bool {
        return other.less(self)
    }
}
"#,
    )
    .expect("écriture de ordering.nova");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&racine)
        .arg("-o")
        .arg(&binaire)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "le projet devrait compiler\nstderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binaire).output().expect("exécution");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        "pick true true false"
    );
    let _ = fs::remove_dir_all(&projet);
}

#[test]
fn std_ord_trie_les_primitifs_et_les_structs() {
    let lignes = lignes_de(
        r#"
use std::cmp::Ord;
use std::collections::vec::Vec;

struct Version { major: i64, minor: i64 }

impl Ord for Version {
    fn less(&self, other: &Version) -> bool {
        if self.major != other.major {
            return self.major < other.major
        }
        return self.minor < other.minor
    }
}

fn dump_i(v: &Vec<i64>) {
    let mut i: usize = 0
    while i < v.len() {
        print(*v.get(i))
        i += 1
    }
}

fn main() -> i32 {
    let mut v: Vec<i64> = Vec::new()
    v.push(5)
    v.push(2)
    v.push(9)
    v.push(1)
    v.push(7)
    v.sort()
    dump_i(&v)
    match v.min() {
        Some(m) => { print("min", *m) }
        None => { print("vide") }
    }
    match v.max() {
        Some(m) => { print("max", *m) }
        None => { print("vide") }
    }

    // non signés : 200 > 130 > 7 (une comparaison signée donnerait l'inverse)
    let mut u: Vec<u8> = Vec::new()
    u.push(200)
    u.push(7)
    u.push(130)
    u.sort()
    print("u8", *u.get(0), *u.get(1), *u.get(2))

    let mut f: Vec<f64> = Vec::new()
    f.push(2.5)
    f.push(0.5)
    f.push(1.5)
    f.sort()
    print("f64", *f.get(0), *f.get(1), *f.get(2))

    let mut vs: Vec<Version> = Vec::new()
    vs.push(Version { major: 2, minor: 0 })
    vs.push(Version { major: 1, minor: 9 })
    vs.push(Version { major: 1, minor: 2 })
    vs.sort()
    print("versions", vs.get(0).major, vs.get(0).minor, vs.get(1).minor, vs.get(2).major)

    let empty: Vec<i64> = Vec::new()
    match empty.max() {
        Some(m) => { print("?", *m) }
        None => { print("vide") }
    }
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        [
            "1",
            "2",
            "5",
            "7",
            "9",
            "min 1",
            "max 9",
            "u8 7 130 200",
            "f64 0.5 1.5 2.5",
            "versions 1 2 9 2",
            "vide"
        ]
    );
}

#[test]
fn std_ord_les_methodes_par_defaut_sur_les_primitifs() {
    let lignes = lignes_de(
        r#"
use std::cmp::Ord;

fn biggest<T: Ord>(a: T, b: T) -> T { return a.max(b) }

fn main() -> i32 {
    let a: i64 = 4
    let b: i64 = 9
    print(a.less(&b), a.greater(&b), a.less_eq(&a), b.greater_eq(&a))
    let n: u8 = 200
    let o: u8 = 7
    let x: f64 = 2.5
    let y: f64 = 2.25
    let c1: char = 'a'
    let c2: char = 'z'
    let s1: usize = 3
    let s2: usize = 10
    let m: i64 = biggest(a, b)
    print(m, n.min(o), x.max(y), c1.less(&c2), biggest(s1, s2))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["true false true true", "9 7 2.5 true 10"]);
}

#[test]
fn le_tri_ne_detruit_chaque_element_qu_une_fois() {
    let lignes = lignes_de(
        r#"
use std::cmp::Ord;
use std::collections::vec::Vec;

struct Res { id: i64 }

impl Res {
    fn drop(&mut self) { print("drop", self.id) }
}

impl Ord for Res {
    fn less(&self, other: &Res) -> bool { return self.id < other.id }
}

fn main() -> i32 {
    let mut v: Vec<Res> = Vec::new()
    v.push(Res { id: 3 })
    v.push(Res { id: 1 })
    v.push(Res { id: 2 })
    v.sort()
    print("trié", v.get(0).id, v.get(1).id, v.get(2).id)
    return 0
}
"#,
    );
    assert_eq!(lignes, ["trié 1 2 3", "drop 1", "drop 2", "drop 3"]);
}

#[test]
fn deux_interfaces_partagent_un_nom_de_methode() {
    let lignes = lignes_de(
        r#"
interface Display {
    fn fmt(&self) -> i64
    fn twice(&self) -> i64 { return self.fmt() * 2 }
}
interface Debug {
    fn fmt(&self) -> i64
}

struct Item { v: i64 }

impl Display for Item {
    fn fmt(&self) -> i64 { return self.v }
}
impl Debug for Item {
    fn fmt(&self) -> i64 { return self.v + 1000 }
}

fn show<T: Display>(x: &T) -> i64 { return x.fmt() }
fn dbg<T: Debug>(x: &T) -> i64 { return x.fmt() }
fn both<T: Display + Debug>(x: &T) -> i64 { return Display::fmt(x) * 10000 + Debug::fmt(x) }

fn main() -> i32 {
    let it = Item { v: 7 }
    print("bound", show(&it), dbg(&it))
    print("qualified", Display::fmt(&it), Debug::fmt(&it))
    print("both", both(&it))
    // la méthode par défaut vise Display::fmt, pas Debug::fmt
    print("default", it.twice())
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        [
            "bound 7 1007",
            "qualified 7 1007",
            "both 71007",
            "default 14"
        ]
    );
}

#[test]
fn methode_inherente_et_methode_d_interface_de_meme_nom() {
    let lignes = lignes_de(
        r#"
interface Show {
    fn show(&self) -> i64
}
struct Item { v: i64 }
impl Item {
    fn show(&self) -> i64 { return self.v }
}
impl Show for Item {
    fn show(&self) -> i64 { return self.v * 100 }
}
fn via_bound<T: Show>(x: &T) -> i64 { return x.show() }
fn main() -> i32 {
    let it = Item { v: 3 }
    print("direct", it.show())
    print("bound", via_bound(&it))
    print("qualified", Show::show(&it))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["direct 3", "bound 300", "qualified 300"]);
}

#[test]
fn meme_interface_avec_deux_arguments_pour_un_meme_type() {
    let lignes = lignes_de(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}

struct Meters { v: i64 }

impl Convert<i64> for Meters {
    fn convert(&self) -> i64 { return self.v * 100 }
}

impl Convert<bool> for Meters {
    fn convert(&self) -> bool { return self.v > 0 }
}

fn as_int<T: Convert<i64>>(x: &T) -> i64 { return x.convert() }
fn as_bool<T: Convert<bool>>(x: &T) -> bool { return x.convert() }

fn main() -> i32 {
    let m = Meters { v: 3 }
    let zero = Meters { v: 0 }
    print("int", as_int(&m), "bool", as_bool(&m), as_bool(&zero))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["int 300 bool true false"]);
}

#[test]
fn une_interface_du_programme_cohabite_avec_celle_de_la_std() {
    // `Mine::less` pour `i64` ne heurte pas `std::cmp::Ord::less` : l'interface
    // de la std n'est pas importée, donc `a.less(&b)` vise celle du programme
    let lignes = lignes_de(
        r#"
interface Mine {
    fn less(&self, other: &Self) -> bool
}
impl Mine for i64 {
    fn less(&self, other: &i64) -> bool { return *self + 100 < *other }
}
fn main() -> i32 {
    let a: i64 = 1
    let b: i64 = 50
    print("mine", a.less(&b))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["mine false"]);
}

#[test]
fn les_deux_interfaces_importees_se_departagent_par_appel_qualifie() {
    let lignes = lignes_de(
        r#"
use std::cmp::Ord;

interface Mine {
    fn less(&self, other: &Self) -> bool
}
impl Mine for i64 {
    fn less(&self, other: &i64) -> bool { return *self + 100 < *other }
}
fn main() -> i32 {
    let a: i64 = 1
    let b: i64 = 50
    print("qualified", Mine::less(&a, &b), Ord::less(&a, &b))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["qualified false true"]);
}

#[test]
fn deplacement_par_valeur_via_une_borne_ne_detruit_qu_une_fois() {
    let lignes = lignes_de(
        r#"
use std::cmp::Ord;

struct Res { id: i64 }

impl Res {
    fn drop(&mut self) { print("drop", self.id) }
}

impl Ord for Res {
    fn less(&self, other: &Res) -> bool { return self.id < other.id }
}

fn biggest<T: Ord>(a: T, b: T) -> T { return a.max(b) }

fn main() -> i32 {
    let x = Res { id: 1 }
    let y = Res { id: 2 }
    let m = biggest(x, y)
    print("winner", m.id)
    let p = Res { id: 5 }
    let q = Res { id: 3 }
    let n = p.min(q)
    print("min", n.id)
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        ["drop 1", "winner 2", "drop 5", "min 3", "drop 3", "drop 2"]
    );
}

#[test]
fn clause_where_sur_fonctions_et_impl_s_execute_comme_les_bornes_en_ligne() {
    let lignes = lignes_de(
        r#"
interface Shape {
    fn area(&self) -> f64
}
interface Named {
    fn id(&self) -> i64
}
struct Circle { r: f64 }
impl Shape for Circle { fn area(&self) -> f64 { return self.r * 3.0 } }
impl Named for Circle { fn id(&self) -> i64 { return 7 } }

fn describe<T>(x: &T) -> f64 where T: Shape + Named {
    let n: i64 = x.id()
    return x.area()
}

fn multi<A, B>(a: &A, b: &B) -> f64
where
    A: Shape,
    B: Shape + Named,
{
    return a.area() + b.area()
}

struct Holder<T> { item: T }

impl<T> Holder<T> where T: Shape {
    fn area_of(&self) -> f64 { return self.item.area() }
}

struct Pair<T> { a: T, b: T }

impl<T> Shape for Pair<T>
where
    T: Shape
{
    fn area(&self) -> f64 { return self.a.area() + self.b.area() }
}

fn show<T: Shape>(x: &T) -> f64 { return x.area() }

fn main() -> i32 {
    let c = Circle { r: 1.0 }
    let d = Circle { r: 2.0 }
    print(describe(&c), multi(&c, &d))
    let h = Holder { item: Circle { r: 3.0 } }
    print(h.area_of())
    let p = Pair { a: Circle { r: 1.0 }, b: Circle { r: 1.0 } }
    print(show(&p))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["3 9", "9", "6"]);
}

#[test]
fn fonctions_associees_d_interface_sur_types_concrets_et_parametres_bornes() {
    let lignes = lignes_de(
        r#"
interface Zero {
    fn zero() -> Self
    fn is_zero(&self) -> bool
}

interface Named {
    fn label() -> i64
}

struct Meters { v: i64 }
struct Wrapper<T> { inner: T }

impl Zero for i64 {
    fn zero() -> i64 { return 0 }
    fn is_zero(&self) -> bool { return *self == 0 }
}
impl Zero for Meters {
    fn zero() -> Meters { return Meters { v: 0 } }
    fn is_zero(&self) -> bool { return self.v == 0 }
}
impl<U: Zero> Zero for Wrapper<U> {
    fn zero() -> Wrapper<U> { return Wrapper { inner: U::zero() } }
    fn is_zero(&self) -> bool { return self.inner.is_zero() }
}
impl Named for Meters {
    fn label() -> i64 { return 77 }
}

fn make<T: Zero>() -> T { return T::zero() }
fn label_of<T: Named>() -> i64 { return T::label() }

fn main() -> i32 {
    let a: i64 = make()
    let m: Meters = make()
    let w: Wrapper<Meters> = make()
    print("make", a, m.v, w.inner.v)
    print("direct", i64::zero(), Meters::zero().v)
    print("label", label_of<Meters>(), Meters::label())
    print("zero", a.is_zero(), w.is_zero())
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        ["make 0 0 0", "direct 0 0", "label 77 77", "zero true true"]
    );
}

#[test]
fn methodes_inherentes_sur_les_types_primitifs() {
    let lignes = lignes_de(
        r#"
impl i64 {
    fn double(&self) -> i64 { return *self * 2 }
    fn add(self, other: i64) -> i64 { return self + other }
}

impl f64 {
    fn half(&self) -> f64 { return *self / 2.0 }
}

impl bool {
    fn flip(&self) -> bool { return !*self }
}

fn main() -> i32 {
    let a: i64 = 21
    let b: f64 = 5.0
    let t: bool = true
    print(a.double(), a.add(4), b.half(), t.flip())
    return 0
}
"#,
    );
    assert_eq!(lignes, ["42 25 2.5 false"]);
}

#[test]
fn litteraux_adoptent_le_type_attendu_a_travers_les_generiques() {
    let lignes = lignes_de(
        r#"
use std::boxed::Box;
use std::collections::vec::Vec;

fn id<T>(x: T) -> T { return x }

struct Cell { v: i64 }
impl Cell {
    fn pick<U>(&self, other: U) -> U { return other }
}

fn main() -> i32 {
    let a: i64 = id(77)
    let b: Box<i64> = Box::new(5)
    let c: f64 = id(2.5)
    let d: u8 = id(200)
    let cell = Cell { v: 1 }
    let e: i64 = cell.pick(88)
    let mut v: Vec<i64> = Vec::new()
    v.push(10)
    let g = id(9)
    print(a, *b.as_ref(), c, d, e, *v.get(0), g)
    let big: i64 = id(3000000000)
    print(big)
    return 0
}
"#,
    );
    assert_eq!(lignes, ["77 5 2.5 200 88 10 9", "3000000000"]);
}

// ---------------------------------------------------------------- refus

#[test]
fn le_binaire_refuse_une_borne_non_satisfaite() {
    let erreur = doit_etre_refuse(
        r#"
interface Shape {
    fn area(&self) -> f64
}
struct Rock { w: f64 }
fn total<T: Shape>(a: &T) -> f64 { return a.area() }
fn main() -> i32 {
    let r = Rock { w: 1.0 }
    let t = total(&r)
    return 0
}
"#,
    );
    assert!(
        erreur.contains("n'implémente pas l'interface 'Shape'"),
        "{erreur}"
    );
}

#[test]
fn le_binaire_refuse_un_impl_incomplet() {
    let erreur = doit_etre_refuse(
        r#"
interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn area(&self) -> f64 { return self.r }
}
fn main() -> i32 { return 0 }
"#,
    );
    assert!(erreur.contains("méthode requise 'scale'"), "{erreur}");
}

#[test]
fn le_binaire_refuse_de_trier_un_type_sans_ord() {
    let erreur = doit_etre_refuse(
        r#"
use std::collections::vec::Vec;
struct Rock { w: i64 }
fn main() -> i32 {
    let mut v: Vec<Rock> = Vec::new()
    v.push(Rock { w: 1 })
    v.sort()
    return 0
}
"#,
    );
    assert!(
        erreur.contains("n'implémente pas l'interface 'std::cmp::Ord'"),
        "{erreur}"
    );
}

#[test]
fn le_binaire_refuse_un_appel_direct_ambigu() {
    let erreur = doit_etre_refuse(
        r#"
interface Display {
    fn fmt(&self) -> i64
}
interface Debug {
    fn fmt(&self) -> i64
}
struct Item { v: i64 }
impl Display for Item { fn fmt(&self) -> i64 { return 1 } }
impl Debug for Item { fn fmt(&self) -> i64 { return 2 } }
fn main() -> i32 {
    let it = Item { v: 7 }
    let a = it.fmt()
    return 0
}
"#,
    );
    assert!(
        erreur.contains("méthode 'fmt' ambiguë sur 'Item'"),
        "{erreur}"
    );
    assert!(erreur.contains("Display::fmt(x, …)"), "{erreur}");
}

#[test]
fn le_binaire_refuse_les_deux_interfaces_importees_en_appel_direct() {
    let erreur = doit_etre_refuse(
        r#"
use std::cmp::Ord;

interface Mine {
    fn less(&self, other: &Self) -> bool
}
impl Mine for i64 {
    fn less(&self, other: &i64) -> bool { return *self < *other }
}
fn main() -> i32 {
    let a: i64 = 1
    let b: i64 = 2
    print(a.less(&b))
    return 0
}
"#,
    );
    assert!(
        erreur.contains("ambiguë sur 'i64' : fournie par"),
        "{erreur}"
    );
}

#[test]
fn le_binaire_demande_d_importer_l_interface_qui_fournit_la_methode() {
    let erreur = doit_etre_refuse(
        r#"
fn main() -> i32 {
    let a: i64 = 1
    let b: i64 = 2
    print(a.less(&b))
    return 0
}
"#,
    );
    assert!(erreur.contains("n'est pas importée ici"), "{erreur}");
    assert!(erreur.contains("use std::cmp::Ord;"), "{erreur}");
}

#[test]
fn le_binaire_refuse_la_meme_interface_implementee_deux_fois_dans_deux_modules() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let projet = std::env::temp_dir().join(format!("nova_iface_double_{nonce}"));
    fs::create_dir_all(&projet).expect("création du projet");
    let racine = projet.join("main.nova");
    fs::write(
        &racine,
        "mod other;\nuse std::cmp::Ord;\n\nimpl Ord for i64 {\n    fn less(&self, other: &i64) -> bool { return false }\n}\n\nfn main() -> i32 { return 0 }\n",
    )
    .expect("écriture de main.nova");
    fs::write(
        projet.join("other.nova"),
        "fn unused() -> i32 { return 1 }\n",
    )
    .expect("écriture de other.nova");
    let check = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&racine)
        .output()
        .expect("lancement de nova check");
    let erreur = String::from_utf8_lossy(&check.stderr).into_owned();
    let _ = fs::remove_dir_all(&projet);
    assert!(!check.status.success(), "devrait être refusé");
    assert!(
        erreur.contains("est déjà implémentée pour le type 'i64'"),
        "{erreur}"
    );
}
