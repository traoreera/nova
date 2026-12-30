//! `std::path` (nova.md §23.34) : manipulation lexicale de chemins POSIX et confinement des chemins relatifs.

mod support;

const MANIPULATION_DE_CHEMINS: &str = r####"
// Tests de `std::path` : cas courants et cas limites.

use std::collections::vec::Vec;
use std::encoding;
use std::path;
use std::text;
use std::text::StringBuilder;

fn show(value: Option<string>) -> string {
    match value {
        Some(s) => {
            let mut out = StringBuilder::new()
            out.push_str("Some(")
            out.push_str(&s)
            out.push_str(")")
            return out.to_string()
        },
        None => { return String.from("None") },
    }
    return String.from("?")
}

fn is(failures: &mut i64, got: string, want: &str, name: &str) {
    if got == want {
        check(failures, true, name)
    } else {
        print("  obtenu :", got, "attendu :", want)
        check(failures, false, name)
    }
}

fn is_opt(failures: &mut i64, got: Option<string>, want: &str, name: &str) {
    is(failures, show(got), want, name)
}

fn joined(parts: &Vec<string>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < parts.len() {
        if i > 0 {
            out.push_byte(124)
        }
        out.push_str(parts.get(i))
        i += 1
    }
    return out.to_string()
}

fn comps(p: &str) -> string {
    let parts: Vec<string> = path::components(p)
    return joined(&parts)
}

fn test_join(failures: &mut i64) {
    is(failures, path::join("a", "b"), "a/b", "join a b")
    is(failures, path::join("a/", "b"), "a/b", "join a/ b")
    is(failures, path::join("/", "b"), "/b", "join / b")
    is(failures, path::join("a", "/b"), "/b", "join absolu remplace")
    is(failures, path::join("", "b"), "b", "join vide b")
    is(failures, path::join("a", ""), "a", "join a vide")
    is(failures, path::join("", ""), "", "join vide vide")
    is(failures, path::join("a//", "b"), "a//b", "join garde a tel quel")
    is(failures, path::join("/srv/www", "css/site.css"), "/srv/www/css/site.css", "join serveur")
    is(failures, path::join("a", "../b"), "a/../b", "join n'interprete pas ..")
    is(failures, path::join("a", "."), "a/.", "join point")
}

fn test_absolute(failures: &mut i64) {
    check(failures, path::is_absolute("/"), "absolu /")
    check(failures, path::is_absolute("/a"), "absolu /a")
    check(failures, path::is_absolute("//a"), "absolu //a")
    check(failures, !path::is_absolute(""), "vide relatif")
    check(failures, !path::is_absolute("a/b"), "a/b relatif")
    check(failures, !path::is_absolute("./a"), "./a relatif")
}

fn test_components(failures: &mut i64) {
    is(failures, comps("/a/b/c"), "/|a|b|c", "components absolu")
    is(failures, comps("a/b"), "a|b", "components relatif")
    is(failures, comps("//a///b/"), "/|a|b", "components //a///b/")
    is(failures, comps(""), "", "components vide")
    is(failures, comps("/"), "/", "components racine")
    is(failures, comps("//"), "/", "components //")
    is(failures, comps("."), "", "components point")
    is(failures, comps("./a/./b/."), "a|b", "components points ignores")
    is(failures, comps("a/../b"), "a|..|b", "components garde ..")
    is(failures, comps(".."), "..", "components ..")
    is(failures, comps(".hidden/.a.b"), ".hidden|.a.b", "components caches")
    is(failures, comps("..."), "...", "components ...")
    check(failures, path::components("").len() == 0, "components vide len 0")
    check(failures, path::components("////").len() == 1, "components //// len 1")
}

