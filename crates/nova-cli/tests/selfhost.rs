//! Auto-hébergement (`docs/auto-hebergement.md`) : le lexer, le parseur, le
//! renommage des liaisons, les méthodes par défaut, le chargement du projet et
//! la table des symboles écrits en NOVA (`selfhost/lexer.nx`, `parser.nx`,
//! `unique.nx`, `interfaces.nx`, `project.nx`, `resolve.nx`) doivent produire
//! exactement les mêmes sorties et diagnostics que leurs modèles Rust.
//!
//! Le programme `selfhost/main.nx` est compilé par le vrai binaire `nova`,
//! puis exécuté (`tokens`, `ast`, `parsed`, `resolve` ou `project`) sur chaque fichier `.nx` de `std/`,
//! `examples/`, `selfhost/` et `conformite/`, sur chaque source `r#"…"#` des tests Rust du
//! dépôt (programmes acceptés et rejetés : le corpus du parseur, les cas de
//! typage et d'ownership…) et sur des sources d'erreur écrites ici. Sa sortie
//! est comparée octet pour octet à celle de la commande `nova` du même nom,
//! qui imprime le résultat Rust dans le même format.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("racine du dépôt")
}

/// Répertoire de travail du test, supprimé même si le test échoue.
struct Bac(PathBuf);

impl Bac {
    fn nouveau() -> Bac {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("horloge postérieure à l'epoch")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("nova_selfhost_{}_{}", std::process::id(), nonce));
        fs::create_dir_all(&dir).expect("création du répertoire temporaire");
        Bac(dir)
    }
}

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fichiers_nx(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entrees: Vec<_> = fs::read_dir(dir)
        .expect("lecture du répertoire")
        .map(|e| e.expect("entrée").path())
        .collect();
    entrees.sort();
    for chemin in entrees {
        if chemin.is_dir() {
            fichiers_nx(&chemin, out);
        } else if chemin.extension().is_some_and(|e| e == "nx") {
            out.push(chemin);
        }
    }
}

/// Sources qui exercent les diagnostics du lexer.
const CAS_D_ERREUR: &[(&str, &str)] = &[
    ("vide", ""),
    ("guillemet_seul", "\""),
    ("apostrophe_seule", "'"),
    ("barre_finale", "\"\\"),
    ("hexa_vide", "0x"),
    (
        "prefixes",
        "0xFF_ffu8 0o17i64 0B1010 0b 0b102 0o8 0xZ 0x1G 0x_1 0b_ 0x1f32 0x1.5 0b1e3\n",
    ),
    ("crlf", "x\r\ny\r\n"),
    (
        "melange",
        "let a = \"x\\q y\"\n\
         let b = \"non fermée\n\
         let c = 'ab'\n\
         let d = 'a\n\
         fn f<'a>(x: &'a i64)\n\
         let e = 12u7 + 3i64 + 0x1F + 0b102 + 1e + 2.5e+ + 1.0f32\n\
         $ é ~ @ # \\\n\
         let g = c\"a\\0b\"\n\
         let h = '\\u{41}' + '\\u{110000}' + \"\\u{zz}\"\r\n\
         let i = 1_000 + 1__0 + 1_\n\
         ( a\n b )\n[ c\n ]\n\
         // commentaire\n\
         /* bloc */ x /* non fermé",
    ),
];

/// Source qui exerce la reprise sur erreur du parseur, les coupures de `>>`
/// et `&&`, les appels génériques annulés et les clauses `where`.
const PARSEUR_ERREURS: &str = r#"@repr(C)
@align(8, "x", 3,)
struct S<'a, T: Ord + Show<i64>> { a: &'a mut T, b: [u8; 4], c: *const fn(i64, &&str) -> bool, }
@inline
mod m;
enum E<T> { A(T, Vec<Vec<T>>), B, C() }
interface I<P> {
    fn m(&self) -> P
    fn d(&'a mut self, x: dyn I<P>) { }
    oops
}
impl<T> I<T> for S<T> where T: Ord, U: Bad, { fn m(self) -> T where T: X { return a?.b[0] as i64 } }
fn f() where Z: A
{
    let x = a < b > (c)
    let y = make<Outer<Inner>>(v) >> 2
    let z = &&x && !y || -z == ~w
    let p = P { a: 1, b: 2
      c: 3 }
    let q = [1, 2, 3,]
    x += await g()
    f() = 3
    match o { Some(Point { x, y: 0, .. }) if x > 0 => {}, Ok(None) => print(1) Err(_) => {} }
    try { raise E } except E as e { } except { }
    try { }
    for i in 0..n { break }
    while c { continue }
    unsafe { *p = 1 }
    if a { } else if b { } else { }
    else
    let = 3
    let r: dyn 5 = 1
    let s: *i64 = 2
    return
}
fn g(
async unsafe fn h() -> Self { return 'a' + '\n' + c"x\0" + 1.5e3 + true }
use a::b::c as d;
use x
struct T { a: i64 b: i64 }
}
"#;

/// Les sources `r#"…"#` des tests Rust du dépôt.
fn sources_des_tests(racine: &Path) -> Vec<String> {
    let mut fichiers = Vec::new();
    for crate_dir in ["crates/nova-frontend/tests", "crates/nova-cli/tests"] {
        let mut entrees: Vec<_> = fs::read_dir(racine.join(crate_dir))
            .expect("lecture des tests")
            .map(|e| e.expect("entrée").path())
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
            .collect();
        entrees.sort();
        fichiers.extend(entrees);
    }
    let mut sources = Vec::new();
    for fichier in fichiers {
        let texte = fs::read_to_string(&fichier).expect("lecture d'un test");
        let mut reste = texte.as_str();
        while let Some(debut) = reste.find("r#\"") {
            let apres = &reste[debut + 3..];
            let Some(fin) = apres.find("\"#") else {
                break;
            };
            sources.push(apres[..fin].to_string());
            reste = &apres[fin + 2..];
        }
    }
    sources
}

/// Compile `selfhost/main.nx` dans `bac` et rend le chemin de l'exécutable.
fn construire(racine: &Path, bac: &Bac) -> PathBuf {
    let executable = bac.0.join("selfhost");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .current_dir(racine)
        .arg("build")
        .arg(racine.join("selfhost/main.nx"))
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "compilation de selfhost/main.nx :\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    executable
}

/// Table des symboles riche en cas particuliers : attributs, alignements,
/// doublons, types primitifs et C, `Self`, `dyn`, `async`, bornes.
const RESOLVE_CAS: &str = r#"
@repr(C)
@align(16)
struct A {
    x: i64,
    y: [u8; 16],
    z: [c_int; 99999999999999999999999],
}
@repr(C)
struct G<T> {
    v: T,
}
@align(3)
@align(1_024u32)
struct B {
    p: *const c_char,
    q: *mut c_void,
    r: fn(i64, &str) -> bool,
    s: fn(),
    t: Future<i64>,
    u: Option<Result<string, c_double>>,
}
@align(4)
@repr(D)
@inconnu
@repr(C)
struct C {
    d: &dyn Show<i64>,
}
@align(9223372036854775808)
struct D {
}
@align(18446744073709551616)
struct E {
}
struct A {
}
enum Option<T> {
    Rien,
    Un(T, T),
}
enum Forme {
    Cercle(f64),
    Carre(f32, f32),
    Vide,
}
interface Show<P> {
    fn show(&self, p: P) -> string
    fn twice(&self, p: P) -> Self { return self }
    fn show(&self) -> i64
    fn make() -> Self
}
interface Show {
}
impl<T: Show<i64> + Ord, U> Show<T> for G<T> where U: Ord {
    fn show(&self, p: T) -> string { return "" }
    fn mk<V: Ord>(self, x: &Self, y: [Self; 2]) -> Option<Self> { return None }
}
impl Show<i64> for i64 {
    fn show(&self, p: i64) -> string { return "" }
    fn show(&self, p: i64) -> string { return "" }
}
impl Show<i64> for usize {
    fn show(&mut self, p: i64) -> string { return "" }
}
impl str {
    fn longueur(&self) -> usize { return 0 }
}
impl bool {
    fn non(self) -> bool { return true }
}
impl &A {
    fn f(&self) { }
}
impl [i64; 3] {
}
impl A {
    fn f(&self) { }
    fn f(&mut self) { }
    async fn attendre(&self) -> i64 { return 1 }
    fn r<'a>(&'a self, x: &'a Option<'a, Self>) -> &'a Self { return self }
}
@extern("C")
fn puts(s: *mut u8) -> c_int
@extern("C")
fn avec_corps() { }
@export("C")
fn sans_corps()
@export("C")
async fn exporte() { }
@export(C)
@extern("D")
@extern("C")
fn attributs() { }
@align(8)
fn mauvais() { }
fn doublon() -> i32 { return 1 }
fn doublon() -> i64 { return 2 }
async unsafe fn plus<T: Show<i64>>(a: T, b: dyn Show) -> Future<T> { return a }
"#;

