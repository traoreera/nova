//! Tests d'exécution des objets-interface (`&dyn I`, `&mut dyn I`) : coercion
//! `&T → &dyn I`, appel par vtable, `Vec<&dyn I>`, `impl` génériques,
//! interfaces génériques, `panic` à travers la vtable. Chaque programme est
//! compilé par le vrai binaire `nova` puis exécuté.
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
    let base = std::env::temp_dir().join(format!("nova_dyn_{nonce}_{numero}"));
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
    let fichier = std::env::temp_dir().join(format!("nova_dyn_refus_{nonce}_{numero}.nova"));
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
fn dispatch_dynamique_par_reference_et_methodes_par_defaut() {
    let lignes = lignes_de(
        r#"
interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
    fn describe(&self) -> i64 { return 100 }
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
    fn describe(&self) -> i64 { return 200 }
}

fn area_of(s: &dyn Shape) -> f64 { return s.area() }
fn grow(s: &mut dyn Shape) { s.scale(2.0) }

fn main() -> i32 {
    let mut c = Circle { r: 1.0 }
    let mut sq = Square { s: 3.0 }
    print("areas", area_of(&c), area_of(&sq))
    grow(&mut c)
    grow(&mut sq)
    print("grown", area_of(&c), area_of(&sq))
    let a: &dyn Shape = &c
    let b: &dyn Shape = &sq
    print("describe", a.describe(), b.describe())
    return 0
}
"#,
    );
    assert_eq!(lignes, ["areas 3 9", "grown 12 36", "describe 100 200"]);
}

#[test]
fn objets_interface_dans_des_conteneurs_des_champs_et_des_retours() {
    let lignes = lignes_de(
        r#"
use std::collections::vec::Vec;

interface Shape {
    fn area(&self) -> f64
    fn combine(&self, other: &dyn Shape) -> f64 { return self.area() + other.area() }
}
interface Convert<T> {
    fn convert(&self) -> T
}

struct Circle { r: f64 }
struct Pair<T> { a: T, b: T }
struct Meters { v: i64 }

impl Shape for Circle {
    fn area(&self) -> f64 { return self.r * self.r * 3.0 }
}
impl<T: Shape> Shape for Pair<T> {
    fn area(&self) -> f64 { return self.a.area() + self.b.area() }
}
impl Convert<i64> for Meters {
    fn convert(&self) -> i64 { return self.v * 100 }
}

struct Holder<'a> { shape: &'a dyn Shape }

impl<'a> Holder<'a> {
    fn area(&self) -> f64 { return self.shape.area() }
}

fn pick<'a>(a: &'a Circle, b: &'a Circle, first: bool) -> &'a dyn Shape {
    if first {
        return a
    }
    return b
}

fn via_bound<T: Shape>(x: &T) -> f64 {
    let d: &dyn Shape = x
    return d.area()
}

fn first_of<'a>(v: &'a Vec<&'a dyn Shape>) -> Option<&'a dyn Shape> {
    if v.len() == 0 {
        return None
    }
    return Some(*v.get(0))
}

fn conv(c: &dyn Convert<i64>) -> i64 { return c.convert() }

fn main() -> i32 {
    let c1 = Circle { r: 1.0 }
    let c2 = Circle { r: 2.0 }
    let p = Pair { a: Circle { r: 1.0 }, b: Circle { r: 1.0 } }
    let mut shapes: Vec<&dyn Shape> = Vec::new()
    shapes.push(&c1)
    shapes.push(&c2)
    shapes.push(&p)
    let mut i: usize = 0
    while i < shapes.len() {
        print("shape", i, shapes.get(i).area())
        i += 1
    }
    let h = Holder { shape: &c2 }
    print("holder", h.area())
    print("pick", pick(&c1, &c2, true).area(), pick(&c1, &c2, false).area())
    print("bound", via_bound(&c2), via_bound(&p))
    print("combine", c1.combine(&c2), shapes.get(2).combine(&c1))
    match first_of(&shapes) {
        Some(s) => { print("first", s.area()) }
        None => { print("vide") }
    }
    let m = Meters { v: 4 }
    print("conv", conv(&m))
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        [
            "shape 0 3",
            "shape 1 12",
            "shape 2 6",
            "holder 12",
            "pick 3 12",
            "bound 12 6",
            "combine 15 9",
            "first 3",
            "conv 400",
        ]
    );
}

