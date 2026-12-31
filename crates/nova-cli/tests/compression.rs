//! `std::compress` (nova.md §23.42) : zlib, gzip et deflate brut, flux, sortie bornée contre les bombes, interopérabilité avec Python et gzip(1).

mod support;

const COMPRESSION_ZLIB_GZIP_ET_DEFLATE: &str = r####"
// Tests de `std::compress` : zlib, gzip, deflate brut ; aller-retour sur de
// nombreuses entrées et tous les niveaux, interopérabilité avec Python et
// gzip(1), données corrompues, bombe de décompression.
use std::compress;
use std::compress::CompressError;
use std::compress::Deflater;
use std::compress::Format;
use std::compress::Inflater;
use std::collections::vec::Vec;
use std::encoding;
use std::filesystem;
use std::process::Command;
use std::text;

// ----- aides -----

fn same(a: &Vec<u8>, b: &Vec<u8>) -> bool {
    if a.len() != b.len() {
        return false
    }
    let mut i: usize = 0
    while i < a.len() {
        if *a.get(i) != *b.get(i) {
            return false
        }
        i += 1
    }
    return true
}

fn low_byte(value: u64) -> u8 {
    return try_as<u8>(value & 255).unwrap()
}

// Texte répétitif de `count` octets.
fn repetitive(count: usize) -> Vec<u8> {
    let unit = text::to_bytes("NOVA compresse bien les textes qui se répètent. ")
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: usize = 0
    while i < count {
        out.push(*unit.get(i % unit.len()))
        i += 1
    }
    return out
}

// Octets pseudo-aléatoires (xorshift64), incompressibles.
fn noise(count: usize, seed: u64) -> Vec<u8> {
    let mut x: u64 = seed
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: usize = 0
    while i < count {
        x = x ^ (x << 13)
        x = x ^ (x >> 7)
        x = x ^ (x << 17)
        out.push(low_byte(x >> 24))
        i += 1
    }
    return out
}

// Formule partagée avec les scripts Python.
fn formula(count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u64 = 0
    let total: u64 = try_as<u64>(count).unwrap()
    while i < total {
        out.push(low_byte((i * 7 + i / 13) % 251))
        i += 1
    }
    return out
}

fn zeros(count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: usize = 0
    while i < count {
        out.push(0)
        i += 1
    }
    return out
}

fn slice(data: &Vec<u8>, start: usize, end: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(end - start)
    let mut i: usize = start
    while i < end {
        out.push(*data.get(i))
        i += 1
    }
    return out
}

// Ajoute `src` à la fin de `dst`.
fn append(dst: &mut Vec<u8>, src: &Vec<u8>) {
    dst.reserve(dst.len() + src.len())
    let mut i: usize = 0
    while i < src.len() {
        dst.push(*src.get(i))
        i += 1
    }
}

fn concat(a: &Vec<u8>, b: &Vec<u8>) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(a.len() + b.len())
    let mut i: usize = 0
    while i < a.len() {
        out.push(*a.get(i))
        i += 1
    }
    let mut j: usize = 0
    while j < b.len() {
        out.push(*b.get(j))
        j += 1
    }
    return out
}

fn flipped(data: &Vec<u8>, index: usize) -> Vec<u8> {
    let mut out = slice(data, 0, data.len())
    let old: u8 = *out.get(index)
    out.set(index, old ^ 255)
    return out
}

// 0 = succès, sinon le numéro de la variante d'erreur.
fn error_code(e: &CompressError) -> i32 {
    match e {
        BadData(_) => { return 1 },
        BadChecksum => { return 2 },
        BadLength => { return 3 },
        Truncated => { return 4 },
        TrailingData => { return 5 },
        TooLarge => { return 6 },
        Memory => { return 7 },
        InvalidLevel(_) => { return 8 },
        Unsupported => { return 9 },
        Finished => { return 10 },
        Internal => { return 11 },
    }
}

fn outcome(r: &Result<Vec<u8>, CompressError>) -> i32 {
    match r {
        Ok(_) => { return 0 },
        Err(e) => { return error_code(e) },
    }
}

// Comme `outcome`, sur un résultat possédé (évite de lier un temporaire).
fn code(r: Result<Vec<u8>, CompressError>) -> i32 {
    return outcome(&r)
}

// Succès ET octets égaux à `want`.
fn same_ok(r: Result<Vec<u8>, CompressError>, want: &Vec<u8>) -> bool {
    match r {
        Ok(bytes) => { return same(&bytes, want) },
        Err(e) => { return false },
    }
    return false
}

fn inflate_code(data: Vec<u8>, max: usize) -> i32 {
    return code(compress::inflate(&data, max))
}

fn gunzip_code(data: Vec<u8>, max: usize) -> i32 {
    return code(compress::gunzip(&data, max))
}

fn raw_code(data: Vec<u8>, max: usize) -> i32 {
    return code(compress::inflate_raw(&data, max))
}

fn format_of(index: i32) -> Format {
    if index == 0 {
        return Format::Zlib
    }
    if index == 1 {
        return Format::Gzip
    }
    return Format::Raw
}