/// Compare, pour chaque source, `selfhost <mode>` à `nova <mode>`.
fn comparer(mode: &str, sources_ecrites: &[(&str, &str)], avec_tests: bool) {
    let racine = racine();
    let bac = Bac::nouveau();
    let executable = construire(&racine, &bac);

    let mut sources = Vec::new();
    for dir in ["std", "examples", "selfhost", "conformite"] {
        fichiers_nx(&racine.join(dir), &mut sources);
    }
    assert!(sources.len() > 30, "sources trouvées : {}", sources.len());
    for (nom, texte) in sources_ecrites {
        let chemin = bac.0.join(format!("{nom}.nx"));
        fs::write(&chemin, texte).expect("écriture d'un cas");
        sources.push(chemin);
    }
    if avec_tests {
        let extraits = sources_des_tests(&racine);
        assert!(
            extraits.len() > 300,
            "extraits trouvés : {}",
            extraits.len()
        );
        for (index, texte) in extraits.iter().enumerate() {
            let chemin = bac.0.join(format!("extrait_{index}.nx"));
            fs::write(&chemin, texte).expect("écriture d'un extrait");
            sources.push(chemin);
        }
    }

    verifier(mode, &executable, &sources, &racine, &bac);
}

/// Compare, pour chaque source, la sortie de `selfhost <mode>` à celle de
/// `nova <mode>`. La bibliothèque standard est désignée par `NOVA_STDLIB`
/// aux deux outils (`selfhost` ne la cherche pas à côté de l'exécutable).
fn verifier(mode: &str, executable: &Path, sources: &[PathBuf], racine: &Path, bac: &Bac) {
    let fils = std::thread::available_parallelism().map_or(4, |n| n.get());
    let taille = sources.len().div_ceil(fils).max(1);
    let mut differences: Vec<String> = std::thread::scope(|portee| {
        let taches: Vec<_> = sources
            .chunks(taille)
            .enumerate()
            .map(|(rang, lot)| {
                let sortie = bac.0.join(format!("sortie_{rang}.txt"));
                portee.spawn(move || verifier_lot(mode, executable, lot, racine, &sortie))
            })
            .collect();
        taches
            .into_iter()
            .flat_map(|tache| tache.join().expect("fil de comparaison"))
            .collect()
    });
    differences.sort();
    assert!(
        differences.is_empty(),
        "selfhost {mode} diffère de la référence Rust sur : {differences:#?}"
    );
}

/// Compare un lot de sources ; rend celles dont les sorties diffèrent.
fn verifier_lot(
    mode: &str,
    executable: &Path,
    sources: &[PathBuf],
    racine: &Path,
    sortie: &Path,
) -> Vec<String> {
    let nova = env!("CARGO_BIN_EXE_nova");
    let std_dir = racine.join("std");
    let mut differences = Vec::new();
    for source in sources {
        let reference = Command::new(nova)
            .env("NOVA_STDLIB", &std_dir)
            .arg(mode)
            .arg(source)
            .output()
            .expect("lancement de la référence Rust");
        assert!(reference.status.success(), "nova {mode} {source:?}");
        let _ = fs::remove_file(sortie);
        let execution = Command::new(executable)
            .env("NOVA_STDLIB", &std_dir)
            .arg(mode)
            .arg(source)
            .arg(sortie)
            .output()
            .expect("lancement de selfhost");
        assert!(
            execution.status.success(),
            "selfhost {mode} sur {source:?} : {:?}\n{}",
            execution.status,
            String::from_utf8_lossy(&execution.stderr)
        );
        let obtenu = fs::read(sortie).expect("lecture de la sortie de selfhost");
        if obtenu != reference.stdout {
            differences.push(source.display().to_string());
        }
    }
    differences
}

#[test]
fn lexer_nova_identique_au_lexer_rust() {
    comparer("tokens", CAS_D_ERREUR, false);
}

#[test]
fn parseur_nova_identique_au_parseur_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.push(("parseur_erreurs", PARSEUR_ERREURS));
    comparer("ast", &cas, true);
}

#[test]
fn resolve_nova_identique_au_resolve_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.push(("parseur_erreurs", PARSEUR_ERREURS));
    cas.push(("resolve_cas", RESOLVE_CAS));
    comparer("resolve", &cas, true);
}

/// Renommage des liaisons (`unique`) et développement des méthodes par
/// défaut (`interfaces`) : masquage, portées, `Interface::m(x)`, appels sur
/// `self` dans une méthode par défaut, `impl` dont l'interface est inconnue.
const PARSED_CAS: &str = r#"
interface Mesure<U> {
    fn taille(&self) -> U
    fn double(&self, n: U) -> Pair<U> {
        let x = self.taille()
        let x = Mesure::taille(self)
        return Pair { a: x, b: n }
    }
    fn nom(&self) -> string {
        return String.from("mesure")
    }
}

interface Vide {
    fn rien(&self) {
    }
}

struct Pair<T> {
    a: T,
    b: T,
}

struct Boite {
    v: i64,
}

impl Mesure<i64> for Boite {
    fn taille(&self) -> i64 {
        return self.v
    }
    fn nom(&self) -> string {
        return String.from("boite")
    }
}

impl Mesure for Pair<i64> {
    fn taille(&self) -> i64 {
        return self.a
    }
}

impl Inconnue for Boite {
}

impl Vide for Boite {
}

fn f(x: i64, y: Option<i64>) -> i64 {
    let x = x + 1
    let mut t = x
    for i in 0..x {
        let t = i
        let x = t * 2
    }
    match y {
        Some(x) => {
            let y = x
        }
        None => {
            let x = 3
        }
    }
    try {
        let x = 4
    }
    except i64 as x {
        let x = x
    }
    while t > 0 {
        let x = t
        t = t - x
    }
    let b = Boite { v: x }
    let n = Mesure::taille(&b)
    let m = Mesure::double(&b, n)
    return x
}
"#;

#[test]
fn unique_et_interfaces_nova_identiques_au_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.push(("parseur_erreurs", PARSEUR_ERREURS));
    cas.push(("resolve_cas", RESOLVE_CAS));
    cas.push(("parsed_cas", PARSED_CAS));
    comparer("parsed", &cas, true);
}

