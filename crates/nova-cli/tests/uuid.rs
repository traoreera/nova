//! `std::uuid` (nova.md §23.33) : versions 3, 4, 5 et 7, analyse tolérante, ordre et unicité.

mod support;

const IDENTIFIANTS_UUID: &str = r####"
// Tests de `std::uuid` : vecteurs des RFC 9562 et 4122, versions 3 à 7, lecture
// tolérante, erreurs, ordre, monotonie des v7 (un thread, plusieurs threads).
use std::cmp::Ord;
use std::collections::hash_map::HashMap;
use std::collections::vec::Vec;
use std::random::Rng;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::Thread;
use std::time;
use std::uuid;
use std::uuid::Uuid;
use std::uuid::UuidError;
use std::uuid::Variant;

// 0 = Ok, 1 = InvalidLength, 2 = InvalidCharacter, 3 = InvalidFormat
fn kind(result: &Result<Uuid, UuidError>) -> i64 {
    match result {
        Ok(u) => { return 0 },
        Err(e) => {
            match e {
                InvalidLength => { return 1 },
                InvalidCharacter => { return 2 },
                InvalidFormat => { return 3 },
            }
        },
    }
}

fn kind_of(text: &str) -> i64 {
    let r = Uuid::parse(text)
    return kind(&r)
}

fn kind_free(text: &str) -> i64 {
    let r = uuid::parse(text)
    return kind(&r)
}

fn kind_v4(bytes: &Vec<u8>) -> i64 {
    let r = Uuid::v4_from_bytes(bytes)
    return kind(&r)
}

fn kind_bytes(bytes: &Vec<u8>) -> i64 {
    let r = Uuid::from_bytes(bytes)
    return kind(&r)
}

fn variant_code(u: &Uuid) -> i64 {
    match u.variant() {
        Ncs => { return 0 },
        Rfc4122 => { return 1 },
        Microsoft => { return 2 },
        Future => { return 3 },
    }
}

fn canonical(text: &str) -> string {
    match Uuid::parse(text) {
        Ok(u) => { return u.to_string() },
        Err(e) => { return String.from("!") },
    }
}

fn constants_and_formats(failures: &mut i64) {
    let nil = Uuid::nil()
    check(failures, nil.to_string() == "00000000-0000-0000-0000-000000000000", "nil : texte")
    check(failures, nil.is_nil() && nil.version() == 0, "nil : is_nil, version 0")
    check(failures, variant_code(&nil) == 0, "nil : variante NCS")
    let max = Uuid::max_value()
    check(failures, max.to_string() == "ffffffff-ffff-ffff-ffff-ffffffffffff", "max : texte")
    check(failures, !max.is_nil() && max.version() == 15 && variant_code(&max) == 3, "max : version 15, variante réservée")
    check(failures, Uuid::namespace_dns().to_string() == "6ba7b810-9dad-11d1-80b4-00c04fd430c8", "espace DNS")
    check(failures, Uuid::namespace_url().to_string() == "6ba7b811-9dad-11d1-80b4-00c04fd430c8", "espace URL")
    check(failures, Uuid::namespace_oid().to_string() == "6ba7b812-9dad-11d1-80b4-00c04fd430c8", "espace OID")
    check(failures, Uuid::namespace_x500().to_string() == "6ba7b814-9dad-11d1-80b4-00c04fd430c8", "espace X500")
    let dns = Uuid::namespace_dns()
    check(failures, dns.to_simple() == "6ba7b8109dad11d180b400c04fd430c8", "to_simple")
    check(failures, dns.to_urn() == "urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8", "to_urn")
    check(failures, dns.to_braced() == "{6ba7b810-9dad-11d1-80b4-00c04fd430c8}", "to_braced")
    check(failures, variant_code(&dns) == 1 && dns.version() == 1, "espace DNS : v1, variante RFC")
}

