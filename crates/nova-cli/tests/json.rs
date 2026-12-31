//! `std::json` (nova.md §23.30) : analyse, écriture et manipulation de valeurs JSON.

mod support;

const PROGRAMME: &str = r####"
use std::json;
use std::json::Json;
use std::text;

fn roundtrip(text: &str) -> string {
    match json::parse(text) {
        Ok(doc) => { return doc.to_string() },
        Err(e) => { return e.describe() },
    }
    return String.from("")
}

fn deep_text(levels: usize, open: &str) -> string {
    let mut b = std::text::StringBuilder::new()
    let mut i: usize = 0
    while i < levels {
        b.push_str(open)
        i += 1
    }
    i = 0
    while i < levels {
        b.push_str("]")
        i += 1
    }
    let text: string = b.to_string()
    match json::parse(&text) {
        Ok(doc) => { return String.from("ok") },
        Err(e) => { return e.describe() },
    }
    return String.from("")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check(&mut failures, roundtrip("null") == "null" && roundtrip(" true ") == "true" && roundtrip("false") == "false", "litteraux")
    check(&mut failures, roundtrip("0") == "0" && roundtrip("-0") == "0" && roundtrip("123") == "123" && roundtrip("-45") == "-45", "entiers")
    check(&mut failures, roundtrip("1.5") == "1.5" && roundtrip("-2.25e2") == "-225.0" && roundtrip("1E3") == "1000.0" && roundtrip("0.1") == "0.1", "flottants")
    check(&mut failures, roundtrip("9223372036854775807") == "9223372036854775807", "i64 max")
    check(&mut failures, roundtrip("9223372036854775808") == "9.223372036854776e+18", "entier trop grand devient flottant")
    check(&mut failures, roundtrip("\"abc\"") == "\"abc\"", "chaine")
    check(&mut failures, roundtrip("\"a\\nb\\t\\\"c\\\\\\/\"") == "\"a\\nb\\t\\\"c\\\\/\"", "echappements")
    check(&mut failures, roundtrip("\"\\u00e9\\u0041\"") == "\"éA\"", "unicode bmp")
    check(&mut failures, roundtrip("\"\\ud83d\\ude00\"") == "\"😀\"", "paire de substituts")
    check(&mut failures, roundtrip("\"\\u0001\"") == "\"\\u0001\"", "controle reecrit")
    check(&mut failures, roundtrip("[]") == "[]" && roundtrip("{}") == "{}" && roundtrip("[ 1 , [ ] , { } ]") == "[1,[],{}]", "vides")
    check(&mut failures, roundtrip("{\"a\":1,\"b\":[true,null,\"x\"],\"c\":{\"d\":2.5}}") == "{\"a\":1,\"b\":[true,null,\"x\"],\"c\":{\"d\":2.5}}", "imbrique")
    check(&mut failures, roundtrip("{\"a\":1,\"b\":2,\"a\":3}") == "{\"a\":3,\"b\":2}", "cle repetee remplace")
    check(&mut failures, roundtrip("{\"é\": \"日本\"}") == "{\"é\":\"日本\"}", "utf-8 passe tel quel")

    check(&mut failures, roundtrip("") == "fin de texte inattendue (octet 0)", "erreur vide")
    check(&mut failures, roundtrip("[1,]") == "caractère inattendu (octet 3)", "virgule finale")
    check(&mut failures, roundtrip("[1 2]") == "`,` ou `]` attendu (octet 3)", "separateur manquant")
    check(&mut failures, roundtrip("{\"a\" 1}") == "`:` attendu (octet 5)", "deux-points manquant")
    check(&mut failures, roundtrip("{a:1}") == "clé de chaîne attendue (octet 1)", "cle sans guillemets")
    check(&mut failures, roundtrip("\"abc") == "chaîne non terminée (octet 4)", "chaine non terminee")
    check(&mut failures, roundtrip("\"a\\qb\"") == "échappement invalide (octet 2)", "echappement inconnu")
    check(&mut failures, roundtrip("01") == "texte après la valeur (octet 1)", "zero initial")
    check(&mut failures, roundtrip("1.") == "nombre invalide (octet 2)" && roundtrip("-") == "nombre invalide (octet 1)" && roundtrip("1e") == "nombre invalide (octet 2)", "nombres invalides")
    check(&mut failures, roundtrip("tru") == "valeur inconnue (octet 3)", "mot incomplet")
    check(&mut failures, roundtrip("1 2") == "texte après la valeur (octet 2)", "texte apres la valeur")
    check(&mut failures, roundtrip("\"\\ud83d\"") == "substitut Unicode isolé (octet 7)" && roundtrip("\"\\ude00\"") == "substitut Unicode isolé (octet 7)", "substituts isoles")
    check(&mut failures, roundtrip("1e999") == "nombre hors limites (octet 5)", "debordement")

    check(&mut failures, deep_text(255, "[") == "ok" && deep_text(257, "[") != "ok", "profondeur limitee")

    let mut doc = Json::object()
    doc.set("nom", Json::text("Awa"))
    doc.set("age", Json::Int(31))
    let mut notes = Json::array()
    notes.push(Json::Float(2.0))
    notes.push(Json::Null)
    doc.set("notes", notes)
    doc.set("age", Json::Int(32))
    check(&mut failures, doc.to_string() == "{\"nom\":\"Awa\",\"age\":32,\"notes\":[2.0,null]}", "construction")
    let pretty: string = doc.to_pretty()
    check(&mut failures, pretty == "{\n  \"nom\": \"Awa\",\n  \"age\": 32,\n  \"notes\": [\n    2.0,\n    null\n  ]\n}", "indente")
    check(&mut failures, doc.get("nom").unwrap().as_str().unwrap() == "Awa" && doc.get("age").unwrap().as_i64().unwrap() == 32, "get et as_*")
    check(&mut failures, doc.get("absent").is_none() && doc.get("notes").unwrap().len() == 2, "get absent et len")
    check(&mut failures, doc.get("notes").unwrap().at(0).unwrap().as_f64().unwrap() == 2.0 && doc.get("notes").unwrap().at(1).unwrap().is_null() && doc.get("notes").unwrap().at(2).is_none(), "at")
    let zero: f64 = 0.0
    let mut nombres = Json::array()
    nombres.push(Json::Float(1.0 / zero))
    nombres.push(Json::Float(zero / zero))
    check(&mut failures, nombres.to_string() == "[null,null]", "infini et nan ecrits null")
    check(&mut failures, json::parse(&pretty).unwrap().to_string() == doc.to_string(), "relecture de la forme indentee")
    return finish(failures)
}
"####;

#[test]
fn analyse_et_ecriture_json() {
    support::verifier("json", PROGRAMME);
}