fn format_name(index: i32) -> string {
    if index == 0 {
        return String.from("zlib")
    }
    if index == 1 {
        return String.from("gzip")
    }
    return String.from("brut")
}

// Aller-retour de `data` dans le format `index` au niveau `level`.
fn roundtrip(data: &Vec<u8>, index: i32, level: i32) -> bool {
    let packed = match_ok(compress::compress(data, format_of(index), level))
    if packed.len() == 0 {
        return false
    }
    let back = compress::decompress(&packed, format_of(index), data.len())
    match back {
        Ok(bytes) => { return same(&bytes, data) },
        Err(e) => { return false },
    }
    return false
}

// Octets d'un succès (vide sur échec).
fn match_ok(r: Result<Vec<u8>, CompressError>) -> Vec<u8> {
    match r {
        Ok(bytes) => { return bytes },
        Err(e) => { return Vec::new() },
    }
    return Vec::new()
}

fn crc_text(data: &Vec<u8>) -> string {
    let mut out: string = text::from_i64(try_as<i64>(data.len()).unwrap())
    return out
}

// Sortie d'un petit programme Python (`-I` : mode isolé).
fn python(script: &str, arg: &str) -> string {
    let mut command = Command::new("python3")
    command.arg("-I")
    command.arg("-c")
    command.arg(script)
    command.arg(arg)
    match command.output() {
        Ok(output) => { return String.from(&output.stdout) },
        Err(e) => { return String.from("python3 absent") },
    }
    return String.from("")
}

fn shell(script: &str) -> i32 {
    let mut command = Command::new("sh")
    command.arg("-c")
    command.arg(script)
    match command.status() {
        Ok(code) => { return code },
        Err(e) => { return -1 },
    }
    return -1
}

fn write_bytes(path: &str, data: &Vec<u8>) {
    let content: string = text::from_bytes(data)
    match filesystem::write(path, &content) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
}

fn read_bytes(path: &str) -> Vec<u8> {
    match filesystem::read_bytes(path) {
        Ok(bytes) => { return bytes },
        Err(e) => { return Vec::new() },
    }
    return Vec::new()
}

// ----- groupes de tests -----

fn test_vecteurs(failures: &mut i64) {
    let hello = text::to_bytes("hello")
    let z = match_ok(compress::deflate(&hello, 6))
    check(failures, encoding::hex_encode(&z) == "789ccb48cdc9c90700062c0215", "zlib de hello (niveau 6) = vecteur de référence")
    let gz = match_ok(compress::gzip(&hello, 6))
    check(failures, encoding::hex_encode(&gz) == "1f8b0800000000000003cb48cdc9c9070086a6103605000000", "gzip de hello = vecteur de référence")
    let raw = match_ok(compress::deflate_raw(&hello, 6))
    check(failures, encoding::hex_encode(&raw) == "cb48cdc9c90700", "deflate brut de hello")
    let empty: Vec<u8> = Vec::new()
    let ez = match_ok(compress::deflate(&empty, 6))
    check(failures, encoding::hex_encode(&ez) == "789c030000000001", "zlib du vide")
    let stored = match_ok(compress::deflate(&empty, 0))
    check(failures, encoding::hex_encode(&stored) == "7801010000ffff00000001", "zlib du vide, niveau 0 (stocké)")
    let one = text::to_bytes("a")
    let stored_a = match_ok(compress::deflate(&one, 0))
    check(failures, encoding::hex_encode(&stored_a) == "7801010100feff6100620062", "zlib de 'a', niveau 0")
    let digits = text::to_bytes("123456789")
    check(failures, compress::crc32(&digits) == 0xCBF43926, "crc32 de 123456789")
    let wiki = text::to_bytes("Wikipedia")
    check(failures, compress::adler32(&wiki) == 0x11E60398, "adler32 de Wikipedia")
    let nothing: Vec<u8> = Vec::new()
    check(failures, compress::crc32(&nothing) == 0, "crc32 du vide")
    check(failures, compress::adler32(&nothing) == 1, "adler32 du vide")
    let first = text::to_bytes("1234")
    let second = text::to_bytes("56789")
    let partial = compress::crc32(&first)
    check(failures, compress::crc32_update(partial, &second) == 0xCBF43926, "crc32 incrémental")
    let wik = text::to_bytes("Wiki")
    let pedia = text::to_bytes("pedia")
    let partial2 = compress::adler32(&wik)
    check(failures, compress::adler32_update(partial2, &pedia) == 0x11E60398, "adler32 incrémental")
}