fn parsing(failures: &mut i64) {
    let want = "6ba7b810-9dad-11d1-80b4-00c04fd430c8"
    check(failures, canonical("6ba7b810-9dad-11d1-80b4-00c04fd430c8") == want, "parse : forme canonique")
    check(failures, canonical("6BA7B810-9DAD-11D1-80B4-00C04FD430C8") == want, "parse : majuscules")
    check(failures, canonical("6Ba7B810-9dAd-11D1-80b4-00C04fd430C8") == want, "parse : casse mêlée")
    check(failures, canonical("6ba7b8109dad11d180b400c04fd430c8") == want, "parse : sans tirets")
    check(failures, canonical("6BA7B8109DAD11D180B400C04FD430C8") == want, "parse : sans tirets, majuscules")
    check(failures, canonical("{6ba7b810-9dad-11d1-80b4-00c04fd430c8}") == want, "parse : accolades")
    check(failures, canonical("{6ba7b8109dad11d180b400c04fd430c8}") == want, "parse : accolades sans tirets")
    check(failures, canonical("urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8") == want, "parse : urn:uuid:")
    check(failures, canonical("URN:UUID:6BA7B810-9DAD-11D1-80B4-00C04FD430C8") == want, "parse : URN:UUID: majuscules")
    check(failures, canonical("urn:uuid:6ba7b8109dad11d180b400c04fd430c8") == want, "parse : urn sans tirets")
    check(failures, canonical("00000000-0000-0000-0000-000000000000") == "00000000-0000-0000-0000-000000000000", "parse : nil")
    check(failures, canonical("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF") == "ffffffff-ffff-ffff-ffff-ffffffffffff", "parse : max")
    // longueurs
    check(failures, kind_of("") == 1, "parse : vide")
    check(failures, kind_of("6") == 1, "parse : un caractère")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430c") == 1, "parse : 35 caractères")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430c88") == 1, "parse : 37 caractères")
    check(failures, kind_of("6ba7b8109dad11d180b400c04fd430c") == 1, "parse : 31 chiffres")
    check(failures, kind_of("6ba7b8109dad11d180b400c04fd430c88") == 1, "parse : 33 chiffres")
    check(failures, kind_of(" 6ba7b810-9dad-11d1-80b4-00c04fd430c8") == 1, "parse : espace devant (37)")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430c8\n") == 1, "parse : saut de ligne final (37)")
    check(failures, kind_of("urn:uuid:") == 1, "parse : préfixe seul")
    check(failures, kind_of("urn:uuid:{6ba7b810-9dad-11d1-80b4-00c04fd430c8}") == 1, "parse : urn et accolades ensemble")
    check(failures, kind_of("{}") == 1, "parse : accolades vides")
    // caractères
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430cg") == 2, "parse : g final")
    check(failures, kind_of("g6a7b810-9dad-11d1-80b4-00c04fd430c8") == 2, "parse : g initial")
    check(failures, kind_of("6ba7b8109dad11d180b400c04fd430cz") == 2, "parse : z sans tirets")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430c ") == 2, "parse : espace dedans")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430é") == 2, "parse : octets non ASCII (36 octets)")
    check(failures, kind_of("6ba7-810-9dad-11d1-80b4-00c04fd430c8") == 2, "parse : tiret là où un chiffre est attendu")
    check(failures, kind_of("6ba7b810-9dad11d1-80b4-00c04fd4-30c8") == 3, "parse : tirets déplacés")
    check(failures, kind_of("6ba7b81009dad-11d1-80b4-00c04fd430c8") == 3, "parse : tiret manquant à la colonne 8")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430c8") == 0, "parse : (contrôle) valide")
    check(failures, kind_of("6ba7b8100-9dad-11d1-80b4-00c04fd430c") == 3, "parse : colonne 8 non tiret")
    check(failures, kind_of("0x6ba7b8109dad11d180b400c04fd430") == 2, "parse : 0x devant")
    // accolades
    check(failures, kind_of("{6ba7b810-9dad-11d1-80b4-00c04fd430c8") == 3, "parse : accolade ouvrante seule")
    check(failures, kind_of("6ba7b810-9dad-11d1-80b4-00c04fd430c8}") == 3, "parse : accolade fermante seule")
    check(failures, kind_of("{") == 3, "parse : une accolade ouvrante")
    check(failures, kind_of("}") == 3, "parse : une accolade fermante")
    // forme libre : la fonction du module
    check(failures, kind_free("6ba7b8109dad11d180b400c04fd430c8") == 0, "uuid::parse")
    // messages
    let bad = Uuid::parse("x")
    match bad {
        Ok(u) => { check(failures, false, "parse x doit échouer") },
        Err(e) => { check(failures, mem.str_len(e.message()) > 5, "message d'erreur non vide") },
    }
}

