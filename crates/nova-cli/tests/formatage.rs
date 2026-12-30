//! Mise en forme de texte (`format` et `std::fmt`, nova.md §23.48).

mod support;

const FORMATS: &str = r####"
use std::collections::vec::Vec;
use std::fmt::Display;
use std::fmt::Debug;
use std::fmt::Formatter;

struct Point {
    x: i64,
    y: i64,
}

impl Display for Point {
    fn fmt(&self, f: &mut Formatter) {
        f.write_str("(")
        f.write(&self.x)
        f.write_str(", ")
        f.write(&self.y)
        f.write_str(")")
    }
}

impl Debug for Point {
    fn debug(&self, f: &mut Formatter) {
        f.write_str("Point { x: ")
        f.write_debug(&self.x)
        f.write_str(", y: ")
        f.write_debug(&self.y)
        f.write_str(" }")
    }
}

fn entoure<T: Display>(valeur: &T) -> string {
    return format("<{}>", valeur)
}

fn etiquette(nom: &str, n: &i64, texte: &string) -> string {
    return format("{nom}={n}/{texte}")
}

fn eq(failures: &mut i64, obtenu: string, attendu: &str, quoi: &str) {
    let ok: bool = obtenu == attendu
    if !ok {
        print("obtenu :", obtenu)
    }
    check(failures, ok, quoi)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let petit: i64 = 42
    let negatif: i64 = -7
    let minimum: i64 = -9223372036854775807 - 1
    let maximum: u64 = 18446744073709551615
    let zero: i64 = 0
    eq(&mut failures, format("{} {} {} {}", petit, negatif, zero, 5), "42 -7 0 5", "entiers")
    eq(&mut failures, format("{}", minimum), "-9223372036854775808", "i64 minimal")
    eq(&mut failures, format("{}", maximum), "18446744073709551615", "u64 maximal")
    eq(&mut failures, format("[{:5}] [{:<5}] [{:^5}] [{:>5}]", petit, petit, petit, petit), "[   42] [42   ] [ 42  ] [   42]", "largeur et alignement")
    eq(&mut failures, format("[{:05}] [{:+}] [{:+05}] [{:05}]", petit, petit, petit, negatif), "[00042] [+42] [+0042] [-0007]", "zéros et signe")
    eq(&mut failures, format("[{:*>6}] [{:-<6}] [{:_^7}]", petit, petit, petit), "[****42] [42----] [__42___]", "remplissage")
    eq(&mut failures, format("{:x} {:X} {:o} {:b} {:#x} {:#b} {:#o}", 255, 255, 8, 5, 255, 5, 8), "ff FF 10 101 0xff 0b101 0o10", "bases")
    eq(&mut failures, format("{:#010b} {:#06x} {:08b}", 5, 255, 5), "0b00000101 0x00ff 00000101", "bases avec zéros")
    let negatif32: i32 = -1
    let negatif8: i8 = -1
    let negatif16: i16 = -2
    eq(&mut failures, format("{:x} {:b} {:x} {:o}", negatif32, negatif8, negatif16, negatif8), "ffffffff 11111111 fffe 377", "complément à deux")
    let grand: u32 = 3735928559
    eq(&mut failures, format("{:X} {:x}", grand, minimum), "DEADBEEF 8000000000000000", "hexadécimal large")

    let pi: f64 = 3.14159
    let un: f64 = 1.0
    let petit_flottant: f64 = 0.1
    eq(&mut failures, format("{} {} {}", pi, un, petit_flottant), "3.14159 1 0.1", "flottants")
    eq(&mut failures, format("{:.2} {:8.3}| {:<8.1}| {:+.1} {:.0}", pi, pi, pi, pi, 2.5), "3.14    3.142| 3.1     | +3.1 2", "précision")
    eq(&mut failures, format("{:e} {:E} {:.1e} {:e}", 1234.5, 1234.5, 1234.5, 0.00012), "1.2345e3 1.2345E3 1.2e3 1.2e-4", "notation scientifique")
    eq(&mut failures, format("{:?} {:?} {:?}", 1.0, 0.5, pi), "1.0 0.5 3.14159", "flottants en Debug")
    let enorme: f64 = 1e308
    let infini: f64 = enorme * 10.0
    let moins: f64 = 0.0 - infini
    eq(&mut failures, format("{} {} {}", infini, moins, infini - infini), "inf -inf NaN", "infinis et NaN")
    eq(&mut failures, format("{:08.2}", negatif), "-0000007", "zéros sur un entier avec précision ignorée")

    let nom: string = String.from("Eve")
    let accent: string = String.from("é")
    eq(&mut failures, format("[{:>6}] [{:<6}] [{:^6}] [{:.2}] [{:*^9}]", nom, nom, nom, "hello", "mid"), "[   Eve] [Eve   ] [ Eve  ] [he] [***mid***]", "textes")
    eq(&mut failures, format("[{:>4}] [{:4}]", accent, accent), "[   é] [é   ]", "largeur en caractères")
    eq(&mut failures, format("{:?} {:?}", nom, "a\"b\n\\"), "\"Eve\" \"a\\\"b\\n\\\\\"", "texte entre guillemets")
    eq(&mut failures, format("{} {:?} {:?} {:?}", 'é', 'x', '\n', '\''), "é 'x' '\\n' '\\''", "caractères")
    eq(&mut failures, format("{} {} [{:>6}]", true, false, true), "true false [  true]", "booléens")

    let quelque: Option<i64> = Some(5)
    let rien: Option<i64> = None
    let mut liste: Vec<i64> = Vec::new()
    liste.push(1)
    liste.push(2)
    liste.push(3)
    let vide: Vec<string> = Vec::new()
    let bon: Result<i64, string> = Ok(1)
    let mauvais: Result<i64, string> = Err(String.from("non"))
    eq(&mut failures, format("{:?} {:?} {:?} {:?}", quelque, rien, liste, vide), "Some(5) None [1, 2, 3] []", "Option et Vec")
    eq(&mut failures, format("{:?} {:?}", bon, mauvais), "Ok(1) Err(\"non\")", "Result")
    let suite: Vec<Option<i64>> = Vec::new()
    eq(&mut failures, format("{:?}", suite), "[]", "conteneurs imbriqués vides")

    eq(&mut failures, format("{{}} {{{}}} }}{{", petit), "{} {42} }{", "accolades")
    eq(&mut failures, format("{1} {0} {1} {}", petit, nom), "Eve 42 Eve 42", "arguments positionnels")
    eq(&mut failures, format("{petit} {nom:>5} {pi:.1}"), "42   Eve 3.1", "variables capturées")
    eq(&mut failures, format("sans pièce"), "sans pièce", "texte seul")
    eq(&mut failures, format(""), "", "texte vide")

    let point: Point = Point { x: 3, y: -4 }
    eq(&mut failures, format("{} {:?}", point, point), "(3, -4) Point { x: 3, y: -4 }", "types du programme")
    eq(&mut failures, entoure(&point), "<(3, -4)>", "paramètre générique")
    eq(&mut failures, entoure(&petit), "<42>", "générique sur i64")
    eq(&mut failures, etiquette("clé", &petit, &nom), "clé=42/Eve", "références et variables capturées")
    eq(&mut failures, format("{}-{}", petit * 2, 1 + 2), "84-3", "expressions")
    return finish(failures)
}
"####;