/// Projet de plusieurs fichiers : modules plats et répertoires, `use`
/// (alias, `self`, `super`, `crate`, méthodes, variantes, types C),
/// méthode par défaut d'une interface d'un autre fichier, et les erreurs de
/// chargement (module en double, ambigu, introuvable, ancienne extension,
/// fichier déjà chargé par un lien, import introuvable, alias déjà pris).
const PROJET_CAS: &[(&str, &str)] = &[
    (
        "main.nx",
        r#"mod geo;
mod util;
mod util;
mod amb;
mod vieux;
mod absent;
mod alias_a;
use geo::Point;
use geo::Point as P;
use geo::forme::Forme;
use geo::forme::Forme::aire;
use util::double;
use util::rien;
use self::util::triple;
use crate::geo::Point::norme;
use std::cmp::Ord;
use core::ffi::c_int;
use util::triple as Point;

fn main() -> i32 {
    let p = Point { x: 1, y: 2 }
    let f = double
    let double = 3
    let g = double
    let q: P = P { x: double, y: triple(2) }
    match geo::Couleur::Rouge {
        geo::Couleur::Rouge => {}
        Couleur::Vert(n) => {}
        _ => {}
    }
    let c: c_int = 0
    let a = Forme::aire(&p)
    let n = Point::norme(&p)
    return util::double(p.x)
}
"#,
    ),
    (
        "util.nx",
        r#"use super::geo::Point;
fn double(x: i64) -> i64 {
    return x * 2
}
fn triple(x: i64) -> i64 {
    return double(x) + x
}
"#,
    ),
    (
        "geo/mod.nx",
        r#"mod forme;
use forme::Forme;
struct Point {
    x: i64,
    y: i64,
}
enum Couleur {
    Rouge,
    Vert(i64),
}
impl Point {
    fn norme(&self) -> i64 {
        return self.x * self.x
    }
}
impl Forme for Point {
    fn aire(&self) -> i64 {
        return 0
    }
}
"#,
    ),
    (
        "geo/forme.nx",
        r#"interface Forme {
    fn aire(&self) -> i64
    fn double_aire(&self) -> i64 {
        return Forme::aire(self) * 2
    }
}
"#,
    ),
    (
        "amb.nx",
        r#"fn x() {}
"#,
    ),
    (
        "amb/mod.nx",
        r#"fn y() {}
"#,
    ),
    (
        "vieux.nova",
        r#"fn z() {}
"#,
    ),
    (
        "alias_a.nx",
        r#"fn w() {
"#,
    ),
];

#[test]
fn project_nova_identique_au_rust() {
    let racine = racine();
    let bac = Bac::nouveau();
    let executable = construire(&racine, &bac);
    let projet = bac.0.join("projet");
    for (nom, texte) in PROJET_CAS {
        let chemin = projet.join(nom);
        fs::create_dir_all(chemin.parent().expect("répertoire")).expect("création du projet");
        fs::write(&chemin, texte).expect("écriture du projet");
    }
    // `mod alias_b;` désigne, par un lien, un fichier déjà chargé
    let principal = projet.join("main.nx");
    let mut texte = fs::read_to_string(&principal).expect("lecture de main.nx");
    texte.push_str("mod alias_b;\n");
    fs::write(&principal, texte).expect("écriture de main.nx");
    std::os::unix::fs::symlink("alias_a.nx", projet.join("alias_b.nx")).expect("lien");

    let mut sources = Vec::new();
    for dir in ["std", "examples", "selfhost", "conformite"] {
        fichiers_nx(&racine.join(dir), &mut sources);
    }
    sources.push(principal);
    verifier("project", &executable, &sources, &racine, &bac);
}

/// Diagnostics des déclarations : types récursifs par valeur, layout C,
/// `dyn` dans les champs, ABI C, conformité des `impl` d'interface
/// (receveur, paramètres, retour, `async`, paramètres propres, méthodes
/// manquantes ou étrangères, arité), signature de `drop`.
const DECLS_CAS: &str = r#"
struct Boucle {
    suivant: Boucle,
}

enum Liste {
    Vide,
    Noeud(i64, Liste),
}

struct Enveloppe<T> {
    valeur: T,
}

struct Indirecte {
    suivant: *mut Indirecte,
    tableau: [Indirecte2; 2],
}

struct Indirecte2 {
    retour: Indirecte,
}

@repr(C)
struct Pointe {
    x: i32,
    nom: string,
    autre: Pointe2,
    ok: *mut Pointe,
    car: char,
    entier: i128,
}

@repr(C)
struct Pointe2 {
    y: f64,
}

interface Forme<T> {
    fn aire(&self) -> T
    fn nom(&self) -> string {
        return String.from("forme")
    }
    fn creer() -> Self
    fn grandir(&mut self, facteur: T) -> Self
    async fn charger(&self) -> i64
    fn convertir<U>(&self, u: U) -> U
}

struct Champs {
    a: dyn Forme<i64>,
    b: &dyn Inconnue,
    c: &dyn Forme,
    d: Enveloppe<dyn Forme<i64>>,
    e: std::boxed::Box<dyn Forme<i64>>,
}

struct Carre {
    cote: i64,
}

impl Forme<i64> for Carre {
    fn aire(self) -> i32 {
        return 0
    }
    fn creer(&self) -> Carre {
        return Carre { cote: 1 }
    }
    fn grandir(&mut self, facteur: i32, autre: i64) -> Self {
        return Carre { cote: facteur }
    }
    fn charger(&self) -> i64 {
        return 1
    }
    fn convertir<U, V>(&self, u: U) -> U {
        return u
    }
    fn etrangere(&self) {
    }
}

struct Rond {
    r: i64,
}

impl Forme<i64> for Rond {
    fn aire(&self) -> i64 {
        return 1
    }
}

impl Forme for Rond {
}

impl Inconnue for Rond {
}

impl Forme<i64, bool> for Carre {
}

impl Rond {
    fn drop(&self, x: i64) -> i64 {
        return x
    }
}

impl Carre {
    fn drop(&mut self) {
    }
}

@extern("C")
fn externe(a: i64, b: string, c: Pointe2, d: void, e: *mut string) -> string

@export("C")
fn exportee(p: Pointe) -> Pointe2 {
    return Pointe2 { y: 1.0 }
}

@extern("C")
fn rend_char() -> char

@extern("C")
fn rappels(a: extern fn(i32) -> i32, b: fn(i32) -> i32, c: extern fn(string), d: extern fn(extern fn() -> u8)) -> extern fn(f64) -> bool

@repr(C)
struct AvecRappel {
    bon: extern fn(*mut u8) -> i32,
    mauvais: fn(i32) -> i32,
}

// Bornes dont l'interface n'est déclarée nulle part (ou pas importée).
struct Borne<T: Inconnue> {
    valeur: T,
}

enum Choix<A: Fantome, B: Fantome + Ord> {
    Gauche(A),
    Droite(B),
}

fn borne_libre<S: Send>(valeur: S) -> i64 {
    return 0
}

impl<S: Absente> Borne<S> {
    fn lire<U: Aussi>(&self, autre: U) -> i64 {
        return 0
    }
}

fn main() -> i32 {
    return 0
}
"#;

