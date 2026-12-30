//! `std::text` (nova.md §23.26) : recherche, découpe, conversions entier/texte et flottant/texte.

mod support;

const PROGRAMME: &str = r####"
use std::collections::vec::Vec;
use std::text;

fn main() -> i32 {
    let mut failures: i64 = 0
    check(&mut failures, text::starts_with("GET /x", "GET"), "starts_with")
    check(&mut failures, !text::starts_with("GE", "GET"), "starts_with court")
    check(&mut failures, text::ends_with("a.html", ".html"), "ends_with")
    check(&mut failures, text::find("abcabc", "ca").unwrap() == 2, "find")
    check(&mut failures, text::find_from("abcabc", "bc", 2).unwrap() == 4, "find_from")
    check(&mut failures, text::find("abc", "x").is_none(), "find absent")
    check(&mut failures, text::find("abc", "").unwrap() == 0 && text::contains("abc", "bc"), "find vide et contains")
    check(&mut failures, text::trim("  \t salut \r\n") == "salut", "trim")
    check(&mut failures, text::to_lowercase("Content-LENGTH") == "content-length", "to_lowercase")
    check(&mut failures, text::to_uppercase("abc-é") == "ABC-é", "to_uppercase")
    check(&mut failures, text::equals_ignore_case("Host", "hOST") && !text::equals_ignore_case("Host", "Hosts"), "equals_ignore_case")
    let parts = text::split("a,,b", ",")
    check(&mut failures, parts.len() == 3 && *parts.get(0) == "a" && *parts.get(1) == "" && *parts.get(2) == "b", "split")
    let seul = text::split("abc", ", ")
    check(&mut failures, seul.len() == 1 && *seul.get(0) == "abc", "split sans separateur")
    check(&mut failures, text::from_i64(0) == "0", "from_i64 0")
    check(&mut failures, text::from_i64(-1205) == "-1205", "from_i64 negatif")
    check(&mut failures, text::from_i64(9223372036854775807) == "9223372036854775807", "from_i64 max")
    let low: i64 = -9223372036854775807 - 1
    check(&mut failures, text::from_i64(low) == "-9223372036854775808", "from_i64 min")
    check(&mut failures, text::parse_i64("1205").unwrap() == 1205, "parse_i64")
    check(&mut failures, text::parse_i64("-42").unwrap() == -42, "parse_i64 negatif")
    check(&mut failures, text::parse_i64("+7").unwrap() == 7, "parse_i64 plus")
    check(&mut failures, text::parse_i64("9223372036854775807").unwrap() == 9223372036854775807, "parse_i64 max")
    check(&mut failures, text::parse_i64("-9223372036854775808").unwrap() == low, "parse_i64 min")
    check(&mut failures, text::parse_i64("9223372036854775808").is_none(), "parse_i64 depasse")
    check(&mut failures, text::parse_i64("").is_none() && text::parse_i64("-").is_none() && text::parse_i64("12a").is_none(), "parse_i64 invalide")
    let octets = text::to_bytes("Zoé")
    check(&mut failures, octets.len() == 4 && text::from_bytes(&octets) == "Zoé", "to_bytes et from_bytes")
    check(&mut failures, text::from_f64(0.1) == "0.1", "from_f64 0.1")
    check(&mut failures, text::from_f64(1.0) == "1" && text::from_f64(1000.0) == "1000" && text::from_f64(-2.5) == "-2.5", "from_f64 entiers et signe")
    check(&mut failures, text::from_f64(1e20) == "1e+20", "from_f64 1e20")
    check(&mut failures, text::from_f64(0.30000000000000004) == "0.30000000000000004", "from_f64 17 chiffres")
    check(&mut failures, text::parse_f64("3.5").unwrap() == 3.5 && text::parse_f64("-1e3").unwrap() == -1000.0 && text::parse_f64(".5").unwrap() == 0.5, "parse_f64")
    check(&mut failures, text::parse_f64("").is_none() && text::parse_f64("abc").is_none() && text::parse_f64("1.5x").is_none() && text::parse_f64(" 1").is_none(), "parse_f64 invalide")
    check(&mut failures, text::parse_f64("nan").is_none() && text::parse_f64("inf").is_none() && text::parse_f64("1e999").is_none(), "parse_f64 refuse nan inf debordement")
    let zero: f64 = 0.0
    let inf: f64 = 1.0 / zero
    check(&mut failures, text::from_f64(inf) == "inf" && text::from_f64(0.0 - inf) == "-inf" && text::from_f64(zero / zero) == "nan", "from_f64 inf et nan")
    check(&mut failures, !text::is_finite_f64(inf) && text::is_finite_f64(1.5), "is_finite_f64")
    return finish(failures)
}
"####;

#[test]
fn fonctions_de_texte_et_conversions() {
    support::verifier("texte", PROGRAMME);
}
