//! `std::hash` (nova.md §23.33) : CRC-32, CRC-32C, Adler-32, FNV-1a, xxHash 32/64 et MD5, d'une traite et en incrémental.

mod support;

const SOMMES_DE_CONTROLE_ET_EMPREINTES: &str = r####"
// Tests de `std::hash` : vecteurs officiels, longueurs frontières, un million
// d'octets, hachage incrémental. Les valeurs de la table de longueurs viennent
// des implémentations de référence (zlib, xxhash 0.8.4, FNV et CRC-32C en C).
use std::collections::vec::Vec;
use std::hash;
use std::hash::Crc32;
use std::hash::Adler32;
use std::hash::Fnv1a32;
use std::hash::Fnv1a64;
use std::text;
use std::text::StringBuilder;

// Octet i = (31 i + 7) mod 256.
fn pattern(n: usize) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::with_capacity(n)
    let mut i: usize = 0
    while i < n {
        v.push(try_as<u8>((i * 31 + 7) & 255).unwrap())
        i += 1
    }
    return v
}

fn label(prefix: &str, n: usize) -> string {
    let mut b = StringBuilder::from(prefix)
    b.push_str(" n=")
    let digits: string = text::from_i64(try_as<i64>(n).unwrap())
    b.push_str(&digits)
    return b.to_string()
}

// Compare toutes les empreintes d'une entrée `pattern(n)` aux valeurs de référence.
fn check_len(failures: &mut i64, n: usize, crc: u32, crcc: u32, adler: u32, fnv32: u32, fnv64: u64, x32a: u32, x32b: u32, x64a: u64, x64b: u64) {
    let data: Vec<u8> = pattern(n)
    let name = label("crc32", n)
    check(failures, hash::crc32_bytes(&data) == crc, &name)
    let name = label("crc32c", n)
    check(failures, hash::crc32c_bytes(&data) == crcc, &name)
    let name = label("adler32", n)
    check(failures, hash::adler32_bytes(&data) == adler, &name)
    let name = label("fnv1a32", n)
    check(failures, hash::fnv1a32_bytes(&data) == fnv32, &name)
    let name = label("fnv1a64", n)
    check(failures, hash::fnv1a64_bytes(&data) == fnv64, &name)
    let name = label("xxh32 graine 0", n)
    check(failures, hash::xxh32_bytes(&data, 0) == x32a, &name)
    let name = label("xxh32 graine 12345", n)
    check(failures, hash::xxh32_bytes(&data, 12345) == x32b, &name)
    let name = label("xxh64 graine 0", n)
    check(failures, hash::xxh64_bytes(&data, 0) == x64a, &name)
    let name = label("xxh64 graine 0x123456789abcdef", n)
    check(failures, hash::xxh64_bytes(&data, 0x123456789abcdef) == x64b, &name)
    // la voie `&str` rend les mêmes valeurs que la voie `&Vec<u8>`
    let as_text: string = text::from_bytes(&data)
    let name = label("voie texte crc32", n)
    check(failures, hash::crc32(&as_text) == crc, &name)
    let name = label("voie texte xxh64", n)
    check(failures, hash::xxh64(&as_text, 0) == x64a, &name)
    let name = label("voie texte xxh32", n)
    check(failures, hash::xxh32(&as_text, 12345) == x32b, &name)
}

// Mêmes entrées, hachées par morceaux de `step` octets.
fn check_chunked(failures: &mut i64, n: usize, step: usize, crc: u32, crcc: u32, adler: u32, fnv32: u32, fnv64: u64) {
    let data: Vec<u8> = pattern(n)
    let mut c = Crc32::new()
    let mut cc = Crc32::new_c()
    let mut a = Adler32::new()
    let mut f32 = Fnv1a32::new()
    let mut f64h = Fnv1a64::new()
    let mut at: usize = 0
    while at < n {
        let mut end: usize = at + step
        if end > n {
            end = n
        }
        let mut part: Vec<u8> = Vec::new()
        let mut i: usize = at
        while i < end {
            part.push(*data.get(i))
            i += 1
        }
        c.update_bytes(&part)
        cc.update_bytes(&part)
        a.update_bytes(&part)
        f32.update_bytes(&part)
        f64h.update_bytes(&part)
        at = end
    }
    let name = label("incremental crc32", n)
    check(failures, c.finish() == crc, &name)
    let name = label("incremental crc32c", n)
    check(failures, cc.finish() == crcc, &name)
    let name = label("incremental adler32", n)
    check(failures, a.finish() == adler, &name)
    let name = label("incremental fnv1a32", n)
    check(failures, f32.finish() == fnv32, &name)
    let name = label("incremental fnv1a64", n)
    check(failures, f64h.finish() == fnv64, &name)
}

