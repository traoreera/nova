//! Auto-hébergement (`docs/auto-hebergement.md`) : le lexer, le parseur et la
//! table des symboles écrits en NOVA (`selfhost/lexer.nx`, `parser.nx`,
//! `resolve.nx`) doivent produire exactement les mêmes tokens, le même AST,
//! la même table et les mêmes diagnostics que `lexer.rs`, `parser.rs` et
//! `resolve::collect`.
//!
//! Le programme `selfhost/main.nx` est compilé par le vrai binaire `nova`,
//! puis exécuté (`tokens`, `ast` ou `resolve`) sur chaque fichier `.nx` de `std/`,
//! `examples/` et `selfhost/`, sur chaque source `r#"…"#` des tests Rust du
//! dépôt (programmes acceptés et rejetés : le corpus du parseur, les cas de
//! typage et d'ownership…) et sur des sources d'erreur écrites ici. Sa sortie
//! est comparée octet pour octet à celle de `nova tokens` / `nova ast` / `nova
//! resolve`, qui impriment le résultat Rust dans le même format.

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
    let nova = env!("CARGO_BIN_EXE_nova");
    let racine = racine();
    let bac = Bac::nouveau();
    let executable = construire(&racine, &bac);

    let mut sources = Vec::new();
    for dir in ["std", "examples", "selfhost"] {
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

    let sortie = bac.0.join("sortie.txt");
    let mut differences = Vec::new();
    for source in &sources {
        let reference = Command::new(nova)
            .arg(mode)
            .arg(source)
            .output()
            .expect("lancement de la référence Rust");
        assert!(reference.status.success(), "nova {mode} {source:?}");
        let _ = fs::remove_file(&sortie);
        let execution = Command::new(&executable)
            .arg(mode)
            .arg(source)
            .arg(&sortie)
            .output()
            .expect("lancement de selfhost");
        assert!(
            execution.status.success(),
            "selfhost {mode} sur {source:?} : {:?}\n{}",
            execution.status,
            String::from_utf8_lossy(&execution.stderr)
        );
        let obtenu = fs::read(&sortie).expect("lecture de la sortie de selfhost");
        if obtenu != reference.stdout {
            differences.push(source.display().to_string());
        }
    }
    assert!(
        differences.is_empty(),
        "selfhost {mode} diffère de la référence Rust sur : {differences:#?}"
    );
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