fn test_parent(failures: &mut i64) {
    is_opt(failures, path::parent("/a/b"), "Some(/a)", "parent /a/b")
    is_opt(failures, path::parent("/a"), "Some(/)", "parent /a")
    is_opt(failures, path::parent("/"), "None", "parent /")
    is_opt(failures, path::parent("//"), "None", "parent //")
    is_opt(failures, path::parent(""), "None", "parent vide")
    is_opt(failures, path::parent("a"), "Some()", "parent a")
    is_opt(failures, path::parent("a/b"), "Some(a)", "parent a/b")
    is_opt(failures, path::parent("a/b/"), "Some(a)", "parent a/b/")
    is_opt(failures, path::parent("a/b//"), "Some(a)", "parent a/b//")
    is_opt(failures, path::parent("//a///b/"), "Some(//a)", "parent //a///b/")
    is_opt(failures, path::parent("."), "None", "parent point")
    is_opt(failures, path::parent("./a"), "Some(.)", "parent ./a")
    is_opt(failures, path::parent("a/."), "Some()", "parent a/.")
    is_opt(failures, path::parent("a/.."), "Some(a)", "parent a/..")
    is_opt(failures, path::parent(".."), "Some()", "parent ..")
    is_opt(failures, path::parent("/a/./b"), "Some(/a/.)", "parent /a/./b")
    // une boucle `parent` se termine
    let mut current: string = String.from("/a/b/c/d")
    let mut steps: i64 = 0
    let mut going = true
    while going && steps < 100 {
        match path::parent(&current) {
            Some(p) => { current = p },
            None => { going = false },
        }
        steps += 1
    }
    check(failures, steps == 5, "boucle parent : 5 etapes")
}

fn test_names(failures: &mut i64) {
    is_opt(failures, path::file_name("/a/b.txt"), "Some(b.txt)", "file_name")
    is_opt(failures, path::file_name("a/b/"), "Some(b)", "file_name barre finale")
    is_opt(failures, path::file_name("a/."), "Some(a)", "file_name a/.")
    is_opt(failures, path::file_name("/"), "None", "file_name /")
    is_opt(failures, path::file_name(""), "None", "file_name vide")
    is_opt(failures, path::file_name("a/.."), "None", "file_name a/..")
    is_opt(failures, path::file_name(".."), "None", "file_name ..")
    is_opt(failures, path::file_name("x"), "Some(x)", "file_name simple")
    is_opt(failures, path::file_name("a//b///"), "Some(b)", "file_name barres")

    is_opt(failures, path::stem("archive.tar.gz"), "Some(archive.tar)", "stem tar.gz")
    is_opt(failures, path::extension("archive.tar.gz"), "Some(gz)", "extension tar.gz")
    is_opt(failures, path::stem(".bashrc"), "Some(.bashrc)", "stem .bashrc")
    is_opt(failures, path::extension(".bashrc"), "None", "extension .bashrc")
    is_opt(failures, path::stem(".bashrc.bak"), "Some(.bashrc)", "stem .bashrc.bak")
    is_opt(failures, path::extension(".bashrc.bak"), "Some(bak)", "extension .bashrc.bak")
    is_opt(failures, path::stem("Makefile"), "Some(Makefile)", "stem Makefile")
    is_opt(failures, path::extension("Makefile"), "None", "extension Makefile")
    is_opt(failures, path::stem("foo."), "Some(foo)", "stem foo.")
    is_opt(failures, path::extension("foo."), "Some()", "extension foo.")
    is_opt(failures, path::extension("a.b/c"), "None", "extension: le point est dans le dossier")
    is_opt(failures, path::extension("/a/b.d/c.txt"), "Some(txt)", "extension du dernier composant")
    is_opt(failures, path::stem("/"), "None", "stem /")
    is_opt(failures, path::extension(""), "None", "extension vide")
    is_opt(failures, path::stem(".."), "None", "stem ..")
    is_opt(failures, path::stem("..."), "Some(..)", "stem ...")
    is_opt(failures, path::extension("..."), "Some()", "extension ...")
    is_opt(failures, path::extension("a.b.c/"), "Some(c)", "extension avec barre finale")
}