#[test]
fn reference_renvoyee_par_une_methode_dynamique_et_panic_a_travers_la_vtable() {
    let run = compiler_et_executer(
        r#"
interface Named {
    fn name(&self) -> &str
    fn check(&self, n: i64) -> i64
}

struct Cat { age: i64 }

impl Named for Cat {
    fn name(&self) -> &str { return "chat" }
    fn check(&self, n: i64) -> i64 {
        if n > self.age {
            panic("trop grand")
        }
        return n
    }
}

fn label<'a>(x: &'a dyn Named) -> &'a str { return x.name() }

fn main() -> i32 {
    let c = Cat { age: 3 }
    let d: &dyn Named = &c
    print(label(d), d.check(2))
    print(d.check(10))
    return 0
}
"#,
    );
    assert_ne!(run.code, Some(0));
    assert!(run.stdout.contains("chat 2"), "{}", run.sortie());
    assert!(run.sortie().contains("trop grand"), "{}", run.sortie());
}

#[test]
fn la_methode_dynamique_appelle_l_impl_du_type_concret_pas_une_homonyme() {
    // deux interfaces fournissent `fmt` au même type : l'objet-interface vise
    // celle de son interface
    let lignes = lignes_de(
        r#"
interface Display {
    fn fmt(&self) -> i64
}
interface Debug {
    fn fmt(&self) -> i64
}
struct Item { v: i64 }
impl Display for Item { fn fmt(&self) -> i64 { return self.v } }
impl Debug for Item { fn fmt(&self) -> i64 { return self.v + 1000 } }

fn show(x: &dyn Display) -> i64 { return x.fmt() }
fn dbg(x: &dyn Debug) -> i64 { return x.fmt() }

fn main() -> i32 {
    let it = Item { v: 7 }
    print(show(&it), dbg(&it))
    return 0
}
"#,
    );
    assert_eq!(lignes, ["7 1007"]);
}