/// Doublons entre modules, signalés à la fusion des tables.
const DECLS_DOUBLONS: &[(&str, &str)] = &[
    (
        "main.nx",
        r#"mod a;
mod b;

interface Nom {
    fn nom(&self) -> i64
}

struct Carre {
    cote: i64,
}

fn main() -> i32 {
    return 0
}
"#,
    ),
    (
        "a.nx",
        r#"use super::Carre;
use super::Nom;

impl Carre {
    fn aire(&self) -> i64 {
        return self.cote
    }
}

impl Nom for Carre {
    fn nom(&self) -> i64 {
        return 1
    }
}
"#,
    ),
    (
        "b.nx",
        r#"use super::Carre;
use super::Nom;

impl Carre {
    fn aire(&self) -> i64 {
        return 2
    }
}

impl Nom for Carre {
    fn nom(&self) -> i64 {
        return 2
    }
}

fn doublon() {
}

fn doublon() {
}
"#,
    ),
];

#[test]
fn decls_nova_identiques_au_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.push(("resolve_cas", RESOLVE_CAS));
    cas.push(("decls_cas", DECLS_CAS));
    comparer("decls", &cas, true);

    let racine = racine();
    let bac = Bac::nouveau();
    let executable = construire(&racine, &bac);
    let projet = bac.0.join("doublons");
    for (nom, texte) in DECLS_DOUBLONS {
        let chemin = projet.join(nom);
        fs::create_dir_all(chemin.parent().expect("répertoire")).expect("création du projet");
        fs::write(&chemin, texte).expect("écriture du projet");
    }
    verifier(
        "decls",
        &executable,
        &[projet.join("main.nx")],
        &racine,
        &bac,
    );
}

/// Typage des corps (`nova typed`, `selfhost/check.nx`) : liaisons et clés
/// `@…` de chaque fonction, puis diagnostics. Comparé comme les autres
/// étapes sur `std/`, `examples/`, `selfhost/`, les extraits des tests Rust
/// et ces cas : instructions et opérateurs, méthodes (créneaux, bornes,
/// `Box` auto-déréférencée), appels génériques (`@inst`, littéraux
/// différés), `match` (motifs imbriqués, plages, gardes, exhaustivité), builtins
/// `mem.*` et objets-interfaces `dyn`.
const TYPED_CAS: &[(&str, &str)] = &[
    (
        "typed_noyau.nx",
        r#"struct Point {
    x: i64,
    y: i64,
}

fn somme(p: &Point) -> i64 {
    return p.x + p.y
}

fn main() -> i32 {
    let a = 1
    let b: i64 = 2
    let mut c = a + 3
    c = c * 2
    let p = Point { x: b, y: 4 }
    let s = somme(&p)
    let t = "texte"
    let ok = t == "x" && s > 3
    let arr = [1, 2, 3]
    let e = arr[1]
    let f = 2.5
    let g = -f
    if ok {
        print(s, e, g)
    }
    let mut i: i64 = 0
    while i < 10 {
        i += 1
    }
    for j in 0..3 {
        print(j)
    }
    let r = &p
    let z: i64 = a
    let q = Point { x: 1 }
    return 0
}
"#,
    ),
    (
        "typed_erreurs.nx",
        r#"struct Paire {
    a: i64,
    b: string,
}

fn double(x: i64) -> i64 {
    return x * 2
}

fn peut_echouer(x: i64) -> Result<i64, i32> {
    if x > 0 {
        return Ok(x)
    }
    return Err(3)
}

fn chaine(x: i64) -> Result<i64, i32> {
    let v = peut_echouer(x)?
    return Ok(v + 1)
}

fn option(x: i64) -> Option<i64> {
    let o: Option<i64> = Some(x)
    let w = o?
    return None
}

fn sans_retour(x: i64) -> i64 {
    if x > 0 {
        return 1
    }
}

fn mauvais(x: i64) -> i64 {
    let y = peut_echouer(x)?
    return y
}

fn main() -> i32 {
    let p = Paire { a: 1, b: String.from("x") }
    let q = Paire { a: 1, b: String.from("x"), a: 2 }
    let r = Paire { a: 1, c: 3, b: String.from("y") }
    let s = Inconnue { a: 1 }
    let n = double(3)
    let m = double(true)
    let k = double(1, 2)
    let u: u8 = 3
    let w = u as i64
    let x = n as i32
    let y = !n
    let z = -u
    let t = ~true
    let mut tab = [1, 2]
    tab[0] = 5
    let idx = tab[true]
    let pq = p.c
    let pp = n.a
    let rr = &double(2)
    let ee = []
    let f: f32 = 1.5
    let g = f as f64
    let h = 1 + true
    let i = n % 2
    let j = 2.0 % 1.0
    let cmp = p.b == "x"
    let bad = p == p
    let lt = true < false
    let and = n && true
    let l = n.a.b
    inconnue(3)
    let v = variable_inconnue
    return 0
}
"#,
    ),
    (
        "typed_references.nx",
        r#"struct Boite<T> {
    v: T,
}

struct Cellule {
    n: i64,
}

fn lire(c: &Cellule) -> i64 {
    return c.n
}

fn ecrire(c: &mut Cellule) {
    c.n = 4
}

fn fausse(c: &Cellule) {
    c.n = 4
}

unsafe fn brut(p: *mut i64) -> i64 {
    return *p
}

fn hors(p: *mut i64) -> i64 {
    return *p
}

fn main() -> i32 {
    let b = Boite { v: 3 }
    let c: Boite<i64> = Boite { v: 3 }
    let d = Boite { v: String.from("s") }
    let mut cel = Cellule { n: 1 }
    ecrire(&mut cel)
    let l = lire(&cel)
    let mut x: i64 = 5
    let r = &mut x
    *r = 6
    let rr = &x
    *rr = 7
    let s = String.from("abc")
    let vue: &str = &s
    try {
        raise 3
    } except e: i32 {
        print(e)
    }
    let mut i = 0
    while i < 3 {
        i = i + 1
        if i == 2 {
            break
        }
    }
    let a: i64 = 3
    let o = a
    let w = a + 1
    unsafe {
        let pp = &mut x
    }
    panic("fin")
}
"#,
    ),
    (
        "typed_methodes.nx",
        r#"use std::collections::vec::Vec;

struct Compteur {
    n: i64,
}

impl Compteur {
    fn nouveau() -> Compteur {
        return Compteur { n: 0 }
    }

    fn incr(&mut self, pas: i64) {
        self.n = self.n + pas
    }

    fn valeur(&self) -> i64 {
        return self.n
    }

    fn consomme(self) -> i64 {
        return self.n
    }
}

struct Boite<T> {
    v: T,
}

impl<T> Boite<T> {
    fn lire(&self) -> &T {
        return &self.v
    }

    fn remplace(&mut self, v: T) {
        self.v = v
    }
}

fn identite<T>(x: T) -> T {
    return x
}

fn premier<T>(v: &Vec<T>) -> Option<&T> {
    if v.len() == 0 {
        return None
    }
    return Some(v.get(0))
}

fn main() -> i32 {
    let mut c = Compteur::nouveau()
    c.incr(2)
    let x = c.valeur()
    let r = &c
    r.incr(1)
    let y = r.consomme()
    c.inconnue()
    c.drop()
    let mut v: Vec<i64> = Vec::new()
    v.push(3)
    v.push(true)
    let n = v.len()
    let p = premier(&v)
    let a = identite(5)
    let b = identite<i64>(5)
    let d = identite<i64, bool>(5)
    let mut bo = Boite { v: 3 }
    bo.remplace(4)
    let l = bo.lire()
    let w = Vec::new()
    let z: Vec<string> = Vec::new()
    let t = Compteur::nouveau().valeur()
    let k = v.get(0)
    return 0
}
"#,
    ),
    (
        "typed_match.nx",
        r#"enum Forme {
    Cercle(i64),
    Carre(i64, i64),
    Vide,
}

