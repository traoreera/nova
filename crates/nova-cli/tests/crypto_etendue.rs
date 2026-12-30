//! `std::crypto` étendu (nova.md §23.44) : PBKDF2/HKDF, Poly1305, ChaCha20-Poly1305 et XChaCha20, AES (CTR/GCM), X25519 et Ed25519, contre les vecteurs officiels (RFC 5869, 7914, 8439, 7748, 8032, FIPS 197, SP 800-38A/D).

mod support;

const DERIVATION_DE_CLES: &str = r####"
// Tests de std::crypto::kdf : PBKDF2-HMAC-SHA-256/512 (RFC 7914 §11 et cas
// usuels, valeurs recalculées avec hashlib.pbkdf2_hmac) et HKDF (RFC 5869,
// annexe A.1 à A.3).
use std::collections::vec::Vec;
use std::crypto;
use std::crypto::CryptoError;
use std::crypto::kdf;
use std::encoding;
use std::text;

fn hx(s: &str) -> Vec<u8> {
    return encoding::hex_decode(s).unwrap()
}

fn bytes(s: &str) -> Vec<u8> {
    return text::to_bytes(s)
}

fn repeat(byte: u8, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    while out.len() < count {
        out.push(byte)
    }
    return out
}

fn sequence(first: u8, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    let mut value: u32 = first as u32
    while out.len() < count {
        out.push(crypto::low_byte_u64((value & 255) as u64))
        value += 1
    }
    return out
}

fn same(r: Result<Vec<u8>, CryptoError>, expected: &str) -> bool {
    match r {
        Ok(v) => { return crypto::to_hex(&v) == expected },
        Err(e) => { return false },
    }
}

// 0 = Ok ; 1.. = variante de l'erreur
fn kind(r: Result<Vec<u8>, CryptoError>) -> i32 {
    match r {
        Ok(v) => { return 0 },
        Err(e) => {
            match e {
                CryptoError::InvalidKeyLength => { return 1 },
                CryptoError::InvalidNonceLength => { return 2 },
                CryptoError::InvalidInputLength => { return 3 },
                CryptoError::InvalidParameter => { return 4 },
                CryptoError::OutputTooLong => { return 5 },
                CryptoError::AuthenticationFailed => { return 6 },
                CryptoError::WeakPublicKey => { return 7 },
            }
        },
    }
}

// PBKDF2-SHA-256 d'un mot de passe et d'un sel textuels, comparé au résultat attendu.
fn p256(pw: &str, salt: &str, c: u32, l: usize, expected: &str) -> bool {
    let p = bytes(pw)
    let s = bytes(salt)
    return same(kdf::pbkdf2_hmac_sha256(&p, &s, c, l), expected)
}

fn p512(pw: &str, salt: &str, c: u32, l: usize, expected: &str) -> bool {
    let p = bytes(pw)
    let s = bytes(salt)
    return same(kdf::pbkdf2_hmac_sha512(&p, &s, c, l), expected)
}

// HKDF-SHA-256 sur des entrées hexadécimales.
fn hk256(salt: &str, ikm: &str, info: &str, l: usize, expected: &str) -> bool {
    let s = hx(salt)
    let k = hx(ikm)
    let i = hx(info)
    return same(kdf::hkdf_sha256(&s, &k, &i, l), expected)
}