fn test_with(failures: &mut i64) {
    is(failures, path::with_extension("a/b.txt", "md"), "a/b.md", "with_extension remplace")
    is(failures, path::with_extension("a/b", "md"), "a/b.md", "with_extension ajoute")
    is(failures, path::with_extension("a/b.tar.gz", "zip"), "a/b.tar.zip", "with_extension derniere")
    is(failures, path::with_extension("a/b.txt", ""), "a/b", "with_extension retire")
    is(failures, path::with_extension(".bashrc", "bak"), ".bashrc.bak", "with_extension fichier cache")
    is(failures, path::with_extension("/", "x"), "/", "with_extension racine")
    is(failures, path::with_extension("", "x"), "", "with_extension vide")
    is(failures, path::with_extension("a/..", "x"), "a/..", "with_extension ..")
    is(failures, path::with_extension("a/b.txt/", "md"), "a/b.md", "with_extension barre finale perdue")
    is(failures, path::with_extension("/x.y", "z"), "/x.z", "with_extension absolu")
    is(failures, path::with_extension("b.", "md"), "b.md", "with_extension point final")

    is(failures, path::with_file_name("a/b.txt", "c.md"), "a/c.md", "with_file_name")
    is(failures, path::with_file_name("b", "c"), "c", "with_file_name simple")
    is(failures, path::with_file_name("/b", "c"), "/c", "with_file_name sous racine")
    is(failures, path::with_file_name("/", "c"), "/c", "with_file_name racine")
    is(failures, path::with_file_name("", "c"), "c", "with_file_name vide")
    is(failures, path::with_file_name("a/..", "c"), "a/../c", "with_file_name ..")
    is(failures, path::with_file_name("a/b/", "c"), "a/c", "with_file_name barre finale")
    is(failures, path::with_file_name("a//b", "c"), "a//c", "with_file_name garde le texte")
}

fn test_normalize(failures: &mut i64) {
    is(failures, path::normalize("/a/b/../c/./d"), "/a/c/d", "normalize general")
    is(failures, path::normalize(""), ".", "normalize vide")
    is(failures, path::normalize("/"), "/", "normalize racine")
    is(failures, path::normalize("//a///b/"), "/a/b", "normalize //a///b/")
    is(failures, path::normalize("a/../.."), "..", "normalize a/../..")
    is(failures, path::normalize("a/.."), ".", "normalize a/..")
    is(failures, path::normalize("."), ".", "normalize .")
    is(failures, path::normalize("./"), ".", "normalize ./")
    is(failures, path::normalize("./a"), "a", "normalize ./a")
    is(failures, path::normalize("../a"), "../a", "normalize ../a")
    is(failures, path::normalize("../../a/b/../../.."), "../../..", "normalize remontees")
    is(failures, path::normalize("/.."), "/", "normalize /..")
    is(failures, path::normalize("/../a"), "/a", "normalize /../a")
    is(failures, path::normalize("/a/../../b"), "/b", "normalize /a/../../b")
    is(failures, path::normalize("/a/b/c/../../.."), "/", "normalize jusqu'a la racine")
    is(failures, path::normalize("a/./b/./c/"), "a/b/c", "normalize points")
    is(failures, path::normalize("a/.../b"), "a/.../b", "normalize ... est un nom")
    is(failures, path::normalize("a/..b/c"), "a/..b/c", "normalize ..b est un nom")
    is(failures, path::normalize("..."), "...", "normalize ...")
    is(failures, path::normalize("a//..//b"), "b", "normalize a//..//b")
    is(failures, path::normalize("a/b/../../../c"), "../c", "normalize debordement relatif")
    // idempotence
    let once: string = path::normalize("a/./b/../../../x/y/../z/")
    let twice: string = path::normalize(&once)
    is(failures, once, "../x/z", "normalize 3 niveaux")
    is(failures, twice, "../x/z", "normalize idempotent")
}

fn test_prefix(failures: &mut i64) {
    check(failures, path::starts_with("/a/b", "/a"), "starts_with /a/b /a")
    check(failures, path::starts_with("/a/b", "/a/b"), "starts_with egaux")
    check(failures, !path::starts_with("/ab", "/a"), "starts_with composant entier")
    check(failures, !path::starts_with("/a", "/a/b"), "starts_with prefixe plus long")
    check(failures, path::starts_with("a/b", ""), "starts_with prefixe vide")
    check(failures, path::starts_with("/a", "/"), "starts_with racine")
    check(failures, !path::starts_with("a", "/"), "starts_with relatif/racine")
    check(failures, !path::starts_with("/a", "a"), "starts_with absolu/relatif")
    check(failures, path::starts_with("a//b/", "a/./b"), "starts_with ignore barres et points")
    check(failures, path::starts_with("", ""), "starts_with vide vide")
    check(failures, !path::starts_with("", "a"), "starts_with vide a")
    check(failures, !path::starts_with("a/../b", "b"), "starts_with ne normalise pas")
    is_opt(failures, path::strip_prefix("/a/b/c", "/a"), "Some(b/c)", "strip_prefix")
    is_opt(failures, path::strip_prefix("/a/b", "/a/b"), "Some()", "strip_prefix egaux")
    is_opt(failures, path::strip_prefix("/a/b", "/x"), "None", "strip_prefix None")
    is_opt(failures, path::strip_prefix("/ab", "/a"), "None", "strip_prefix /ab")
    is_opt(failures, path::strip_prefix("/a/b", "/"), "Some(a/b)", "strip_prefix racine")
    is_opt(failures, path::strip_prefix("/a/b", ""), "Some(/a/b)", "strip_prefix vide")
    is_opt(failures, path::strip_prefix("a/b/c/", "a"), "Some(b/c)", "strip_prefix barre finale")
    is_opt(failures, path::strip_prefix("a//b", "a/"), "Some(b)", "strip_prefix barres")
}