fn vectors(failures: &mut i64) {
    // CRC-32 (IEEE) : vecteur de contrôle classique et autres
    check(failures, hash::crc32("123456789") == 0xcbf43926, "crc32 123456789")
    check(failures, hash::crc32("") == 0, "crc32 vide")
    check(failures, hash::crc32("a") == 0xe8b7be43, "crc32 a")
    check(failures, hash::crc32("The quick brown fox jumps over the lazy dog") == 0x414fa339, "crc32 renard")
    // CRC-32C (Castagnoli) : RFC 3720 annexe B.4 et vecteur de contrôle
    check(failures, hash::crc32c("123456789") == 0xe3069283, "crc32c 123456789")
    check(failures, hash::crc32c("") == 0, "crc32c vide")
    let mut zeros: Vec<u8> = Vec::new()
    let mut ones: Vec<u8> = Vec::new()
    let mut asc: Vec<u8> = Vec::new()
    let mut desc: Vec<u8> = Vec::new()
    let top: usize = 31
    let mut i: usize = 0
    while i < 32 {
        zeros.push(0)
        ones.push(255)
        asc.push(try_as<u8>(i).unwrap())
        desc.push(try_as<u8>(top - i).unwrap())
        i += 1
    }
    check(failures, hash::crc32c_bytes(&zeros) == 0x8a9136aa, "crc32c 32 zéros (RFC 3720)")
    check(failures, hash::crc32c_bytes(&ones) == 0x62a8ab43, "crc32c 32 octets 0xff (RFC 3720)")
    check(failures, hash::crc32c_bytes(&asc) == 0x46dd794e, "crc32c 0..31 (RFC 3720)")
    check(failures, hash::crc32c_bytes(&desc) == 0x113fdb5c, "crc32c 31..0 (RFC 3720)")
    // Adler-32 (RFC 1950)
    check(failures, hash::adler32("") == 1, "adler32 vide")
    check(failures, hash::adler32("Wikipedia") == 0x11e60398, "adler32 Wikipedia")
    check(failures, hash::adler32("abc") == 0x024d0127, "adler32 abc")
    check(failures, hash::adler32("123456789") == 0x091e01de, "adler32 123456789")
    // FNV-1a (vecteurs de Fowler, Noll et Vo)
    check(failures, hash::fnv1a32("") == 0x811c9dc5, "fnv1a32 vide")
    check(failures, hash::fnv1a32("a") == 0xe40c292c, "fnv1a32 a")
    check(failures, hash::fnv1a32("foobar") == 0xbf9cf968, "fnv1a32 foobar")
    check(failures, hash::fnv1a64("") == 0xcbf29ce484222325, "fnv1a64 vide")
    check(failures, hash::fnv1a64("a") == 0xaf63dc4c8601ec8c, "fnv1a64 a")
    check(failures, hash::fnv1a64("foobar") == 0x85944171f73967e8, "fnv1a64 foobar")
    // xxHash
    check(failures, hash::xxh32("", 0) == 0x02cc5d05, "xxh32 vide")
    check(failures, hash::xxh32("abc", 0) == 0x32d153ff, "xxh32 abc")
    check(failures, hash::xxh64("", 0) == 0xef46db3751d8e999, "xxh64 vide")
    check(failures, hash::xxh64("abc", 0) == 0x44bc2cf5ad770999, "xxh64 abc")
    check(failures, hash::xxh64("", 0) != hash::xxh64("", 1), "xxh64 : la graine compte")
    check(failures, hash::xxh32("abc", 0) != hash::xxh32("abc", 1), "xxh32 : la graine compte")
    // écriture hexadécimale
    check(failures, hash::hex32(0xcbf43926) == "cbf43926", "hex32")
    check(failures, hash::hex32(0x00ab) == "000000ab", "hex32 zéros de tête")
    check(failures, hash::hex64(0x44bc2cf5ad770999) == "44bc2cf5ad770999", "hex64")
    check(failures, hash::hex64(1) == "0000000000000001", "hex64 un")
}