fn hk512(salt: &str, ikm: &str, info: &str, l: usize, expected: &str) -> bool {
    let s = hx(salt)
    let k = hx(ikm)
    let i = hx(info)
    return same(kdf::hkdf_sha512(&s, &k, &i, l), expected)
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ----- PBKDF2-HMAC-SHA-256 -----
    check(&mut failures, p256("password", "salt", 1, 32, "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"), "pbkdf2-sha256 c=1")
    check(&mut failures, p256("password", "salt", 2, 32, "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"), "pbkdf2-sha256 c=2")
    check(&mut failures, p256("password", "salt", 4096, 32, "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"), "pbkdf2-sha256 c=4096")
    check(&mut failures, p256("passwordPASSWORDpassword", "saltSALTsaltSALTsaltSALTsaltSALTsalt", 4096, 40, "348c89dbcbd32b2f32d814b8116e84cf2b17347ebc1800181c4e2a1fb8dd53e1c635518c7dac47e9"), "pbkdf2-sha256 40 octets, deux blocs")
    let nul_pw = hx("7061737300776f7264")
    let nul_salt = hx("7361006c74")
    check(&mut failures, same(kdf::pbkdf2_hmac_sha256(&nul_pw, &nul_salt, 4096, 16), "89b69d0516f829893c696226650a8687"), "pbkdf2-sha256 octets nuls")
    check(&mut failures, p256("passwd", "salt", 1, 64, "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783"), "pbkdf2-sha256 RFC 7914 §11 (c=1)")
    check(&mut failures, p256("Password", "NaCl", 80000, 64, "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56a1d425a1225833549adb841b51c9b3176a272bdebba1d078478f62b397f33c8d"), "pbkdf2-sha256 RFC 7914 §11 (c=80000)")
    check(&mut failures, p256("", "salt", 1, 20, "f135c27993baf98773c5cdb40a5706ce6a345cde"), "pbkdf2-sha256 mot de passe vide")
    check(&mut failures, p256("password", "", 3, 70, "02048ce01cff51053aa4002a47f6ce3d1e123a76a6b178a8790d8b7c0906360683304e3132be4233ccc37935a8be843a1cf838e02ffb60ead821ea65e33766da6f31b20aace6"), "pbkdf2-sha256 sel vide, 70 octets")
    let long_key = repeat(0x6b, 100)
    let short_salt = bytes("s")
    check(&mut failures, same(kdf::pbkdf2_hmac_sha256(&long_key, &short_salt, 5, 33), "ae28d0c984d518ce78df9d4a437e52947cd3a9f5616eef9443e7de8b17e8c1cd7c"), "pbkdf2-sha256 mot de passe plus long qu'un bloc")
    check(&mut failures, p256("password", "salt", 1, 0, ""), "pbkdf2-sha256 longueur nulle")

    // ----- PBKDF2-HMAC-SHA-512 -----
    check(&mut failures, p512("password", "salt", 1, 64, "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252c02d470a285a0501bad999bfe943c08f050235d7d68b1da55e63f73b60a57fce"), "pbkdf2-sha512 c=1")
    check(&mut failures, p512("password", "salt", 2, 64, "e1d9c16aa681708a45f5c7c4e215ceb66e011a2e9f0040713f18aefdb866d53cf76cab2868a39b9f7840edce4fef5a82be67335c77a6068e04112754f27ccf4e"), "pbkdf2-sha512 c=2")
    check(&mut failures, p512("password", "salt", 4096, 64, "d197b1b33db0143e018b12f3d1d1479e6cdebdcc97c5c0f87f6902e072f457b5143f30602641b3d55cd335988cb36b84376060ecd532e039b742a239434af2d5"), "pbkdf2-sha512 c=4096")
    check(&mut failures, p512("passwordPASSWORDpassword", "saltSALTsaltSALTsaltSALTsaltSALTsalt", 4096, 100, "8c0511f4c6e597c6ac6315d8f0362e225f3c501495ba23b868c005174dc4ee71115b59f9e60cd9532fa33e0f75aefe30225c583a186cd82bd4daea9724a3d3b804f75bdd41494fa324cab24bcc680fb3b96a30cf5d21fac3c2875913919f3399b1d9ce7e"), "pbkdf2-sha512 100 octets, deux blocs")
    let long_key2 = repeat(0x6b, 200)
    check(&mut failures, same(kdf::pbkdf2_hmac_sha512(&long_key2, &short_salt, 3, 130), "3de02a478606e509e0234896722a15b7200f4de869f195f7f3eb417de797867ff37baf740d9caec725de934d534ae81cb10c5e352998ad6bc728e38b59409460a6770997f8196e1a000b0e38f34c10d9c959861477fa9ab1928f23028186b587480b6b375c293d5466e955766fa6a0cebab7a4675eba8d7088f0b5e43803a35768fb"), "pbkdf2-sha512 clé de 200 octets, 130 octets")

    // ----- erreurs de PBKDF2 -----
    let pw = bytes("password")
    let salt = bytes("salt")
    check(&mut failures, kind(kdf::pbkdf2_hmac_sha256(&pw, &salt, 0, 32)) == 4, "pbkdf2-sha256 0 itération : InvalidParameter")
    check(&mut failures, kind(kdf::pbkdf2_hmac_sha512(&pw, &salt, 0, 32)) == 4, "pbkdf2-sha512 0 itération : InvalidParameter")
    check(&mut failures, kind(kdf::pbkdf2_hmac_sha256(&pw, &salt, 1, 1048577)) == 5, "pbkdf2-sha256 sortie trop longue : OutputTooLong")
    check(&mut failures, kind(kdf::pbkdf2_hmac_sha512(&pw, &salt, 1, 4000000000)) == 5, "pbkdf2-sha512 sortie énorme : OutputTooLong")

    // ----- HKDF-SHA-256, RFC 5869 annexe A -----
    let ikm1 = repeat(0x0b, 22)
    let salt1 = sequence(0, 13)
    let info1 = sequence(0xf0, 10)
    let empty: Vec<u8> = Vec::new()
    let prk_a1 = kdf::hkdf_extract_sha256(&salt1, &ikm1)
    check(&mut failures, crypto::to_hex(&prk_a1) == "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5", "hkdf A.1 PRK")
    check(&mut failures, same(kdf::hkdf_sha256(&salt1, &ikm1, &info1, 42), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"), "hkdf A.1 OKM")
    check(&mut failures, same(kdf::hkdf_expand_sha256(&prk_a1, &info1, 42), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"), "hkdf A.1 expand seul")
    let ikm2 = sequence(0, 80)
    let salt2 = sequence(0x60, 80)
    let info2 = sequence(0xb0, 80)
    check(&mut failures, same(kdf::hkdf_sha256(&salt2, &ikm2, &info2, 82), "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87"), "hkdf A.2 (entrées longues, 82 octets)")
    check(&mut failures, same(kdf::hkdf_sha256(&empty, &ikm1, &empty, 42), "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"), "hkdf A.3 (sel et info vides)")
    let prk_a3 = kdf::hkdf_extract_sha256(&empty, &ikm1)
    check(&mut failures, crypto::to_hex(&prk_a3) == "19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04", "hkdf A.3 PRK")

    // ----- HKDF-SHA-512 (valeurs de la bibliothèque `cryptography`) -----
    check(&mut failures, same(kdf::hkdf_sha512(&salt1, &ikm1, &info1, 42), "832390086cda71fb47625bb5ceb168e4c8e26a1a16ed34d9fc7fe92c1481579338da362cb8d9f925d7cb"), "hkdf-sha512 A.1")
    check(&mut failures, same(kdf::hkdf_sha512(&empty, &ikm1, &empty, 42), "f5fa02b18298a72a8c23898a8703472c6eb179dc204c03425c970e3b164bf90fff22d04836d0e2343bac"), "hkdf-sha512 A.3")

    // ----- limites de HKDF -----
    check(&mut failures, same(kdf::hkdf_sha256(&salt1, &ikm1, &info1, 0), ""), "hkdf longueur nulle")
    check(&mut failures, kind(kdf::hkdf_sha256(&salt1, &ikm1, &info1, 8160)) == 0, "hkdf-sha256 255 blocs accepté")
    check(&mut failures, kind(kdf::hkdf_sha256(&salt1, &ikm1, &info1, 8161)) == 5, "hkdf-sha256 8161 octets : OutputTooLong")
    check(&mut failures, kind(kdf::hkdf_sha512(&salt1, &ikm1, &info1, 16321)) == 5, "hkdf-sha512 16321 octets : OutputTooLong")
    let short_prk = repeat(1, 31)
    let short_prk2 = repeat(1, 63)
    check(&mut failures, kind(kdf::hkdf_expand_sha256(&short_prk, &info1, 10)) == 1, "hkdf-expand PRK trop court : InvalidKeyLength")
    check(&mut failures, kind(kdf::hkdf_expand_sha512(&short_prk2, &info1, 10)) == 1, "hkdf-expand-sha512 PRK trop court : InvalidKeyLength")

    // ----- HMAC sur octets : RFC 4231 cas 2 -----
    let jefe = bytes("Jefe")
    let what = bytes("what do ya want for nothing?")
    let mac256 = kdf::hmac_sha256_bytes(&jefe, &what)
    let mac512 = kdf::hmac_sha512_bytes(&jefe, &what)
    check(&mut failures, crypto::to_hex(&mac256) == "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843", "hmac_sha256_bytes RFC 4231 cas 2")
    check(&mut failures, crypto::to_hex(&mac512) == "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737", "hmac_sha512_bytes RFC 4231 cas 2")

    // ----- descriptions des erreurs -----
    let e1 = CryptoError::InvalidKeyLength
    let e2 = CryptoError::InvalidNonceLength
    let e3 = CryptoError::InvalidInputLength
    let e4 = CryptoError::InvalidParameter
    let e5 = CryptoError::OutputTooLong
    let e6 = CryptoError::AuthenticationFailed
    let e7 = CryptoError::WeakPublicKey
    check(&mut failures, e1.message() == "taille de clé incorrecte", "message InvalidKeyLength")
    check(&mut failures, e2.message() == "taille de nonce incorrecte", "message InvalidNonceLength")
    check(&mut failures, e3.message() == "taille d'entrée incorrecte", "message InvalidInputLength")
    check(&mut failures, e4.message() == "paramètre invalide", "message InvalidParameter")
    check(&mut failures, e5.message() == "sortie demandée trop longue", "message OutputTooLong")
    check(&mut failures, e6.message() == "authentification échouée", "message AuthenticationFailed")
    check(&mut failures, e7.message() == "clé publique d'ordre faible", "message WeakPublicKey")
    return finish(failures)
}
"####;

const CHACHA_ET_POLY1305: &str = r####"
// Tests de std::crypto::{poly1305, chacha} : vecteurs de la RFC 8439 (§2.3.2,
// §2.4.2, §2.5.2, §2.6.2, §2.8.2, annexe A.3), de HChaCha20 / XChaCha20-Poly1305
// (draft-irtf-cfrg-xchacha-03) et empreintes de comparaisons croisées avec la
// bibliothèque Python `cryptography` (OpenSSL) sur des entrées de toutes les
// longueurs 0..=200.
use std::collections::vec::Vec;
use std::crypto;
use std::crypto::CryptoError;
use std::crypto::chacha;
use std::crypto::poly1305;
use std::encoding;
use std::text;

fn hx(s: &str) -> Vec<u8> {
    return encoding::hex_decode(s).unwrap()
}

fn bytes(s: &str) -> Vec<u8> {
    return text::to_bytes(s)
}

// Octets (graine * 31 + i * 7 + 3) mod 256, i = 0..count.
fn pattern(seed: u32, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u32 = 0
    while (i as usize) < count {
        out.push(crypto::low_byte_u64(((seed * 31 + i * 7 + 3) & 255) as u64))
        i += 1
    }
    return out
}

fn repeat(byte: u8, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    while out.len() < count {
        out.push(byte)
    }
    return out
}

fn same(r: Result<Vec<u8>, CryptoError>, expected: &str) -> bool {
    match r {
        Ok(v) => { return crypto::to_hex(&v) == expected },
        Err(e) => { return false },
    }
}

// 0 = Ok ; 1.. = variante de l'erreur
fn kind(r: Result<Vec<u8>, CryptoError>) -> i32 {
    match r {
        Ok(v) => { return 0 },
        Err(e) => {
            match e {
                CryptoError::InvalidKeyLength => { return 1 },
                CryptoError::InvalidNonceLength => { return 2 },
                CryptoError::InvalidInputLength => { return 3 },
                CryptoError::InvalidParameter => { return 4 },
                CryptoError::OutputTooLong => { return 5 },
                CryptoError::AuthenticationFailed => { return 6 },
                CryptoError::WeakPublicKey => { return 7 },
            }
        },
    }
}

fn append(acc: &mut Vec<u8>, more: &Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        acc.push(*more.get(i))
        i += 1
    }
}

fn digest_hex(acc: &Vec<u8>) -> string {
    let text_form: string = text::from_bytes(acc)
    let digest = crypto::sha256(&text_form)
    return crypto::to_hex(&digest)
}

fn poly(key: &str, message: &str, expected: &str) -> bool {
    let k = hx(key)
    let m = hx(message)
    return same(poly1305::mac(&k, &m), expected)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let key = hx("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    let plain = bytes("Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.")
    let empty: Vec<u8> = Vec::new()
    let plain_hex: string = crypto::to_hex(&plain)

    // ----- ChaCha20 : RFC 8439 -----
    let n_block = hx("000000090000004a00000000")
    check(&mut failures, same(chacha::chacha20_block(&key, &n_block, 1), "10f1e7e4d13b5915500fdd1fa32071c4c7d1f4c733c068030422aa9ac3d46c4ed2826446079faa0914c2d705d98b02a2b5129cd1de164eb9cbd083e8a2503c4e"), "chacha20 bloc §2.3.2")
    let n_enc = hx("000000000000004a00000000")
    check(&mut failures, same(chacha::chacha20_xor(&key, &n_enc, 1, &plain), "6e2e359a2568f98041ba0728dd0d6981e97e7aec1d4360c20a27afccfd9fae0bf91b65c5524733ab8f593dabcd62b3571639d624e65152ab8f530c359f0861d807ca0dbf500d6a6156a38e088a22b65e52bc514d16ccf806818ce91ab77937365af90bbf74a35be6b40b8eedf2785e42874d"), "chacha20 chiffrement §2.4.2")
    let ct = chacha::chacha20_xor(&key, &n_enc, 1, &plain).unwrap()
    check(&mut failures, same(chacha::chacha20_xor(&key, &n_enc, 1, &ct), &plain_hex), "chacha20 déchiffre par le même appel")
    check(&mut failures, kind(chacha::chacha20_xor(&key, &n_enc, 1, &empty)) == 0, "chacha20 message vide")
    check(&mut failures, kind(chacha::chacha20_xor(&key, &n_enc, 4294967295, &plain)) == 5, "chacha20 compteur qui déborde : OutputTooLong")
    check(&mut failures, kind(chacha::chacha20_xor(&key, &n_enc, 4294967295, &empty)) == 0, "chacha20 vide au dernier compteur")
    let short_key = repeat(1, 31)
    let short_nonce = repeat(1, 11)
    check(&mut failures, kind(chacha::chacha20_xor(&short_key, &n_enc, 0, &plain)) == 1, "chacha20 clé de 31 octets")
    check(&mut failures, kind(chacha::chacha20_xor(&key, &short_nonce, 0, &plain)) == 2, "chacha20 nonce de 11 octets")
    check(&mut failures, kind(chacha::chacha20_block(&short_key, &n_enc, 0)) == 1, "chacha20_block clé trop courte")

    // ----- Poly1305 : RFC 8439 §2.5.2 et annexe A.3 -----
    check(&mut failures, poly("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b", "43727970746f6772617068696320466f72756d2052657365617263682047726f7570", "a8061dc1305136c6c22b8baf0c0127a9"), "poly1305 §2.5.2")
    check(&mut failures, poly("0200000000000000000000000000000000000000000000000000000000000000", "ffffffffffffffffffffffffffffffff", "03000000000000000000000000000000"), "poly1305 cas limite 1")
    check(&mut failures, poly("02000000000000000000000000000000ffffffffffffffffffffffffffffffff", "02000000000000000000000000000000", "03000000000000000000000000000000"), "poly1305 cas limite 2")
    check(&mut failures, poly("0100000000000000000000000000000000000000000000000000000000000000", "fffffffffffffffffffffffffffffffff0ffffffffffffffffffffffffffffff11000000000000000000000000000000", "05000000000000000000000000000000"), "poly1305 cas limite 3")
    check(&mut failures, poly("0100000000000000000000000000000000000000000000000000000000000000", "fffffffffffffffffffffffffffffffffbfefefefefefefefefefefefefefefe01010101010101010101010101010101", "00000000000000000000000000000000"), "poly1305 cas limite 4")
    check(&mut failures, poly("0200000000000000000000000000000000000000000000000000000000000000", "fdffffffffffffffffffffffffffffff", "faffffffffffffffffffffffffffffff"), "poly1305 cas limite 5")
    check(&mut failures, poly("0100000000000000000000000000000000000000000000000000000000000000", "e33594d7505e43b900000000000000003394d7505e4379cd010000000000000000000000000000000000000000000000", "16ca6b28afa1bc860200000000000000"), "poly1305 cas limite 6")
    check(&mut failures, poly("0000000000000000000000000000000000000000000000000000000000000000", "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000", "00000000000000000000000000000000"), "poly1305 cas limite 7")
    check(&mut failures, poly("0000000000000000000000000000000036e5f6b5c5e06070f0efca96227a863e", "416e79207375626d697373696f6e20746f20746865204945544620696e74656e6465642062792074686520436f6e7472696275746f7220666f72207075626c69636174696f6e20617320616c6c206f722070617274206f6620616e204945544620496e7465726e65742d4472616674206f722052464320616e6420616e792073746174656d656e74206d6164652077697468696e2074686520636f6e74657874206f6620616e204945544620616374697669747920697320636f6e7369646572656420616e20224945544620436f6e747269627574696f6e222e20537563682073746174656d656e747320696e636c756465206f72616c2073746174656d656e747320696e20494554462073657373696f6e732c2061732077656c6c206173207772697474656e20616e6420656c656374726f6e696320636f6d6d756e69636174696f6e73206d61646520617420616e792074696d65206f7220706c6163652c207768696368206172652061646472657373656420746f", "36e5f6b5c5e06070f0efca96227a863e"), "poly1305 cas limite 8")
    check(&mut failures, poly("36e5f6b5c5e06070f0efca96227a863e00000000000000000000000000000000", "416e79207375626d697373696f6e20746f20746865204945544620696e74656e6465642062792074686520436f6e7472696275746f7220666f72207075626c69636174696f6e20617320616c6c206f722070617274206f6620616e204945544620496e7465726e65742d4472616674206f722052464320616e6420616e792073746174656d656e74206d6164652077697468696e2074686520636f6e74657874206f6620616e204945544620616374697669747920697320636f6e7369646572656420616e20224945544620436f6e747269627574696f6e222e20537563682073746174656d656e747320696e636c756465206f72616c2073746174656d656e747320696e20494554462073657373696f6e732c2061732077656c6c206173207772697474656e20616e6420656c656374726f6e696320636f6d6d756e69636174696f6e73206d61646520617420616e792074696d65206f7220706c6163652c207768696368206172652061646472657373656420746f", "f3477e7cd95417af89a6b8794c310cf0"), "poly1305 cas limite 9")
    let poly_key = repeat(7, 32)
    check(&mut failures, kind(poly1305::mac(&poly_key, &empty)) == 0, "poly1305 message vide")
    let key31 = repeat(7, 31)
    let key33 = repeat(7, 33)
    check(&mut failures, kind(poly1305::mac(&key31, &empty)) == 1, "poly1305 clé de 31 octets")
    check(&mut failures, kind(poly1305::mac(&key33, &empty)) == 1, "poly1305 clé de 33 octets")
    let mut acc: Vec<u8> = Vec::new()
    let mut n: u32 = 0
    while n <= 100 {
        let k = pattern(n + 7, 32)
        let m = pattern(n + 9, n as usize)
        let tag = poly1305::mac(&k, &m).unwrap()
        append(&mut acc, &tag)
        n += 1
    }
    check(&mut failures, digest_hex(&acc) == "08ea4c0a7b0b482662a7f75797f5e37988a1e24e4c20714ad0fca87191564b38", "poly1305 : 101 longueurs croisées avec OpenSSL")
    let mut acc2: Vec<u8> = Vec::new()
    n = 0
    while n < 70 {
        let k = repeat(255, 32)
        let m = repeat(255, n as usize)
        let tag = poly1305::mac(&k, &m).unwrap()
        append(&mut acc2, &tag)
        n += 1
    }
    check(&mut failures, digest_hex(&acc2) == "d5c2e7dafe91b1e35a5f2f04a983e0129b418819af126b9010d418ac6560b9f1", "poly1305 : messages 0xff, clé maximale")

    // ----- flux ChaCha20 sur toutes les longueurs -----
    let mut acc3: Vec<u8> = Vec::new()
    n = 0
    while n <= 200 {
        let k = pattern(n, 32)
        let nn = pattern(n + 1, 12)
        let d = pattern(n + 5, n as usize)
        let x = chacha::chacha20_xor(&k, &nn, 5, &d).unwrap()
        append(&mut acc3, &x)
        n += 1
    }
    check(&mut failures, digest_hex(&acc3) == "a345d91c99ad65d371482528bfe8db4f0b0b4eb6b85f27b8946f446a3a9e91a2", "chacha20 : 201 longueurs croisées avec OpenSSL")

    // ----- AEAD ChaCha20-Poly1305 : RFC 8439 §2.6.2 et §2.8.2 -----
    let akey = hx("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f")
    let anonce = hx("070000004041424344454647")
    let aad = hx("50515253c0c1c2c3c4c5c6c7")
    let sealed = chacha::seal(&akey, &anonce, &aad, &plain)
    check(&mut failures, same(chacha::seal(&akey, &anonce, &aad, &plain), "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc3ff4def08e4b7a9de576d26586cec64b61161ae10b594f09e26a7e902ecbd0600691"), "aead §2.8.2 : chiffré et tag")
    let boxed = chacha::seal(&akey, &anonce, &aad, &plain).unwrap()
    check(&mut failures, boxed.len() == plain.len() + 16, "aead : longueur = clair + 16")
    check(&mut failures, same(chacha::open(&akey, &anonce, &aad, &boxed), &plain_hex), "aead : open rend le clair")
    let bare = chacha::seal(&akey, &anonce, &empty, &empty).unwrap()
    check(&mut failures, bare.len() == 16, "aead : tout vide = tag seul")
    check(&mut failures, kind(chacha::open(&akey, &anonce, &empty, &bare)) == 0, "aead : tout vide s'ouvre")

    // altérations : chaque octet du chiffré, du tag, de l'aad, la clé, le nonce
    let mut flipped_all = true
    let mut b: usize = 0
    while b < boxed.len() {
        let mut bad: Vec<u8> = Vec::new()
        append(&mut bad, &boxed)
        let old: u8 = *bad.get(b)
        bad.set(b, old ^ 1)
        if kind(chacha::open(&akey, &anonce, &aad, &bad)) != 6 {
            flipped_all = false
        }
        b += 1
    }
    check(&mut failures, flipped_all, "aead : toute altération d'un octet est rejetée (AuthenticationFailed)")
    let other_aad = hx("50515253c0c1c2c3c4c5c6c8")
    check(&mut failures, kind(chacha::open(&akey, &anonce, &other_aad, &boxed)) == 6, "aead : aad différente rejetée")
    check(&mut failures, kind(chacha::open(&akey, &anonce, &empty, &boxed)) == 6, "aead : aad omise rejetée")
    let other_nonce = hx("070000004041424344454648")
    check(&mut failures, kind(chacha::open(&akey, &other_nonce, &aad, &boxed)) == 6, "aead : autre nonce rejeté")
    check(&mut failures, kind(chacha::open(&key, &anonce, &aad, &boxed)) == 6, "aead : autre clé rejetée")
    let mut truncated: Vec<u8> = Vec::new()
    b = 0
    while b + 1 < boxed.len() {
        truncated.push(*boxed.get(b))
        b += 1
    }
    check(&mut failures, kind(chacha::open(&akey, &anonce, &aad, &truncated)) == 6, "aead : message tronqué rejeté")
    let tiny = repeat(0, 15)
    check(&mut failures, kind(chacha::open(&akey, &anonce, &aad, &tiny)) == 6, "aead : moins de 16 octets rejeté")
    check(&mut failures, kind(chacha::open(&akey, &anonce, &aad, &empty)) == 6, "aead : entrée vide rejetée")
    check(&mut failures, kind(chacha::seal(&short_key, &anonce, &aad, &plain)) == 1, "aead seal : clé trop courte")
    check(&mut failures, kind(chacha::seal(&akey, &short_nonce, &aad, &plain)) == 2, "aead seal : nonce trop court")
    check(&mut failures, kind(chacha::open(&short_key, &anonce, &aad, &boxed)) == 1, "aead open : clé trop courte")
    check(&mut failures, kind(chacha::open(&akey, &short_nonce, &aad, &boxed)) == 2, "aead open : nonce trop court")
    let seal_check = kind(sealed)
    check(&mut failures, seal_check == 0, "aead : seal réussit")

    let mut acc4: Vec<u8> = Vec::new()
    n = 0
    while n <= 200 {
        let k = pattern(n, 32)
        let nn = pattern(n + 1, 12)
        let ad = pattern(n + 2, (n % 37) as usize)
        let d = pattern(n + 3, n as usize)
        let x = chacha::seal(&k, &nn, &ad, &d).unwrap()
        append(&mut acc4, &x)
        let back = chacha::open(&k, &nn, &ad, &x).unwrap()
        if back.len() != d.len() {
            failures += 1
        }
        n += 1
    }
    check(&mut failures, digest_hex(&acc4) == "ff5a9ff6c8cd8655561a743022c6fef4d820835fff4eb82949419fd5c9c5c92f", "aead : 201 longueurs croisées avec OpenSSL")

    // ----- HChaCha20 et XChaCha20-Poly1305 -----
    let hn = hx("000000090000004a0000000031415927")
    check(&mut failures, same(chacha::hchacha20(&key, &hn), "82413b4227b27bfed30e42508a877d73a0f9e4d58a74a853c12ec41326d3ecdc"), "hchacha20 (draft xchacha §2.2.1)")
    check(&mut failures, kind(chacha::hchacha20(&key, &n_block)) == 2, "hchacha20 : nonce de 12 octets refusé")
    check(&mut failures, kind(chacha::hchacha20(&short_key, &hn)) == 1, "hchacha20 : clé trop courte")
    let xnonce = hx("404142434445464748494a4b4c4d4e4f5051525354555657")
    check(&mut failures, same(chacha::xseal(&akey, &xnonce, &aad, &plain), "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b4522f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff921f9664c97637da9768812f615c68b13b52ec0875924c1c7987947deafd8780acf49"), "xchacha20-poly1305 (draft A.3.1)")
    let xboxed = chacha::xseal(&akey, &xnonce, &aad, &plain).unwrap()
    check(&mut failures, same(chacha::xopen(&akey, &xnonce, &aad, &xboxed), &plain_hex), "xchacha20-poly1305 : open rend le clair")
    check(&mut failures, kind(chacha::xopen(&akey, &xnonce, &empty, &xboxed)) == 6, "xchacha20-poly1305 : aad omise rejetée")
    check(&mut failures, kind(chacha::xopen(&akey, &anonce, &aad, &xboxed)) == 2, "xchacha20-poly1305 : nonce de 12 octets refusé")
    check(&mut failures, kind(chacha::xseal(&akey, &anonce, &aad, &plain)) == 2, "xseal : nonce de 12 octets refusé")
    check(&mut failures, kind(chacha::xseal(&short_key, &xnonce, &aad, &plain)) == 1, "xseal : clé trop courte")
    let mut acc5: Vec<u8> = Vec::new()
    n = 0
    while n <= 200 {
        let k = pattern(n, 32)
        let nn = pattern(n + 1, 24)
        let ad = pattern(n + 2, (n % 37) as usize)
        let d = pattern(n + 3, n as usize)
        let x = chacha::xseal(&k, &nn, &ad, &d).unwrap()
        append(&mut acc5, &x)
        let back = chacha::xopen(&k, &nn, &ad, &x).unwrap()
        if back.len() != d.len() {
            failures += 1
        }
        n += 1
    }
    check(&mut failures, digest_hex(&acc5) == "1085d05c2b31897b35b18028538d7f89b1f519e6717367c8e83a677908c94c75", "xchacha20-poly1305 : 201 longueurs (référence Python)")
    return finish(failures)
}
"####;

const AES_CTR_ET_GCM: &str = r####"
// Tests de std::crypto::aes : FIPS 197 (annexe B et C : AES-128/192/256),
// NIST SP 800-38A (CTR, F.5), AES-GCM (cas de test 1 à 6, 7 à 12 et 13 à 18 du
// document de McGrew et Viega « The Galois/Counter Mode of Operation »,
// SP 800-38D) recoupés avec la bibliothèque Python `cryptography` (OpenSSL)
// et avec une référence GCM en Python pur pour les IV de moins de 8 octets.
use std::collections::vec::Vec;
use std::crypto;
use std::crypto::CryptoError;
use std::crypto::aes;
use std::encoding;
use std::text;

fn hx(s: &str) -> Vec<u8> {
    return encoding::hex_decode(s).unwrap()
}

// Octets (graine * 31 + i * 7 + 3) mod 256, i = 0..count.
fn pattern(seed: u32, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u32 = 0
    while (i as usize) < count {
        out.push(crypto::low_byte_u64(((seed * 31 + i * 7 + 3) & 255) as u64))
        i += 1
    }
    return out
}

fn repeat(byte: u8, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    while out.len() < count {
        out.push(byte)
    }
    return out
}

fn same(r: Result<Vec<u8>, CryptoError>, expected: &str) -> bool {
    match r {
        Ok(v) => { return crypto::to_hex(&v) == expected },
        Err(e) => { return false },
    }
}

// 0 = Ok ; 1.. = variante de l'erreur
fn kind(r: Result<Vec<u8>, CryptoError>) -> i32 {
    match r {
        Ok(v) => { return 0 },
        Err(e) => {
            match e {
                CryptoError::InvalidKeyLength => { return 1 },
                CryptoError::InvalidNonceLength => { return 2 },
                CryptoError::InvalidInputLength => { return 3 },
                CryptoError::InvalidParameter => { return 4 },
                CryptoError::OutputTooLong => { return 5 },
                CryptoError::AuthenticationFailed => { return 6 },
                CryptoError::WeakPublicKey => { return 7 },
            }
        },
    }
}

fn append(acc: &mut Vec<u8>, more: &Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        acc.push(*more.get(i))
        i += 1
    }
}

fn digest_hex(acc: &Vec<u8>) -> string {
    let text_form: string = text::from_bytes(acc)
    let digest = crypto::sha256(&text_form)
    return crypto::to_hex(&digest)
}

// Chiffre `block` sous `key`, compare à `expected`, déchiffre `expected`.
fn block_ok(key: &str, block: &str, expected: &str) -> bool {
    let k = hx(key)
    let b = hx(block)
    let e = hx(expected)
    return same(aes::encrypt_block(&k, &b), expected) && same(aes::decrypt_block(&k, &e), block)
}

fn gcm_ok(key: &str, iv: &str, aad: &str, plain: &str, expected: &str) -> bool {
    let k = hx(key)
    let i = hx(iv)
    let a = hx(aad)
    let p = hx(plain)
    let sealed = hx(expected)
    if !same(aes::gcm_seal(&k, &i, &a, &p), expected) {
        return false
    }
    return same(aes::gcm_open(&k, &i, &a, &sealed), plain)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let empty: Vec<u8> = Vec::new()

    // ----- blocs : FIPS 197 annexes B et C, SP 800-38A F.1.1 -----
    check(&mut failures, block_ok("000102030405060708090a0b0c0d0e0f", "00112233445566778899aabbccddeeff", "69c4e0d86a7b0430d8cdb78070b4c55a"), "bloc FIPS 197 C.1 AES-128")
    check(&mut failures, block_ok("000102030405060708090a0b0c0d0e0f1011121314151617", "00112233445566778899aabbccddeeff", "dda97ca4864cdfe06eaf70a0ec0d7191"), "bloc FIPS 197 C.2 AES-192")
    check(&mut failures, block_ok("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f", "00112233445566778899aabbccddeeff", "8ea2b7ca516745bfeafc49904b496089"), "bloc FIPS 197 C.3 AES-256")
    check(&mut failures, block_ok("2b7e151628aed2a6abf7158809cf4f3c", "3243f6a8885a308d313198a2e0370734", "3925841d02dc09fbdc118597196a0b32"), "bloc FIPS 197 annexe B")
    check(&mut failures, block_ok("2b7e151628aed2a6abf7158809cf4f3c", "6bc1bee22e409f96e93d7e117393172a", "3ad77bb40d7a3660a89ecaf32466ef97"), "bloc SP 800-38A F.1.1")

    // ----- tailles de clé et de bloc incorrectes -----
    let k16 = repeat(1, 16)
    let blk = repeat(2, 16)
    let r5 = repeat(1, 5)
    let r7 = repeat(1, 7)
    let r15 = repeat(1, 15)
    let r20 = repeat(1, 20)
    let r33 = repeat(1, 33)
    let b15 = repeat(2, 15)
    let b17 = repeat(2, 17)
    let zero12 = repeat(0, 12)
    let zero15 = repeat(0, 15)
    check(&mut failures, kind(aes::encrypt_block(&r15, &blk)) == 1, "clé de 15 octets : InvalidKeyLength")
    check(&mut failures, kind(aes::encrypt_block(&r20, &blk)) == 1, "clé de 20 octets : InvalidKeyLength")
    check(&mut failures, kind(aes::encrypt_block(&empty, &blk)) == 1, "clé vide : InvalidKeyLength")
    check(&mut failures, kind(aes::decrypt_block(&r33, &blk)) == 1, "déchiffrement, clé de 33 octets")
    check(&mut failures, kind(aes::encrypt_block(&k16, &b15)) == 3, "bloc de 15 octets : InvalidInputLength")
    check(&mut failures, kind(aes::encrypt_block(&k16, &b17)) == 3, "bloc de 17 octets : InvalidInputLength")
    check(&mut failures, kind(aes::decrypt_block(&k16, &empty)) == 3, "bloc vide : InvalidInputLength")
    check(&mut failures, kind(aes::ctr_xor(&k16, &zero15, &blk)) == 2, "CTR : compteur de 15 octets")
    check(&mut failures, kind(aes::ctr_xor(&r5, &blk, &blk)) == 1, "CTR : clé de 5 octets")
    check(&mut failures, kind(aes::gcm_seal(&r7, &zero12, &empty, &blk)) == 1, "GCM seal : clé de 7 octets")
    check(&mut failures, kind(aes::gcm_seal(&k16, &empty, &empty, &blk)) == 2, "GCM seal : IV vide : InvalidNonceLength")
    check(&mut failures, kind(aes::gcm_open(&k16, &empty, &empty, &blk)) == 2, "GCM open : IV vide : InvalidNonceLength")
    check(&mut failures, kind(aes::gcm_open(&r7, &zero12, &empty, &blk)) == 1, "GCM open : clé de 7 octets")

    // ----- CTR : SP 800-38A F.5.1 et F.5.5 -----
    let sp_pt = hx("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710")
    let sp_ctr = hx("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff")
    let sp_k1 = hx("2b7e151628aed2a6abf7158809cf4f3c")
    let sp_k3 = hx("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4")
    check(&mut failures, same(aes::ctr_xor(&sp_k1, &sp_ctr, &sp_pt), "874d6191b620e3261bef6864990db6ce9806f66b7970fdff8617187bb9fffdff5ae4df3edbd5d35e5b4f09020db03eab1e031dda2fbe03d1792170a0f3009cee"), "CTR-AES128 F.5.1 (4 blocs)")
    check(&mut failures, same(aes::ctr_xor(&sp_k3, &sp_ctr, &sp_pt), "601ec313775789a5b7a7f504bbf3d228f443e3ca4d62b59aca84e990cacaf5c52b0930daa23de94ce87017ba2d84988ddfc9c58db67aada613c2dd08457941a6"), "CTR-AES256 F.5.5 (4 blocs)")
    let ctr_ct = aes::ctr_xor(&sp_k1, &sp_ctr, &sp_pt).unwrap()
    check(&mut failures, same(aes::ctr_xor(&sp_k1, &sp_ctr, &ctr_ct), "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710"), "CTR déchiffre par le même appel")
    check(&mut failures, kind(aes::ctr_xor(&sp_k1, &sp_ctr, &empty)) == 0, "CTR sur un message vide")
    let d90 = pattern(1, 70)
    let wrap1 = hx("00000000000000000000000fffffffff")
    let wrap2 = hx("ffffffffffffffffffffffffffffffff")
    check(&mut failures, same(aes::ctr_xor(&sp_k1, &wrap1, &d90), "cc726691e44035a8131bd3f57c49ed9ce014bf27a39b0e009660b98b6a721a9d60d89dddce91ed33ba647c1ce33baa70ea01253e87aa01e8c812995b580699b1b635950a2d72"), "CTR : retenue au-delà de 32 bits")
    check(&mut failures, same(aes::ctr_xor(&sp_k1, &wrap2, &d90), "a8dbb6367cb2caa75351147549032e27ef6ecbabb40d2570f49328985ff6a094551b6d572a94928c94b52ef6912f0bade546ae74c6ec7ea1d5a68c8ff93fcb52a4758f3c8bd0"), "CTR : repli du compteur de 128 bits")

    // ----- GCM : cas de test de McGrew et Viega -----
    check(&mut failures, gcm_ok("00000000000000000000000000000000", "000000000000000000000000", "", "", "58e2fccefa7e3061367f1d57a4e7455a"), "GCM cas 1")
    check(&mut failures, gcm_ok("00000000000000000000000000000000", "000000000000000000000000", "", "00000000000000000000000000000000", "0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf"), "GCM cas 2")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888", "", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255", "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091473f59854d5c2af327cd64a62cf35abd2ba6fab4"), "GCM cas 3")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e0915bc94fbc3221a5db94fae95ae7121a47"), "GCM cas 4")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308", "cafebabefacedbad", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "61353b4c2806934a777ff51fa22a4755699b2a714fcdc6f83766e5f97b6c742373806900e49f24b22b097544d4896b424989b5e1ebac0f07c23f45983612d2e79e3b0785561be14aaca2fccb"), "GCM cas 5 (IV de 64 bits)")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308", "9313225df88406e555909c5aff5269aa6a7a9538534f7da1e4c303d2a318a728c3c0c95156809539fcf0e2429a6b525416aedbf5a0de6a57a637b39b", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "8ce24998625615b603a033aca13fb894be9112a5c3a211a8ba262a3cca7e2ca701e4a9a4fba43c90ccdcb281d48c7c6fd62875d2aca417034c34aee5619cc5aefffe0bfa462af43c1699d050"), "GCM cas 6 (IV de 480 bits)")
    check(&mut failures, gcm_ok("000000000000000000000000000000000000000000000000", "000000000000000000000000", "", "", "cd33b28ac773f74ba00ed1f312572435"), "GCM cas 7 (AES-192)")
    check(&mut failures, gcm_ok("000000000000000000000000000000000000000000000000", "000000000000000000000000", "", "00000000000000000000000000000000", "98e7247c07f0fe411c267e4384b0f6002ff58d80033927ab8ef4d4587514f0fb"), "GCM cas 8 (AES-192)")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c", "cafebabefacedbaddecaf888", "", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255", "3980ca0b3c00e841eb06fac4872a2757859e1ceaa6efd984628593b40ca1e19c7d773d00c144c525ac619d18c84a3f4718e2448b2fe324d9ccda2710acade2569924a7c8587336bfb118024db8674a14"), "GCM cas 9 (AES-192)")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c", "cafebabefacedbaddecaf888", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "3980ca0b3c00e841eb06fac4872a2757859e1ceaa6efd984628593b40ca1e19c7d773d00c144c525ac619d18c84a3f4718e2448b2fe324d9ccda27102519498e80f1478f37ba55bd6d27618c"), "GCM cas 10 (AES-192)")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c", "cafebabefacedbad", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "0f10f599ae14a154ed24b36e25324db8c566632ef2bbb34f8347280fc4507057fddc29df9a471f75c66541d4d4dad1c9e93a19a58e8b473fa0f062f765dcc57fcf623a24094fcca40d3533f8"), "GCM cas 11 (AES-192, IV de 64 bits)")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c", "9313225df88406e555909c5aff5269aa6a7a9538534f7da1e4c303d2a318a728c3c0c95156809539fcf0e2429a6b525416aedbf5a0de6a57a637b39b", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "d27e88681ce3243c4830165a8fdcf9ff1de9a1d8e6b447ef6ef7b79828666e4581e79012af34ddd9e2f037589b292db3e67c036745fa22e7e9b7373bdcf566ff291c25bbb8568fc3d376a6d9"), "GCM cas 12 (AES-192, IV de 480 bits)")
    check(&mut failures, gcm_ok("0000000000000000000000000000000000000000000000000000000000000000", "000000000000000000000000", "", "", "530f8afbc74536b9a963b4f1c4cb738b"), "GCM cas 13")
    check(&mut failures, gcm_ok("0000000000000000000000000000000000000000000000000000000000000000", "000000000000000000000000", "", "00000000000000000000000000000000", "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919"), "GCM cas 14")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888", "", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255", "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662898015adb094dac5d93471bdec1a502270e3cc6c"), "GCM cas 15")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f66276fc6ece0f4e1768cddf8853bb2d551b"), "GCM cas 16")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308", "cafebabefacedbad", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "c3762df1ca787d32ae47c13bf19844cbaf1ae14d0b976afac52ff7d79bba9de0feb582d33934a4f0954cc2363bc73f7862ac430e64abe499f47c9b1f3a337dbf46a792c45e454913fe2ea8f2"), "GCM cas 17 (AES-256, IV de 64 bits)")
    check(&mut failures, gcm_ok("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308", "9313225df88406e555909c5aff5269aa6a7a9538534f7da1e4c303d2a318a728c3c0c95156809539fcf0e2429a6b525416aedbf5a0de6a57a637b39b", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "5a8def2f0c9e53f1f75d7853659e2a20eeb2b22aafde6419a058ab4f6f746bf40fc0c3b780f244452da3ebf1c5d82cdea2418997200ef82e44ae7e3fa44a8266ee1c8eb0c8b5d4cf5ae9f19a"), "GCM cas 18 (AES-256, IV de 480 bits)")

    // ----- altérations -----
    let gk = hx("feffe9928665731c6d6a8f9467308308")
    let giv = hx("cafebabefacedbaddecaf888")
    let gaad = hx("feedfacedeadbeeffeedfacedeadbeefabaddad2")
    let gplain = hx("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39")
    let sealed = aes::gcm_seal(&gk, &giv, &gaad, &gplain).unwrap()
    let other_iv = hx("cafebabefacedbaddecaf889")
    let other_key = hx("feffe9928665731c6d6a8f9467308309")
    let mut all_rejected = true
    let mut b: usize = 0
    while b < sealed.len() {
        let mut bad: Vec<u8> = Vec::new()
        append(&mut bad, &sealed)
        let old: u8 = *bad.get(b)
        bad.set(b, old ^ 0x80)
        if kind(aes::gcm_open(&gk, &giv, &gaad, &bad)) != 6 {
            all_rejected = false
        }
        b += 1
    }
    check(&mut failures, all_rejected, "GCM : toute altération d'un octet est rejetée")
    check(&mut failures, kind(aes::gcm_open(&gk, &giv, &empty, &sealed)) == 6, "GCM : aad omise rejetée")
    check(&mut failures, kind(aes::gcm_open(&gk, &other_iv, &gaad, &sealed)) == 6, "GCM : autre IV rejeté")
    check(&mut failures, kind(aes::gcm_open(&other_key, &giv, &gaad, &sealed)) == 6, "GCM : autre clé rejetée")
    check(&mut failures, kind(aes::gcm_open(&gk, &giv, &gaad, &zero15)) == 6, "GCM : moins de 16 octets rejeté")
    check(&mut failures, kind(aes::gcm_open(&gk, &giv, &gaad, &empty)) == 6, "GCM : entrée vide rejetée")
    let mut truncated: Vec<u8> = Vec::new()
    b = 0
    while b + 1 < sealed.len() {
        truncated.push(*sealed.get(b))
        b += 1
    }
    check(&mut failures, kind(aes::gcm_open(&gk, &giv, &gaad, &truncated)) == 6, "GCM : message tronqué rejeté")

    // ----- recoupements en masse -----
    let mut acc: Vec<u8> = Vec::new()
    let mut n: u32 = 0
    while n <= 100 {
        let which = n % 3
        let mut klen: usize = 16
        if which == 1 {
            klen = 24
        }
        if which == 2 {
            klen = 32
        }
        let key = pattern(n, klen)
        let iv = pattern(n + 1, ((n % 40) + 1) as usize)
        let aad = pattern(n + 2, (n % 37) as usize)
        let pt = pattern(n + 3, n as usize)
        let sealed2 = aes::gcm_seal(&key, &iv, &aad, &pt).unwrap()
        append(&mut acc, &sealed2)
        let back = aes::gcm_open(&key, &iv, &aad, &sealed2).unwrap()
        if back.len() != pt.len() {
            failures += 1
        }
        n += 1
    }
    check(&mut failures, digest_hex(&acc) == "7ed7e7d7491b2f2b6d0d82a8ee95a26f28f64ab699e95187b1723aa070f885b5", "GCM : 101 messages, clés de 128/192/256 bits, IV de 1 à 40 octets")
    let mut acc2: Vec<u8> = Vec::new()
    n = 0
    while n <= 100 {
        let which = n % 3
        let mut klen: usize = 16
        if which == 1 {
            klen = 24
        }
        if which == 2 {
            klen = 32
        }
        let key = pattern(n + 9, klen)
        let blk2 = pattern(n + 4, 16)
        let c = aes::encrypt_block(&key, &blk2).unwrap()
        append(&mut acc2, &c)
        let p = aes::decrypt_block(&key, &c).unwrap()
        if crypto::to_hex(&p) != crypto::to_hex(&blk2) {
            failures += 1
        }
        n += 1
    }
    check(&mut failures, digest_hex(&acc2) == "78073311e7279a2429b1703749059eb872c50d4797935665fc079cff9595c07a", "blocs : 101 clés et blocs, chiffrement et déchiffrement")
    let mut acc3: Vec<u8> = Vec::new()
    n = 0
    while n <= 100 {
        let which = n % 3
        let mut klen: usize = 16
        if which == 1 {
            klen = 24
        }
        if which == 2 {
            klen = 32
        }
        let key = pattern(n + 5, klen)
        let cb = pattern(n + 6, 16)
        let pt = pattern(n + 7, n as usize)
        let c = aes::ctr_xor(&key, &cb, &pt).unwrap()
        append(&mut acc3, &c)
        n += 1
    }
    check(&mut failures, digest_hex(&acc3) == "1464a3032ed64d713503f1e4152d7ca134b6f096167f8c24e129875d7ef4140c", "CTR : 101 messages")
    return finish(failures)
}
"####;