fn test_relative(failures: &mut i64) {
    is_opt(failures, path::relative_to("/a/b", "/a/c/d"), "Some(../c/d)", "relative_to frere")
    is_opt(failures, path::relative_to("/a", "/a/b/c"), "Some(b/c)", "relative_to descendant")
    is_opt(failures, path::relative_to("/a/b", "/a/b"), "Some(.)", "relative_to egaux")
    is_opt(failures, path::relative_to("/a/b/c", "/a"), "Some(../..)", "relative_to ancetre")
    is_opt(failures, path::relative_to("/a/b", "/x/y"), "Some(../../x/y)", "relative_to disjoint")
    is_opt(failures, path::relative_to("/", "/a"), "Some(a)", "relative_to racine")
    is_opt(failures, path::relative_to("/a", "/"), "Some(..)", "relative_to vers la racine")
    is_opt(failures, path::relative_to("a/b", "a/c"), "Some(../c)", "relative_to relatifs")
    is_opt(failures, path::relative_to("/a", "b"), "None", "relative_to melange")
    is_opt(failures, path::relative_to("a", "/b"), "None", "relative_to melange 2")
    is_opt(failures, path::relative_to("../a", "b"), "None", "relative_to base avec ..")
    is_opt(failures, path::relative_to("../a", "../b"), "Some(../b)", "relative_to meme remontee")
    is_opt(failures, path::relative_to("a/../b", "b/c"), "Some(c)", "relative_to normalise")
    is_opt(failures, path::relative_to("", ""), "Some(.)", "relative_to vides")
    is_opt(failures, path::relative_to("", "a/b"), "Some(a/b)", "relative_to base vide")
    is_opt(failures, path::relative_to("/a//b/", "/a/./b/c"), "Some(c)", "relative_to barres")
    is_opt(failures, path::relative_to("/a/b", "/a/b/../c"), "Some(../c)", "relative_to avec ..")
}

fn test_safe(failures: &mut i64) {
    check(failures, path::is_safe_relative("a/b/c.txt"), "sur : a/b/c.txt")
    check(failures, path::is_safe_relative(""), "sur : vide")
    check(failures, path::is_safe_relative("."), "sur : point")
    check(failures, path::is_safe_relative("a/../b"), "sur : a/../b")
    check(failures, path::is_safe_relative("a/.."), "sur : a/.. (reste a la base)")
    check(failures, path::is_safe_relative("a/b/../../c"), "sur : a/b/../../c")
    check(failures, path::is_safe_relative("..a"), "sur : ..a est un nom")
    check(failures, path::is_safe_relative("a/.../b"), "sur : ... est un nom")
    check(failures, path::is_safe_relative(".hidden"), "sur : fichier cache")
    check(failures, !path::is_safe_relative("/etc/passwd"), "refus : absolu")
    check(failures, !path::is_safe_relative("//etc"), "refus : //")
    check(failures, !path::is_safe_relative(".."), "refus : ..")
    check(failures, !path::is_safe_relative("../a"), "refus : ../a")
    check(failures, !path::is_safe_relative("a/../../b"), "refus : a/../../b")
    check(failures, !path::is_safe_relative("a/b/../../../c"), "refus : sort apres 3 ..")
    check(failures, !path::is_safe_relative("a/../.."), "refus : a/../..")
    check(failures, !path::is_safe_relative("./../a"), "refus : ./../a")
    check(failures, !path::is_safe_relative("a//../../x"), "refus : barres doubles")
    // octet NUL (troncature d'un chemin C)
    let mut b = StringBuilder::new()
    b.push_str("a")
    b.push_byte(0)
    b.push_str("b")
    check(failures, !path::is_safe_relative(b.as_str()), "refus : octet NUL")
}