fn test_aller_retour(failures: &mut i64) {
    // petites entrées : tous les formats et tous les niveaux
    let mut inputs: Vec<Vec<u8>> = Vec::new()
    let empty: Vec<u8> = Vec::new()
    inputs.push(empty)
    inputs.push(text::to_bytes("x"))
    inputs.push(text::to_bytes("bonjour tout le monde"))
    inputs.push(noise(70000, 12345))
    inputs.push(zeros(300000))
    let mut bad: i64 = 0
    let mut k: usize = 0
    while k < inputs.len() {
        let mut format: i32 = 0
        while format < 3 {
            let mut level: i32 = -1
            while level <= 9 {
                if !roundtrip(inputs.get(k), format, level) {
                    bad += 1
                    print("aller-retour raté : entrée", k, format_name(format), "niveau", level)
                }
                level += 1
            }
            format += 1
        }
        k += 1
    }
    check(failures, bad == 0, "aller-retour : 5 petites entrées x 3 formats x niveaux -1..9")
    // 1 Mio : répétitif et aléatoire, niveaux 0, 1, 6 et 9
    let mut big_inputs: Vec<Vec<u8>> = Vec::new()
    big_inputs.push(repetitive(1048576))
    big_inputs.push(noise(1048576, 88172645463325252))
    let mut bad_big: i64 = 0
    let mut b: usize = 0
    while b < big_inputs.len() {
        let mut format: i32 = 0
        while format < 3 {
            if !roundtrip(big_inputs.get(b), format, 0) {
                bad_big += 1
            }
            if !roundtrip(big_inputs.get(b), format, 1) {
                bad_big += 1
            }
            if !roundtrip(big_inputs.get(b), format, 6) {
                bad_big += 1
            }
            if !roundtrip(big_inputs.get(b), format, 9) {
                bad_big += 1
            }
            format += 1
        }
        b += 1
    }
    check(failures, bad_big == 0, "aller-retour : 1 Mio répétitif et aléatoire, 3 formats, niveaux 0, 1, 6, 9")
    // le texte répétitif se compresse beaucoup, le bruit pas du tout
    let rep = repetitive(1048576)
    let small = match_ok(compress::deflate(&rep, 9))
    check(failures, small.len() > 0 && small.len() < 20000, "1 Mio répétitif tient dans moins de 20 Kio")
    let rnd = noise(1048576, 99)
    let big = match_ok(compress::deflate(&rnd, 9))
    check(failures, big.len() > 1048576 && big.len() < 1048576 + 1024, "1 Mio aléatoire grossit à peine")
    // le niveau 0 ne compresse pas, le niveau 9 compresse au moins autant que 1
    let level0 = match_ok(compress::deflate(&rep, 0))
    let level1 = match_ok(compress::deflate(&rep, 1))
    let level9 = match_ok(compress::deflate(&rep, 9))
    check(failures, level0.len() > 1048576, "niveau 0 : stocké")
    check(failures, level9.len() <= level1.len(), "niveau 9 <= niveau 1")
    // texte
    let gz = match_ok(compress::gzip_text("été à Paris", 5))
    match compress::gunzip_text(&gz, 100) {
        Ok(back) => { check(failures, back == "été à Paris", "gzip_text / gunzip_text") },
        Err(e) => { check(failures, false, "gzip_text / gunzip_text") },
    }
    let zz = match_ok(compress::deflate_text("abc", 5))
    match compress::inflate_text(&zz, 100) {
        Ok(back) => { check(failures, back == "abc", "deflate_text / inflate_text") },
        Err(e) => { check(failures, false, "deflate_text / inflate_text") },
    }
    // détection automatique zlib / gzip
    let hello = text::to_bytes("détection automatique")
    let as_zlib = match_ok(compress::deflate(&hello, 6))
    let as_gzip = match_ok(compress::gzip(&hello, 6))
    let a = compress::decompress(&as_zlib, Format::Auto, 1000)
    let b = compress::decompress(&as_gzip, Format::Auto, 1000)
    check(failures, same_ok(a, &hello), "Auto lit du zlib")
    check(failures, same_ok(b, &hello), "Auto lit du gzip")
}

fn test_niveaux_et_formats(failures: &mut i64) {
    let data = text::to_bytes("niveaux")
    check(failures, code(compress::deflate(&data, 10)) == 8, "niveau 10 refusé")
    check(failures, code(compress::deflate(&data, -2)) == 8, "niveau -2 refusé")
    check(failures, code(compress::compress(&data, Format::Auto, 6)) == 9, "Auto refusé pour compresser")
    match Deflater::new(Format::Zlib, 99) {
        Ok(d) => { check(failures, false, "Deflater::new avec niveau 99") },
        Err(e) => { check(failures, e.message() == "niveau de compression invalide : 99", "message du niveau invalide") },
    }
    // un flux terminé ne reprend pas
    match Deflater::new(Format::Zlib, 6) {
        Ok(d) => {
            let mut z = d
            let a = z.feed(&data)
            let b = z.finish()
            let c = z.feed(&data)
            let e = z.finish()
            check(failures, outcome(&a) == 0 && outcome(&b) == 0, "feed puis finish")
            check(failures, outcome(&c) == 10 && outcome(&e) == 10, "feed et finish après finish : Finished")
        },
        Err(e) => { check(failures, false, "Deflater::new") },
    }
}