fn incremental(failures: &mut i64) {
    // « 123456789 » en deux fois, en un octet à la fois, après un reset
    let mut h = Crc32::new()
    check(failures, h.finish() == 0, "crc32 incrémental : vide")
    h.update("1234")
    h.update("56789")
    check(failures, h.finish() == 0xcbf43926, "crc32 incrémental en deux morceaux")
    check(failures, h.finish() == 0xcbf43926, "crc32 : finish ne consomme pas")
    h.reset()
    let text = "123456789"
    let mut i: usize = 0
    while i < 9 {
        h.update_byte(text::byte_at(text, i))
        i += 1
    }
    check(failures, h.finish() == 0xcbf43926, "crc32 octet par octet après reset")
    h.update("")
    check(failures, h.finish() == 0xcbf43926, "crc32 : update vide sans effet")
    let mut c = Crc32::new_c()
    c.update("12345")
    c.update("6789")
    check(failures, c.finish() == 0xe3069283, "crc32c incrémental")
    let mut a = Adler32::new()
    check(failures, a.finish() == 1, "adler32 incrémental : vide")
    a.update("Wiki")
    a.update("pedia")
    check(failures, a.finish() == 0x11e60398, "adler32 incrémental")
    a.reset()
    check(failures, a.finish() == 1, "adler32 reset")
    a.update_byte(97)
    a.update_byte(98)
    a.update_byte(99)
    check(failures, a.finish() == 0x024d0127, "adler32 octet par octet")
    let mut f = Fnv1a32::new()
    f.update("foo")
    f.update("bar")
    check(failures, f.finish() == 0xbf9cf968, "fnv1a32 incrémental")
    f.reset()
    check(failures, f.finish() == 0x811c9dc5, "fnv1a32 reset")
    let mut g = Fnv1a64::new()
    g.update("foo")
    g.update_byte(98)
    g.update("ar")
    check(failures, g.finish() == 0x85944171f73967e8, "fnv1a64 incrémental")
}

