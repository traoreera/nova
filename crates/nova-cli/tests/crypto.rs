//! `std::crypto` (nova.md §23.21) : SHA-224/256/384/512 et HMAC-SHA-256/512
//! en NOVA pur, vérifiés sur les vecteurs de FIPS 180-4 (« abc », messages de
//! 448 et 896 bits, un million de « a ») et de la RFC 4231 (cas 2 et 6).

use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct Bac(std::path::PathBuf);

impl Drop for Bac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Compile et exécute `source` ; rend les lignes de sa sortie, sans les
/// espaces que `print` ajoute après chaque argument.
fn executer(source: &str) -> Vec<String> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let bac = Bac(std::env::temp_dir().join(format!("nova_crypto_{}_{nonce}", std::process::id())));
    fs::create_dir_all(&bac.0).expect("répertoire temporaire");
    let fichier = bac.0.join("main.nx");
    let binaire = bac.0.join("programme");
    fs::write(&fichier, source).expect("écriture de la source");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&fichier)
        .arg("-o")
        .arg(&binaire)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "la compilation devrait réussir\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binaire).output().expect("exécution");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout)
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect()
}

#[test]
fn sha2_et_hmac_suivent_les_vecteurs_officiels() {
    let lignes = executer(
        r#"
use std::collections::vec::Vec;
use std::crypto;
use std::text::StringBuilder;

fn show(label: &str, digest: Vec<u8>) {
    print(label, crypto::to_hex(&digest))
}

fn main() -> i32 {
    show("sha224-abc", crypto::sha224("abc"))
    show("sha256-vide", crypto::sha256(""))
    show("sha256-abc", crypto::sha256("abc"))
    show("sha256-448", crypto::sha256("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"))
    show("sha384-abc", crypto::sha384("abc"))
    show("sha512-vide", crypto::sha512(""))
    show("sha512-896", crypto::sha512("abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"))
    let mut b = StringBuilder::new()
    let mut i: i64 = 0
    while i < 1000 {
        b.push_str("a")
        i += 1
    }
    let mille = b.to_string()
    let mut h = crypto::Sha256::new()
    let mut g = crypto::Sha512::new()
    let mut j: i64 = 0
    while j < 1000 {
        h.update(&mille)
        g.update(&mille)
        j += 1
    }
    show("sha256-million", h.finish())
    show("sha512-million", g.finish())
    show("hmac256-jefe", crypto::hmac_sha256("Jefe", "what do ya want for nothing?"))
    show("hmac512-jefe", crypto::hmac_sha512("Jefe", "what do ya want for nothing?"))
    let mut k = StringBuilder::new()
    let mut n: i64 = 0
    while n < 131 {
        k.push_byte(170)
        n += 1
    }
    let longue = k.to_string()
    show("hmac256-longue", crypto::hmac_sha256(&longue, "Test Using Larger Than Block-Size Key - Hash Key First"))
    show("hmac512-longue", crypto::hmac_sha512(&longue, "Test Using Larger Than Block-Size Key - Hash Key First"))
    let x = crypto::sha256("abc")
    let y = crypto::sha256("abc")
    let z = crypto::sha256("abd")
    print(crypto::equal(&x, &y), crypto::equal(&x, &z))
    return 0
}
"#,
    );
    let attendu = [
        "sha224-abc 23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7",
        "sha256-vide e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "sha256-abc ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "sha256-448 248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        "sha384-abc cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
        "sha512-vide cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
        "sha512-896 8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909",
        "sha256-million cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        "sha512-million e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b",
        "hmac256-jefe 5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        "hmac512-jefe 164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
        "hmac256-longue 60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
        "hmac512-longue 80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598",
        "true false",
    ];
    assert_eq!(lignes, attendu);
}

/// `update` en deux morceaux, coupés à chaque position d'un message de
/// 200 octets (tous les cas de remplissage partiel d'un bloc de 64 ou 128
/// octets), donne l'empreinte d'une traite.
#[test]
fn update_incremental_egal_au_calcul_d_une_traite() {
    let lignes = executer(
        r#"
use std::collections::vec::Vec;
use std::crypto;
use std::text;
use std::text::StringBuilder;

fn main() -> i32 {
    let mut b = StringBuilder::new()
    let mut n: u32 = 0
    while n < 200 {
        b.push_byte(text::low_byte(n))
        n += 1
    }
    let message = b.to_string()
    let entier256 = crypto::sha256(&message)
    let entier512 = crypto::sha512(&message)
    let mut ecarts: i64 = 0
    let mut coupe: usize = 0
    while coupe <= 200 {
        let debut = text::substring(&message, 0, coupe)
        let fin = text::substring(&message, coupe, 200)
        let mut h = crypto::Sha256::new()
        h.update(&debut)
        h.update(&fin)
        let d256 = h.finish()
        let mut g = crypto::Sha512::new()
        g.update(&debut)
        g.update(&fin)
        let d512 = g.finish()
        if !crypto::equal(&d256, &entier256) || !crypto::equal(&d512, &entier512) {
            ecarts += 1
        }
        coupe += 1
    }
    print(ecarts, crypto::to_hex(&entier256))
    return 0
}
"#,
    );
    let attendu = "0 1901da1c9f699b48f6b2636e65cbf73abf99d0441ef67f5c540a42f7051dec6f";
    assert_eq!(lignes, [attendu]);
}

/// SHA-1 (RFC 3174, utilisé par la poignée de main WebSocket) : vecteurs
/// officiels, le million de `a`, et un calcul coupé en deux à chaque position
/// d'un message de 200 octets.
#[test]
fn sha1_suit_les_vecteurs_officiels() {
    let lignes = executer(
        r#"
use std::collections::vec::Vec;
use std::crypto;
use std::text::StringBuilder;

fn show(label: &str, digest: Vec<u8>) {
    print(label, crypto::to_hex(&digest))
}

fn message(count: usize) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < count {
        let offset: u8 = try_as<u8>(i % 26).unwrap()
        out.push_byte(97 + offset)
        i += 1
    }
    return out.to_string()
}

fn main() -> i32 {
    show("vide", crypto::sha1(""))
    show("abc", crypto::sha1("abc"))
    show("deux-blocs", crypto::sha1("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"))
    let mut million = crypto::Sha1::new()
    let mut i: usize = 0
    while i < 1000000 {
        million.update_byte(97)
        i += 1
    }
    show("million", million.finish())
    let whole: string = message(200)
    let reference: Vec<u8> = crypto::sha1(&whole)
    let expected: string = crypto::to_hex(&reference)
    let mut same: bool = true
    let mut cut: usize = 0
    while cut <= 200 {
        let mut h = crypto::Sha1::new()
        let first: string = text_slice(&whole, 0, cut)
        let second: string = text_slice(&whole, cut, 200)
        h.update(&first)
        h.update(&second)
        let digest: Vec<u8> = h.finish()
        if crypto::to_hex(&digest) != expected {
            same = false
        }
        cut += 1
    }
    print("coupures", same)
    return 0
}

fn text_slice(value: &str, start: usize, end: usize) -> string {
    return std::text::substring(value, start, end)
}
"#,
    );
    let attendu = [
        "vide da39a3ee5e6b4b0d3255bfef95601890afd80709",
        "abc a9993e364706816aba3e25717850c26c9cd0d89d",
        "deux-blocs 84983e441c3bd26ebaae4aa1f95129e5e54670f1",
        "million 34aa973cd4c4daa4f61eeb2bdbad27316534016f",
        "coupures true",
    ];
    assert_eq!(lignes, attendu);
}