fn test_flux(failures: &mut i64) {
    let data = repetitive(200000)
    // Deflater par morceaux de 1000 octets, Inflater par morceaux de 7
    let mut packed: Vec<u8> = Vec::new()
    match Deflater::new(Format::Gzip, 6) {
        Ok(d) => {
            let mut z = d
            let mut at: usize = 0
            while at < data.len() {
                let mut end = at + 1000
                if end > data.len() {
                    end = data.len()
                }
                let piece = slice(&data, at, end)
                let out = match_ok(z.feed(&piece))
                append(&mut packed, &out)
                at = end
            }
            let tail = match_ok(z.finish())
            append(&mut packed, &tail)
        },
        Err(e) => {},
    }
    check(failures, packed.len() > 0 && packed.len() < 20000, "Deflater : flux gzip complet")
    let one_shot = match_ok(compress::gunzip(&packed, 300000))
    check(failures, same(&one_shot, &data), "le flux se relit en une passe")
    match Inflater::new(Format::Gzip, 300000) {
        Ok(i) => {
            let mut z = i
            let mut got: Vec<u8> = Vec::new()
            let mut at: usize = 0
            let mut failed = false
            while at < packed.len() {
                let mut end = at + 7
                if end > packed.len() {
                    end = packed.len()
                }
                let piece = slice(&packed, at, end)
                match z.feed(&piece) {
                    Ok(out) => { append(&mut got, &out) },
                    Err(e) => { failed = true },
                }
                at = end
            }
            check(failures, !failed, "Inflater : alimenté 7 octets par 7 octets")
            check(failures, z.is_finished(), "Inflater : fin du flux vue")
            check(failures, same(&got, &data), "Inflater : sortie identique")
            check(failures, z.total_out() == 200000, "Inflater::total_out")
            let rest = z.finish()
            check(failures, outcome(&rest) == 0, "finish après un flux complet")
        },
        Err(e) => { check(failures, false, "Inflater::new") },
    }
    // finish sur un flux inachevé
    let half = slice(&packed, 0, packed.len() / 2)
    match Inflater::new(Format::Gzip, 300000) {
        Ok(i) => {
            let mut z = i
            let a = z.feed(&half)
            check(failures, outcome(&a) == 0, "demi-flux accepté par feed")
            check(failures, !z.is_finished(), "demi-flux : pas fini")
            check(failures, code(z.finish()) == 4, "finish d'un demi-flux : Truncated")
        },
        Err(e) => {},
    }
    // données après la fin du flux
    let x = text::to_bytes("x")
    let extra = concat(&packed, &x)
    match Inflater::new(Format::Gzip, 300000) {
        Ok(i) => {
            let mut z = i
            check(failures, code(z.feed(&packed)) == 0, "flux complet par feed")
            check(failures, code(z.feed(&x)) == 5, "octet de plus après la fin : TrailingData")
        },
        Err(e) => {},
    }
    check(failures, code(compress::gunzip(&extra, 300000)) == 5, "gunzip : octet de plus : TrailingData")
    // vidage synchronisé : le début du message est décodable avant la fin
    match Deflater::new(Format::Raw, 6) {
        Ok(d) => {
            let mut z = d
            let message = text::to_bytes("premier message")
            let wire = match_ok(z.flush(&message))
            check(failures, wire.len() > 0, "flush rend des octets")
            match Inflater::new(Format::Raw, 1000) {
                Ok(i) => {
                    let mut r = i
                    let out = match_ok(r.feed(&wire))
                    check(failures, same(&out, &message), "le pair décode le message vidé")
                    check(failures, !r.is_finished(), "flux brut pas fini après flush")
                    let second = text::to_bytes("deuxième")
                    let wire2 = match_ok(z.flush(&second))
                    let out2 = match_ok(r.feed(&wire2))
                    check(failures, same(&out2, &second), "deuxième message")
                    let last = match_ok(z.finish())
                    let out3 = match_ok(r.feed(&last))
                    check(failures, out3.len() == 0 && r.is_finished(), "fin du flux brut")
                },
                Err(e) => {},
            }
        },
        Err(e) => {},
    }
}

fn test_membres_gzip(failures: &mut i64) {
    let a = text::to_bytes("premier membre ")
    let b = text::to_bytes("second membre")
    let ga = match_ok(compress::gzip(&a, 6))
    let gb = match_ok(compress::gzip(&b, 9))
    let both = concat(&ga, &gb)
    let joined = concat(&a, &b)
    let back = compress::gunzip(&both, 1000)
    check(failures, same_ok(back, &joined), "deux membres gzip concaténés")
    check(failures, code(compress::gunzip(&both, 28)) == 0, "deux membres : borne exacte")
    check(failures, code(compress::gunzip(&both, 27)) == 6, "deux membres : la borne porte sur le total")
    // coupé au milieu du second membre
    let cut = slice(&both, 0, both.len() - 5)
    check(failures, code(compress::gunzip(&cut, 1000)) == 4, "second membre tronqué : Truncated")
    // alimenté octet par octet à travers la frontière des membres
    match Inflater::new(Format::Gzip, 1000) {
        Ok(i) => {
            let mut z = i
            let mut got: Vec<u8> = Vec::new()
            let mut at: usize = 0
            let mut failed = false
            while at < both.len() {
                let piece = slice(&both, at, at + 1)
                match z.feed(&piece) {
                    Ok(out) => { append(&mut got, &out) },
                    Err(e) => { failed = true },
                }
                at += 1
            }
            check(failures, !failed && same(&got, &joined), "membres gzip octet par octet")
        },
        Err(e) => {},
    }
    // Auto reconnaît aussi les membres gzip successifs
    check(failures, same_ok(compress::decompress(&both, Format::Auto, 1000), &joined), "Auto : deux membres gzip concaténés")
    // du bruit après un membre n'est pas un membre
    let garbage = text::to_bytes("ordures")
    let noise_after = concat(&ga, &garbage)
    check(failures, code(compress::gunzip(&noise_after, 1000)) == 5, "gzip suivi d'ordures : TrailingData")
    // zlib et brut n'acceptent pas de suite
    let z = match_ok(compress::deflate(&a, 6))
    check(failures, inflate_code(concat(&z, &z), 1000) == 5, "deux flux zlib concaténés : TrailingData")
}