struct Point {
    x: i64,
    y: i64,
}

fn aire(f: &Forme) -> i64 {
    match f {
        Forme::Cercle(r) => {
            return *r
        }
        Forme::Carre(a, b) => {
            return *a + *b
        }
        Vide => {
            return 0
        }
    }
}

fn main() -> i32 {
    let f = Forme::Cercle(3)
    match f {
        Forme::Cercle(r) => {
            print(r)
        }
        Forme::Carre(a, _) => {
            print(a)
        }
    }
    let o: Option<Option<i64>> = Some(Some(3))
    match o {
        Some(Some(n)) if n > 2 => {
            print(n)
        }
        Some(None) => {
            print(0)
        }
        None => {
            print(1)
        }
    }
    let res: Result<i64, i32> = Ok(1)
    match res {
        Some(x) => {
            print(x)
        }
        Ok(v) => {
            print(v)
        }
    }
    let b = true
    match b {
        true => {
            print(1)
        }
    }
    let n: i64 = 3
    match n {
        1 => {
            print(1)
        }
    }
    let p = Point { x: 1, y: 2 }
    match p {
        Point { x, y: 2 } => {
            print(x)
        }
        Point { x, z, x } => {
            print(x)
        }
        Point { .. } => {
            print(0)
        }
    }
    match o {
        Some(Some(n)) => {
            print(n)
        }
        Some(Ok(z)) => {
            print(z)
        }
        _ => {
            print(2)
        }
    }
    match &f {
        Forme::Cercle(r) => print(*r)
        _ => print(0)
    }
    match n {
        x if x => print(x)
        _ => print(0)
    }
    return 0
}
"#,
    ),
    (
        "typed_interfaces.nx",
        r#"interface Montre {
    fn montre(&self) -> i64
    fn double(&self) -> i64 {
        return self.montre() * 2
    }
}

interface Zero {
    fn zero() -> Self
}

struct A {
    v: i64,
}

impl Montre for A {
    fn montre(&self) -> i64 {
        return self.v
    }
}

impl Zero for A {
    fn zero() -> A {
        return A { v: 0 }
    }
}

struct B {
    v: i64,
}

fn somme<T: Montre>(x: &T) -> i64 {
    return x.montre() + x.double()
}

fn nul<T: Zero>() -> T {
    return T::zero()
}

fn rien<T>(x: &T) -> i64 {
    return x.montre()
}

fn main() -> i32 {
    let a = A { v: 2 }
    let s = somme(&a)
    let b = B { v: 3 }
    let t = somme(&b)
    let z: A = nul()
    let z2 = A::zero()
    let m = Montre::montre(&a)
    return 0
}
"#,
    ),
    (
        "typed_mem.nx",
        r#"struct P { a: i64, f: f64 }
struct K { a: i64, s: string }
fn main() -> i32 {
    let p = mem.alloc(8)
    let q = mem.alloc(true)
    let n: u64 = mem.size_of<i64>()
    let z = mem.size_of()
    let h = mem.hash<K>(&K { a: 1, s: String.from("x") })
    let h2 = mem.hash<P>(&P { a: 1, f: 2.0 })
    let e = mem.equal<i64>(&1, &2)
    let l = mem.str_len("abc")
    let bad = mem.str_len(3)
    let nope = mem.frobnicate(1)
    let few = mem.free()
    unsafe {
        let t = mem.cast<i64>(p)
        mem.write(t, 0, 42)
        let r = mem.read<i64>(t, 0)
        let a = mem.addr<i64>(t, 1)
        let u = mem.cast(p)
        let v = mem.read(t, 0)
        let w = mem.str_from_raw(mem.str_ptr("ab"), 2)
        let x = mem.string_from_raw(mem.str_ptr("ab"), true)
        mem.free(5)
        let nul = mem.is_null(t)
        let g = mem.realloc(p, 16)
    }
    return 0
}
"#,
    ),
    (
        "typed_dyn.nx",
        r#"interface Shape {
    fn area(&self) -> i64
    fn grow(&mut self, by: i64)
    fn make() -> Self
    fn same(&self, o: &Self) -> bool
}
interface Other {
    fn x(&self) -> i64
}
struct Sq { s: i64 }
struct No { n: i64 }
impl Shape for Sq {
    fn area(&self) -> i64 { return self.s * self.s }
    fn grow(&mut self, by: i64) { self.s = self.s + by }
    fn make() -> Self { return Sq { s: 1 } }
    fn same(&self, o: &Sq) -> bool { return self.s == o.s }
}
fn total(a: &dyn Shape) -> i64 {
    return a.area()
}
fn main() -> i32 {
    let mut q = Sq { s: 2 }
    let n = No { n: 1 }
    let a = total(&q)
    let b = total(&n)
    let r: &dyn Shape = &q
    let x = r.area()
    r.grow(1)
    let y = r.missing()
    let z = r.same(&q)
    let w = r.area(3)
    let m: &mut dyn Shape = &q
    let o: &dyn Other = &q
    return 0
}
"#,
    ),
    (
        "typed_plages.nx",
        r#"fn f(n: i64, c: char, b: &u8) -> i64 {
    match c {
        'é'..='ü' => { return 1 }
        'ü'..'é' => { return 2 }
        _ => { return 0 }
    }
    match n {
        1_000..=999 => { return 5 }
        -0..=0 => { return 6 }
        0..-0 => { return 7 }
        _ => { return 8 }
    }
    match b {
        1..3 => { return 9 }
        _ => { return 0 }
    }
    match Some(n) {
        Some(1..3) => { return 1 }
        Some(-1) => { return 2 }
        Some('a'..'c') => { return 2 }
        _ => { return 0 }
    }
}
"#,
    ),
];

#[test]
fn typed_nova_identique_au_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    for (nom, texte) in TYPED_CAS {
        cas.push((nom.trim_end_matches(".nx"), texte));
    }
    comparer("typed", &cas, true);
}

/// Analyse de possession (`nova owned`, `selfhost/ownership.nx`) : résumés
/// d'origine d'appel, sites de destruction et diagnostics d'ownership.
/// Comparée comme les autres étapes sur `std/`, `examples/`, `selfhost/`,
/// les extraits des tests Rust (dont tout le corpus négatif de
/// `ownership.rs`) et ces cas : déplacements et états fusionnés, emprunts
/// et porteurs (NLL), réemprunt implicite, durées de vie de retour,
/// conteneurs de références, `match` (porteur du sujet, gardes) et `try`.
const OWNED_CAS: &[(&str, &str)] = &[
    (
        "owned_deplacements",
        r#"struct R {
    s: string,
}

fn prendre(r: R) -> i64 {
    return 1
}

fn main() -> i32 {
    let a = R { s: String.from("x") }
    let b = a
    let c = a
    let mut d = R { s: String.from("y") }
    if true {
        let e = prendre(d)
    }
    let f = d
    let mut g = R { s: String.from("z") }
    while false {
        let h = prendre(g)
    }
    g = R { s: String.from("w") }
    let i = g.s
    return 0
}
"#,
    ),
    (
        "owned_emprunts",
        r#"use std::collections::vec::Vec;

struct Boite<'a> {
    r: &'a i64,
}

fn premier<'a>(a: &'a i64, b: &i64) -> &'a i64 {
    return a
}

fn mauvais<'a>(a: &'a i64, b: &i64) -> &'a i64 {
    return b
}

fn sans_duree(a: &i64, b: &i64) -> &i64 {
    return a
}

fn ajouter(v: &mut Vec<i64>, x: i64) {
    v.push(x)
}