const X25519: &str = r####"
// Tests de std::crypto::x25519 : RFC 7748 §5.2 (deux vecteurs et l'itération
// 1 puis 1000 fois), §6.1 (échange Alice/Bob), points d'ordre faible et
// coordonnées non réduites, recoupés avec la bibliothèque Python `cryptography`
// (OpenSSL) et une référence en entiers Python.
use std::collections::vec::Vec;
use std::crypto;
use std::crypto::CryptoError;
use std::crypto::x25519;
use std::encoding;
use std::text;

fn hx(s: &str) -> Vec<u8> {
    return encoding::hex_decode(s).unwrap()
}

// Octets (graine * 31 + i * 7 + 3) mod 256, i = 0..count.
fn pattern(seed: u32, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u32 = 0
    while (i as usize) < count {
        out.push(crypto::low_byte_u64(((seed * 31 + i * 7 + 3) & 255) as u64))
        i += 1
    }
    return out
}

fn repeat(byte: u8, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    while out.len() < count {
        out.push(byte)
    }
    return out
}

fn same(r: Result<Vec<u8>, CryptoError>, expected: &str) -> bool {
    match r {
        Ok(v) => { return crypto::to_hex(&v) == expected },
        Err(e) => { return false },
    }
}

// 0 = Ok ; 1.. = variante de l'erreur
fn kind(r: Result<Vec<u8>, CryptoError>) -> i32 {
    match r {
        Ok(v) => { return 0 },
        Err(e) => {
            match e {
                CryptoError::InvalidKeyLength => { return 1 },
                CryptoError::InvalidNonceLength => { return 2 },
                CryptoError::InvalidInputLength => { return 3 },
                CryptoError::InvalidParameter => { return 4 },
                CryptoError::OutputTooLong => { return 5 },
                CryptoError::AuthenticationFailed => { return 6 },
                CryptoError::WeakPublicKey => { return 7 },
            }
        },
    }
}