fn test_corruption(failures: &mut i64) {
    let data = repetitive(5000)
    let z = match_ok(compress::deflate(&data, 6))
    let gz = match_ok(compress::gzip(&data, 6))
    let raw = match_ok(compress::deflate_raw(&data, 6))
    // vide, et mauvais format
    let empty: Vec<u8> = Vec::new()
    check(failures, code(compress::inflate(&empty, 10)) == 4, "inflate du vide : Truncated")
    check(failures, code(compress::gunzip(&empty, 10)) == 4, "gunzip du vide : Truncated")
    check(failures, code(compress::inflate_raw(&empty, 10)) == 4, "inflate_raw du vide : Truncated")
    check(failures, code(compress::gunzip(&z, 10000)) == 1, "gunzip d'un flux zlib : BadData")
    check(failures, code(compress::inflate(&gz, 10000)) == 1, "inflate d'un flux gzip : BadData")
    check(failures, inflate_code(noise(100, 7), 10000) == 1, "inflate de bruit : BadData")
    check(failures, gunzip_code(text::to_bytes("pas du gzip du tout"), 10000) == 1, "gunzip de texte : BadData")
    match compress::gunzip(&z, 10000) {
        Ok(b) => {},
        Err(e) => { check(failures, e.message() == "données compressées invalides : incorrect header check", "message de BadData") },
    }
    // trailer gzip : CRC-32 (8 octets avant la fin) puis ISIZE (4 derniers)
    let crc_at = gz.len() - 8
    let size_at = gz.len() - 4
    check(failures, gunzip_code(flipped(&gz, crc_at), 10000) == 2, "CRC-32 faux : BadChecksum")
    check(failures, gunzip_code(flipped(&gz, crc_at + 3), 10000) == 2, "CRC-32 faux (octet fort) : BadChecksum")
    check(failures, gunzip_code(flipped(&gz, size_at), 10000) == 3, "ISIZE faux : BadLength")
    check(failures, gunzip_code(flipped(&gz, size_at + 3), 10000) == 3, "ISIZE faux (octet fort) : BadLength")
    // Adler-32 de zlib : 4 derniers octets
    check(failures, inflate_code(flipped(&z, z.len() - 1), 10000) == 2, "Adler-32 faux : BadChecksum")
    // en-tête gzip : magic
    check(failures, gunzip_code(flipped(&gz, 0), 10000) == 1, "magic gzip faux : BadData")
    check(failures, gunzip_code(flipped(&gz, 2), 10000) == 1, "méthode gzip fausse : BadData")
    // tronqué à chaque longueur possible : jamais un succès
    let mut all_rejected = true
    let mut gz_truncated = true
    let mut raw_truncated = true
    let mut n: usize = 0
    while n < z.len() {
        if inflate_code(slice(&z, 0, n), 10000) != 4 {
            all_rejected = false
        }
        n += 1
    }
    let mut m: usize = 0
    while m < gz.len() {
        if gunzip_code(slice(&gz, 0, m), 10000) != 4 {
            gz_truncated = false
        }
        m += 1
    }
    let mut p: usize = 0
    while p < raw.len() {
        if raw_code(slice(&raw, 0, p), 10000) == 0 {
            raw_truncated = false
        }
        p += 1
    }
    check(failures, all_rejected, "zlib tronqué à toute longueur : Truncated")
    check(failures, gz_truncated, "gzip tronqué à toute longueur : Truncated")
    check(failures, raw_truncated, "deflate brut tronqué à toute longueur : jamais un succès")
    // un octet corrompu au milieu : une erreur, jamais un résultat faux accepté
    let mut silent: i64 = 0
    let mut at: usize = 0
    while at < gz.len() {
        let damaged = flipped(&gz, at)
        match compress::gunzip(&damaged, 10000) {
            Ok(bytes) => {
                if !same(&bytes, &data) {
                    silent += 1
                }
            },
            Err(e) => {},
        }
        at += 1
    }
    check(failures, silent == 0, "gzip : aucun octet altéré ne donne un résultat faux sans erreur")
    // dictionnaire prédéfini : refusé proprement (en-tête zlib avec FDICT)
    let with_dict = encoding::hex_decode("78200102030400").unwrap()
    check(failures, code(compress::inflate(&with_dict, 100)) == 1, "FDICT : BadData (dictionnaire non pris en charge)")
    match compress::inflate(&with_dict, 100) {
        Ok(b) => {},
        Err(e) => { check(failures, e.message() == "données compressées invalides : dictionnaire prédéfini requis", "message du dictionnaire manquant") },
    }
    // du bruit en deflate brut : une erreur ou un résultat borné, jamais un plantage
    let junk = noise(100000, 424242)
    let junk_code = raw_code(junk, 1000000)
    check(failures, junk_code == 0 || junk_code == 1 || junk_code == 4 || junk_code == 6, "bruit en deflate brut : erreur ou résultat borné")
}

