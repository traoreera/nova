//! `std::url` (nova.md §23.28) : URL absolues, cibles de requête et paramètres.

mod support;

const PROGRAMME: &str = r####"
use std::collections::vec::Vec;
use std::url;
use std::url::Param;
use std::url::Url;

fn erreur(input: &str) -> string {
    match Url::parse(input) {
        Ok(u) => { return String.from("aucune") },
        Err(e) => { return e.message() },
    }
    return String.from("")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    match Url::parse("HTTP://user:pw@Exemple.org:8080/a/b%20c?x=1&y=a%20b+c#haut") {
        Ok(u) => {
            check(&mut failures, u.scheme == "http", "schema en minuscules")
            check(&mut failures, u.host == "Exemple.org", "hote garde sa casse")
            check(&mut failures, u.port == 8080, "port")
            check(&mut failures, u.path == "/a/b%20c", "chemin")
            check(&mut failures, u.query == "x=1&y=a%20b+c", "requete")
            check(&mut failures, u.fragment == "haut", "fragment")
            check(&mut failures, u.query_get("y").unwrap() == "a b c", "query_get decode")
            check(&mut failures, u.query_get("x").unwrap() == "1" && u.query_get("z").is_none(), "query_get")
            check(&mut failures, u.to_string() == "http://Exemple.org:8080/a/b%20c?x=1&y=a%20b+c#haut", "to_string")
            check(&mut failures, u.target() == "/a/b%20c?x=1&y=a%20b+c", "target")
        },
        Err(e) => { check(&mut failures, false, "parse complet") },
    }
    match Url::parse("https://exemple.org") {
        Ok(u) => {
            check(&mut failures, u.port == 443 && u.path == "/" && u.query == "", "defauts https")
            check(&mut failures, u.to_string() == "https://exemple.org/", "to_string sans port")
        },
        Err(e) => { check(&mut failures, false, "parse https") },
    }
    match Url::parse("http://[::1]:3000/x") {
        Ok(u) => {
            check(&mut failures, u.host == "::1" && u.port == 3000, "ipv6")
            check(&mut failures, u.authority() == "[::1]:3000", "authority ipv6")
        },
        Err(e) => { check(&mut failures, false, "parse ipv6") },
    }
    match Url::parse("gopher://h/?q#f") {
        Ok(u) => { check(&mut failures, u.port == 0 && u.query == "q" && u.fragment == "f", "schema inconnu") },
        Err(e) => { check(&mut failures, false, "parse gopher") },
    }
    check(&mut failures, erreur("") == "URL vide", "erreur vide")
    check(&mut failures, erreur("exemple.org/x") == "schéma manquant (attendu `schéma://`)", "erreur schema manquant")
    check(&mut failures, erreur("1http://x") == "schéma invalide", "erreur schema invalide")
    check(&mut failures, erreur("http:///x") == "hôte manquant", "erreur hote manquant")
    check(&mut failures, erreur("http://x:99999/") == "port invalide (0 à 65535)", "erreur port trop grand")
    check(&mut failures, erreur("http://x:ab/") == "port invalide (0 à 65535)", "erreur port texte")
    check(&mut failures, erreur("http://a b/") == "hôte invalide", "erreur hote avec espace")
    check(&mut failures, erreur("http://[::1/") == "hôte invalide", "erreur crochet ouvert")

    let t = url::parse_target("/rechercher?q=a%26b&n=3#x")
    check(&mut failures, t.path == "/rechercher" && t.query == "q=a%26b&n=3", "parse_target")
    let t2 = url::parse_target("/seul")
    check(&mut failures, t2.path == "/seul" && t2.query == "", "parse_target sans requete")
    let params = url::parse_query("a=1&&b&c=%zz&d=x+y")
    check(&mut failures, params.len() == 4, "parse_query ignore les paires vides")
    check(&mut failures, params.get(1).name == "b" && params.get(1).value == "", "paire sans =")
    check(&mut failures, params.get(2).value == "%zz" && params.get(3).value == "x y", "% mal forme et plus")
    let mut paires: Vec<Param> = Vec::new()
    paires.push(Param { name: String.from("q"), value: String.from("a b&c") })
    paires.push(Param { name: String.from("é"), value: String.from("1") })
    check(&mut failures, url::build_query(&paires) == "q=a%20b%26c&%C3%A9=1", "build_query")
    return finish(failures)
}
"####;

#[test]
fn analyse_et_construction_d_url() {
    support::verifier("url", PROGRAMME);
}