#[test]
fn formats() {
    support::verifier("formatage_formats", FORMATS);
}

/// Programme minimal qui ne compile pas : `nova check` doit citer `attendu`.
fn refuse(nom: &str, corps: &str, attendu: &str) {
    let bac = support::Bac::nouveau(nom);
    let fichier = bac.0.join("main.nx");
    std::fs::write(
        &fichier,
        format!("fn f(x: i64, nom: string) -> string {{\n    return {corps}\n}}\n"),
    )
    .expect("écriture de la source");
    let sortie = std::process::Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&fichier)
        .output()
        .expect("lancement de nova check");
    let erreurs = String::from_utf8_lossy(&sortie.stderr).to_string();
    assert!(!sortie.status.success(), "{corps} devrait être refusé");
    assert!(
        erreurs.contains(attendu),
        "{corps} : « {attendu} » attendu, reçu :\n{erreurs}"
    );
}

#[test]
fn chaine_de_format_invalide_est_refusee() {
    refuse(
        "format_ouvrante",
        r#"format("{} {", x)"#,
        "accolade ouvrante '{' non fermée",
    );
    refuse(
        "format_fermante",
        r#"format("fin}", x)"#,
        "accolade fermante '}' isolée",
    );
    refuse(
        "format_absent",
        r#"format("{} {}", x)"#,
        "argument 1 absent",
    );
    refuse("format_indice", r#"format("{3}", x)"#, "argument 3 absent");
    refuse(
        "format_nom",
        r#"format("{a b}", x)"#,
        "nom d'argument invalide 'a b'",
    );
    refuse(
        "format_inutilise",
        r#"format("rien", x)"#,
        "argument 0 inutilisé",
    );
    refuse(
        "format_deux_fois",
        r#"format("{0}{0}", x + 1)"#,
        "lu plusieurs fois",
    );
}

#[test]
fn type_sans_display_est_refuse() {
    // `Compte` n'implémente ni `Display` ni `Debug`
    let bac = support::Bac::nouveau("format_sans_display");
    let fichier = bac.0.join("main.nx");
    std::fs::write(
        &fichier,
        "struct Compte { n: i64 }\n\nfn f(c: Compte) -> string {\n    return format(\"{}\", c)\n}\n",
    )
    .expect("écriture de la source");
    let sortie = std::process::Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&fichier)
        .output()
        .expect("lancement de nova check");
    let erreurs = String::from_utf8_lossy(&sortie.stderr).to_string();
    assert!(!sortie.status.success());
    assert!(
        erreurs.contains("Display") || erreurs.contains("fmt_to"),
        "{erreurs}"
    );
}