#[test]
fn le_binaire_refuse_une_coercion_vers_un_type_qui_n_implemente_pas() {
    let erreur = doit_etre_refuse(
        r#"
interface Shape {
    fn area(&self) -> f64
}
struct Rock { w: f64 }
fn area_of(s: &dyn Shape) -> f64 { return s.area() }
fn main() -> i32 {
    let r = Rock { w: 1.0 }
    let a = area_of(&r)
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
fn le_binaire_refuse_un_objet_interface_sans_taille() {
    let erreur = doit_etre_refuse(
        r#"
interface Shape {
    fn area(&self) -> f64
}
fn f(s: dyn Shape) { }
fn main() -> i32 { return 0 }
"#,
    );
    assert!(erreur.contains("n'a pas de taille connue"), "{erreur}");
}

#[test]
fn box_possede_sa_valeur_et_la_detruit_une_fois() {
    let lignes = lignes_de(
        r#"
use std::boxed::Box;

struct Res { id: i64 }
impl Res {
    fn drop(&mut self) { print("drop", self.id) }
}

fn main() -> i32 {
    let five: i64 = 5
    let a: Box<i64> = Box::new(five)
    let r: &i64 = a.as_ref()
    print("val", *r)
    let mut b: Box<Res> = Box::new(Res { id: 7 })
    print("res", b.as_ref().id)
    let m: &mut Res = b.as_mut()
    m.id = 8
    print("res", b.as_ref().id)
    return 0
}
"#,
    );
    assert_eq!(lignes, ["val 5", "res 7", "res 8", "drop 8"]);
}

#[test]
fn vec_de_box_dyn_dispatch_et_destructeurs_dans_l_ordre() {
    let lignes = lignes_de(
        r#"
use std::boxed::Box;
use std::collections::vec::Vec;

interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
    fn name(&self) -> i64 { return 0 }
}

struct Circle { r: f64 }
struct Square { s: f64 }
struct Pair<T> { a: T, b: T }

impl Circle {
    fn drop(&mut self) { print("drop circle", self.r) }
}
impl Square {
    fn drop(&mut self) { print("drop square", self.s) }
}

impl Shape for Circle {
    fn area(&self) -> f64 { return self.r * self.r * 3.0 }
    fn scale(&mut self, k: f64) { self.r = self.r * k }
    fn name(&self) -> i64 { return 1 }
}
impl Shape for Square {
    fn area(&self) -> f64 { return self.s * self.s }
    fn scale(&mut self, k: f64) { self.s = self.s * k }
    fn name(&self) -> i64 { return 2 }
}
impl<T: Shape> Shape for Pair<T> {
    fn area(&self) -> f64 { return self.a.area() + self.b.area() }
    fn scale(&mut self, k: f64) {
        self.a.scale(k)
        self.b.scale(k)
    }
}

fn total(shapes: &Vec<Box<dyn Shape>>) -> f64 {
    let mut sum: f64 = 0.0
    let mut i: usize = 0
    while i < shapes.len() {
        sum = sum + shapes.get(i).area()
        i += 1
    }
    return sum
}

fn make(circle: bool) -> Box<dyn Shape> {
    if circle {
        return Box::new(Circle { r: 1.0 })
    }
    return Box::new(Square { s: 2.0 })
}

fn main() -> i32 {
    let b: Box<dyn Shape> = Box::new(Circle { r: 2.0 })
    print("area", b.area(), "name", b.name())
    let mut shapes: Vec<Box<dyn Shape>> = Vec::new()
    shapes.push(Box::new(Circle { r: 1.0 }))
    shapes.push(Box::new(Square { s: 3.0 }))
    shapes.push(make(false))
    print("total", total(&shapes))
    let mut m: Box<dyn Shape> = make(true)
    m.scale(2.0)
    print("scaled", m.area())
    print("end")
    return 0
}
"#,
    );
    assert_eq!(
        lignes,
        [
            "area 12 name 1",
            "total 16",
            "scaled 12",
            "end",
            // `m`, puis les éléments du Vec dans l'ordre, puis `b`
            "drop circle 2",
            "drop circle 1",
            "drop square 3",
            "drop square 2",
            "drop circle 2",
        ]
    );
}

#[test]
fn box_dyn_dans_un_champ_une_option_et_une_interface_generique() {
    let lignes = lignes_de(
        r#"
use std::boxed::Box;

interface Convert<T> {
    fn convert(&self) -> T
}
interface Shape {
    fn area(&self) -> f64
}

struct Meters { v: i64 }
struct Circle { r: f64 }

impl Convert<i64> for Meters {
    fn convert(&self) -> i64 { return self.v * 100 }
}
impl Shape for Circle {
    fn area(&self) -> f64 { return self.r * 3.0 }
}

struct Slot { content: Box<dyn Shape>, label: i64 }

fn maybe(flag: bool) -> Option<Box<dyn Shape>> {
    if flag {
        return Some(Box::new(Circle { r: 2.0 }))
    }
    return None
}

fn main() -> i32 {
    let s = Slot { content: Box::new(Circle { r: 1.0 }), label: 9 }
    print("slot", s.content.area(), s.label)
    match maybe(true) {
        Some(b) => { print("some", b.area()) }
        None => { print("none") }
    }
    match maybe(false) {
        Some(b) => { print("some", b.area()) }
        None => { print("none") }
    }
    let c: Box<dyn Convert<i64>> = Box::new(Meters { v: 4 })
    print("conv", c.convert())
    return 0
}
"#,
    );
    assert_eq!(lignes, ["slot 3 9", "some 6", "none", "conv 400"]);
}

#[test]
fn le_binaire_refuse_une_boite_dyn_pour_un_type_qui_n_implemente_pas() {
    let erreur = doit_etre_refuse(
        r#"
use std::boxed::Box;
interface Shape {
    fn area(&self) -> f64
}
struct Rock { w: f64 }
fn main() -> i32 {
    let b: Box<dyn Shape> = Box::new(Rock { w: 1.0 })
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
fn le_binaire_refuse_une_methode_mutante_sur_une_boite_non_mutable() {
    let erreur = doit_etre_refuse(
        r#"
use std::boxed::Box;
interface Shape {
    fn scale(&mut self, k: f64)
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn scale(&mut self, k: f64) { self.r = self.r * k }
}
fn main() -> i32 {
    let b: Box<dyn Shape> = Box::new(Circle { r: 1.0 })
    b.scale(2.0)
    return 0
}
"#,
    );
    assert!(
        erreur.contains("(&mut self) sur 'b' non mutable"),
        "{erreur}"
    );
}

#[test]
fn le_binaire_refuse_d_utiliser_une_boite_apres_son_deplacement() {
    let erreur = doit_etre_refuse(
        r#"
use std::boxed::Box;
interface Shape {
    fn area(&self) -> f64
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn area(&self) -> f64 { return self.r }
}
fn take(b: Box<dyn Shape>) { }
fn main() -> i32 {
    let b: Box<dyn Shape> = Box::new(Circle { r: 1.0 })
    take(b)
    let a = b.area()
    return 0
}
"#,
    );
    assert!(erreur.contains("après son déplacement"), "{erreur}");
}