fn append(acc: &mut Vec<u8>, more: &Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        acc.push(*more.get(i))
        i += 1
    }
}

fn digest_hex(acc: &Vec<u8>) -> string {
    let text_form: string = text::from_bytes(acc)
    let digest = crypto::sha256(&text_form)
    return crypto::to_hex(&digest)
}

fn mult(k: &str, u: &str, expected: &str) -> bool {
    let kb = hx(k)
    let ub = hx(u)
    return same(x25519::x25519(&kb, &ub), expected)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let empty: Vec<u8> = Vec::new()

    // ----- RFC 7748 §5.2 -----
    check(&mut failures, mult("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4", "e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c", "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"), "x25519 RFC 7748 §5.2 vecteur 1")
    check(&mut failures, mult("4b66e9d4d1b4673c5ad22691957d6af5c11b6421e0ea01d42ca4169e7918ba0d", "e5210f12786811d3f4b7959d0538ae2c31dbe7106fc03c3efc4cd549c715a493", "95cbde9476e8907d7aade45cb4b873f88b595a68799fa152e6f8f7647aac7957"), "x25519 RFC 7748 §5.2 vecteur 2 (u avec le bit 255)")

    // itération : (k, u) <- (X25519(k, u), k), à partir de k = u = 9
    let mut k = x25519::base_point()
    let mut u = x25519::base_point()
    let mut i: u32 = 0
    let mut after_one = true
    while i < 1000 {
        let next = x25519::x25519(&k, &u).unwrap()
        u = k
        k = next
        if i == 0 {
            after_one = crypto::to_hex(&k) == "422c8e7a6227d7bca1350b3e2bb7279f7897b87bb6854b783c60e80311ae3079"
        }
        i += 1
    }
    check(&mut failures, after_one, "x25519 itéré 1 fois (RFC 7748 §5.2)")
    check(&mut failures, crypto::to_hex(&k) == "684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51", "x25519 itéré 1000 fois (RFC 7748 §5.2)")

    // ----- RFC 7748 §6.1 : échange Alice / Bob -----
    let alice_sk = hx("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
    let bob_sk = hx("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")
    check(&mut failures, same(x25519::public_key(&alice_sk), "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"), "clé publique d'Alice")
    check(&mut failures, same(x25519::public_key(&bob_sk), "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"), "clé publique de Bob")
    let alice_pk = x25519::public_key(&alice_sk).unwrap()
    let bob_pk = x25519::public_key(&bob_sk).unwrap()
    check(&mut failures, same(x25519::shared_secret(&alice_sk, &bob_pk), "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742"), "secret partagé vu par Alice")
    check(&mut failures, same(x25519::shared_secret(&bob_sk, &alice_pk), "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742"), "secret partagé vu par Bob")

    // ----- points d'ordre faible et coordonnées non réduites (clé d'Alice) -----
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "0000000000000000000000000000000000000000000000000000000000000000", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 u = 0")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "0100000000000000000000000000000000000000000000000000000000000000", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 u = 1")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 point d'ordre 8")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 point d'ordre 8 (autre)")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 u = p - 1")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 u = p (non réduit)")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f", "0000000000000000000000000000000000000000000000000000000000000000"), "x25519 u = p + 1 (non réduit)")
    check(&mut failures, mult("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", "359668d79a67267a57ffef8f0f4a9882a7c0e3122cb1999c5626346383f9f811"), "x25519 u = 2^256 - 1 (bit 255 ignoré)")
    let zero_u = repeat(0, 32)
    let order8 = hx("e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800")
    let one_u = hx("0100000000000000000000000000000000000000000000000000000000000000")
    check(&mut failures, kind(x25519::shared_secret(&alice_sk, &zero_u)) == 7, "shared_secret : u = 0 donne WeakPublicKey")
    check(&mut failures, kind(x25519::shared_secret(&alice_sk, &order8)) == 7, "shared_secret : point d'ordre 8 donne WeakPublicKey")
    check(&mut failures, kind(x25519::shared_secret(&alice_sk, &one_u)) == 7, "shared_secret : u = 1 donne WeakPublicKey")
    check(&mut failures, kind(x25519::x25519(&alice_sk, &zero_u)) == 0, "x25519 brut : u = 0 accepté (résultat nul)")

    // ----- tailles incorrectes -----
    let short = repeat(1, 31)
    let long = repeat(1, 33)
    check(&mut failures, kind(x25519::x25519(&short, &zero_u)) == 1, "x25519 : scalaire de 31 octets")
    check(&mut failures, kind(x25519::x25519(&long, &zero_u)) == 1, "x25519 : scalaire de 33 octets")
    check(&mut failures, kind(x25519::x25519(&empty, &zero_u)) == 1, "x25519 : scalaire vide")
    check(&mut failures, kind(x25519::x25519(&alice_sk, &short)) == 3, "x25519 : u de 31 octets")
    check(&mut failures, kind(x25519::x25519(&alice_sk, &long)) == 3, "x25519 : u de 33 octets")
    check(&mut failures, kind(x25519::public_key(&short)) == 1, "public_key : clé de 31 octets")
    check(&mut failures, kind(x25519::shared_secret(&short, &bob_pk)) == 1, "shared_secret : clé de 31 octets")
    check(&mut failures, kind(x25519::shared_secret(&alice_sk, &short)) == 3, "shared_secret : pair de 31 octets")

    // ----- recoupement en masse (60 couples de 32 octets) -----
    let mut acc: Vec<u8> = Vec::new()
    let mut n: u32 = 0
    while n < 60 {
        let kk = pattern(n, 32)
        let uu = pattern(n + 100, 32)
        let r = x25519::x25519(&kk, &uu).unwrap()
        append(&mut acc, &r)
        n += 1
    }
    check(&mut failures, digest_hex(&acc) == "bca4a2db37b10a6f4223af2354d42adb3ee687fafdd0c34cdb73f3c66fd77f7d", "x25519 : 60 couples croisés avec la référence")
    return finish(failures)
}
"####;