fn test_bornes(failures: &mut i64) {
    let data = repetitive(100000)
    let z = match_ok(compress::deflate(&data, 6))
    let gz = match_ok(compress::gzip(&data, 6))
    check(failures, code(compress::inflate(&z, 100000)) == 0, "borne exacte : accepté")
    check(failures, code(compress::inflate(&z, 99999)) == 6, "borne - 1 : TooLarge")
    check(failures, code(compress::inflate(&z, 1)) == 6, "borne 1 : TooLarge")
    check(failures, code(compress::inflate(&z, 0)) == 6, "borne 0 : TooLarge")
    check(failures, code(compress::gunzip(&gz, 100000)) == 0, "gunzip : borne exacte")
    check(failures, code(compress::gunzip(&gz, 99999)) == 6, "gunzip : borne - 1")
    let empty: Vec<u8> = Vec::new()
    let ez = match_ok(compress::deflate(&empty, 6))
    check(failures, code(compress::inflate(&ez, 0)) == 0, "vide avec borne 0 : accepté")
    check(failures, code(compress::inflate(&z, 18446744073709551615)) == 0, "borne usize::MAX : pas de débordement")
    // bombe : 1 Gio de zéros, compressé par morceaux de 1 Mio
    let chunk = zeros(1048576)
    let mut bomb: Vec<u8> = Vec::new()
    match Deflater::new(Format::Gzip, 1) {
        Ok(d) => {
            let mut z = d
            let mut i: i32 = 0
            while i < 1024 {
                let out = match_ok(z.feed(&chunk))
                append(&mut bomb, &out)
                i += 1
            }
            let tail = match_ok(z.finish())
            append(&mut bomb, &tail)
        },
        Err(e) => {},
    }
    print("bombe : 1 Gio de zéros compressé en", bomb.len(), "octets")
    check(failures, bomb.len() > 1000 && bomb.len() < 8000000, "la bombe tient dans moins de 8 Mo")
    let started = std::time::monotonic_nanos()
    let result = compress::gunzip(&bomb, 1048576)
    check(failures, outcome(&result) == 6, "bombe de 1 Gio avec max_output = 1 Mio : TooLarge")
    match result {
        Ok(b) => {},
        Err(e) => { check(failures, e.message() == "sortie plus grande que la borne max_output", "message de TooLarge") },
    }
    let elapsed = std::time::monotonic_nanos() - started
    check(failures, elapsed < 1000000000, "TooLarge en moins d'une seconde (rien de décompressé en trop)")
    // par flux : le dépassement tombe dans un feed
    match Inflater::new(Format::Gzip, 1048576) {
        Ok(i) => {
            let mut z = i
            let mut at: usize = 0
            let mut last: i32 = 0
            while at < bomb.len() && last == 0 {
                let mut end = at + 4096
                if end > bomb.len() {
                    end = bomb.len()
                }
                let piece = slice(&bomb, at, end)
                last = code(z.feed(&piece))
                at = end
            }
            check(failures, last == 6, "bombe par flux : TooLarge dans un feed")
            let again = slice(&bomb, 0, 10)
            check(failures, code(z.feed(&again)) == 6, "l'échec est durable")
        },
        Err(e) => {},
    }
    // une bombe de 64 Mio, décompressée en entier en flux (la sortie est jetée
    // au fil de l'eau : la mémoire reste bornée) avec une borne exacte
    let mut small_bomb: Vec<u8> = Vec::new()
    match Deflater::new(Format::Gzip, 1) {
        Ok(d) => {
            let mut z = d
            let mut i: i32 = 0
            while i < 64 {
                let out = match_ok(z.feed(&chunk))
                append(&mut small_bomb, &out)
                i += 1
            }
            let tail = match_ok(z.finish())
            append(&mut small_bomb, &tail)
        },
        Err(e) => {},
    }
    let mut total: u64 = 0
    let mut finished = false
    let mut ok = true
    match Inflater::new(Format::Gzip, 67108864) {
        Ok(i) => {
            let mut z = i
            let mut at: usize = 0
            while at < small_bomb.len() && ok {
                let mut end = at + 65536
                if end > small_bomb.len() {
                    end = small_bomb.len()
                }
                let piece = slice(&small_bomb, at, end)
                match z.feed(&piece) {
                    Ok(out) => {},
                    Err(e) => { ok = false },
                }
                at = end
            }
            total = z.total_out()
            finished = z.is_finished()
        },
        Err(e) => { ok = false },
    }
    check(failures, ok && finished && total == 67108864, "bombe de 64 Mio décompressée en flux avec max_output = 64 Mio exactement")
    // une borne d'un octet de moins : la fin du flux la franchit
    match Inflater::new(Format::Gzip, 67108863) {
        Ok(i) => {
            let mut z = i
            let mut at: usize = 0
            let mut last: i32 = 0
            while at < small_bomb.len() && last == 0 {
                let mut end = at + 65536
                if end > small_bomb.len() {
                    end = small_bomb.len()
                }
                let piece = slice(&small_bomb, at, end)
                last = code(z.feed(&piece))
                at = end
            }
            check(failures, last == 6, "borne 64 Mio - 1 : TooLarge sur le dernier octet")
            check(failures, z.total_out() == 67108864, "total_out s'arrête à la borne + 1")
        },
        Err(e) => {},
    }
    check(failures, code(compress::gunzip(&small_bomb, 67108863)) == 6, "gunzip en une passe : borne - 1 : TooLarge")
}