fn round_trips(failures: &mut i64) {
    let mut rng = Rng::from_seed(2025)
    let mut ok: bool = true
    let mut i: usize = 0
    while i < 2000 {
        let u = Uuid::from_parts(rng.next_u64(), rng.next_u64())
        let text: string = u.to_string()
        let simple: string = u.to_simple()
        let urn: string = u.to_urn()
        let braced: string = u.to_braced()
        if mem.str_len(&text) != 36 || mem.str_len(&simple) != 32 {
            ok = false
        }
        match Uuid::parse(&text) {
            Ok(back) => { if !back.equals(&u) { ok = false } },
            Err(e) => { ok = false },
        }
        match Uuid::parse(&simple) {
            Ok(back) => { if !back.equals(&u) { ok = false } },
            Err(e) => { ok = false },
        }
        match Uuid::parse(&urn) {
            Ok(back) => { if !back.equals(&u) { ok = false } },
            Err(e) => { ok = false },
        }
        match Uuid::parse(&braced) {
            Ok(back) => { if !back.equals(&u) { ok = false } },
            Err(e) => { ok = false },
        }
        let bytes: Vec<u8> = u.to_bytes()
        match Uuid::from_bytes(&bytes) {
            Ok(back) => { if !back.equals(&u) || bytes.len() != 16 { ok = false } },
            Err(e) => { ok = false },
        }
        i += 1
    }
    check(failures, ok, "2000 UUID : texte (4 formes) et octets font l'aller-retour")
}

fn random_garbage(failures: &mut i64) {
    // du texte quelconque ne doit jamais faire paniquer `parse`
    let alphabet: string = String.from("0123456789abcdefABCDEF-{}:urnuid xg")
    let size: usize = mem.str_len(&alphabet)
    let mut rng = Rng::from_seed(77)
    let mut parsed: i64 = 0
    let mut n: usize = 0
    while n < 20000 {
        let length: usize = try_as<usize>(rng.range(0, 45)).unwrap()
        let mut b = StringBuilder::new()
        let mut k: usize = 0
        while k < length {
            let at: usize = try_as<usize>(rng.below(try_as<u64>(size).unwrap())).unwrap()
            b.push_byte(text::byte_at(&alphabet, at))
            k += 1
        }
        let candidate: string = b.to_string()
        if kind_of(&candidate) == 0 {
            parsed += 1
        }
        n += 1
    }
    check(failures, parsed >= 0, "20 000 textes aléatoires : aucune panique")
}