fn grandes_entrees(failures: &mut i64) {
    // octets non UTF-8 par la voie texte : même valeur que par la voie `Vec<u8>`
    let mut raw: Vec<u8> = Vec::new()
    let high: usize = 255
    let mut i: usize = 0
    while i < 300 {
        raw.push(try_as<u8>(high - (i % 256)).unwrap())
        i += 1
    }
    let as_text: string = text::from_bytes(&raw)
    check(failures, hash::crc32(&as_text) == hash::crc32_bytes(&raw), "octets hauts : crc32 texte = octets")
    check(failures, hash::xxh64(&as_text, 7) == hash::xxh64_bytes(&raw, 7), "octets hauts : xxh64 texte = octets")
    check(failures, hash::fnv1a64(&as_text) == hash::fnv1a64_bytes(&raw), "octets hauts : fnv1a64 texte = octets")
    // un vecteur vide (capacité 0) se hache comme le texte vide
    let nothing: Vec<u8> = Vec::new()
    check(failures, hash::crc32_bytes(&nothing) == 0, "crc32 d'un Vec vide")
    check(failures, hash::adler32_bytes(&nothing) == 1, "adler32 d'un Vec vide")
    check(failures, hash::xxh64_bytes(&nothing, 0) == 0xef46db3751d8e999, "xxh64 d'un Vec vide")
    check(failures, hash::xxh32_bytes(&nothing, 0) == 0x02cc5d05, "xxh32 d'un Vec vide")
    check(failures, hash::fnv1a32_bytes(&nothing) == 0x811c9dc5, "fnv1a32 d'un Vec vide")
    // un octet isolé
    let one: Vec<u8> = text::to_bytes("a")
    check(failures, hash::crc32("a") == hash::crc32_bytes(&one), "un octet : crc32")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    vectors(&mut failures)
    incremental(&mut failures)
    grandes_entrees(&mut failures)

    check_len(&mut failures, 0, 0x00000000, 0x00000000, 0x00000001, 0x811c9dc5, 0xcbf29ce484222325, 0x02cc5d05, 0xa9458298, 0xef46db3751d8e999, 0x51e24c0e9077a48c)
    check_len(&mut failures, 1, 0x4c667a2e, 0x86b737ba, 0x00080008, 0x020c5866, 0xaf63ba4c8601b2c6, 0x002e0d32, 0x7f37729f, 0xa96c7f0ce858bbb7, 0x63f3595cc59f5425)
    check_chunked(&mut failures, 1, 7, 0x4c667a2e, 0x86b737ba, 0x00080008, 0x020c5866, 0xaf63ba4c8601b2c6)
    check_len(&mut failures, 2, 0xdc9501c5, 0x8d10d7a1, 0x0036002e, 0x796eecc0, 0x08287007b4e2f2a0, 0xceb77c10, 0xe265679a, 0xac378c5993cd5f9a, 0x34c8e3f54ed42646)
    check_len(&mut failures, 3, 0x3f66f9ac, 0x765a7c83, 0x00a90073, 0xae9e555f, 0xbfa942185da2bb1f, 0xaca17380, 0x79070b7f, 0x56e6957632a487f9, 0x2dd3de03d79b780f)
    check_len(&mut failures, 4, 0x4782c3f6, 0x65f1c5dc, 0x018000d7, 0x1e402be1, 0x4f56ca671b849201, 0x073faa82, 0xba8c58d6, 0xc60d15b1e3ff8f04, 0x881a72a2895ded30)
    check_len(&mut failures, 5, 0xf22ae8fd, 0x5d2e4463, 0x02da015a, 0x01044b46, 0x550c6f33c244f2e6, 0x16ac9537, 0x59650b5b, 0x808815858624dd4e, 0xc0b67bf2c16e11bc)
    check_len(&mut failures, 7, 0x3e483922, 0x5110a112, 0x079302bd, 0x27b49bd7, 0xd35312172464add7, 0xa9a7eebf, 0xe1f11c23, 0xafbefc3d6c6f9a8e, 0xc8f1700a6fafeb9e)
    check_len(&mut failures, 8, 0xa7560428, 0x40795c72, 0x0b30039d, 0xb8505795, 0x7ad4f452d7125475, 0xb9893c6c, 0x2d260856, 0x3da5c7aa269683e0, 0x1727919cb64b240f)
    check_len(&mut failures, 9, 0xca12fefe, 0x6fe35da6, 0x0fcc049c, 0x90799bde, 0xca2fb2c37425a67e, 0xef682a43, 0x64c8c27f, 0x4b17a9ba9e215c09, 0x06420ed585121c0e)
    check_len(&mut failures, 15, 0x8f77fabb, 0x9b0c1517, 0x32270721, 0x89e5b19f, 0x783fbfa2d48ea91f, 0x9f29f87b, 0xcec20a62, 0xae2a37eb9357caa7, 0x141c34b367416e1f)
    check_len(&mut failures, 16, 0x0636a895, 0xcf7845a4, 0x3a2007f9, 0x5b9612c5, 0xe2fc68af2e6a7d25, 0x3f6c9665, 0x036b7662, 0xa19ad429b02bc413, 0x2c6db85a21a7021b)
    check_len(&mut failures, 17, 0x71b8d951, 0x10c70233, 0x431008f0, 0x5f3ea4b6, 0x1d63b3abdef3cbd6, 0xe048ecdb, 0x51a07922, 0xfe9f0feb7eeedc09, 0x0ad12dede1a3ca78)
    check_chunked(&mut failures, 17, 7, 0x71b8d951, 0x10c70233, 0x431008f0, 0x5f3ea4b6, 0x1d63b3abdef3cbd6)
    check_len(&mut failures, 31, 0x45d69b08, 0x17430993, 0xeb4f0f29, 0xb781a08f, 0xc4bf699c47db1d8f, 0x00f1525c, 0x444f37ec, 0x4a74f3a1a39ad4a1, 0x7930c60020465077)
    check_len(&mut failures, 32, 0x4923fba6, 0x9ac661b0, 0xfb400ff1, 0x280f4fc5, 0x2c5dbb8e1952bfa5, 0xee42e668, 0x21d01782, 0x8d57d6a4671cc43d, 0x815b5d25513b13b8)
    check_len(&mut failures, 33, 0xd390bd70, 0xd7082b08, 0x0c2710d8, 0x32199286, 0xb604f475079afd26, 0x770b5126, 0xace5cf86, 0x62c9fd21ed857664, 0x1cbd9f0a49f557e8)
    check_len(&mut failures, 63, 0x794b269d, 0xd7013350, 0xdfcc1f39, 0x594b656f, 0x690f7316f18ff46f, 0x471925bb, 0x3c3e0b0d, 0x5c320a0d2707057f, 0xace5c92c30275215)
    check_len(&mut failures, 64, 0x84c86088, 0x2b1d65d8, 0xffad1fe1, 0x58b13845, 0x153556fc779cee25, 0xf2a797fa, 0x0e2ea88a, 0x7bbabbc45729d17e, 0xd5e6b36d0a907eff)
    check_len(&mut failures, 65, 0x34e57bec, 0x1c1bb57f, 0x206420a8, 0x20fbf4a6, 0xa691b0ff3fa9ea06, 0x832b0571, 0x08bf015e, 0xf3980c34bae65dc1, 0xc1e2246d4c012d94)
    check_len(&mut failures, 100, 0xb5a935fc, 0xe26c441c, 0xcf473227, 0xdb23aea1, 0xf275ebb2a87c0581, 0x75936eb8, 0x1809d271, 0xefa0ad2d3e70c151, 0x71b1b6ea709b5c4a)
    check_chunked(&mut failures, 100, 7, 0xb5a935fc, 0xe26c441c, 0xcf473227, 0xdb23aea1, 0xf275ebb2a87c0581)
    check_len(&mut failures, 255, 0x50a22b05, 0x0fd95f5e, 0x7a307e99, 0x24acceaf, 0xacacffcc8793572f, 0xdbe7dd0a, 0x486225b4, 0x2c3db4bb567f731e, 0x3f8049102c289731)
    check_len(&mut failures, 256, 0x0ce9d363, 0xc6c61f2f, 0xf9b17f81, 0x0308b9c5, 0xfd4e6f8a5f5e2725, 0xd40ce0c6, 0xa8d6e0c9, 0x7c1ff7b1d57c10d5, 0xaa1d578900580dc9)
    check_len(&mut failures, 1000, 0x8902161e, 0xff52ee97, 0xd9f3f1bc, 0xa33b1355, 0xa49c508c67a32e35, 0xa793e7c7, 0xf4313785, 0x99594f4828043d35, 0x20259413565cbd55)
    check_len(&mut failures, 4097, 0x7538d5a2, 0xefbf0598, 0x1529f871, 0x0e8d9866, 0xc51ca869d42e72c6, 0xcd84450e, 0xda20eaa3, 0xd42496bbbecacb1d, 0xc54e5bc628e37a40)
    check_chunked(&mut failures, 4097, 7, 0x7538d5a2, 0xefbf0598, 0x1529f871, 0x0e8d9866, 0xc51ca869d42e72c6)
    check_len(&mut failures, 1000000, 0xd3a09eda, 0xd4420536, 0x21e6f0d8, 0x271c7045, 0x1a4b965bae69f625, 0xa733cedc, 0x20fbd8b4, 0x57ba94c0f58392fc, 0xd8af94e59104c5dd)
    check_chunked(&mut failures, 1000000, 4096, 0xd3a09eda, 0xd4420536, 0x21e6f0d8, 0x271c7045, 0x1a4b965bae69f625)
    return finish(failures)
}
"####;

#[test]
fn sommes_de_controle_et_empreintes() {
    support::verifier(
        "hachage_sommes_de_controle_et_empreintes",
        SOMMES_DE_CONTROLE_ET_EMPREINTES,
    );
}