const ED25519: &str = r####"
// Tests de std::crypto::ed25519 : vecteurs de la RFC 8032 §7.1 (TEST 1, 2, 3 et
// SHA(abc)), recoupements avec la bibliothèque Python `cryptography` (OpenSSL)
// sur des clés et des messages de tailles variées, et rejets : signature ou
// message altérés, S >= L, clés publiques non canoniques / hors courbe, tailles
// incorrectes. (Le vecteur « TEST 1024 » n'est pas repris : son message de
// 1023 octets est remplacé par un message de 1023 octets recoupé avec OpenSSL.)
use std::collections::vec::Vec;
use std::crypto;
use std::crypto::CryptoError;
use std::crypto::ed25519;
use std::encoding;
use std::text;

fn hx(s: &str) -> Vec<u8> {
    return encoding::hex_decode(s).unwrap()
}

// Octets (graine * 31 + i * 7 + 3) mod 256, i = 0..count.
fn pattern(seed: u32, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u32 = 0
    while (i as usize) < count {
        out.push(crypto::low_byte_u64(((seed * 31 + i * 7 + 3) & 255) as u64))
        i += 1
    }
    return out
}

fn repeat(byte: u8, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    while out.len() < count {
        out.push(byte)
    }
    return out
}

fn same(r: Result<Vec<u8>, CryptoError>, expected: &str) -> bool {
    match r {
        Ok(v) => { return crypto::to_hex(&v) == expected },
        Err(e) => { return false },
    }
}