fn test_python(failures: &mut i64) {
    let data = formula(300000)
    let mut level: i32 = 1
    while level <= 9 {
        let gz = match_ok(compress::gzip(&data, level))
        write_bytes("nova_z_ours.gz", &gz)
        let seen = python("import gzip,sys,zlib; d=gzip.open(sys.argv[1]).read(); print(len(d), zlib.crc32(d))", "nova_z_ours.gz")
        let want = text::from_i64(300000) // longueur
        let mut expected = text::from_i64(try_as<i64>(compress::crc32(&data)).unwrap())
        if level == 1 {
            check(failures, text::starts_with(&seen, "300000 ") && text::contains(&seen, &expected), "Python relit notre gzip (niveau 1)")
        }
        if level == 9 {
            check(failures, text::starts_with(&seen, "300000 ") && text::contains(&seen, &expected), "Python relit notre gzip (niveau 9)")
        }
        level += 1
    }
    let z = match_ok(compress::deflate(&data, 6))
    write_bytes("nova_z_ours.z", &z)
    let seen_z = python("import sys,zlib; d=zlib.decompress(open(sys.argv[1],'rb').read()); print(len(d), zlib.crc32(d))", "nova_z_ours.z")
    let crc = text::from_i64(try_as<i64>(compress::crc32(&data)).unwrap())
    check(failures, text::starts_with(&seen_z, "300000 ") && text::contains(&seen_z, &crc), "Python relit notre zlib")
    let raw = match_ok(compress::deflate_raw(&data, 6))
    write_bytes("nova_z_ours.raw", &raw)
    let seen_r = python("import sys,zlib; d=zlib.decompress(open(sys.argv[1],'rb').read(), -15); print(len(d), zlib.crc32(d))", "nova_z_ours.raw")
    check(failures, text::starts_with(&seen_r, "300000 ") && text::contains(&seen_r, &crc), "Python relit notre deflate brut")
    // Python -> NOVA
    let made = python("import gzip,zlib; d=bytes((i*7+i//13)%251 for i in range(300000)); open('nova_z_py.gz','wb').write(gzip.compress(d,9)); open('nova_z_py.z','wb').write(zlib.compress(d,5)); c=zlib.compressobj(7,8,-15); open('nova_z_py.raw','wb').write(c.compress(d)+c.flush()); print('fait')", "")
    check(failures, text::starts_with(&made, "fait"), "Python écrit ses fichiers")
    let py_gz = read_bytes("nova_z_py.gz")
    let py_z = read_bytes("nova_z_py.z")
    let py_raw = read_bytes("nova_z_py.raw")
    check(failures, py_gz.len() > 0 && same_ok(compress::gunzip(&py_gz, 300000), &data), "NOVA relit le gzip de Python")
    check(failures, py_z.len() > 0 && same_ok(compress::inflate(&py_z, 300000), &data), "NOVA relit le zlib de Python")
    check(failures, py_raw.len() > 0 && same_ok(compress::inflate_raw(&py_raw, 300000), &data), "NOVA relit le deflate brut de Python")
    check(failures, same_ok(compress::decompress(&py_gz, Format::Auto, 300000), &data), "Auto relit le gzip de Python")
    check(failures, same_ok(compress::decompress(&py_z, Format::Auto, 300000), &data), "Auto relit le zlib de Python")
    // gzip multi-membre fabriqué par Python
    let multi = python("import gzip,sys; open('nova_z_multi.gz','wb').write(gzip.compress(b'un ')+gzip.compress(b'deux ')+gzip.compress(b'trois')); print('fait')", "")
    let mg = read_bytes("nova_z_multi.gz")
    let three = text::to_bytes("un deux trois")
    check(failures, text::starts_with(&multi, "fait") && same_ok(compress::gunzip(&mg, 100), &three), "gzip multi-membre de Python")
    let cleaned = shell("rm -f nova_z_ours.gz nova_z_ours.z nova_z_ours.raw nova_z_py.gz nova_z_py.z nova_z_py.raw nova_z_multi.gz")
}