fn versions_and_variants(failures: &mut i64) {
    // exemples de la RFC 9562 (annexe A)
    let v1 = Uuid::parse("C232AB00-9414-11EC-B3C8-9F6BDECED846").unwrap()
    check(failures, v1.version() == 1 && variant_code(&v1) == 1, "RFC A.1 : version 1, variante RFC")
    check(failures, v1.to_string() == "c232ab00-9414-11ec-b3c8-9f6bdeced846", "RFC A.1 : minuscules")
    let v6 = Uuid::parse("1EC9414C-232A-6B00-B3C8-9F6BDECED846").unwrap()
    check(failures, v6.version() == 6 && variant_code(&v6) == 1, "RFC A.3 : version 6")
    let v7 = Uuid::parse("017F22E2-79B0-7CC3-98C4-DC0C0C07398F").unwrap()
    check(failures, v7.version() == 7 && variant_code(&v7) == 1, "RFC A.6 : version 7")
    check(failures, v7.timestamp_ms().unwrap() == 1645557742000, "RFC A.6 : horodatage 1645557742000")
    let v8 = Uuid::parse("2489E9AD-2EE2-8E00-8EC9-32D5F69181C0").unwrap()
    check(failures, v8.version() == 8 && variant_code(&v8) == 1, "RFC B.1 : version 8")
    check(failures, v8.timestamp_ms().is_none(), "timestamp_ms : None hors v7")
    // variantes
    let ncs = Uuid::parse("00000000-0000-0000-7000-000000000000").unwrap()
    check(failures, variant_code(&ncs) == 0, "variante 0xxx = NCS")
    let rfc_low = Uuid::parse("00000000-0000-0000-8000-000000000000").unwrap()
    let rfc_high = Uuid::parse("00000000-0000-0000-bfff-ffffffffffff").unwrap()
    check(failures, variant_code(&rfc_low) == 1 && variant_code(&rfc_high) == 1, "variante 10xx = RFC")
    let ms = Uuid::parse("00000000-0000-0000-c000-000000000000").unwrap()
    let ms_high = Uuid::parse("00000000-0000-0000-dfff-ffffffffffff").unwrap()
    check(failures, variant_code(&ms) == 2 && variant_code(&ms_high) == 2, "variante 110x = Microsoft")
    let future = Uuid::parse("00000000-0000-0000-e000-000000000000").unwrap()
    check(failures, variant_code(&future) == 3, "variante 111x = réservée")
}

fn v4_cases(failures: &mut i64) {
    // exemple de la RFC 9562 (B.2) : les octets tirés donnent ce texte
    let mut raw: Vec<u8> = Vec::new()
    let bytes: [u8; 16] = [0x91, 0x91, 0x08, 0xf7, 0x52, 0xd1, 0x43, 0x20, 0x9b, 0xac, 0xf8, 0x47, 0xdb, 0x41, 0x48, 0xa8]
    let mut i: usize = 0
    while i < 16 {
        raw.push(bytes[i])
        i += 1
    }
    let example = Uuid::v4_from_bytes(&raw).unwrap()
    check(failures, example.to_string() == "919108f7-52d1-4320-9bac-f847db4148a8", "v4 : exemple de la RFC")
    // les bits de version et de variante sont forcés
    let mut zeros: Vec<u8> = Vec::new()
    let mut ones: Vec<u8> = Vec::new()
    let mut j: usize = 0
    while j < 16 {
        zeros.push(0)
        ones.push(255)
        j += 1
    }
    let from_zeros = Uuid::v4_from_bytes(&zeros).unwrap()
    let from_ones = Uuid::v4_from_bytes(&ones).unwrap()
    check(failures, from_zeros.to_string() == "00000000-0000-4000-8000-000000000000", "v4 de zéros : bits forcés")
    check(failures, from_ones.to_string() == "ffffffff-ffff-4fff-bfff-ffffffffffff", "v4 de 0xff : bits forcés")
    let mut short: Vec<u8> = Vec::new()
    short.push(1)
    check(failures, kind_v4(&short) == 1, "v4_from_bytes : 1 octet refusé")
    let empty: Vec<u8> = Vec::new()
    check(failures, kind_v4(&empty) == 1, "v4_from_bytes : vide refusé")
    zeros.push(0)
    check(failures, kind_v4(&zeros) == 1, "v4_from_bytes : 17 octets refusés")
    // v4 du système : version, variante, unicité
    let mut all: Vec<Uuid> = Vec::new()
    let mut ok: bool = true
    let mut n: usize = 0
    while n < 2000 {
        let u = Uuid::v4().unwrap()
        if u.version() != 4 || variant_code(&u) != 1 {
            ok = false
        }
        all.push(u)
        n += 1
    }
    check(failures, ok, "v4 : version 4 et variante RFC (2000 tirages)")
    all.sort()
    let mut distinct: bool = true
    let mut k: usize = 1
    while k < all.len() {
        if all.get(k - 1).equals(all.get(k)) {
            distinct = false
        }
        k += 1
    }
    check(failures, distinct, "v4 : 2000 identifiants tous différents")
    // v4 reproductible depuis un générateur
    let mut a = Rng::from_seed(1)
    let mut b = Rng::from_seed(1)
    let ua = Uuid::v4_with(&mut a)
    let ub = Uuid::v4_with(&mut b)
    check(failures, ua.equals(&ub) && ua.version() == 4 && variant_code(&ua) == 1, "v4_with : reproductible")
}