fn main() -> i32 {
    let mut x: i64 = 1
    let r = &x
    x = 2
    let mut y: i64 = 3
    let m = &mut y
    let n = &y
    *m = 4
    let mut v: Vec<usize> = Vec::new()
    v.push(v.len())
    let mut u: Vec<i64> = Vec::new()
    let w = &mut u
    ajouter(w, 5)
    ajouter(w, 6)
    let mut refs: Vec<&i64> = Vec::new()
    let z: i64 = 7
    refs.push(&z)
    let b = Boite { r: &z }
    let p = premier(&x, &y)
    print(*p, *b.r)
    return 0
}
"#,
    ),
    (
        "owned_match",
        r#"use std::collections::hash_map::HashMap;

enum Forme {
    Cercle(string),
    Carre(i64),
}

fn nom(f: &Forme) -> i64 {
    match f {
        Forme::Cercle(s) => { return 1 },
        Forme::Carre(n) => { return *n },
    }
    return 0
}

fn main() -> i32 {
    let f = Forme::Cercle(String.from("c"))
    match f {
        Forme::Cercle(s) if s == "c" => { print(s) },
        Forme::Cercle(s) => { print(s) },
        Forme::Carre(n) => { print(n) },
    }
    let g = Forme::Carre(2)
    let mut m: HashMap<i64, i64> = HashMap::new()
    match m.get_mut(&1) {
        Some(c) => { *c = 3 },
        None => {
            let ignored = m.insert(1, 2)
        },
    }
    let o: Option<string> = Some(String.from("o"))
    match o {
        Some(t) if prendre(t) => { print(1) },
        _ => { print(2) },
    }
    try {
        raise 1
    }
    except i64 as e {
        print(e)
    }
    return 0
}

fn prendre(t: string) -> bool {
    return true
}
"#,
    ),
    (
        "owned_champs_disjoints",
        r#"struct Dedans {
    n: i64,
    m: i64,
}

struct Pilote {
    total: i64,
}

impl Pilote {
    fn ajoute(&mut self, k: i64) {
        self.total = self.total + k
    }

    fn lit(&self) -> i64 {
        return self.total
    }
}

struct Paire {
    a: Dedans,
    b: Dedans,
    c: Pilote,
    d: Pilote,
    t: [i64; 4],
}

fn neuve() -> Paire {
    return Paire { a: Dedans { n: 1, m: 2 }, b: Dedans { n: 3, m: 4 }, c: Pilote { total: 0 }, d: Pilote { total: 0 }, t: [0, 0, 0, 0] }
}

fn somme(x: &mut Dedans, y: &mut Dedans) -> i64 {
    x.n = y.n + 1
    return x.n
}

fn locaux() -> i64 {
    let mut p = neuve()
    let x = &mut p.a
    let y = &mut p.b
    x.n = 10
    y.n = 20
    return p.a.n + p.b.n
}

fn sous_champs(p: &mut Paire) -> i64 {
    let x = &mut p.a.n
    let y = &mut p.a.m
    let z = &mut p.b
    *x = 1
    *y = 2
    z.n = 3
    return p.b.n
}

fn lecture_ecriture(p: &mut Paire) -> i64 {
    let r = &mut p.a
    let lu = p.b.n
    p.b.m = 9
    r.n = lu
    return p.b.m
}

fn methodes(p: &mut Paire) -> i64 {
    let r = &mut p.c
    p.d.ajoute(4)
    r.ajoute(5)
    return p.d.lit() + r.lit()
}

fn arguments(p: &mut Paire) -> i64 {
    return somme(&mut p.a, &mut p.b)
}

fn partage(p: &mut Paire) -> i64 {
    let r = &p.a
    p.b.n = 7
    p.d.ajoute(1)
    return r.n + p.b.n
}

fn main() -> i32 {
    return 0
}
"#,
    ),
    (
        "owned_champs_recouverts",
        r#"struct Dedans {
    n: i64,
    m: i64,
}

struct Pilote {
    total: i64,
}

impl Pilote {
    fn ajoute(&mut self, k: i64) {
        self.total = self.total + k
    }

    fn lit(&self) -> i64 {
        return self.total
    }
}

struct Paire {
    a: Dedans,
    b: Dedans,
    c: Pilote,
    d: Pilote,
    t: [i64; 4],
}

fn neuve() -> Paire {
    return Paire { a: Dedans { n: 1, m: 2 }, b: Dedans { n: 3, m: 4 }, c: Pilote { total: 0 }, d: Pilote { total: 0 }, t: [0, 0, 0, 0] }
}

fn somme(x: &mut Dedans, y: &mut Dedans) -> i64 {
    x.n = y.n + 1
    return x.n
}

fn deux_fois() -> i64 {
    let mut p = neuve()
    let x = &mut p.a
    let y = &mut p.a
    x.n = 1
    y.n = 2
    return 0
}

fn partage_pendant_mutable() -> i64 {
    let mut p = neuve()
    let x = &mut p.a
    let y = &p.a
    x.n = 5
    return y.n
}

fn liaison_entiere() -> i64 {
    let mut p = neuve()
    let x = &mut p.a
    let y = &p
    x.n = 5
    return y.b.n
}

fn liaison_entiere_d_abord() -> i64 {
    let mut p = neuve()
    let y = &p
    let x = &mut p.a
    x.n = 5
    return y.b.n
}

fn sous_champ_puis_champ() -> i64 {
    let mut p = neuve()
    let x = &mut p.a.n
    let y = &mut p.a
    *x = 5
    y.m = 1
    return 0
}

fn ecriture_du_champ_emprunte() -> i64 {
    let mut p = neuve()
    let x = &mut p.a
    p.a.n = 9
    x.m = 5
    return 0
}

fn ecriture_du_champ_entier() -> i64 {
    let mut p = neuve()
    let x = &mut p.a.n
    p.a = Dedans { n: 0, m: 0 }
    *x = 5
    return 0
}

fn ecriture_de_la_liaison() -> i64 {
    let mut p = neuve()
    let x = &mut p.a
    p = neuve()
    x.n = 5
    return 0
}

fn methode_du_champ_emprunte() -> i64 {
    let mut p = neuve()
    let r = &mut p.c
    p.c.ajoute(4)
    r.ajoute(5)
    return 0
}

fn indice() -> i64 {
    let mut p = neuve()
    let x = &mut p.t[0]
    let y = &p.t[1]
    *x = 5
    return *y
}

fn par_reference_partagee(p: &Paire) -> i64 {
    let x = &mut p.a
    x.n = 1
    return 0
}

fn la_reference_elle_meme(p: &mut Paire) -> i64 {
    let x = &mut p
    return 0
}

fn main() -> i32 {
    return 0
}
"#,
    ),
    (
        "owned_arguments_liberes",
        r#"struct Cellule {
    n: i64,
}

struct Couple {
    a: Cellule,
    b: Cellule,
}

impl Couple {
    fn somme(&self, autre: &Couple) -> i64 {
        return self.a.n + autre.a.n
    }
}

fn cumule(p: &mut Couple) -> i64 {
    p.a.n = p.a.n + 1
    return p.a.n + p.b.n
}

fn lit(p: &Couple) -> i64 {
    return p.a.n
}

fn cellule(c: &mut Cellule) -> i64 {
    c.n = c.n + 1
    return c.n
}

fn deux(x: &mut Couple, y: &Couple) -> i64 {
    return x.a.n + y.a.n
}

fn deux_mut(x: &mut Couple, y: &mut Couple) -> i64 {
    return x.a.n + y.a.n
}