fn test_gzip_commande(failures: &mut i64) {
    let data = noise(200000, 31337)
    let textual = repetitive(150000)
    write_bytes("nova_z_in.bin", &data)
    write_bytes("nova_z_txt.txt", &textual)
    // gzip(1) -> NOVA, plusieurs niveaux, avec nom et date dans l'en-tête
    let code = shell("gzip -9 -k -f nova_z_in.bin && gzip -1 -c nova_z_txt.txt > nova_z_txt1.gz && gzip -c -n nova_z_txt.txt > nova_z_txtn.gz")
    check(failures, code == 0, "gzip(1) tourne")
    let from_gzip = read_bytes("nova_z_in.bin.gz")
    check(failures, from_gzip.len() > 0 && same_ok(compress::gunzip(&from_gzip, 300000), &data), "NOVA relit gzip -9 -k (nom et date dans l'en-tête)")
    let t1 = read_bytes("nova_z_txt1.gz")
    check(failures, t1.len() > 0 && same_ok(compress::gunzip(&t1, 300000), &textual), "NOVA relit gzip -1")
    let tn = read_bytes("nova_z_txtn.gz")
    check(failures, tn.len() > 0 && same_ok(compress::gunzip(&tn, 300000), &textual), "NOVA relit gzip -n")
    // fichier vide
    let c2 = shell(": > nova_z_empty && gzip -c nova_z_empty > nova_z_empty.gz")
    let eg = read_bytes("nova_z_empty.gz")
    check(failures, c2 == 0 && eg.len() > 0 && match_ok(compress::gunzip(&eg, 0)).len() == 0 && code(compress::gunzip(&eg, 0)) == 0, "NOVA relit le gzip d'un fichier vide")
    // cat a.gz b.gz
    let c3 = shell("cat nova_z_txt1.gz nova_z_in.bin.gz > nova_z_cat.gz")
    let cat = read_bytes("nova_z_cat.gz")
    let expected = concat(&textual, &data)
    check(failures, c3 == 0 && same_ok(compress::gunzip(&cat, 400000), &expected), "NOVA relit deux fichiers gzip mis bout à bout")
    // NOVA -> gzip(1)
    let ours = match_ok(compress::gzip(&data, 6))
    write_bytes("nova_z_ours.gz", &ours)
    let c4 = shell("gzip -t nova_z_ours.gz")
    check(failures, c4 == 0, "gzip -t valide notre sortie")
    let c5 = shell("gzip -dc nova_z_ours.gz | cmp - nova_z_in.bin")
    check(failures, c5 == 0, "gzip -dc relit notre sortie à l'identique")
    let ours_text = match_ok(compress::gzip(&textual, 9))
    write_bytes("nova_z_ours2.gz", &ours_text)
    check(failures, shell("gzip -dc nova_z_ours2.gz | cmp - nova_z_txt.txt") == 0, "gzip -dc relit notre gzip -9 (texte)")
    // un fichier abîmé est refusé par gzip(1) comme par nous
    let broken = flipped(&ours, ours.len() / 2)
    write_bytes("nova_z_broken.gz", &broken)
    check(failures, shell("gzip -t nova_z_broken.gz 2>/dev/null") != 0, "gzip -t refuse le fichier abîmé")
    check(failures, code(compress::gunzip(&broken, 300000)) != 0, "NOVA refuse le fichier abîmé")
    let cleaned = shell("rm -f nova_z_in.bin nova_z_in.bin.gz nova_z_txt.txt nova_z_txt1.gz nova_z_txtn.gz nova_z_empty nova_z_empty.gz nova_z_cat.gz nova_z_ours.gz nova_z_ours2.gz nova_z_broken.gz")
}

fn lap(label: &str, since: i64) -> i64 {
    let now = std::time::monotonic_nanos()
    print("  [", label, (now - since) / 1000000, "ms ]")
    return now
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let mut t = std::time::monotonic_nanos()
    test_vecteurs(&mut failures)
    t = lap("vecteurs", t)
    test_niveaux_et_formats(&mut failures)
    t = lap("niveaux", t)
    test_aller_retour(&mut failures)
    t = lap("aller-retour", t)
    test_flux(&mut failures)
    t = lap("flux", t)
    test_membres_gzip(&mut failures)
    t = lap("membres", t)
    test_corruption(&mut failures)
    t = lap("corruption", t)
    test_bornes(&mut failures)
    t = lap("bornes", t)
    test_python(&mut failures)
    t = lap("python", t)
    test_gzip_commande(&mut failures)
    t = lap("gzip(1)", t)
    return finish(failures)
}
"####;

#[test]
fn compression_zlib_gzip_et_deflate() {
    support::verifier(
        "compression_compression_zlib_gzip_et_deflate",
        COMPRESSION_ZLIB_GZIP_ET_DEFLATE,
    );
}