// Cible d'une requête HTTP : on décode avant de vérifier.
fn target_is_safe(target: &str) -> bool {
    match encoding::percent_decode(target) {
        Some(decoded) => { return path::is_safe_relative(&decoded) },
        None => { return false },
    }
    return false
}

fn test_static_server(failures: &mut i64) {
    check(failures, target_is_safe("css/site.css"), "cible : css/site.css")
    check(failures, target_is_safe("a%20b/c.txt"), "cible : %20")
    check(failures, !target_is_safe("%2e%2e/etc/passwd"), "cible : %2e%2e")
    check(failures, !target_is_safe("a/%2E%2E/%2e%2E/x"), "cible : a/%2E%2E/%2e%2E")
    check(failures, !target_is_safe("%2Fetc"), "cible : %2F absolu")
    check(failures, !target_is_safe("a%00b"), "cible : %00")
    check(failures, !target_is_safe("a%zz"), "cible : % mal forme")
    // une URL se confine avec join + normalize + starts_with
    let root: &str = "/srv/www"
    let joined_in: string = path::join(root, "a/../b.txt")
    let inside: string = path::normalize(&joined_in)
    check(failures, path::starts_with(&inside, root), "confinement : a/../b.txt")
    let joined_out: string = path::join(root, "../etc/passwd")
    let outside: string = path::normalize(&joined_out)
    check(failures, !path::starts_with(&outside, root), "confinement : ../etc/passwd")
}

fn test_env(failures: &mut i64) {
    match path::home_dir() {
        Some(h) => { check(failures, mem.str_len(&h) > 0, "home_dir non vide") },
        None => { check(failures, true, "home_dir absent (permis)") },
    }
    let t: string = path::temp_dir()
    check(failures, mem.str_len(&t) > 0, "temp_dir non vide")
}

// Chemins très longs : 50 000 composants.
fn test_long(failures: &mut i64) {
    let mut b = StringBuilder::new()
    let mut i: i64 = 0
    while i < 50000 {
        b.push_str("/seg")
        b.push_str("//")
        i += 1
    }
    let long: string = b.to_string()
    let comps: Vec<string> = path::components(&long)
    check(failures, comps.len() == 50001, "long : 50001 composants")
    let normal: string = path::normalize(&long)
    check(failures, mem.str_len(&normal) == 50000 * 4, "long : normalize")
    let mut up = StringBuilder::new()
    let mut k: i64 = 0
    while k < 50000 {
        up.push_str("x/")
        k += 1
    }
    let mut k2: i64 = 0
    while k2 < 50000 {
        up.push_str("../")
        k2 += 1
    }
    let deep: string = up.to_string()
    is(failures, path::normalize(&deep), ".", "long : x/ puis ../ s'annulent")
    check(failures, path::is_safe_relative(&deep), "long : sur")
    up.push_str("..")
    let over: string = up.to_string()
    check(failures, !path::is_safe_relative(&over), "long : un .. de trop")
    check(failures, path::file_name(&long).unwrap() == "seg", "long : file_name")
    let par: string = path::parent(&long).unwrap()
    check(failures, mem.str_len(&par) > 0, "long : parent")
    let rel: string = path::relative_to("/", &long).unwrap()
    check(failures, mem.str_len(&rel) == 50000 * 4 - 1, "long : relative_to")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_join(&mut failures)
    test_absolute(&mut failures)
    test_components(&mut failures)
    test_parent(&mut failures)
    test_names(&mut failures)
    test_with(&mut failures)
    test_normalize(&mut failures)
    test_prefix(&mut failures)
    test_relative(&mut failures)
    test_safe(&mut failures)
    test_static_server(&mut failures)
    test_env(&mut failures)
    test_long(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn manipulation_de_chemins() {
    support::verifier("chemins_manipulation_de_chemins", MANIPULATION_DE_CHEMINS);
}