// 0 = Ok ; 1.. = variante de l'erreur
fn kind(r: Result<Vec<u8>, CryptoError>) -> i32 {
    match r {
        Ok(v) => { return 0 },
        Err(e) => {
            match e {
                CryptoError::InvalidKeyLength => { return 1 },
                CryptoError::InvalidNonceLength => { return 2 },
                CryptoError::InvalidInputLength => { return 3 },
                CryptoError::InvalidParameter => { return 4 },
                CryptoError::OutputTooLong => { return 5 },
                CryptoError::AuthenticationFailed => { return 6 },
                CryptoError::WeakPublicKey => { return 7 },
            }
        },
    }
}

fn append(acc: &mut Vec<u8>, more: &Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        acc.push(*more.get(i))
        i += 1
    }
}

fn digest_hex(acc: &Vec<u8>) -> string {
    let text_form: string = text::from_bytes(acc)
    let digest = crypto::sha256(&text_form)
    return crypto::to_hex(&digest)
}

// Une signature (hexadécimale) est-elle acceptée pour (clé, message) ?
fn accepts(public: &Vec<u8>, message: &Vec<u8>, signature_hex: &str) -> bool {
    let signature = hx(signature_hex)
    return ed25519::verify(public, message, &signature)
}

// Vecteur complet : clé publique, signature, vérification.
fn vector_ok(seed: &str, message: &str, public: &str, signature: &str) -> bool {
    let s = hx(seed)
    let m = hx(message)
    let p = hx(public)
    if !same(ed25519::public_key(&s), public) {
        return false
    }
    if !same(ed25519::sign(&s, &m), signature) {
        return false
    }
    let sig = hx(signature)
    return ed25519::verify(&p, &m, &sig)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let empty: Vec<u8> = Vec::new()

    // ----- RFC 8032 §7.1 -----
    check(&mut failures, vector_ok("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60", "", "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"), "RFC 8032 §7.1 TEST 1 (message vide)")
    check(&mut failures, vector_ok("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb", "72", "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c", "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"), "RFC 8032 §7.1 TEST 2 (1 octet)")
    check(&mut failures, vector_ok("c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7", "af82", "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025", "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a"), "RFC 8032 §7.1 TEST 3 (2 octets)")
    check(&mut failures, vector_ok("833fe62409237b9d62ec77587520911e9a759cec1d19755b7da901b96dca3d42", "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f", "ec172b93ad5e563bf4932c70e1245034c35467ef2efd4d64ebf819683467e2bf", "dc2a4459e7369633a52b1bf277839a00201009a3efbf3ecb69bea2186c26b58909351fc9ac90b3ecfdfbc7c66431e0303dca179c138ac17ad9bef1177331a704"), "RFC 8032 §7.1 TEST SHA(abc) (64 octets)")

    // ----- altérations de la signature de TEST 1 -----
    let seed1 = hx("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
    let pk1 = ed25519::public_key(&seed1).unwrap()
    let sig1 = ed25519::sign(&seed1, &empty).unwrap()
    check(&mut failures, ed25519::verify(&pk1, &empty, &sig1), "TEST 1 : signature acceptée")
    check(&mut failures, !accepts(&pk1, &empty, "e4564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"), "signature altérée (R, premier octet) rejetée")
    check(&mut failures, !accepts(&pk1, &empty, "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901545fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"), "signature altérée (R, dernier octet) rejetée")
    check(&mut failures, !accepts(&pk1, &empty, "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555eb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"), "signature altérée (S, premier octet) rejetée")
    check(&mut failures, !accepts(&pk1, &empty, "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100a"), "signature altérée (S, dernier octet) rejetée")
    check(&mut failures, !accepts(&pk1, &empty, "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901554c8c7872aa064e049dbb3013fbf29380d25bf5f0595bbe24655141438e7a101b"), "signature altérée (S + L) rejetée")
    check(&mut failures, !accepts(&pk1, &empty, "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010"), "signature altérée (S = L) rejetée")
    let other_msg = hx("00")
    check(&mut failures, !ed25519::verify(&pk1, &other_msg, &sig1), "message différent rejeté")
    let other_pk = hx("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c")
    check(&mut failures, !ed25519::verify(&other_pk, &empty, &sig1), "autre clé publique rejetée")
    check(&mut failures, ed25519::verify(&pk1, &empty, &sig1), "la signature reste valide après ces essais")

    // ----- clés publiques invalides -----
    let sig_zero = repeat(0, 64)
    let non_canonical = hx("edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f")
    let x_zero_signed = hx("0100000000000000000000000000000000000000000000000000000000000080")
    let off_curve = hx("0200000000000000000000000000000000000000000000000000000000000000")
    let big_y = hx("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff")
    check(&mut failures, !ed25519::verify(&non_canonical, &empty, &sig1), "clé non canonique (y = p) rejetée")
    check(&mut failures, !ed25519::verify(&x_zero_signed, &empty, &sig1), "clé x = 0 avec bit de signe rejetée")
    check(&mut failures, !ed25519::verify(&off_curve, &empty, &sig1), "clé hors de la courbe rejetée")
    check(&mut failures, !ed25519::verify(&big_y, &empty, &sig1), "clé y >= p rejetée")
    check(&mut failures, !ed25519::verify(&non_canonical, &empty, &sig_zero), "signature nulle, clé non canonique")
    // Clé d'ordre 4 (y = 0) et signature (R, S = 0) forgée pour elle : la RFC
    // l'accepte sous son encodage canonique, mais pas sous y = p (non canonique).
    let small_pk = hx("0000000000000000000000000000000000000000000000000000000000000000")
    let small_msg = hx("7065746974206f726472652000")
    check(&mut failures, accepts(&small_pk, &small_msg, "00000000000000000000000000000000000000000000000000000000000000800000000000000000000000000000000000000000000000000000000000000000"), "clé d'ordre 4 : signature forgée acceptée sous l'encodage canonique")
    check(&mut failures, !accepts(&non_canonical, &small_msg, "00000000000000000000000000000000000000000000000000000000000000800000000000000000000000000000000000000000000000000000000000000000"), "même clé, encodage non canonique (y = p) : rejetée")

    // ----- tailles incorrectes -----
    let short_seed = repeat(1, 31)
    let long_seed = repeat(1, 33)
    check(&mut failures, kind(ed25519::public_key(&short_seed)) == 1, "public_key : graine de 31 octets")
    check(&mut failures, kind(ed25519::public_key(&long_seed)) == 1, "public_key : graine de 33 octets")
    check(&mut failures, kind(ed25519::public_key(&empty)) == 1, "public_key : graine vide")
    check(&mut failures, kind(ed25519::sign(&short_seed, &empty)) == 1, "sign : graine de 31 octets")
    let short_pk = repeat(1, 31)
    let long_pk = repeat(1, 33)
    check(&mut failures, !ed25519::verify(&short_pk, &empty, &sig1), "verify : clé de 31 octets")
    check(&mut failures, !ed25519::verify(&long_pk, &empty, &sig1), "verify : clé de 33 octets")
    let short_sig = repeat(1, 63)
    let long_sig = repeat(1, 65)
    check(&mut failures, !ed25519::verify(&pk1, &empty, &short_sig), "verify : signature de 63 octets")
    check(&mut failures, !ed25519::verify(&pk1, &empty, &long_sig), "verify : signature de 65 octets")
    check(&mut failures, !ed25519::verify(&pk1, &empty, &empty), "verify : signature vide")
    check(&mut failures, !ed25519::verify(&empty, &empty, &sig1), "verify : clé vide")

    // ----- recoupements avec OpenSSL -----
    let mut acc: Vec<u8> = Vec::new()
    let mut n: u32 = 0
    while n < 12 {
        let seed = pattern(n, 32)
        let msg = pattern(n + 5, (n * 13) as usize)
        let pk = ed25519::public_key(&seed).unwrap()
        let sig = ed25519::sign(&seed, &msg).unwrap()
        append(&mut acc, &pk)
        append(&mut acc, &sig)
        if !ed25519::verify(&pk, &msg, &sig) {
            failures += 1
        }
        n += 1
    }
    check(&mut failures, digest_hex(&acc) == "26a15d36f368bb8b78e6149ad5a79337cb36b2c06a5a52c3afa5a614e8f5a4e7", "12 couples (graine, message) croisés avec OpenSSL")
    let seed_long = pattern(77, 32)
    let msg_long = pattern(78, 1023)
    check(&mut failures, same(ed25519::sign(&seed_long, &msg_long), "076ec62686042dff28a5ada0cb94acfb6bd8599c6eb31b7fff1737e6cb380542c814c332a24ecdf3a3d44f29959fde46a92e0a4d97a911b6422abceb9130f502"), "signature d'un message de 1023 octets")
    return finish(failures)
}
"####;

const NON_REGRESSION_SHA_HMAC: &str = r####"
// Tests de non-régression de std::crypto (SHA-1, SHA-2, HMAC) : vecteurs de
// FIPS 180-4 (« abc », 448 et 896 bits, un million de « a ») et de la RFC 4231,
// puis comparaison avec `hashlib` / `hmac` de Python sur des messages de toutes
// les longueurs 0..=300 (la compression de SHA-256/512 a été réécrite sur des
// tableaux locaux : ces tests garantissent qu'elle donne les mêmes empreintes).
use std::collections::vec::Vec;
use std::crypto;
use std::text;

fn pattern(seed: u32, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u32 = 0
    while (i as usize) < count {
        out.push(crypto::low_byte_u64(((seed * 31 + i * 7 + 3) & 255) as u64))
        i += 1
    }
    return out
}

fn append(acc: &mut Vec<u8>, more: Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        acc.push(*more.get(i))
        i += 1
    }
}