fn garde<'a>(p: &'a mut Couple) -> &'a mut Cellule {
    return &mut p.a
}

fn neuf() -> Couple {
    return Couple { a: Cellule { n: 1 }, b: Cellule { n: 2 } }
}

fn libere() -> i64 {
    let mut p = neuf()
    let mut q = neuf()
    print(cumule(&mut p), p.b.n)
    let x = cumule(&mut p) + lit(&p)
    let y = lit(&p) + cumule(&mut p)
    let z = q.somme(&p) + cumule(&mut p) + q.somme(&p)
    let w = cellule(&mut p.a) + p.a.n
    let v = cumule((&mut p)) + lit(&p)
    return x + y + z + w + v
}

fn main() -> i32 {
    return 0
}
"#,
    ),
    (
        "owned_arguments_gardes",
        r#"struct Cellule {
    n: i64,
}

struct Couple {
    a: Cellule,
    b: Cellule,
}

impl Couple {
    fn somme(&self, autre: &Couple) -> i64 {
        return self.a.n + autre.a.n
    }
}

fn cumule(p: &mut Couple) -> i64 {
    p.a.n = p.a.n + 1
    return p.a.n + p.b.n
}

fn lit(p: &Couple) -> i64 {
    return p.a.n
}

fn cellule(c: &mut Cellule) -> i64 {
    c.n = c.n + 1
    return c.n
}

fn deux(x: &mut Couple, y: &Couple) -> i64 {
    return x.a.n + y.a.n
}

fn deux_mut(x: &mut Couple, y: &mut Couple) -> i64 {
    return x.a.n + y.a.n
}

fn garde<'a>(p: &'a mut Couple) -> &'a mut Cellule {
    return &mut p.a
}

fn neuf() -> Couple {
    return Couple { a: Cellule { n: 1 }, b: Cellule { n: 2 } }
}

fn r1() -> i64 {
    let mut p = neuf()
    return deux(&mut p, &p)
}

fn r2() -> i64 {
    let mut p = neuf()
    return cumule(&mut p) + deux_mut(&mut p, &mut p)
}

fn r3() -> i64 {
    let mut p = neuf()
    let r = garde(&mut p)
    let k = lit(&p)
    r.n = 3
    return k
}

fn r4() -> i64 {
    let mut p = neuf()
    let r = &mut p.a
    let k = cellule(&mut p.a)
    r.n = 1
    return k
}

fn main() -> i32 {
    return 0
}
"#,
    ),
    (
        "owned_references_reaffectees",
        r#"struct Noeud {
    val: i64,
    fin: bool,
}

impl Noeud {
    fn choisit<'a>(&'a self, autre: &'a Noeud) -> Option<&'a Noeud> {
        if self.fin {
            return None
        }
        return Some(autre)
    }

    fn lit<'a>(&'a self) -> &'a i64 {
        return &self.val
    }

    fn avance<'a>(&'a mut self) -> &'a mut Noeud {
        return self
    }
}

fn parcours(a: &Noeud, b: &Noeud) -> i64 {
    let mut node = a
    let mut total: i64 = 0
    while true {
        total += node.val
        match node.choisit(b) {
            Some(next) => { node = next },
            None => { break },
        }
    }
    return total
}

fn prete(a: &Noeud, b: &Noeud) -> i64 {
    let mut cur = a
    let r = cur.lit()
    cur = b
    return *r + cur.val
}

fn curseur(a: &mut Noeud) -> i64 {
    let mut cur = a
    let mut i: i64 = 0
    while i < 3 {
        cur = cur.avance()
        cur.val = cur.val + 1
        i += 1
    }
    return cur.val
}

fn main() -> i32 {
    return 0
}
"#,
    ),
    (
        "owned_references_reaffectees_refusees",
        r#"struct Noeud {
    val: i64,
    fin: bool,
}

impl Noeud {
    fn choisit<'a>(&'a self, autre: &'a Noeud) -> Option<&'a Noeud> {
        if self.fin {
            return None
        }
        return Some(autre)
    }

    fn lit<'a>(&'a self) -> &'a i64 {
        return &self.val
    }

    fn avance<'a>(&'a mut self) -> &'a mut Noeud {
        return self
    }
}

fn k1(p: &mut Noeud) -> i64 {
    let r = p.lit()
    *p = Noeud { val: 9, fin: true }
    return *r
}

fn k2(p: &mut Noeud) -> i64 {
    let r = p.lit()
    p.val = 5
    return *r
}

fn k3(a: &Noeud, b: &Noeud) -> i64 {
    let mut cur = a
    let r = &cur
    cur = b
    return (*r).val
}

fn k4() -> i64 {
    let mut n = Noeud { val: 1, fin: false }
    let r = n.lit()
    n = Noeud { val: 2, fin: false }
    return *r
}

fn main() -> i32 {
    return 0
}
"#,
    ),
];

#[test]
fn owned_nova_identique_au_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.extend_from_slice(OWNED_CAS);
    comparer("owned", &cas, true);
}

/// Cas propres au MIR : boucles (`for` désucré, `break`/`continue`), drop
/// flags, temporaires des builtins emprunteurs, résultats ignorés, `panic`,
/// motifs en cascade (gardes, structures, imbriqués, plages, sujet emprunté)
/// et `try` imbriqués.
const MIR_CAS: &[(&str, &str)] = &[
    (
        "mir_variantes_nues_apres_point_d_interrogation",
        r#"enum Step {
    Row,
    Done,
}

fn mk(n: i64) -> Result<Step, i32> {
    if n == 0 { return Ok(Step::Row) }
    return Ok(Step::Done)
}

fn lire(n: i64) -> Result<i64, i32> {
    match mk(n)? {
        Row => { return Ok(10) }
        Done => { return Ok(20) }
    }
}

fn main() -> i32 {
    match lire(1) {
        Ok(v) => { return 0 }
        Err(e) => { return 1 }
    }
}
"#,
    ),
    (
        "mir_boucles",
        r#"struct R {
    s: string,
}

fn donner(n: i64) -> R {
    return R { s: String.from("x") }
}

fn prendre(r: R) -> i64 {
    return 1
}

fn texte() -> string {
    return String.from("t")
}

fn main() -> i32 {
    let mut total: i64 = 0
    let debut: i64 = 0
    let fin: i64 = 10
    for i in debut..fin {
        if i == 3 {
            continue
        }
        if i == 8 {
            break
        }
        total += i
        total *= 2
    }
    let mut r = donner(1)
    let mut k: i64 = 0
    while k < 3 {
        if k == 1 {
            let x = prendre(r)
            r = donner(2)
        }
        k = k + 1
    }
    let mut maybe = donner(3)
    if total > 5 {
        let y = prendre(maybe)
    }
    print(texte(), donner(4).s)
    donner(5)
    unsafe {
        let z: i64 = 4
    }
    if total < 0 {
        panic("négatif")
    }
    return 0
}
"#,
    ),
    (
        "mir_motifs",
        r#"enum Forme {
    Rond(string, i64),
    Carre(i64),
    Vide,
}

struct Point {
    x: i64,
    nom: string,
}

enum Arbre {
    Feuille(i64),
    Noeud(Option<string>, Forme),
}

fn aire(f: &Forme) -> i64 {
    match f {
        Forme::Rond(n, r) => {
            return *r
        }
        Forme::Carre(c) if *c > 2 => {
            return *c
        }
        _ => {
            return 0
        }
    }
}

fn nom(p: Point) -> string {
    match p {
        Point { x: 0, nom } => {
            return nom
        }
        Point { x, nom } => {
            return nom
        }
    }
}

