//! `std::encoding` (nova.md §23.27) : hexadécimal, base64 (RFC 4648) et pourcent-encodage.

mod support;

const PROGRAMME: &str = r####"
use std::encoding;
use std::text;

fn b64(value: &str) -> string {
    let bytes = text::to_bytes(value)
    return encoding::base64_encode(&bytes)
}

fn b64url(value: &str) -> string {
    let bytes = text::to_bytes(value)
    return encoding::base64url_encode(&bytes)
}

fn roundtrip(value: &str) -> bool {
    let encoded = b64(value)
    match encoding::base64_decode(&encoded) {
        Some(bytes) => { return text::from_bytes(&bytes) == value },
        None => { return false },
    }
    return false
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check(&mut failures, b64("") == "", "b64 vide")
    check(&mut failures, b64("f") == "Zg==", "b64 f")
    check(&mut failures, b64("fo") == "Zm8=", "b64 fo")
    check(&mut failures, b64("foo") == "Zm9v", "b64 foo")
    check(&mut failures, b64("foob") == "Zm9vYg==", "b64 foob")
    check(&mut failures, b64("fooba") == "Zm9vYmE=", "b64 fooba")
    check(&mut failures, b64("foobar") == "Zm9vYmFy", "b64 foobar")
    check(&mut failures, roundtrip("") && roundtrip("f") && roundtrip("fo") && roundtrip("foobar"), "b64 aller-retour")
    check(&mut failures, roundtrip("é à ü — 日本語"), "b64 utf-8")
    let e1: string = String.from("Zm9v!")
    let e2: string = String.from("Zm9")
    let e3: string = String.from("Z")
    check(&mut failures, encoding::base64_decode(&e1).is_none() && encoding::base64_decode(&e2).is_none() && encoding::base64_decode(&e3).is_none(), "b64 refuse le mal forme")
    let special = text::to_bytes("subjects?_d>")
    check(&mut failures, encoding::base64_encode(&special) == "c3ViamVjdHM/X2Q+" && encoding::base64url_encode(&special) == "c3ViamVjdHM_X2Q-", "base64url alphabet")
    let url_text: string = String.from("c3ViamVjdHM_X2Q-")
    check(&mut failures, encoding::base64url_decode(&url_text).is_some(), "base64url decode")
    check(&mut failures, b64url("f") == "Zg", "base64url sans bourrage")
    let bytes = text::to_bytes("Zoé")
    check(&mut failures, encoding::hex_encode(&bytes) == "5a6fc3a9", "hex_encode")
    let decoded = encoding::hex_decode("5A6fC3a9")
    let mut hex_ok = false
    match decoded {
        Some(octets) => { hex_ok = text::from_bytes(&octets) == "Zoé" },
        None => {},
    }
    check(&mut failures, hex_ok, "hex_decode")
    check(&mut failures, encoding::hex_decode("abc").is_none() && encoding::hex_decode("zz").is_none(), "hex refuse le mal forme")
    check(&mut failures, encoding::percent_encode("a b&c=d/é~") == "a%20b%26c%3Dd%2F%C3%A9~", "percent_encode")
    let p1 = encoding::percent_decode("a%20b%26c%3Dd%2F%C3%A9~+")
    check(&mut failures, p1.is_some() && p1.unwrap() == "a b&c=d/é~+", "percent_decode")
    let p2 = encoding::percent_decode_form("a+b%2B")
    check(&mut failures, p2.is_some() && p2.unwrap() == "a b+", "percent_decode_form")
    check(&mut failures, encoding::percent_decode("100%").is_none() && encoding::percent_decode("%4").is_none() && encoding::percent_decode("%zz").is_none(), "percent refuse le mal forme")
    check(&mut failures, encoding::percent_decode("%41").unwrap() == "A", "percent en fin de texte")
    return finish(failures)
}
"####;

#[test]
fn hex_base64_et_pourcent() {
    support::verifier("encodage", PROGRAMME);
}