fn name_based(failures: &mut i64) {
    let dns = Uuid::namespace_dns()
    let url = Uuid::namespace_url()
    let oid = Uuid::namespace_oid()
    let x500 = Uuid::namespace_x500()
    let nil = Uuid::nil()
    let max = Uuid::max_value()
    check(failures, Uuid::v5(&dns, "www.example.com").to_string() == "2ed6657d-e927-568b-95e1-2665a8aea6a2", "v5 DNS www.example.com (RFC 9562 A.4)")
    check(failures, Uuid::v3(&dns, "www.example.com").to_string() == "5df41881-3aed-3515-88a7-2f4a814cf09e", "v3 DNS www.example.com (RFC 9562 A.2)")
    check(failures, Uuid::v5(&dns, "python.org").to_string() == "886313e1-3b8a-5372-9b90-0c9aee199e5d", "v5 DNS python.org")
    check(failures, Uuid::v3(&dns, "python.org").to_string() == "6fa459ea-ee8a-3ca4-894e-db77e160355e", "v3 DNS python.org")
    check(failures, Uuid::v5(&dns, "").to_string() == "4ebd0208-8328-5d69-8c44-ec50939c0967", "v5 DNS nom vide")
    check(failures, Uuid::v3(&dns, "").to_string() == "c87ee674-4ddc-3efe-a74e-dfe25da5d7b3", "v3 DNS nom vide")
    check(failures, Uuid::v5(&url, "http://example.com/").to_string() == "0a300ee9-f9e4-5697-a51a-efc7fafaba67", "v5 URL")
    check(failures, Uuid::v3(&oid, "1.3.6.1").to_string() == "dd1a1cef-13d5-368a-ad82-eca71acd4cd1", "v3 OID")
    check(failures, Uuid::v5(&oid, "2.5.4.3").to_string() == "8fbdd450-9155-5273-9d11-347a949ee1c1", "v5 OID 2.5.4.3")
    check(failures, Uuid::v5(&x500, "cn=x").to_string() == "a951fb6d-5aab-5a72-8e2e-9aa8df8d1f8f", "v5 X500")
    check(failures, Uuid::v5(&x500, "cn=Awa,o=NOVA").to_string() == "ac858a04-b8a9-5cbd-87ec-203fd4d96b2c", "v5 X500 cn=Awa,o=NOVA")
    check(failures, Uuid::v5(&url, "https://nova-lang.dev/").to_string() == "b92adbb3-3d73-5a91-b0ab-6a850775c28c", "v5 URL nova-lang.dev")
    check(failures, Uuid::v3(&url, "https://nova-lang.dev/").to_string() == "ece29853-5ddb-3708-b689-f76edf100673", "v3 URL nova-lang.dev")
    // octets non ASCII
    check(failures, Uuid::v5(&dns, "café ☕").to_string() == "7dd36fd9-9ba7-5311-be09-0745a6aa26cf", "v5 nom UTF-8")
    check(failures, Uuid::v3(&dns, "café ☕").to_string() == "afb80efa-e111-31b1-b58e-24306fb1529a", "v3 nom UTF-8")
    // espaces de noms atypiques : nul et max
    check(failures, Uuid::v5(&nil, "x").to_string() == "f3e951bb-a80b-5e6c-a038-a56ee0caa25d", "v5 espace nul")
    check(failures, Uuid::v3(&max, "x").to_string() == "b90db47c-72b2-3ed7-80a3-789939340917", "v3 espace max")
    // un nom de 100 000 octets
    let mut b = StringBuilder::with_capacity(100000)
    let mut i: usize = 0
    while i < 100000 {
        b.push_byte(97)
        i += 1
    }
    let long: string = b.to_string()
    check(failures, Uuid::v5(&dns, &long).to_string() == "7907800d-1f92-5a2b-bcb7-8efcd36527bd", "v5 nom de 100 000 octets")
    check(failures, Uuid::v3(&dns, &long).to_string() == "cf4cd30a-2de6-3f0c-9e55-27b6b0567739", "v3 nom de 100 000 octets")
    // déterminisme, versions, variante, dépendance à l'espace
    let one = Uuid::v5(&dns, "a")
    let two = Uuid::v5(&dns, "a")
    let other = Uuid::v5(&url, "a")
    check(failures, one.equals(&two) && !one.equals(&other), "v5 : déterministe, dépend de l'espace")
    check(failures, one.version() == 5 && variant_code(&one) == 1, "v5 : version 5, variante RFC")
    check(failures, Uuid::v3(&dns, "a").version() == 3, "v3 : version 3")
}