fn profond(a: Arbre) -> i64 {
    match a {
        Arbre::Noeud(Some(s), Forme::Rond(t, 3)) => {
            return 1
        }
        Arbre::Noeud(None, f) => {
            return 2
        }
        Arbre::Feuille(n) if n > 1 => {
            return n
        }
        Arbre::Feuille(1..=9) => {
            return 9
        }
        _ => {
            return 0
        }
    }
}

fn simple(o: Option<i64>) -> i64 {
    match o {
        Some(v) => {
            return v
        }
        None => {
            return 0
        }
    }
}

fn main() -> i32 {
    let f = Forme::Rond(String.from("r"), 2)
    let a = aire(&f)
    let b = nom(Point { x: 1, nom: String.from("p") })
    let c = profond(Arbre::Feuille(3))
    match f {
        Forme::Rond(n, _) => print(n)
        Forme::Carre(_) => print("c")
        Vide => print("v")
    }
    return 0
}
"#,
    ),
    (
        "mir_exceptions",
        r#"struct R {
    s: string,
}

fn prendre(r: R) -> i64 {
    return 1
}

fn risque(n: i64) -> i64 {
    if n > 2 {
        raise n
    }
    return n
}

fn main() -> i32 {
    let r = R { s: String.from("a") }
    try {
        let x = risque(3)
        let y = prendre(r)
        try {
            raise 5
        }
        except i64 as e {
            print(e)
        }
    }
    except i64 as e {
        print(e)
    }
    except {
        print("autre")
    }
    return 0
}
"#,
    ),
];

/// HIR et MIR (`selfhost/hir.nx`, `selfhost/mir.nx`) contre `nova mir`.
#[test]
fn mir_nova_identique_au_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.extend_from_slice(OWNED_CAS);
    cas.extend_from_slice(MIR_CAS);
    comparer("mir", &cas, true);
}

/// Cas propres au codegen : conversions `try_as` de toutes les familles
/// (128 bits compris), futures `async` avec et sans résultat, erreur de
/// codegen.
const IR_CAS: &[(&str, &str)] = &[
    (
        "ir_try_as",
        r#"fn main() -> i32 {
    let a: i64 = 300
    let b: u8 = 7
    let c: f64 = 2.5
    let d: f32 = 1.0
    let e: i128 = 5
    let r1 = try_as<u8>(a)
    let r2 = try_as<i8>(b)
    let r3 = try_as<u64>(a)
    let r4 = try_as<f32>(a)
    let r5 = try_as<i32>(c)
    let r6 = try_as<u128>(c)
    let r7 = try_as<f32>(c)
    let r8 = try_as<f64>(d)
    let r9 = try_as<u64>(e)
    let r10 = try_as<i64>(e)
    let r11 = try_as<f64>(e)
    let r12 = try_as<u16>(c)
    return 0
}
"#,
    ),
    (
        "ir_async",
        r#"struct Boite {
    n: i64,
}

impl Boite {
    fn drop(&mut self) {
        print(self.n)
    }
}

async fn valeur(b: Boite, x: i64) -> string {
    return String.from("v")
}

async fn rien(t: string) {
    print(t)
}

fn main() -> i32 {
    let f = valeur(Boite { n: 1 }, 2)
    let s = block_on(f)
    block_on(rien(s))
    return 0
}
"#,
    ),
    (
        "ir_async_destructions",
        r#"struct Boite {
    n: i64,
}

impl Boite {
    fn drop(&mut self) {
        print("drop", self.n)
    }
}

async fn fabrique(x: i64) -> Boite {
    return Boite { n: x }
}

async fn echoue(b: Boite) -> Boite {
    if b.n > 0 {
        raise 3
    }
    return Boite { n: 0 }
}

fn main() -> i32 {
    let b = block_on(fabrique(7))
    print("lu", b.n)
    let f = fabrique(8)
    let g = echoue(Boite { n: 9 })
    try {
        let h = block_on(echoue(Boite { n: 10 }))
    }
    except {
        print("exception")
    }
    return 0
}
"#,
    ),
];

#[test]
fn ir_nova_identique_au_rust() {
    let mut cas: Vec<(&str, &str)> = CAS_D_ERREUR.to_vec();
    cas.extend_from_slice(OWNED_CAS);
    cas.extend_from_slice(MIR_CAS);
    cas.extend_from_slice(IR_CAS);
    comparer("ir", &cas, true);
}

/// Amorçage (docs/auto-hebergement.md, étape 6) : le compilateur NOVA,
/// compilé par le compilateur Rust (génération 1), se compile lui-même
/// (génération 2) ; les deux binaires doivent être identiques à l'octet près,
/// ce qui fait de la génération 2 un point fixe. La génération 1 construit
/// aussi un programme qui lie un compagnon C, la libm (`@link`) et le runtime,
/// et rend les diagnostics d'un programme invalide.
#[test]
fn amorcage_point_fixe() {
    let racine = racine();
    let bac = Bac::nouveau();
    let generation1 = construire(&racine, &bac);
    let nova_build = |compilateur: &Path, source: &Path, sortie: &Path| {
        Command::new(compilateur)
            .current_dir(&racine)
            .env("NOVA_STDLIB", racine.join("std"))
            .arg("build")
            .arg(source)
            .arg(sortie)
            .output()
            .expect("lancement du compilateur NOVA")
    };

    let generation2 = bac.0.join("generation2");
    let build = nova_build(&generation1, &racine.join("selfhost/main.nx"), &generation2);
    assert!(
        build.status.success(),
        "la génération 1 doit compiler selfhost/main.nx :\n{}{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let un = fs::read(&generation1).expect("lecture de la génération 1");
    let deux = fs::read(&generation2).expect("lecture de la génération 2");
    assert!(un == deux, "les générations 1 et 2 diffèrent");
    let restes: Vec<_> = fs::read_dir(&bac.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|nom| nom.ends_with(".nova.d"))
        .collect();
    assert!(restes.is_empty(), "intermédiaires laissés : {restes:?}");

    // programme avec compagnon C, libm et `async` (runtime `std/mod.c`)
    let projet = bac.0.join("projet");
    fs::create_dir_all(&projet).unwrap();
    fs::write(
        projet.join("main.nx"),
        "use std::math;\n\n@extern(\"C\")\nfn compagnon_c() -> i32\n\nasync fn sept() -> i64 {\n    return 7\n}\n\nasync fn principal() -> i64 {\n    let v = await sept()\n    return v\n}\n\nfn main() -> i32 {\n    let mut c: i32 = 0\n    unsafe { c = compagnon_c() }\n    let r = block_on(principal())\n    print(c, r, math::sqrt(16.0))\n    return 0\n}\n",
    )
    .unwrap();
    fs::write(
        projet.join("main.c"),
        "int compagnon_c(void) { return 5; }\n",
    )
    .unwrap();
    let programme = bac.0.join("programme");
    let build = nova_build(&generation1, &projet.join("main.nx"), &programme);
    assert!(
        build.status.success(),
        "construction du programme :\n{}{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&programme)
        .output()
        .expect("exécution du programme");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "5 7 4 \n");

    // programme invalide : diagnostics et code 1, aucun binaire
    fs::write(
        projet.join("faux.nx"),
        "fn main() -> i32 {\n    return true\n}\n",
    )
    .unwrap();
    let faux = bac.0.join("faux");
    let build = nova_build(&generation1, &projet.join("faux.nx"), &faux);
    assert_eq!(build.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&build.stdout).contains("faux.nx"));
    assert!(!faux.exists());
}