fn digest_hex(acc: &Vec<u8>) -> string {
    let text_form: string = text::from_bytes(acc)
    let digest = crypto::sha256(&text_form)
    return crypto::to_hex(&digest)
}

fn hex_of(d: Vec<u8>) -> string {
    return crypto::to_hex(&d)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check(&mut failures, hex_of(crypto::sha1("abc")) == "a9993e364706816aba3e25717850c26c9cd0d89d", "sha1 abc")
    check(&mut failures, hex_of(crypto::sha224("abc")) == "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7", "sha224 abc")
    check(&mut failures, hex_of(crypto::sha256("")) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "sha256 vide")
    check(&mut failures, hex_of(crypto::sha256("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "sha256 abc")
    check(&mut failures, hex_of(crypto::sha256("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1", "sha256 448 bits")
    check(&mut failures, hex_of(crypto::sha384("abc")) == "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7", "sha384 abc")
    check(&mut failures, hex_of(crypto::sha512("abc")) == "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f", "sha512 abc")
    check(&mut failures, hex_of(crypto::sha512("abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu")) == "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909", "sha512 896 bits")
    check(&mut failures, hex_of(crypto::hmac_sha256("Jefe", "what do ya want for nothing?")) == "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843", "hmac-sha256 RFC 4231 cas 2")
    check(&mut failures, hex_of(crypto::hmac_sha512("Jefe", "what do ya want for nothing?")) == "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737", "hmac-sha512 RFC 4231 cas 2")

    // un million de « a »
    let mut h256 = crypto::Sha256::new()
    let mut h512 = crypto::Sha512::new()
    let mut i: u32 = 0
    while i < 1000000 {
        h256.update_byte(0x61)
        h512.update_byte(0x61)
        i += 1
    }
    check(&mut failures, hex_of(h256.finish()) == "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0", "sha256 un million de a")
    check(&mut failures, hex_of(h512.finish()) == "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b", "sha512 un million de a")

    // mise à jour en morceaux irréguliers : même empreinte qu'en une fois
    let data = pattern(5, 1000)
    let mut s256 = crypto::Sha256::new()
    let mut s512 = crypto::Sha512::new()
    let mut pos: usize = 0
    let mut step: usize = 1
    while pos < data.len() {
        let mut j: usize = 0
        while j < step && pos + j < data.len() {
            s256.update_byte(*data.get(pos + j))
            j += 1
        }
        pos += step
        step = step * 3 + 1
        if step > 130 {
            step = 1
        }
    }
    let mut t512 = crypto::Sha512::new()
    t512.update_bytes(&data)
    let mut t256 = crypto::Sha256::new()
    t256.update_bytes(&data)
    check(&mut failures, hex_of(s256.finish()) == "5f46be7e25e8e177495e33a473212203fa5d15f6f896b65043fc1021385678b5", "sha256 en morceaux irréguliers (1000 octets)")
    check(&mut failures, hex_of(t256.finish()) == "5f46be7e25e8e177495e33a473212203fa5d15f6f896b65043fc1021385678b5", "sha256 update_bytes (1000 octets)")
    check(&mut failures, hex_of(t512.finish()) == "4e65c49a37ac91b46bd45ef8a5b537f54c0c15fda50d76fa752beaca06fbed214910c34bd18ef1dbd02c04fa50d9a2ce1f005afab839d38b572900c331deec78", "sha512 update_bytes (1000 octets)")

    // toutes les longueurs de 0 à 300
    let mut a224: Vec<u8> = Vec::new()
    let mut a256: Vec<u8> = Vec::new()
    let mut a384: Vec<u8> = Vec::new()
    let mut a512: Vec<u8> = Vec::new()
    let mut a1: Vec<u8> = Vec::new()
    let mut m256: Vec<u8> = Vec::new()
    let mut m512: Vec<u8> = Vec::new()
    let mut n: u32 = 0
    while n <= 300 {
        let msg_bytes = pattern(n, n as usize)
        let msg: string = text::from_bytes(&msg_bytes)
        append(&mut a224, crypto::sha224(&msg))
        append(&mut a256, crypto::sha256(&msg))
        append(&mut a384, crypto::sha384(&msg))
        append(&mut a512, crypto::sha512(&msg))
        append(&mut a1, crypto::sha1(&msg))
        let key_bytes = pattern(n + 1, (n % 150) as usize)
        let key: string = text::from_bytes(&key_bytes)
        let body_bytes = pattern(n + 2, n as usize)
        let body: string = text::from_bytes(&body_bytes)
        append(&mut m256, crypto::hmac_sha256(&key, &body))
        let key2_bytes = pattern(n + 1, (n % 250) as usize)
        let key2: string = text::from_bytes(&key2_bytes)
        append(&mut m512, crypto::hmac_sha512(&key2, &body))
        n += 1
    }
    check(&mut failures, digest_hex(&a224) == "cab358caa192b6b7d3aaf49e905535cdc76309037e43e61f92149011edb9db4b", "sha224 : 301 longueurs")
    check(&mut failures, digest_hex(&a256) == "6415f7b0a3845b7e5815b0604f75577ef9eacad4b3591b7e3a51990ee7bca841", "sha256 : 301 longueurs")
    check(&mut failures, digest_hex(&a384) == "23cb9a02ac74c6eb68643ae1c1e577510030eef8f18f6130e7a20b797efd7731", "sha384 : 301 longueurs")
    check(&mut failures, digest_hex(&a512) == "9dc499c11546931d4ff9c41053daf6428d42e97e75194c257dcda8b318efbd98", "sha512 : 301 longueurs")
    check(&mut failures, digest_hex(&a1) == "48fa193d007b6a1463348eaf515a93771906de617870c281468263caefbb157c", "sha1 : 301 longueurs")
    check(&mut failures, digest_hex(&m256) == "6c6095a97dc8555fc9ad94a1247c47463ad10bdfc4a3d20080c6673f85235e6e", "hmac-sha256 : 301 longueurs, clés jusqu'à 149 octets")
    check(&mut failures, digest_hex(&m512) == "e73cfda13cf6aa7204bdb286eb7b1b305b0fdc452e05682ce2153513548a88b5", "hmac-sha512 : 301 longueurs, clés jusqu'à 249 octets")
    return finish(failures)
}
"####;

const FLUX_COMPLETS: &str = r####"
// Scénario de bout en bout avec les nouveaux modules : accord de clés X25519
// (clés de la RFC 7748 §6.1) -> HKDF-SHA-256 -> ChaCha20-Poly1305 / AES-GCM,
// mot de passe -> PBKDF2 -> clé AES, signature Ed25519 d'un message scellé.
use std::collections::vec::Vec;
use std::crypto;
use std::crypto::CryptoError;
use std::crypto::aes;
use std::crypto::chacha;
use std::crypto::ed25519;
use std::crypto::kdf;
use std::crypto::x25519;
use std::encoding;
use std::text;

fn hx(s: &str) -> Vec<u8> {
    return encoding::hex_decode(s).unwrap()
}

fn same_bytes(a: &Vec<u8>, b: &Vec<u8>) -> bool {
    return crypto::equal(a, b)
}

// Clé de session de 32 octets tirée d'un secret partagé.
fn session_key(shared: &Vec<u8>, info: &str) -> Vec<u8> {
    let salt = text::to_bytes("nova flux test")
    let label = text::to_bytes(info)
    return kdf::hkdf_sha256(&salt, shared, &label, 32).unwrap()
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // Alice et Bob dérivent la même clé de session.
    let alice_sk = hx("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
    let bob_sk = hx("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")
    let alice_pk = x25519::public_key(&alice_sk).unwrap()
    let bob_pk = x25519::public_key(&bob_sk).unwrap()
    let shared_a = x25519::shared_secret(&alice_sk, &bob_pk).unwrap()
    let shared_b = x25519::shared_secret(&bob_sk, &alice_pk).unwrap()
    let key_a = session_key(&shared_a, "chacha")
    let key_b = session_key(&shared_b, "chacha")
    check(&mut failures, same_bytes(&key_a, &key_b), "les deux côtés dérivent la même clé de session")
    let key_other = session_key(&shared_a, "autre usage")
    check(&mut failures, !same_bytes(&key_a, &key_other), "un autre `info` donne une autre clé")

    // Alice scelle, Bob ouvre (ChaCha20-Poly1305).
    let nonce = hx("000000000000000000000001")
    let header = text::to_bytes("en-tête authentifié")
    let message = text::to_bytes("Bonjour Bob, voici un message confidentiel.")
    let sealed = chacha::seal(&key_a, &nonce, &header, &message).unwrap()
    let opened = chacha::open(&key_b, &nonce, &header, &sealed).unwrap()
    check(&mut failures, same_bytes(&opened, &message), "ChaCha20-Poly1305 : aller-retour entre Alice et Bob")

    // Même chose en AES-256-GCM avec une autre clé de session.
    let gcm_key = session_key(&shared_a, "aes")
    let iv = hx("0102030405060708090a0b0c")
    let sealed_gcm = aes::gcm_seal(&gcm_key, &iv, &header, &message).unwrap()
    let opened_gcm = aes::gcm_open(&gcm_key, &iv, &header, &sealed_gcm).unwrap()
    check(&mut failures, same_bytes(&opened_gcm, &message), "AES-256-GCM : aller-retour")
    check(&mut failures, !same_bytes(&sealed_gcm, &sealed), "les deux AEAD donnent des chiffrés différents")

    // Mot de passe -> PBKDF2 -> clé AES-128 -> CTR.
    let password = text::to_bytes("correct horse battery staple")
    let salt = text::to_bytes("sel de test")
    let derived = kdf::pbkdf2_hmac_sha256(&password, &salt, 1000, 32).unwrap()
    let mut aes_key: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < 16 {
        aes_key.push(*derived.get(i))
        i += 1
    }
    let mut counter: Vec<u8> = Vec::new()
    while counter.len() < 16 {
        counter.push(0)
    }
    let ctr_ct = aes::ctr_xor(&aes_key, &counter, &message).unwrap()
    let ctr_pt = aes::ctr_xor(&aes_key, &counter, &ctr_ct).unwrap()
    check(&mut failures, same_bytes(&ctr_pt, &message), "AES-128-CTR : aller-retour avec une clé issue de PBKDF2")
    check(&mut failures, !same_bytes(&ctr_ct, &message), "AES-CTR : le chiffré diffère du clair")

    // Alice signe le message scellé ; Bob vérifie, puis détecte une altération.
    let signature = ed25519::sign(&alice_sk, &sealed).unwrap()
    let alice_sign_pk = ed25519::public_key(&alice_sk).unwrap()
    check(&mut failures, ed25519::verify(&alice_sign_pk, &sealed, &signature), "Ed25519 : signature du message scellé")
    let mut forged = chacha::seal(&key_a, &nonce, &header, &message).unwrap()
    let first: u8 = *forged.get(0)
    forged.set(0, first ^ 1)
    check(&mut failures, !ed25519::verify(&alice_sign_pk, &forged, &signature), "Ed25519 : message scellé altéré rejeté")
    let opened_forged = chacha::open(&key_b, &nonce, &header, &forged)
    let mut rejected = false
    match opened_forged {
        Ok(v) => { rejected = false },
        Err(e) => {
            match e {
                CryptoError::AuthenticationFailed => { rejected = true },
                CryptoError::InvalidKeyLength => { rejected = false },
                CryptoError::InvalidNonceLength => { rejected = false },
                CryptoError::InvalidInputLength => { rejected = false },
                CryptoError::InvalidParameter => { rejected = false },
                CryptoError::OutputTooLong => { rejected = false },
                CryptoError::WeakPublicKey => { rejected = false },
            }
        },
    }
    check(&mut failures, rejected, "ChaCha20-Poly1305 : message altéré refusé par open")
    return finish(failures)
}
"####;

#[test]
fn derivation_de_cles() {
    support::verifier("crypto_etendue_derivation_de_cles", DERIVATION_DE_CLES);
}

#[test]
fn chacha_et_poly1305() {
    support::verifier("crypto_etendue_chacha_et_poly1305", CHACHA_ET_POLY1305);
}

#[test]
fn aes_ctr_et_gcm() {
    support::verifier("crypto_etendue_aes_ctr_et_gcm", AES_CTR_ET_GCM);
}

#[test]
fn x25519() {
    support::verifier("crypto_etendue_x25519", X25519);
}

#[test]
fn ed25519() {
    support::verifier("crypto_etendue_ed25519", ED25519);
}

#[test]
fn non_regression_sha_hmac() {
    support::verifier(
        "crypto_etendue_non_regression_sha_hmac",
        NON_REGRESSION_SHA_HMAC,
    );
}

#[test]
fn flux_complets() {
    support::verifier("crypto_etendue_flux_complets", FLUX_COMPLETS);
}