fn v7_cases(failures: &mut i64) {
    // exemple de la RFC 9562 (A.6)
    let example = Uuid::v7_from_parts(0x017f22e279b0, 0xcc3, 0x18c4dc0c0c07398f)
    check(failures, example.to_string() == "017f22e2-79b0-7cc3-98c4-dc0c0c07398f", "v7_from_parts : exemple de la RFC")
    check(failures, example.timestamp_ms().unwrap() == 1645557742000, "v7_from_parts : horodatage")
    // masques : rand_a sur 12 bits, rand_b sur 62 bits, ms sur 48 bits
    let wide = Uuid::v7_from_parts(0, 0xffff, 0xffffffffffffffff)
    check(failures, wide.to_string() == "00000000-0000-7fff-bfff-ffffffffffff", "v7_from_parts : champs tronqués")
    let early = Uuid::v7_from_parts(0 - 5, 0, 0)
    check(failures, early.to_string() == "00000000-0000-7000-8000-000000000000", "v7_from_parts : ms négatif compté pour 0")
    let late = Uuid::v7_from_parts(0x1000000000001, 0, 0)
    check(failures, late.timestamp_ms().unwrap() == 1, "v7_from_parts : ms réduit à 48 bits")
    // v7 réels : version, variante, heure proche, croissance stricte dans la même milliseconde
    let before: i64 = time::unix_millis()
    let mut previous = Uuid::v7().unwrap()
    check(failures, previous.version() == 7 && variant_code(&previous) == 1, "v7 : version 7, variante RFC")
    let mut increasing: bool = true
    let mut ok: bool = true
    let mut n: usize = 0
    while n < 20000 {
        let next = Uuid::v7().unwrap()
        if !previous.less(&next) {
            increasing = false
        }
        if next.version() != 7 || variant_code(&next) != 1 {
            ok = false
        }
        previous = next
        n += 1
    }
    let after: i64 = time::unix_millis()
    check(failures, increasing, "v7 : 20 000 identifiants strictement croissants")
    check(failures, ok, "v7 : version et variante sur 20 000 identifiants")
    let stamp: i64 = previous.timestamp_ms().unwrap()
    check(failures, stamp >= before && stamp <= after + 1000, "v7 : horodatage dans l'intervalle de mesure")
}

fn burst(count: i64) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = Vec::new()
    let mut i: i64 = 0
    while i < count {
        out.push(Uuid::v7().unwrap())
        i += 1
    }
    return out
}

fn is_increasing(v: &Vec<Uuid>) -> bool {
    let mut i: usize = 1
    while i < v.len() {
        if !v.get(i - 1).less(v.get(i)) {
            return false
        }
        i += 1
    }
    return true
}

fn v7_threads(failures: &mut i64) {
    let work: fn(i64) -> Vec<Uuid> = burst
    let t1: Thread<Vec<Uuid>> = threading::spawn(work, 5000)
    let t2: Thread<Vec<Uuid>> = threading::spawn(work, 5000)
    let t3: Thread<Vec<Uuid>> = threading::spawn(work, 5000)
    let t4: Thread<Vec<Uuid>> = threading::spawn(work, 5000)
    let a: Vec<Uuid> = t1.join()
    let b: Vec<Uuid> = t2.join()
    let c: Vec<Uuid> = t3.join()
    let d: Vec<Uuid> = t4.join()
    check(failures, a.len() == 5000 && b.len() == 5000 && c.len() == 5000 && d.len() == 5000, "4 threads × 5000 v7")
    check(failures, is_increasing(&a) && is_increasing(&b) && is_increasing(&c) && is_increasing(&d), "v7 : chaque thread voit des identifiants croissants")
    let mut all: Vec<Uuid> = Vec::new()
    let mut i: usize = 0
    while i < 5000 {
        all.push(a.get(i).copy())
        all.push(b.get(i).copy())
        all.push(c.get(i).copy())
        all.push(d.get(i).copy())
        i += 1
    }
    all.sort()
    check(failures, is_increasing(&all), "v7 : 20 000 identifiants de 4 threads, tous distincts")
}

fn ordering_and_keys(failures: &mut i64) {
    let a = Uuid::parse("00000000-0000-0000-0000-000000000001").unwrap()
    let b = Uuid::parse("00000000-0000-0000-0000-000000000002").unwrap()
    let c = Uuid::parse("00000000-0000-0001-0000-000000000000").unwrap()
    check(failures, a.less(&b) && b.less(&c) && a.less(&c), "ordre : comparaison lexicographique")
    check(failures, !b.less(&a) && !a.less(&a), "ordre : strict")
    let twin = a.copy()
    check(failures, a.equals(&twin) && !a.equals(&b), "égalité")
    let nil = Uuid::nil()
    let max = Uuid::max_value()
    check(failures, nil.less(&a) && c.less(&max), "ordre : nil et max aux extrémités")
    let mut v: Vec<Uuid> = Vec::new()
    v.push(c.copy())
    v.push(a.copy())
    v.push(max.copy())
    v.push(b.copy())
    v.push(nil.copy())
    v.sort()
    check(failures, v.get(0).is_nil() && v.get(1).equals(&a) && v.get(2).equals(&b) && v.get(3).equals(&c) && v.get(4).equals(&max), "sort : ordre croissant")
    // clés de table de hachage
    let mut table: HashMap<Uuid, i64> = HashMap::new()
    table.insert(a.copy(), 1)
    table.insert(b.copy(), 2)
    table.insert(nil.copy(), 0)
    check(failures, *table.get(&a).unwrap() == 1 && *table.get(&b).unwrap() == 2 && *table.get(&nil).unwrap() == 0, "UUID comme clé de HashMap")
    check(failures, table.get(&c).is_none(), "HashMap : clé absente")
    // octets
    let dns = Uuid::namespace_dns()
    let bytes: Vec<u8> = dns.to_bytes()
    check(failures, bytes.len() == 16 && *bytes.get(0) == 0x6b && *bytes.get(3) == 0x10 && *bytes.get(8) == 0x80 && *bytes.get(15) == 0xc8, "to_bytes : octets dans l'ordre du texte")
    check(failures, dns.byte(0) == 0x6b && dns.byte(15) == 0xc8 && dns.byte(16) == 0, "byte(i) et hors plage")
    let mut fifteen: Vec<u8> = Vec::new()
    let mut seventeen: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < 15 {
        fifteen.push(1)
        seventeen.push(1)
        i += 1
    }
    seventeen.push(1)
    seventeen.push(1)
    let empty: Vec<u8> = Vec::new()
    check(failures, kind_bytes(&fifteen) == 1, "from_bytes : 15 octets refusés")
    check(failures, kind_bytes(&seventeen) == 1, "from_bytes : 17 octets refusés")
    check(failures, kind_bytes(&empty) == 1, "from_bytes : vide refusé")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    constants_and_formats(&mut failures)
    parsing(&mut failures)
    round_trips(&mut failures)
    random_garbage(&mut failures)
    versions_and_variants(&mut failures)
    v4_cases(&mut failures)
    name_based(&mut failures)
    v7_cases(&mut failures)
    v7_threads(&mut failures)
    ordering_and_keys(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn identifiants_uuid() {
    support::verifier("uuid_identifiants_uuid", IDENTIFIANTS_UUID);
}
