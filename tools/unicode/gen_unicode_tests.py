#!/usr/bin/env python3
"""Génère les programmes de test `tests/unicode_*.nx` de `std::unicode`.

Usage :
    python3 -I gen_unicode_tests.py [--ucd DOSSIER_UCD] [--out DOSSIER_TESTS] [NOM_DE_TEST ...]

`--ucd` (par défaut `ucd/17.0.0`, nommé d'après la version) reçoit les fichiers de l'UCD ; les
fichiers de test officiels manquants y sont téléchargés. Il faut `perl` (avec `Unicode::UCD`, base
de la MÊME version que les tables : Perl 5.44 pour Unicode 17) et `python3` ; sans noms de test
en argument, les cinq programmes sont régénérés (environ 50 s).

Les valeurs attendues viennent de sources INDÉPENDANTES du code C testé :
  * Perl (`Unicode::UCD`, `Unicode::Normalize`, `lc`/`uc`/`fc`), dont la base est celle
    des tables (Unicode 17.0.0) ;
  * Python (`unicodedata`, `str.lower/upper/casefold/title`, `unicodedata.normalize`),
    dont la base est plus ancienne (voir `unicodedata.unidata_version`) : on ne le consulte
    que pour les points de code que Python connaît, et on liste les écarts attendus ;
  * les fichiers de test OFFICIELS de l'UCD : NormalizationTest.txt, GraphemeBreakTest.txt,
    WordBreakTest.txt.
Les textes sont embarqués en hexadécimal (octets UTF-8) : un littéral NOVA n'a pas d'échappement
`\\u{…}`, et ce codage permet aussi les octets invalides.
"""

import argparse
import os
import random
import subprocess
import sys
import unicodedata
import urllib.request

NCP = 0x110000
HERE = os.path.dirname(os.path.abspath(__file__))
GC_ORDER = ["Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe",
            "Pi", "Pf", "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn"]
EAW = ["N", "A", "F", "H", "Na", "W"]


# ----------------------------------------------------------------- oracles --

def hx(s):
    """Hexadécimal des octets UTF-8 de `s` (str) ou de `s` (bytes)."""
    if isinstance(s, str):
        s = s.encode("utf-8", "surrogatepass")
    return s.hex()


def perl_inv(names):
    out = subprocess.run(["perl", os.path.join(HERE, "ucd_inv.pl")] + names, capture_output=True,
                         text=True, check=True).stdout.split("\n")
    res, cur = {}, None
    for line in out:
        if line.startswith("PROP "):
            _, name, fmt = line.split()
            cur = res.setdefault(name, [])
            continue
        if line:
            a, _, b = line.partition(" ")
            cur.append((int(a), b))
    return res


def expand(lst, conv=lambda v: v, adjusted=False):
    arr = [None] * NCP
    for i, (start, v) in enumerate(lst):
        end = lst[i + 1][0] if i + 1 < len(lst) else NCP
        if adjusted:
            base = int(v) if v else 0
            for cp in range(start, end):
                arr[cp] = (base + cp - start) if base else cp
        else:
            x = conv(v)
            for cp in range(start, end):
                arr[cp] = x
    return arr


def rle(arr):
    """« début:valeur;… » : une plage par changement de valeur."""
    parts, prev = [], object()
    for cp, v in enumerate(arr):
        if v != prev:
            parts.append("%d:%d" % (cp, v))
            prev = v
    return ";".join(parts)


def perl_run(code, inputs):
    return subprocess.run(["perl", "-CS", "-e", code], input=inputs, capture_output=True, text=True,
                          check=True).stdout.split("\n")


# --------------------------------------------------------- code NOVA commun --

HELPERS = r'''
use std::collections::vec::Vec;
use std::text;
use std::unicode;

fn hexval(c: u8) -> u8 {
    if c >= 48 && c <= 57 {
        return c - 48
    }
    if c >= 97 && c <= 102 {
        return c - 87
    }
    return 0
}

// Octets décrits en hexadécimal (les textes de ce fichier, y compris mal formés).
fn unhex(hex: &str) -> string {
    let mut bytes: Vec<u8> = Vec::new()
    let n: usize = mem.str_len(hex)
    let mut i: usize = 0
    while i + 1 < n {
        let hi: u8 = hexval(text::byte_at(hex, i))
        let lo: u8 = hexval(text::byte_at(hex, i + 1))
        bytes.push(hi * 16 + lo)
        i += 2
    }
    return text::from_bytes(&bytes)
}

fn to_usize(value: i64) -> usize {
    return try_as<usize>(value).unwrap()
}

fn to_i32(value: i64) -> i32 {
    return try_as<i32>(value).unwrap()
}

fn int_of(field: &str) -> i64 {
    return text::parse_i64(field).unwrap()
}

// Table « début:valeur;… » développée pour tous les points de code.
fn expand(data: &str) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::with_capacity(1114112)
    let runs: Vec<string> = text::split(data, ";")
    let mut value: i32 = 0
    let mut i: usize = 0
    while i < runs.len() {
        let pair: Vec<string> = text::split(runs.get(i), ":")
        let start: usize = to_usize(int_of(pair.get(0)))
        while out.len() < start {
            out.push(value)
        }
        value = to_i32(int_of(pair.get(1)))
        i += 1
    }
    while out.len() < 1114112 {
        out.push(value)
    }
    return out
}

// Un texte d'au plus 40 octets et son hexadécimal, pour les messages d'échec.
fn show(label: &str, n: i64) {
    print("  écart", label, n)
}

fn main_ok(failures: &mut i64, bad: i64, total: i64, what: &str) {
    if bad == 0 {
        print("ok", what, total)
    } else {
        print("ECHEC", what, bad, "écarts sur", total)
        *failures += 1
    }
}
'''


def nova_str(s):
    assert '"' not in s and "\\" not in s and "\n" not in s
    return '"' + s + '"'


# ------------------------------------------------------------------ UTF-8 --

def utf8_info(b):
    try:
        b.decode("utf-8")
        upto = len(b)
        err_end = None
    except UnicodeDecodeError as e:
        upto, err_end = e.start, e.end
    lossy = b.decode("utf-8", "replace")
    if not b:
        first = (0, 0, 0)
    elif upto > 0:
        c = b[:upto].decode("utf-8")[0]
        first = (ord(c), len(c.encode("utf-8")), 1)
    else:
        first = (0xFFFD, err_end, 0)
    return "%s,%d,%d,%d,%d,%d,%s" % (b.hex(), upto, len(lossy), first[0], first[1], first[2], hx(lossy))


def hostile_corpus():
    rnd = random.Random(2024)
    hand = [
        b"", b"a", b"\x7f", b"\x00", b"\xc2\x80", b"\xdf\xbf", b"\xe0\xa0\x80", b"\xed\x9f\xbf", b"\xee\x80\x80",
        b"\xef\xbf\xbf", b"\xf0\x90\x80\x80", b"\xf4\x8f\xbf\xbf", "aé€😀z".encode(),
        # formes trop longues
        b"\xc0\x80", b"\xc1\xbf", b"\xe0\x80\x80", b"\xe0\x9f\xbf", b"\xf0\x80\x80\x80", b"\xf0\x8f\xbf\xbf",
        # substituts
        b"\xed\xa0\x80", b"\xed\xbf\xbf", b"\xed\xa0\x80\xed\xb0\x80",
        # au-delà de 0x10FFFF
        b"\xf4\x90\x80\x80", b"\xf5\x80\x80\x80", b"\xf7\xbf\xbf\xbf", b"\xf8\x88\x80\x80\x80", b"\xfc\x84\x80\x80\x80\x80",
        # octets de suite orphelins, octets interdits
        b"\x80", b"\xbf", b"a\x80b", b"\xff", b"\xfe", b"\xff\xfe", b"\xc0", b"\xc1",
        # tronquées
        b"\xc2", b"\xe2", b"\xe2\x82", b"\xf0", b"\xf0\x9f", b"\xf0\x9f\x98", b"a\xe2\x82", b"\xe2\x82a", b"\xf0\x9f\x98a",
        # mélanges
        b"\xe2\x82\xac\xe2\x82", b"\xf0\x9f\x98\x80\xf0\x9f\x98", b"\xc3\xa9\xc3", b"\xc3\xc3\xa9", b"\xe0\xe0\xa0\x80",
    ]
    corpus = list(hand)
    leads = [0x80, 0xBF, 0xC0, 0xC1, 0xC2, 0xDF, 0xE0, 0xE1, 0xED, 0xEE, 0xF0, 0xF1, 0xF4, 0xF5, 0xFF, 0xA0, 0x9F, 0x90, 0x8F, 0x41, 0x7F]
    for _ in range(2500):
        corpus.append(bytes(rnd.choice(leads) if rnd.random() < 0.8 else rnd.randrange(256) for _ in range(rnd.randint(1, 9))))
    for _ in range(1500):
        s = "".join(chr(rnd.choice([0x41, 0xE9, 0x20AC, 0x1F600, 0x7FF, 0x800, 0xFFFF, 0x10000, 0x10FFFF])) for _ in range(rnd.randint(1, 6))).encode()
        k = rnd.randrange(len(s) + 1)
        corpus.append(s[:k] + bytes([rnd.randrange(256)]) + s[k + 1:] if rnd.random() < 0.5 else s[:k])
    return corpus


UTF8_MAIN = r'''
fn check_hostile(failures: &mut i64, data: &str) {
    let cases: Vec<string> = text::split(data, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < cases.len() {
        let f: Vec<string> = text::split(cases.get(i), ",")
        let s: string = unhex(f.get(0))
        let upto: usize = to_usize(int_of(f.get(1)))
        let count: usize = to_usize(int_of(f.get(2)))
        let d = unicode::decode_at(&s, 0)
        let cp: u32 = try_as<u32>(int_of(f.get(3))).unwrap()
        let len: usize = to_usize(int_of(f.get(4)))
        let valid: bool = int_of(f.get(5)) == 1
        let lossy: string = unhex(f.get(6))
        let total: usize = mem.str_len(&s)
        if unicode::valid_up_to(&s) != upto {
            bad += 1
            show("valid_up_to", wide_of(i))
        }
        if unicode::is_valid_utf8(&s) != (upto == total) {
            bad += 1
            show("is_valid_utf8", wide_of(i))
        }
        if unicode::char_count(&s) != count {
            bad += 1
            show("char_count", wide_of(i))
        }
        if d.cp != cp || d.len != len || d.valid != valid {
            bad += 1
            show("decode_at", wide_of(i))
        }
        if unicode::to_valid_utf8(&s) != lossy {
            bad += 1
            show("to_valid_utf8", wide_of(i))
        }
        let cps: Vec<u32> = unicode::code_points(&s)
        if cps.len() != count {
            bad += 1
            show("code_points", wide_of(i))
        }
        match unicode::code_points_strict(&s) {
            Ok(v) => {
                if upto != total || v.len() != count {
                    bad += 1
                    show("code_points_strict accepte", wide_of(i))
                }
            },
            Err(e) => {
                if upto == total || e.message() != "UTF-8 mal formé" {
                    bad += 1
                    show("code_points_strict refuse", wide_of(i))
                }
            },
        }
        if (unicode::is_nfc(&s) || unicode::is_nfd(&s)) && upto != total {
            bad += 1
            show("is_nfc sur du texte mal formé", wide_of(i))
        }
        match unicode::nfc(&s) {
            Ok(_) => {
                if upto != total {
                    bad += 1
                    show("nfc accepte du texte mal formé", wide_of(i))
                }
            },
            Err(_) => {
                if upto == total {
                    bad += 1
                    show("nfc refuse du texte valide", wide_of(i))
                }
            },
        }
        // aller par next_boundary, retour par prev_boundary : mêmes positions
        let mut forward: Vec<usize> = Vec::new()
        let mut p: usize = 0
        forward.push(0)
        while p < total {
            let q: usize = unicode::next_boundary(&s, p)
            if q <= p {
                bad += 1
                show("next_boundary n'avance pas", wide_of(i))
                p = total
            } else {
                p = q
                forward.push(p)
            }
        }
        if forward.len() != count + 1 {
            bad += 1
            show("nombre de frontières", wide_of(i))
        }
        let mut k: usize = forward.len()
        let mut pos: usize = total
        while k > 0 {
            k -= 1
            if *forward.get(k) != pos {
                bad += 1
                show("prev_boundary", wide_of(i))
                k = 0
            } else if pos > 0 {
                pos = unicode::prev_boundary(&s, pos)
            }
        }
        // le texte « réparé » est valide et stable
        let fixed: string = unicode::to_valid_utf8(&s)
        if !unicode::is_valid_utf8(&fixed) || unicode::to_valid_utf8(&fixed) != fixed {
            bad += 1
            show("to_valid_utf8 idempotent", wide_of(i))
        }
        // les fonctions de casse ne plantent pas et recopient les octets mal formés
        let low: string = unicode::to_lower(&s)
        let up: string = unicode::to_upper(&s)
        let title: string = unicode::to_title(&s)
        let fold: string = unicode::casefold(&s)
        if unicode::compare_ci(&low, &s) != 0 || unicode::compare_ci(&up, &s) != 0 || unicode::compare_ci(&title, &s) != 0 {
            bad += 1
            show("casse et repli", wide_of(i))
        }
        if unicode::eq_ignore_case(&s, &s) != true {
            bad += 1
            show("eq_ignore_case reflexif", wide_of(i))
        }
        if upto != total {
            // un texte mal formé n'est jamais égal à sa réparation, même en ignorant la casse
            if unicode::eq_ignore_case(&s, &fixed) {
                bad += 1
                show("eq_ignore_case texte mal formé", wide_of(i))
            }
            if unicode::string_width(&s) > 4 * total {
                bad += 1
            }
            let g: Vec<usize> = unicode::grapheme_boundaries(&s)
            if *g.get(g.len() - 1) != total {
                bad += 1
                show("grapheme_boundaries", wide_of(i))
            }
            let w: Vec<usize> = unicode::word_boundaries(&s)
            if *w.get(w.len() - 1) != total {
                bad += 1
                show("word_boundaries", wide_of(i))
            }
        }
        i += 1
    }
    main_ok(failures, bad, wide_of(cases.len()), "UTF-8 : décodage, validité, frontières et réparation")
}

fn wide_of(count: usize) -> i64 {
    return try_as<i64>(count).unwrap()
}

// Tous les scalaires Unicode : encode, utf8_len, decode_at, code_points, UTF-16.
fn check_all_scalars(failures: &mut i64) {
    let mut bad: i64 = 0
    let mut sb = text::StringBuilder::new()
    let mut all: Vec<u32> = Vec::with_capacity(1112064)
    let mut cp: u32 = 0
    while cp <= 1114111 {
        let scalar: bool = !(cp >= 55296 && cp <= 57343)
        sb.clear()
        let wrote: bool = unicode::encode(cp, &mut sb)
        if wrote != scalar {
            bad += 1
            show("encode accepte/refuse à tort", wide_of_u32(cp))
        } else if scalar {
            let n: usize = sb.len()
            let d = unicode::decode_at(sb.as_str(), 0)
            if n != unicode::utf8_len(cp) || d.cp != cp || d.len != n || !d.valid {
                bad += 1
                show("aller-retour UTF-8", wide_of_u32(cp))
            }
            all.push(cp)
        } else if sb.len() != 0 || unicode::utf8_len(cp) != 0 {
            bad += 1
            show("encode d'un substitut", wide_of_u32(cp))
        }
        cp += 1
    }
    main_ok(failures, bad, 1114112, "UTF-8 : encode / decode_at sur tous les points de code")
    // valeurs hors Unicode
    let mut beyond: i64 = 0
    sb.clear()
    let first: bool = unicode::encode(1114112, &mut sb)
    let second: bool = unicode::encode(4294967295, &mut sb)
    if first || second || sb.len() != 0 {
        beyond += 1
    }
    if unicode::utf8_len(1114112) != 0 || unicode::utf8_len(4294967295) != 0 {
        beyond += 1
    }
    main_ok(failures, beyond, 4, "UTF-8 : encode refuse > 0x10FFFF")

    // le texte entier (environ 4,3 Mo) : from_code_points, code_points, UTF-16
    let mut bad2: i64 = 0
    let big: string = unicode::from_code_points(&all).unwrap()
    if mem.str_len(&big) != 4382592 || !unicode::is_valid_utf8(&big) || unicode::char_count(&big) != 1112064 {
        bad2 += 1
        show("from_code_points : taille", 0)
    }
    let back: Vec<u32> = unicode::code_points_strict(&big).unwrap()
    if back.len() != all.len() {
        bad2 += 1
    } else {
        let mut i: usize = 0
        while i < all.len() {
            if *back.get(i) != *all.get(i) {
                bad2 += 1
                i = all.len()
            }
            i += 1
        }
    }
    let units: Vec<u16> = unicode::to_utf16(&big).unwrap()
    if units.len() != 1112064 + 1048576 || unicode::utf16_len(&big) != units.len() {
        bad2 += 1
        show("to_utf16 : longueur", 0)
    }
    let again: string = unicode::from_utf16(&units).unwrap()
    if again != big {
        bad2 += 1
        show("from_utf16 : aller-retour", 0)
    }
    main_ok(failures, bad2, 6, "UTF-8/UTF-16 : texte de tous les scalaires (4,3 Mo)")
}

fn wide_of_u32(value: u32) -> i64 {
    return try_as<i64>(value).unwrap()
}

fn check_errors(failures: &mut i64) {
    let mut bad: i64 = 0
    // from_code_points refuse substituts et valeurs trop grandes, accepte le vide
    let mut v: Vec<u32> = Vec::new()
    v.push(65)
    v.push(55296)
    if unicode::from_code_points(&v).is_ok() {
        bad += 1
    }
    let mut w: Vec<u32> = Vec::new()
    w.push(1114112)
    match unicode::from_code_points(&w) {
        Ok(_) => { bad += 1 },
        Err(e) => {
            if e.message() != "point de code invalide" {
                bad += 1
            }
        },
    }
    let empty: Vec<u32> = Vec::new()
    match unicode::from_code_points(&empty) {
        Ok(s) => {
            if mem.str_len(&s) != 0 {
                bad += 1
            }
        },
        Err(_) => { bad += 1 },
    }
    // UTF-16 : substituts isolés refusés, paire acceptée
    let mut bad16: i64 = 0
    let mut u: Vec<u16> = Vec::new()
    u.push(55357)
    if unicode::from_utf16(&u).is_ok() {
        bad16 += 1
    }
    u.push(56832)
    match unicode::from_utf16(&u) {
        Ok(s) => {
            if s != "😀" {
                bad16 += 1
            }
        },
        Err(_) => { bad16 += 1 },
    }
    let mut lone: Vec<u16> = Vec::new()
    lone.push(56832)
    if unicode::from_utf16(&lone).is_ok() {
        bad16 += 1
    }
    let mut mixed: Vec<u16> = Vec::new()
    mixed.push(56832)
    mixed.push(55357)
    if unicode::from_utf16(&mixed).is_ok() {
        bad16 += 1
    }
    let mut cut: Vec<u16> = Vec::new()
    cut.push(55357)
    cut.push(65)
    match unicode::from_utf16(&cut) {
        Ok(_) => { bad16 += 1 },
        Err(e) => {
            if e.message() != "UTF-16 mal formé (substitut isolé)" {
                bad16 += 1
            }
        },
    }
    let invalid: string = unhex("ff61")
    if unicode::to_utf16(&invalid).is_ok() {
        bad16 += 1
    }
    let none: Vec<u16> = unicode::to_utf16("").unwrap()
    if none.len() != 0 || unicode::from_utf16(&none).unwrap() != "" {
        bad16 += 1
    }
    let units: Vec<u16> = unicode::to_utf16("a€😀").unwrap()
    if units.len() != 4 || *units.get(0) != 97 || *units.get(1) != 8364 || *units.get(2) != 55357 || *units.get(3) != 56832 {
        bad16 += 1
    }
    main_ok(failures, bad, 4, "code points : valeurs refusées")
    main_ok(failures, bad16, 8, "UTF-16 : substituts isolés et texte mal formé")
}

fn check_boundaries(failures: &mut i64) {
    let mut bad: i64 = 0
    let t: string = String.from("aé€😀")
    // frontières : 0 1 3 6 10
    if unicode::next_boundary(&t, 0) != 1 || unicode::next_boundary(&t, 1) != 3 || unicode::next_boundary(&t, 3) != 6 || unicode::next_boundary(&t, 6) != 10 {
        bad += 1
    }
    if unicode::next_boundary(&t, 10) != 10 || unicode::next_boundary(&t, 99) != 10 {
        bad += 1
    }
    if unicode::prev_boundary(&t, 10) != 6 || unicode::prev_boundary(&t, 6) != 3 || unicode::prev_boundary(&t, 3) != 1 || unicode::prev_boundary(&t, 1) != 0 || unicode::prev_boundary(&t, 0) != 0 {
        bad += 1
    }
    if unicode::prev_boundary(&t, 99) != 6 {
        bad += 1
    }
    if !unicode::is_char_boundary(&t, 0) || !unicode::is_char_boundary(&t, 3) || !unicode::is_char_boundary(&t, 10) {
        bad += 1
    }
    if unicode::is_char_boundary(&t, 2) || unicode::is_char_boundary(&t, 7) || unicode::is_char_boundary(&t, 11) {
        bad += 1
    }
    let e = unicode::decode_at(&t, 99)
    if e.len != 0 || e.valid {
        bad += 1
    }
    // décodage au milieu d'une séquence : octet de suite isolé
    let mid = unicode::decode_at(&t, 2)
    if mid.valid || mid.len != 1 || mid.cp != 65533 {
        bad += 1
    }
    let empty = unicode::decode_at("", 0)
    if empty.len != 0 || empty.valid || empty.cp != 0 {
        bad += 1
    }
    if unicode::char_count("") != 0 || !unicode::is_valid_utf8("") || unicode::valid_up_to("") != 0 {
        bad += 1
    }
    if unicode::code_points("").len() != 0 || unicode::next_boundary("", 0) != 0 || unicode::prev_boundary("", 0) != 0 {
        bad += 1
    }
    main_ok(failures, bad, 12, "frontières, texte vide, position hors du texte")
}

fn build_repeated(piece: &str, times: usize) -> string {
    let mut sb = text::StringBuilder::with_capacity(times * mem.str_len(piece))
    let mut i: usize = 0
    while i < times {
        sb.push_str(piece)
        i += 1
    }
    return sb.to_string()
}

// Entrées de 1 Mo : ASCII, 2 octets, 3 octets, 4 octets, octets invalides.
fn check_large(failures: &mut i64) {
    let mut bad: i64 = 0
    let ascii: string = build_repeated("abcdefgh", 131072)
    if !unicode::is_valid_utf8(&ascii) || unicode::char_count(&ascii) != 1048576 || unicode::valid_up_to(&ascii) != 1048576 {
        bad += 1
    }
    let two: string = build_repeated("é", 524288)
    if !unicode::is_valid_utf8(&two) || unicode::char_count(&two) != 524288 {
        bad += 1
    }
    let three: string = build_repeated("€", 349525)
    if !unicode::is_valid_utf8(&three) || unicode::char_count(&three) != 349525 {
        bad += 1
    }
    let four: string = build_repeated("😀", 262144)
    if !unicode::is_valid_utf8(&four) || unicode::char_count(&four) != 262144 || unicode::utf16_len(&four) != 524288 {
        bad += 1
    }
    let ff: string = unhex("ff")
    let junk: string = build_repeated(&ff, 1048576)
    if unicode::is_valid_utf8(&junk) || unicode::valid_up_to(&junk) != 0 || unicode::char_count(&junk) != 1048576 {
        bad += 1
    }
    let fixed: string = unicode::to_valid_utf8(&junk)
    if mem.str_len(&fixed) != 3 * 1048576 || !unicode::is_valid_utf8(&fixed) {
        bad += 1
    }
    let cps: Vec<u32> = unicode::code_points(&junk)
    if cps.len() != 1048576 || *cps.get(0) != 65533 || *cps.get(1048575) != 65533 {
        bad += 1
    }
    // un octet fautif tout au bout d'un mégaoctet valide
    let tail: string = build_repeated("abcdefgh", 131071)
    let mut sb = text::StringBuilder::from(&tail)
    sb.push_str("abcdefg")
    sb.push_byte(255)
    let almost: string = sb.to_string()
    if unicode::valid_up_to(&almost) != 1048575 || unicode::is_valid_utf8(&almost) {
        bad += 1
    }
    // séquence tronquée à la fin
    let mut cut = text::StringBuilder::from(&tail)
    cut.push_byte(240)
    cut.push_byte(159)
    let trunc: string = cut.to_string()
    if unicode::valid_up_to(&trunc) != 1048568 || unicode::char_count(&trunc) != 1048568 + 1 {
        bad += 1
    }
    main_ok(failures, bad, 9, "entrées de 1 Mo (ASCII, 2, 3, 4 octets, invalides, tronquées)")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check_hostile(&mut failures, @@HOSTILE@@)
    check_all_scalars(&mut failures)
    check_errors(&mut failures)
    check_boundaries(&mut failures)
    check_large(&mut failures)
    return finish(failures)
}
'''


def gen_utf8():
    data = ";".join(utf8_info(b) for b in hostile_corpus())
    return HELPERS + UTF8_MAIN.replace("@@HOSTILE@@", nova_str(data))


# ------------------------------------------------------------- propriétés --

PROPS_MAIN = r'''
fn wide_of(count: usize) -> i64 {
    return try_as<i64>(count).unwrap()
}

fn fail(bad: &mut i64, label: &str, n: i64) {
    *bad += 1
    if *bad < 4 {
        show(label, n)
    }
}

fn predicate_mask(cp: u32) -> i32 {
    let mut m: i32 = 0
    if unicode::is_alphabetic(cp) { m = m | 1 }
    if unicode::is_lowercase(cp) { m = m | 2 }
    if unicode::is_uppercase(cp) { m = m | 4 }
    if unicode::is_whitespace(cp) { m = m | 8 }
    if unicode::is_default_ignorable(cp) { m = m | 16 }
    if unicode::is_cased(cp) { m = m | 32 }
    if unicode::is_extended_pictographic(cp) { m = m | 64 }
    if unicode::is_letter(cp) { m = m | 128 }
    if unicode::is_mark(cp) { m = m | 256 }
    if unicode::is_numeric(cp) { m = m | 512 }
    if unicode::is_alphanumeric(cp) { m = m | 1024 }
    if unicode::is_punctuation(cp) { m = m | 2048 }
    if unicode::is_symbol(cp) { m = m | 4096 }
    if unicode::is_control(cp) { m = m | 8192 }
    if unicode::is_digit(cp) { m = m | 16384 }
    return m
}

fn digit_of(cp: u32) -> i32 {
    match unicode::digit_value(cp) {
        Some(v) => { return try_as<i32>(v).unwrap() },
        None => { return -1 },
    }
    return -1
}

fn usize_of(value: i32) -> usize {
    return to_usize(value as i64)
}

fn eaw_of(cp: u32) -> i32 {
    let code: string = unicode::east_asian_width(cp).code()
    if code == "N" { return 0 }
    if code == "A" { return 1 }
    if code == "F" { return 2 }
    if code == "H" { return 3 }
    if code == "Na" { return 4 }
    if code == "W" { return 5 }
    return -1
}

// Toutes les propriétés de tous les points de code, contre Perl (Unicode 17).
fn check_all_code_points(failures: &mut i64) {
    let names: string = String.from("LuLlLtLmLoMnMcMeNdNlNoPcPdPsPePiPfPoSmScSkSoZsZlZpCcCfCsCoCn")
    let gc: Vec<i32> = expand(@@GC@@)
    let ccc: Vec<i32> = expand(@@CCC@@)
    let eaw: Vec<i32> = expand(@@EAW@@)
    let dig: Vec<i32> = expand(@@DIGIT@@)
    let mask: Vec<i32> = expand(@@MASK@@)
    let width: Vec<i32> = expand(@@WIDTH@@)
    let widthc: Vec<i32> = expand(@@WIDTHC@@)
    let mut bad_gc: i64 = 0
    let mut bad_ccc: i64 = 0
    let mut bad_eaw: i64 = 0
    let mut bad_dig: i64 = 0
    let mut bad_mask: i64 = 0
    let mut bad_w: i64 = 0
    let mut bad_code: i64 = 0
    let mut cp: u32 = 0
    while cp <= 1114111 {
        let i: usize = cp as usize
        let wanted: i32 = *gc.get(i)
        let cat = unicode::general_category(cp)
        if cat.index() != wanted {
            fail(&mut bad_gc, "catégorie", wide_of(i))
        }
        let at: usize = 2 * to_usize(wanted as i64)
        if cat.code() != text::substring(&names, at, at + 2) {
            fail(&mut bad_code, "Category::code", wide_of(i))
        }
        if (unicode::combining_class(cp) as i32) != *ccc.get(i) {
            fail(&mut bad_ccc, "classe de combinaison", wide_of(i))
        }
        if eaw_of(cp) != *eaw.get(i) {
            fail(&mut bad_eaw, "East Asian Width", wide_of(i))
        }
        if digit_of(cp) != *dig.get(i) {
            fail(&mut bad_dig, "chiffre décimal", wide_of(i))
        }
        if predicate_mask(cp) != *mask.get(i) {
            fail(&mut bad_mask, "prédicats", wide_of(i))
        }
        if unicode::char_width(cp) != usize_of(*width.get(i)) || unicode::char_width_cjk(cp) != usize_of(*widthc.get(i)) {
            fail(&mut bad_w, "largeur", wide_of(i))
        }
        cp += 1
    }
    main_ok(failures, bad_gc, 1114112, "general_category de tous les points de code")
    main_ok(failures, bad_code, 1114112, "Category::code de tous les points de code")
    main_ok(failures, bad_ccc, 1114112, "combining_class de tous les points de code")
    main_ok(failures, bad_eaw, 1114112, "east_asian_width de tous les points de code")
    main_ok(failures, bad_dig, 1114112, "digit_value de tous les points de code")
    main_ok(failures, bad_mask, 1114112, "prédicats (alphabetic, case, space, ignorable, letter, mark, numeric, punct, symbol, control, digit…)")
    main_ok(failures, bad_w, 1114112, "char_width / char_width_cjk de tous les points de code")
}

// Contre `unicodedata` de Python, pour les points de code qu'il connaît (base plus ancienne) :
// catégorie, classe de combinaison, East Asian Width, chiffre décimal. Les tables valent « x + 1 »
// (0 = point de code inconnu de Python ou dont la valeur a changé depuis).
fn check_python(failures: &mut i64) {
    let gc: Vec<i32> = expand(@@PYGC@@)
    let ccc: Vec<i32> = expand(@@PYCCC@@)
    let eaw: Vec<i32> = expand(@@PYEAW@@)
    let dig: Vec<i32> = expand(@@PYDIGIT@@)
    let mut bad: i64 = 0
    let mut known: i64 = 0
    let mut cp: u32 = 0
    while cp <= 1114111 {
        let i: usize = cp as usize
        if *gc.get(i) > 0 {
            known += 1
            if unicode::general_category(cp).index() + 1 != *gc.get(i) { bad += 1 }
            if (unicode::combining_class(cp) as i32) + 1 != *ccc.get(i) { bad += 1 }
            if eaw_of(cp) + 1 != *eaw.get(i) { bad += 1 }
            if digit_of(cp) + 1 != *dig.get(i) { bad += 1 }
        }
        cp += 1
    }
    main_ok(failures, bad, known, "catégorie, ccc, East Asian Width et chiffres contre unicodedata (Python)")
}

fn check_width(failures: &mut i64) {
    let mut bad: i64 = 0
    // (texte, largeur, largeur CJK)
    let cases: Vec<string> = text::split(@@WIDTHS@@, ";")
    let mut i: usize = 0
    while i < cases.len() {
        let f: Vec<string> = text::split(cases.get(i), ",")
        let s: string = unhex(f.get(0))
        let w: usize = to_usize(int_of(f.get(1)))
        let wc: usize = to_usize(int_of(f.get(2)))
        if unicode::string_width(&s) != w || unicode::string_width_cjk(&s) != wc {
            bad += 1
            show("string_width", wide_of(i))
        }
        i += 1
    }
    main_ok(failures, bad, wide_of(cases.len()), "string_width : ASCII, CJK, marques, emoji ZWJ, drapeaux, Hangul, contrôles")
    // grande entrée : 1 Mo d'ASCII, de caractères larges
    let mut sb = text::StringBuilder::with_capacity(1048576)
    let mut k: usize = 0
    while k < 349525 {
        sb.push_str("日")
        k += 1
    }
    let wide_text: string = sb.to_string()
    let mut bad2: i64 = 0
    if unicode::string_width(&wide_text) != 349525 * 2 { bad2 += 1 }
    let mut sb2 = text::StringBuilder::with_capacity(1048576)
    let mut m: usize = 0
    while m < 1048576 {
        sb2.push_byte(120)
        m += 1
    }
    let ones: string = sb2.to_string()
    if unicode::string_width(&ones) != 1048576 { bad2 += 1 }
    main_ok(failures, bad2, 2, "string_width de 1 Mo")
}

fn check_misc(failures: &mut i64) {
    let mut bad: i64 = 0
    if unicode::version() != "17.0.0" { bad += 1 }
    // points de code hors Unicode : aucune propriété
    if unicode::general_category(1114112).code() != "Cn" || unicode::general_category(4294967295).code() != "Cn" { bad += 1 }
    if unicode::is_alphabetic(1114112) || unicode::is_whitespace(4294967295) || unicode::char_width(1114112) != 1 { bad += 1 }
    if unicode::is_digit(48) != true || unicode::digit_value(55).unwrap() != 7 { bad += 1 }
    if unicode::digit_value(1637).unwrap() != 5 { bad += 1 }
    if unicode::digit_value(65).is_some() || unicode::digit_value(178).is_some() { bad += 1 }
    if !unicode::is_numeric(178) || unicode::is_digit(178) || !unicode::is_numeric(8545) { bad += 1 }
    if unicode::is_alphabetic(48) || !unicode::is_alphabetic(233) || !unicode::is_alphanumeric(48) { bad += 1 }
    if !unicode::is_whitespace(32) || !unicode::is_whitespace(160) || !unicode::is_whitespace(12288) || unicode::is_whitespace(8203) { bad += 1 }
    if !unicode::is_control(0) || !unicode::is_control(127) || !unicode::is_control(133) || unicode::is_control(32) { bad += 1 }
    if unicode::combining_class(769) != 230 || unicode::combining_class(803) != 220 || unicode::combining_class(65) != 0 { bad += 1 }
    if !unicode::is_default_ignorable(173) || !unicode::is_default_ignorable(8205) || unicode::is_default_ignorable(65) { bad += 1 }
    if unicode::general_category(65).code() != "Lu" || unicode::general_category(8364).code() != "Sc" || unicode::general_category(55296).code() != "Cs" { bad += 1 }
    if unicode::general_category(57344).code() != "Co" || unicode::general_category(888).code() != "Cn" || unicode::general_category(8232).code() != "Zl" { bad += 1 }
    if unicode::char_width(0) != 0 || unicode::char_width(65) != 1 || unicode::char_width(26085) != 2 || unicode::char_width(769) != 0 { bad += 1 }
    if unicode::char_width(161) != 1 || unicode::char_width_cjk(161) != 2 { bad += 1 }
    main_ok(failures, bad, 16, "vecteurs de propriétés (hors plage, chiffres, espaces, contrôles…)")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check_misc(&mut failures)
    check_width(&mut failures)
    check_python(&mut failures)
    check_all_code_points(&mut failures)
    return finish(failures)
}
'''


def width_of(cp, gc, ign, ea, cjk):
    name = GC_ORDER[gc[cp]]
    if name in ("Cc", "Zl", "Zp"):
        return 0
    if cp == 0xAD:
        return 1
    if name in ("Mn", "Me", "Cf"):
        return 0
    if ign[cp] and name != "Lo":
        return 0
    if 0x1160 <= cp <= 0x11FF or 0xD7B0 <= cp <= 0xD7FF:
        return 0
    e = EAW[ea[cp]]
    if e in ("F", "W"):
        return 2
    if e == "A":
        return 2 if cjk else 1
    return 1


# Largeurs d'affichage attendues, écrites à la main : (texte, largeur, largeur CJK)
WIDTH_VECTORS = [
    ("", 0, 0), ("a", 1, 1), ("abc", 3, 3), ("日本語", 6, 6), ("e\u0301", 1, 1), ("e\u0301\u0323", 1, 1), ("\u00e9", 1, 2),
    ("한국어", 6, 6), ("\u1100\u1161\u11a8", 2, 2), ("\u1100", 2, 2), ("\u1161", 0, 0), ("😀", 2, 2), ("👍🏽", 2, 2),
    ("👨\u200d👩\u200d👧\u200d👦", 2, 2), ("🇫🇷", 2, 2), ("🇫", 1, 1), ("🇫🇷🇩🇪", 4, 4), ("\u2764\ufe0f", 2, 2), ("\u2764", 1, 1),
    ("\u00a9\ufe0f", 2, 2), ("abc\tdef", 6, 6), ("\r\n", 0, 0), ("a\u200bb", 2, 2), ("\u00ad", 1, 1), ("ｱｲｳ", 3, 3),
    ("ＡＢＣ", 6, 6), ("\u00a1", 1, 2), ("\u2018x\u2019", 3, 5), ("α", 1, 2), ("é日", 3, 4), ("\u0000", 0, 0), ("\u007f", 0, 0),
    ("\U0001f468\U0001f3fb\u200d\u2695\ufe0f", 2, 2), ("\ufe0f", 0, 0), ("\u200d", 0, 0), ("ab\u0301c\u0301", 3, 3),
    ("\U00020000", 2, 2), ("\U0003fffd", 2, 2), ("\u3000", 2, 2), ("\u2028", 0, 0), ("x" * 1000, 1000, 1000),
    ("a\u0301\u0301\u0301", 1, 1), ("\u0301", 0, 0), ("\U0001f600\U0001f600", 4, 4),
    ("Straße", 6, 7), ("\u2460", 1, 2),
]


def gen_props():
    names = ["gc", "ccc", "ea", "Alphabetic", "Lowercase", "Uppercase", "White_Space", "Default_Ignorable_Code_Point",
             "Cased", "ExtPict", "nt", "nv"]
    d = perl_inv(names)
    gc = expand(d["gc"], lambda v: GC_ORDER.index(v))
    ccc = expand(d["ccc"], int)
    ea = expand(d["ea"], lambda v: EAW.index(v))
    yn = lambda v: 1 if v == "Y" else 0
    flag = {n: expand(d[n], yn) for n in ["Alphabetic", "Lowercase", "Uppercase", "White_Space",
                                          "Default_Ignorable_Code_Point", "Cased", "ExtPict"]}
    nt = expand(d["nt"])
    nv = [None] * NCP
    lst = d["nv"]
    for i, (start, v) in enumerate(lst):
        end = lst[i + 1][0] if i + 1 < len(lst) else NCP
        try:
            base = int(v)
        except ValueError:
            continue
        for cp in range(start, end):
            nv[cp] = base + cp - start
    digit = [nv[cp] if nt[cp] == "Decimal" else -1 for cp in range(NCP)]
    cat = lambda *ns: {GC_ORDER.index(n) for n in ns}
    letter, mark, num = cat("Lu", "Ll", "Lt", "Lm", "Lo"), cat("Mn", "Mc", "Me"), cat("Nd", "Nl", "No")
    punct, sym = cat("Pc", "Pd", "Ps", "Pe", "Pi", "Pf", "Po"), cat("Sm", "Sc", "Sk", "So")
    mask = []
    for cp in range(NCP):
        g = gc[cp]
        mask.append(flag["Alphabetic"][cp] | flag["Lowercase"][cp] << 1 | flag["Uppercase"][cp] << 2
                    | flag["White_Space"][cp] << 3 | flag["Default_Ignorable_Code_Point"][cp] << 4 | flag["Cased"][cp] << 5
                    | flag["ExtPict"][cp] << 6 | (g in letter) << 7 | (g in mark) << 8 | (g in num) << 9
                    | bool(flag["Alphabetic"][cp] or g in num) << 10 | (g in punct) << 11 | (g in sym) << 12
                    | (g == GC_ORDER.index("Cc")) << 13 | (g == GC_ORDER.index("Nd")) << 14)
    ign = flag["Default_Ignorable_Code_Point"]
    width = [width_of(cp, gc, ign, ea, False) for cp in range(NCP)]
    widthc = [width_of(cp, gc, ign, ea, True) for cp in range(NCP)]
    py = {"gc": [], "ccc": [], "eaw": [], "dig": []}
    differing = []
    for cp in range(NCP):
        ch = chr(cp)
        pc = unicodedata.category(ch)
        known = not (pc == "Cn" or 0xD800 <= cp <= 0xDFFF)
        if known:
            e = (GC_ORDER.index(pc), unicodedata.combining(ch), EAW.index(unicodedata.east_asian_width(ch)),
                 unicodedata.decimal(ch, -1))
            if e != (gc[cp], ccc[cp], ea[cp], digit[cp]):
                differing.append(cp)
                known = False
        if known:
            for k, v in zip(("gc", "ccc", "eaw", "dig"), e):
                py[k].append(v + 1)
        else:
            for k in py:
                py[k].append(0)
    print("propriétés : %d points de code où Python (Unicode %s) diffère de Perl (Unicode 17) : %s" % (
        len(differing), unicodedata.unidata_version, [hex(c) for c in differing[:12]]), file=sys.stderr)
    widths = ";".join("%s,%d,%d" % (hx(s) or "", w, wc) for s, w, wc in WIDTH_VECTORS)
    return (HELPERS + PROPS_MAIN).replace("@@GC@@", nova_str(rle(gc))).replace("@@CCC@@", nova_str(rle(ccc))) \
        .replace("@@EAW@@", nova_str(rle(ea))).replace("@@DIGIT@@", nova_str(rle(digit))) \
        .replace("@@MASK@@", nova_str(rle(mask))).replace("@@WIDTHC@@", nova_str(rle(widthc))) \
        .replace("@@WIDTH@@", nova_str(rle(width))).replace("@@PYGC@@", nova_str(rle(py["gc"]))) \
        .replace("@@PYCCC@@", nova_str(rle(py["ccc"]))).replace("@@PYEAW@@", nova_str(rle(py["eaw"]))) \
        .replace("@@PYDIGIT@@", nova_str(rle(py["dig"]))).replace("@@WIDTHS@@", nova_str(widths))

# ------------------------------------------------------------------ casse --

def gen_case():
    names = ["Simple_Lowercase_Mapping", "Simple_Uppercase_Mapping", "Simple_Titlecase_Mapping", "Simple_Case_Folding"]
    d = perl_inv(names)
    maps = [expand(d[n], adjusted=True) for n in names]
    deltas = [rle([maps[k][cp] - cp for cp in range(NCP)]) for k in range(4)]
    # casse complète de chaque point de code isolé (Perl : lc, uc, ucfirst, fc) ; on garde ceux qui changent
    cps = [c for c in range(NCP) if not 0xD800 <= c <= 0xDFFF]
    res = perl_run('use feature qw(fc unicode_strings); while (<STDIN>) { chomp; my $s = chr($_); '
                   'printf "%s %s %s %s\\n", join(",", map {ord} split //, lc $s), join(",", map {ord} split //, uc $s), '
                   'join(",", map {ord} split //, ucfirst $s), join(",", map {ord} split //, fc $s); }',
                   "\n".join(str(c) for c in cps))
    full = []
    for c, line in zip(cps, res):
        fields = ["".join(chr(int(x)) for x in f.split(",")) for f in line.split(" ")]
        if any(f != chr(c) for f in fields):
            full.append("%x,%s" % (c, ",".join(hx(f) for f in fields)))
    return deltas, ";".join(full)


def case_strings():
    rnd = random.Random(7)
    pool = list("aAbBzZ éÉßẞſ ǅǄǆ ΣσςΑΩᾳᾼ ﬁﬂﬃﬀ ʼnǰẖẗ İıIi \u0307\u0301\u0345 ΐΰ ᾀᾈ ᾳ 12-'.\u2019 ǈǉϴθ ᲀᲁ ȺⱥꞍ\u1e9e Ꭰꭰ 𐐀𐐨 ς Σ") + ["\U0001F600", "\u00df", "\u0130", "\ufb03"]
    strs = ["".join(rnd.choice(pool) for _ in range(rnd.randint(0, 12))) for _ in range(2500)]
    hand = ["", "ß", "straße", "STRASSE", "ŉ", "ǰ", "ΐ", "ΰ", "և", "ﬃ", "ǆ", "ǅ", "Ǆ", "ΟΔΟΣ", "ΟΔΟΣ ΣΟΦΟΣ", "Σ", "ΑΣ", "ΑΣΑ", "Α.Σ", "Α\u0301Σ",
            "ΑΣ\u0301", "ΑΣ.Α", "Σ Α", "AΣ", "a.Σ", "ΑΣ'", "Σ'Α", "ΑΣ\u2019Α", "İ", "i̇", "İstanbul", "I", "ı", "ǈ", "ᾳ", "ᾼ", "ᾈ", "ﬓ", "ẞ", "ß ß", "ǅungla",
            "ὈΔΥΣΣΕΎΣ", "ΧΑΟΣ", "ΧΑΟΣΣ", "ϴ", "ϑ", "Ꭰ", "ꭰ", "𐐀", "𐐨", "a\u0345Σ"]
    return hand + strs


def title_strings():
    return ["hello world", "HELLO WORLD", "they're here", "THEY'RE HERE", "o'neil", "3rd place", "ǆungla ǆ", "ßtrasse ß", "ﬁsh ﬁnd",
            "hello  world\tfoo\nbar", "hello-world", "hello_world", "a.b c", "x1y2 z", "ΟΔΟΣ ΟΔΟΣ", "éclair ÉCLAIR", "ß", "ǈ ǉ", "ʼn", "'twas",
            "\u201cquote\u201d", "jean-pierre", "one,two three", "42", "", "a", "A", "ab cd", "AB CD", "john's book", "rock 'n' roll", "ΣΑΣ ΣΑΣ", "ǰ ǰ"]


TITLE_PERL = r'''
use utf8; use feature qw(unicode_strings);
binmode(STDOUT, ":utf8");
while (my $hex = <STDIN>) {
    chomp $hex;
    my $s = pack("H*", $hex);
    utf8::decode($s);
    my @parts = map { my $w = $_; utf8::encode($w); unpack("H*", $w) } split(/(?<=\b{wb})/, $s);
    print join(",", @parts), "\n";
}
'''


def _cased(c):
    return c.islower() or c.isupper() or unicodedata.category(c) == "Lt"


def title_batch(strings):
    """Casse de titre de référence (Unicode 3.13, toTitlecase) : segmentation `\\b{wb}` de Perl (UAX #29),
    puis pour chaque mot la correspondance de titre complète (`str.title()`) du premier caractère « cased » et les
    minuscules complètes `str.lower()` du reste, avec leur sigma final ; indépendant du C testé."""
    out = subprocess.run(["perl", "-e", TITLE_PERL], input="\n".join(hx(s) for s in strings) + "\n",
                         capture_output=True, text=True, check=True).stdout.split("\n")
    res = []
    for line in out[:len(strings)]:
        text_ = ""
        for h in line.split(","):
            w = bytes.fromhex(h).decode("utf-8") if h else ""
            first = next((i for i, c in enumerate(w) if _cased(c)), None)
            if first is None:
                text_ += w
            else:
                text_ += w[:first] + w[first].title() + w.lower()[len(w[:first + 1].lower()):]
        res.append(hx(text_))
    return res


CASE_MAIN = r'''
fn wide_of(count: usize) -> i64 {
    return try_as<i64>(count).unwrap()
}

fn fail(bad: &mut i64, label: &str, n: i64) {
    *bad += 1
    if *bad < 6 {
        show(label, n)
    }
}

// Correspondances simples de tous les points de code, contre Perl.
fn check_simple(failures: &mut i64) {
    let lower: Vec<i32> = expand(@@LOWER@@)
    let upper: Vec<i32> = expand(@@UPPER@@)
    let title: Vec<i32> = expand(@@TITLE@@)
    let fold: Vec<i32> = expand(@@FOLD@@)
    let mut bad: i64 = 0
    let mut cp: u32 = 0
    while cp <= 1114111 {
        let i: usize = cp as usize
        let c: i64 = cp as i64
        if (unicode::simple_lower(cp) as i64) != c + ((*lower.get(i)) as i64) { bad += 1 }
        if (unicode::simple_upper(cp) as i64) != c + ((*upper.get(i)) as i64) { bad += 1 }
        if (unicode::simple_title(cp) as i64) != c + ((*title.get(i)) as i64) { bad += 1 }
        if (unicode::simple_fold(cp) as i64) != c + ((*fold.get(i)) as i64) { bad += 1 }
        cp += 1
    }
    main_ok(failures, bad, 1114112, "simple_lower / simple_upper / simple_title / simple_fold de tous les points de code")
    // hors Unicode : identité
    let mut beyond: i64 = 0
    if unicode::simple_lower(1114112) != 1114112 || unicode::simple_upper(4294967295) != 4294967295 { beyond += 1 }
    main_ok(failures, beyond, 2, "simple_* hors Unicode")
}

fn to_cp(hexcp: &str) -> u32 {
    // le champ est le code en hexadécimal (sans zéros de tête)
    let mut value: u32 = 0
    let n: usize = mem.str_len(hexcp)
    let mut i: usize = 0
    while i < n {
        value = value * 16 + (hexval(text::byte_at(hexcp, i)) as u32)
        i += 1
    }
    return value
}

// Casse complète de chaque point de code qui change, contre Perl (lc, uc, ucfirst, fc).
fn check_full(failures: &mut i64) {
    let rows: Vec<string> = text::split(@@FULL@@, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < rows.len() {
        let f: Vec<string> = text::split(rows.get(i), ",")
        let c: u32 = to_cp(f.get(0))
        let mut sb = text::StringBuilder::new()
        let wrote: bool = unicode::encode(c, &mut sb)
        let s: string = sb.to_string()
        if unicode::to_lower(&s) != unhex(f.get(1)) { fail(&mut bad, "to_lower", wide_of(i)) }
        if unicode::to_upper(&s) != unhex(f.get(2)) { fail(&mut bad, "to_upper", wide_of(i)) }
        if unicode::to_title(&s) != unhex(f.get(3)) { fail(&mut bad, "to_title", wide_of(i)) }
        if unicode::casefold(&s) != unhex(f.get(4)) { fail(&mut bad, "casefold", wide_of(i)) }
        if !wrote { fail(&mut bad, "encode", wide_of(i)) }
        i += 1
    }
    main_ok(failures, bad, wide_of(rows.len()), "casse complète des points de code isolés qui changent (ß, ŉ, ligatures, grec…)")
    // points de code que la casse ne touche pas : un sur 4099, hors liste
    let mut ident: i64 = 0
    let mut checked: i64 = 0
    let mut cp: u32 = 0
    while cp <= 1114111 {
        if !(cp >= 55296 && cp <= 57343) {
            let mut sb = text::StringBuilder::new()
            let wrote: bool = unicode::encode(cp, &mut sb)
            let s: string = sb.to_string()
            if unicode::simple_lower(cp) == cp && unicode::simple_upper(cp) == cp && unicode::simple_fold(cp) == cp && unicode::simple_title(cp) == cp {
                let l: string = unicode::to_lower(&s)
                let u: string = unicode::to_upper(&s)
                let t: string = unicode::to_title(&s)
                let f: string = unicode::casefold(&s)
                checked += 1
                if wrote && (l != s || t != s || (u != s && cp != 223 && cp != 329)) && f != s {
                    ident += 1
                }
            }
        }
        cp += 4099
    }
    main_ok(failures, ident, checked, "points de code non modifiés par la casse")
}

// to_lower / to_upper / casefold de chaînes (SpecialCasing, sigma final, séquences) contre Python.
fn check_strings(failures: &mut i64) {
    let rows: Vec<string> = text::split(@@STRINGS@@, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < rows.len() {
        let f: Vec<string> = text::split(rows.get(i), ",")
        let s: string = unhex(f.get(0))
        if unicode::to_lower(&s) != unhex(f.get(1)) { fail(&mut bad, "to_lower", wide_of(i)) }
        if unicode::to_upper(&s) != unhex(f.get(2)) { fail(&mut bad, "to_upper", wide_of(i)) }
        if unicode::casefold(&s) != unhex(f.get(3)) { fail(&mut bad, "casefold", wide_of(i)) }
        let cf: string = unhex(f.get(3))
        if !unicode::eq_ignore_case(&s, &cf) || unicode::compare_ci(&s, &cf) != 0 { fail(&mut bad, "eq_ignore_case", wide_of(i)) }
        i += 1
    }
    main_ok(failures, bad, wide_of(rows.len()), "chaînes : to_lower, to_upper, casefold, eq_ignore_case contre Python")
}

fn check_title(failures: &mut i64) {
    let rows: Vec<string> = text::split(@@TITLES@@, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < rows.len() {
        let f: Vec<string> = text::split(rows.get(i), ",")
        let s: string = unhex(f.get(0))
        let got: string = unicode::to_title(&s)
        if got != unhex(f.get(1)) {
            bad += 1
            print("  to_title", f.get(0), "obtenu", got)
        }
        i += 1
    }
    main_ok(failures, bad, wide_of(rows.len()), "to_title : premier caractère « cased » de chaque mot UAX #29")
}

fn check_compare(failures: &mut i64) {
    let mut bad: i64 = 0
    if !unicode::eq_ignore_case("Straße", "STRASSE") { bad += 1 }
    if !unicode::eq_ignore_case("ǅ", "ǆ") || !unicode::eq_ignore_case("ǅ", "Ǆ") { bad += 1 }
    if !unicode::eq_ignore_case("ﬃ", "FFI") { bad += 1 }
    if unicode::eq_ignore_case("abc", "abd") || unicode::eq_ignore_case("abc", "ab") || unicode::eq_ignore_case("ab", "abc") { bad += 1 }
    if !unicode::eq_ignore_case("", "") || unicode::eq_ignore_case("", "a") { bad += 1 }
    if !unicode::eq_ignore_case("ΣΑΣ", "σας") { bad += 1 }
    if unicode::eq_ignore_case("é", "e") { bad += 1 }
    if unicode::compare_ci("a", "B") != -1 || unicode::compare_ci("B", "a") != 1 || unicode::compare_ci("abc", "ABC") != 0 { bad += 1 }
    if unicode::compare_ci("ab", "abc") != -1 || unicode::compare_ci("abc", "ab") != 1 || unicode::compare_ci("", "") != 0 { bad += 1 }
    if unicode::compare_codepoints("a", "b") != -1 || unicode::compare_codepoints("b", "a") != 1 || unicode::compare_codepoints("é", "é") != 0 { bad += 1 }
    // l'ordre est celui des points de code : « z » < « é » < « € » < « 😀 »
    if unicode::compare_codepoints("z", "é") != -1 || unicode::compare_codepoints("é", "€") != -1 || unicode::compare_codepoints("€", "😀") != -1 { bad += 1 }
    if unicode::compare_codepoints("", "a") != -1 || unicode::compare_codepoints("a", "") != 1 { bad += 1 }
    // un octet mal formé n'est égal qu'à lui-même
    let a: string = unhex("61ff62")
    let b: string = unhex("61fe62")
    if unicode::eq_ignore_case(&a, &b) || !unicode::eq_ignore_case(&a, &a) || unicode::eq_ignore_case(&a, "a?b") { bad += 1 }
    main_ok(failures, bad, 13, "eq_ignore_case, compare_ci, compare_codepoints : vecteurs")
}

fn check_turkic(failures: &mut i64) {
    let mut bad: i64 = 0
    // turc / azéri : I ↔ ı, İ ↔ i
    if unicode::to_lower_locale("I", Locale::Turkic) != "ı" { bad += 1 }
    if unicode::to_lower_locale("İ", Locale::Turkic) != "i" { bad += 1 }
    if unicode::to_upper_locale("i", Locale::Turkic) != "İ" { bad += 1 }
    if unicode::to_upper_locale("ı", Locale::Turkic) != "I" { bad += 1 }
    if unicode::to_lower_locale("DİYARBAKIR", Locale::Turkic) != "diyarbakır" { bad += 1 }
    if unicode::to_upper_locale("diyarbakır", Locale::Turkic) != "DİYARBAKIR" { bad += 1 }
    // I + point suscrit : le point disparaît (After_I / Before_Dot)
    let dotted: string = unhex("49cc87")
    let ring_dot: string = unhex("49cca3cc87")
    if unicode::to_lower_locale(&dotted, Locale::Turkic) != "i" { bad += 1 }
    if unicode::to_lower_locale(&ring_dot, Locale::Turkic) != unhex("69cca3") { bad += 1 }
    if unicode::to_lower_locale(&dotted, Locale::Root) != unhex("69cc87") { bad += 1 }
    if unicode::casefold_locale("IİiI", Locale::Turkic) != "ıiiı" { bad += 1 }
    if unicode::casefold_locale("IİiI", Locale::Root) != unhex("6969cc876969") { bad += 1 }
    if unicode::to_title_locale("istanbul irmak", Locale::Turkic) != "İstanbul İrmak" { bad += 1 }
    // neutre : İ → i̇ (i + point), I → i
    if unicode::to_lower("İ") != unhex("69cc87") || unicode::to_lower("I") != "i" || unicode::to_upper("ı") != "I" { bad += 1 }
    if unicode::to_lower_locale("Straße ΟΔΟΣ", Locale::Root) != unicode::to_lower("Straße ΟΔΟΣ") { bad += 1 }
    main_ok(failures, bad, 14, "casse turque (Locale::Turkic) et neutre")
}

fn check_sigma(failures: &mut i64) {
    let mut bad: i64 = 0
    // sigma final : suit une lettre « cased » (marques ignorées), non suivi d'une autre
    if unicode::to_lower("ΟΔΟΣ") != "οδος" { bad += 1 }
    if unicode::to_lower("Σ") != "σ" { bad += 1 }
    if unicode::to_lower("ΣΑΣ") != "σας" { bad += 1 }
    if unicode::to_lower("ΑΣ ΑΣ") != "ας ας" { bad += 1 }
    if unicode::to_lower("ΑΣ.Α") != "ασ.α" || unicode::to_lower("ΑΣΑ") != "ασα" || unicode::to_lower("ΑΣ.") != "ας." { bad += 1 }
    if unicode::to_lower("Α.Σ") != "α.ς" { bad += 1 }
    if unicode::to_lower("1Σ") != "1σ" || unicode::to_lower("Σ1") != "σ1" { bad += 1 }
    main_ok(failures, bad, 7, "sigma final")
}

// Grandes entrées : casse de 1 Mo ASCII, de 2 Mo de motifs accentués, 1 M de sigmas.
fn check_large(failures: &mut i64) {
    let mut bad: i64 = 0
    let mut sb = text::StringBuilder::with_capacity(1048576)
    let mut i: usize = 0
    while i < 131072 {
        sb.push_str("aBcDeFgH")
        i += 1
    }
    let ascii: string = sb.to_string()
    let up: string = unicode::to_upper(&ascii)
    let lo: string = unicode::to_lower(&ascii)
    if mem.str_len(&up) != 1048576 || mem.str_len(&lo) != 1048576 || !unicode::eq_ignore_case(&up, &lo) { bad += 1 }
    if text::byte_at(&up, 1) != 66 || text::byte_at(&lo, 0) != 97 || text::byte_at(&lo, 1048575) != 104 { bad += 1 }
    let mut sb2 = text::StringBuilder::with_capacity(2097152)
    let mut j: usize = 0
    while j < 262144 {
        sb2.push_str("ßΣǆ ")
        j += 1
    }
    let mixed: string = sb2.to_string()
    let um: string = unicode::to_upper(&mixed)
    let fm: string = unicode::casefold(&mixed)
    let tm: string = unicode::to_title(&mixed)
    // ß → SS, Σ → Σ, ǆ → Ǆ : 2 + 2 + 2 + 1 octets par motif ; repli : ss σ ǆ ; titre : Ss σ ǆ
    if mem.str_len(&um) != 262144 * 7 || mem.str_len(&fm) != 262144 * 7 || mem.str_len(&tm) != 262144 * 7 { bad += 1 }
    if !unicode::eq_ignore_case(&mixed, &um) { bad += 1 }
    let lm: string = unicode::to_lower(&mixed)
    if !unicode::is_valid_utf8(&lm) || unicode::char_count(&lm) != 262144 * 4 { bad += 1 }
    // un million de sigmas : le dernier seul est final
    let mut sb3 = text::StringBuilder::with_capacity(2097152)
    let mut k: usize = 0
    while k < 1048576 {
        sb3.push_str("Σ")
        k += 1
    }
    let sig: string = sb3.to_string()
    let lsig: string = unicode::to_lower(&sig)
    if unicode::char_count(&lsig) != 1048576 || unicode::decode_at(&lsig, 2 * 1048575).cp != 962 || unicode::decode_at(&lsig, 2 * 1048574).cp != 963 { bad += 1 }
    // un Σ suivi d'un demi-million de Case_Ignorable : un seul parcours, pas de coût quadratique
    let mut sb4 = text::StringBuilder::with_capacity(2097152)
    sb4.push_str("AΣ")
    let mut m: usize = 0
    while m < 524288 {
        sb4.push_str("·")
        m += 1
    }
    let marks: string = sb4.to_string()
    let lmarks: string = unicode::to_lower(&marks)
    if unicode::char_count(&lmarks) != 524290 || unicode::decode_at(&lmarks, 1).cp != 962 { bad += 1 }
    main_ok(failures, bad, 8, "casse de grandes entrées (1 Mo ASCII, 2 Mo ßΣǆ, 1 M de sigmas)")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check_compare(&mut failures)
    check_turkic(&mut failures)
    check_sigma(&mut failures)
    check_title(&mut failures)
    check_strings(&mut failures)
    check_simple(&mut failures)
    check_full(&mut failures)
    check_large(&mut failures)
    return finish(failures)
}
'''


def gen_case_test():
    deltas, full = gen_case()
    strs = case_strings()
    rows = []
    for s in strs:
        rows.append("%s,%s,%s,%s" % (hx(s), hx(s.lower()), hx(s.upper()), hx(s.casefold())))
    tstr = title_strings()
    titles = ["%s,%s" % (hx(s), e) for s, e in zip(tstr, title_batch(tstr))]
    src = (HELPERS + CASE_MAIN).replace("use std::unicode;", "use std::unicode;\nuse std::unicode::Locale;")
    for key, d in zip(("LOWER", "UPPER", "TITLE", "FOLD"), deltas):
        src = src.replace("@@%s@@" % key, nova_str(d))
    return src.replace("@@FULL@@", nova_str(full)).replace("@@STRINGS@@", nova_str(";".join(rows))) \
        .replace("@@TITLES@@", nova_str(";".join(titles)))

# ----------------------------------------------------------- normalisation --

def official_normalization(ucd):
    rows = []
    for line in open(os.path.join(ucd, "NormalizationTest.txt"), encoding="utf-8"):
        line = line.split("#")[0].strip()
        if not line or line.startswith("@"):
            continue
        fields = [[int(x, 16) for x in f.split()] for f in line.split(";")[:5]]
        rows.append(",".join(hx("".join(chr(c) for c in f)) for f in fields))
    return rows


def norm_strings():
    rnd = random.Random(99)
    pool = list("aAeEoOnNcCzZ") + ["\u0300", "\u0301", "\u0302", "\u0303", "\u0308", "\u0323", "\u0327", "\u0328", "\u0316", "\u0345", "\u05b0", "\u064b",
            "\u0e38", "\u3099", "\u309a", "\u093c", "\u0941", "\u200d", "ﬁ", "ﬃ", "²", "½", "㎏", "Å", "Å", "Ω", "K", "ｱ", "ｶﾞ", "ＡＢ", "①", "ǆ", "Ǆ", "ǅ",
            "\uf900", "\u2126", "\u0958", "\u0929", "\u09cb", "\u09be", "\u0b4b", "\u1100", "\u1161", "\u11a8", "\uac00", "\uac01", "\ud55c", "\u1112", "\u1175", "\u11c2",
            "ẛ", "ẛ\u0323", "ǭ", "ᾳ", "ΐ", "ﷺ", "\U0001d15e", "\U0001d157\U0001d165", "\U0001f600", "\u1e0b\u0323", "\u1e0d\u0307", "\u0344", "\u0f73", "\u0f75", "\u0f81",
            " ", "-", "1"]
    out = []
    for _ in range(3500):
        out.append("".join(rnd.choice(pool) for _ in range(rnd.randint(0, 9))))
    out += ["", "a", "é", "e\u0301", "\u1e9b\u0323", "\ud55c\u1100", "\u1100\u1161", "\u1100\u1161\u11a8", "\uac00\u11a8", "\uac01\u11a8", "\u212b", "\u0041\u030a",
            "\u00c5", "\u0061\u0316\u0301", "\u0061\u0301\u0316", "\u0061\u0301\u0316\u0301\u0316"]
    return out


def norm_rows():
    forms = ("NFC", "NFD", "NFKC", "NFKD")
    rows = []
    for s in norm_strings():
        cells = [hx(s)]
        for f in forms:
            cells.append(hx(unicodedata.normalize(f, s)))
        flags = "".join("1" if unicodedata.is_normalized(f, s) else "0" for f in forms)
        rows.append(",".join(cells) + "," + flags)
    return rows


NORM_MAIN = r'''
fn wide_of(count: usize) -> i64 {
    return try_as<i64>(count).unwrap()
}

fn fail(bad: &mut i64, label: &str, n: i64) {
    *bad += 1
    if *bad < 6 {
        show(label, n)
    }
}

fn norm_of(text: &str, form: i32) -> string {
    match form {
        0 => { return unicode::nfc(text).unwrap() },
        1 => { return unicode::nfd(text).unwrap() },
        2 => { return unicode::nfkc(text).unwrap() },
        _ => { return unicode::nfkd(text).unwrap() },
    }
    return String.from("")
}

// NormalizationTest.txt (officiel, UCD 17) : c2 = NFC(c1..c3), c3 = NFD(c1..c3), c4 = NFKC(tous),
// c5 = NFKD(tous), plus NFC/NFD de c4 et c5.
fn check_official(failures: &mut i64) {
    let rows: Vec<string> = text::split(@@OFFICIAL@@, ";")
    let mut bad: i64 = 0
    let mut checks: i64 = 0
    let mut i: usize = 0
    while i < rows.len() {
        let f: Vec<string> = text::split(rows.get(i), ",")
        let c1: string = unhex(f.get(0))
        let c2: string = unhex(f.get(1))
        let c3: string = unhex(f.get(2))
        let c4: string = unhex(f.get(3))
        let c5: string = unhex(f.get(4))
        if norm_of(&c1, 0) != c2 || norm_of(&c2, 0) != c2 || norm_of(&c3, 0) != c2 { fail(&mut bad, "NFC(c1..c3)", wide_of(i)) }
        if norm_of(&c4, 0) != c4 || norm_of(&c5, 0) != c4 { fail(&mut bad, "NFC(c4, c5)", wide_of(i)) }
        if norm_of(&c1, 1) != c3 || norm_of(&c2, 1) != c3 || norm_of(&c3, 1) != c3 { fail(&mut bad, "NFD(c1..c3)", wide_of(i)) }
        if norm_of(&c4, 1) != c5 || norm_of(&c5, 1) != c5 { fail(&mut bad, "NFD(c4, c5)", wide_of(i)) }
        if norm_of(&c1, 2) != c4 || norm_of(&c2, 2) != c4 || norm_of(&c3, 2) != c4 || norm_of(&c4, 2) != c4 || norm_of(&c5, 2) != c4 { fail(&mut bad, "NFKC", wide_of(i)) }
        if norm_of(&c1, 3) != c5 || norm_of(&c2, 3) != c5 || norm_of(&c3, 3) != c5 || norm_of(&c4, 3) != c5 || norm_of(&c5, 3) != c5 { fail(&mut bad, "NFKD", wide_of(i)) }
        // is_normalized est cohérent avec la normalisation, pour les cinq colonnes et les quatre formes
        if unicode::is_nfc(&c2) != true || unicode::is_nfd(&c3) != true || unicode::is_nfkc(&c4) != true || unicode::is_nfkd(&c5) != true { fail(&mut bad, "is_normalized des formes", wide_of(i)) }
        if unicode::is_nfc(&c1) != (c1 == c2) || unicode::is_nfd(&c1) != (c1 == c3) || unicode::is_nfkc(&c1) != (c1 == c4) || unicode::is_nfkd(&c1) != (c1 == c5) { fail(&mut bad, "is_normalized de c1", wide_of(i)) }
        if unicode::is_nfc(&c3) != (c3 == c2) || unicode::is_nfd(&c2) != (c2 == c3) || unicode::is_nfkd(&c4) != (c4 == c5) || unicode::is_nfkc(&c5) != (c5 == c4) { fail(&mut bad, "is_normalized croisé", wide_of(i)) }
        checks += 1
        i += 1
    }
    main_ok(failures, bad, checks, "NormalizationTest.txt officiel : NFC, NFD, NFKC, NFKD et is_normalized")
}

// Chaînes aléatoires construites sur des caractères « pièges », contre Python (unicodedata).
fn check_python(failures: &mut i64) {
    let rows: Vec<string> = text::split(@@PYTHON@@, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < rows.len() {
        let f: Vec<string> = text::split(rows.get(i), ",")
        let s: string = unhex(f.get(0))
        if unicode::nfc(&s).unwrap() != unhex(f.get(1)) { fail(&mut bad, "nfc", wide_of(i)) }
        if unicode::nfd(&s).unwrap() != unhex(f.get(2)) { fail(&mut bad, "nfd", wide_of(i)) }
        if unicode::nfkc(&s).unwrap() != unhex(f.get(3)) { fail(&mut bad, "nfkc", wide_of(i)) }
        if unicode::nfkd(&s).unwrap() != unhex(f.get(4)) { fail(&mut bad, "nfkd", wide_of(i)) }
        let flags: string = String.from(f.get(5))
        let want_nfc: bool = text::byte_at(&flags, 0) == 49
        let want_nfd: bool = text::byte_at(&flags, 1) == 49
        let want_nfkc: bool = text::byte_at(&flags, 2) == 49
        let want_nfkd: bool = text::byte_at(&flags, 3) == 49
        if unicode::is_nfc(&s) != want_nfc || unicode::is_nfd(&s) != want_nfd || unicode::is_nfkc(&s) != want_nfkc || unicode::is_nfkd(&s) != want_nfkd { fail(&mut bad, "is_normalized", wide_of(i)) }
        let want_nfd_text: string = unhex(f.get(2))
        let want_nfc_text: string = unhex(f.get(1))
        let want_nfkc_text: string = unhex(f.get(3))
        if unicode::eq_normalized(&s, &want_nfd_text) != true || unicode::eq_normalized(&want_nfc_text, &s) != true { fail(&mut bad, "eq_normalized", wide_of(i)) }
        if unicode::eq_normalized_form(&s, &want_nfkc_text, Form::Nfkd) != true { fail(&mut bad, "eq_normalized_form", wide_of(i)) }
        if unicode::normalize(&s, Form::Nfkc).unwrap() != unhex(f.get(3)) { fail(&mut bad, "normalize", wide_of(i)) }
        i += 1
    }
    main_ok(failures, bad, wide_of(rows.len()), "chaînes aléatoires contre Python (unicodedata.normalize / is_normalized)")
}

// Les 11 172 syllabes Hangul : décomposition algorithmique et recomposition.
fn check_hangul(failures: &mut i64) {
    let mut bad: i64 = 0
    let mut s: u32 = 44032
    while s <= 55203 {
        let idx: u32 = s - 44032
        let l: u32 = 4352 + idx / 588
        let v: u32 = 4449 + (idx % 588) / 28
        let t: u32 = 4519 + idx % 28
        let mut syl = text::StringBuilder::new()
        unicode::encode(s, &mut syl)
        let mut jamo = text::StringBuilder::new()
        unicode::encode(l, &mut jamo)
        unicode::encode(v, &mut jamo)
        if idx % 28 != 0 {
            unicode::encode(t, &mut jamo)
        }
        let a: string = syl.to_string()
        let b: string = jamo.to_string()
        if unicode::nfd(&a).unwrap() != b || unicode::nfc(&b).unwrap() != a || unicode::nfc(&a).unwrap() != a || unicode::nfkd(&a).unwrap() != b || unicode::nfkc(&b).unwrap() != a {
            bad += 1
            show("hangul", try_as<i64>(s).unwrap())
        }
        if !unicode::is_nfc(&a) || unicode::is_nfd(&a) || !unicode::is_nfd(&b) || unicode::is_nfc(&b) {
            bad += 1
            show("hangul is_normalized", try_as<i64>(s).unwrap())
        }
        s += 1
    }
    main_ok(failures, bad, 11172, "Hangul : 11 172 syllabes, NFD algorithmique et NFC")
    // cas limites : LV + T se compose, LVT + T non, V ou T isolés non
    let mut odd: i64 = 0
    let lv_t: string = unhex("@@LV_T@@")
    let lvt_t: string = unhex("@@LVT_T@@")
    let l_v: string = unhex("@@L_V@@")
    let v_alone: string = unhex("@@V_ALONE@@")
    let l_l: string = unhex("@@L_L@@")
    let l_t: string = unhex("@@L_T@@")
    if unicode::nfc(&lv_t).unwrap() != unhex("@@LVT@@") { odd += 1 }
    if unicode::nfc(&lvt_t).unwrap() != lvt_t { odd += 1 }
    if unicode::nfc(&l_v).unwrap() != unhex("@@LV@@") { odd += 1 }
    if unicode::nfc(&v_alone).unwrap() != v_alone { odd += 1 }
    if unicode::nfc(&l_l).unwrap() != l_l { odd += 1 }
    if unicode::nfc(&l_t).unwrap() != l_t { odd += 1 }
    main_ok(failures, odd, 6, "Hangul : cas limites de composition")
}

fn repeat_hex(piece: &str, times: usize) -> string {
    let unit: string = unhex(piece)
    let mut sb = text::StringBuilder::with_capacity(times * mem.str_len(&unit))
    let mut i: usize = 0
    while i < times {
        sb.push_str(&unit)
        i += 1
    }
    return sb.to_string()
}

fn check_errors(failures: &mut i64) {
    let mut bad: i64 = 0
    // texte mal formé : refusé par les quatre formes, jamais accepté par is_normalized
    let cases: Vec<string> = text::split("ff;c0af;e282;ed a0 80;f4908080;80;61c3;c3;f09f98", ";")
    let mut i: usize = 0
    while i < cases.len() {
        let s: string = unhex(cases.get(i))
        if unicode::nfc(&s).is_ok() || unicode::nfd(&s).is_ok() || unicode::nfkc(&s).is_ok() || unicode::nfkd(&s).is_ok() { bad += 1 }
        if unicode::is_nfc(&s) || unicode::is_nfd(&s) || unicode::is_nfkc(&s) || unicode::is_nfkd(&s) { bad += 1 }
        if unicode::eq_normalized(&s, &s) { bad += 1 }
        match unicode::nfc(&s) {
            Ok(_) => { bad += 1 },
            Err(e) => {
                if e.message() != "UTF-8 mal formé" { bad += 1 }
            },
        }
        i += 1
    }
    let ff: string = unhex("ff")
    if unicode::eq_normalized("é", &ff) || unicode::eq_normalized(&ff, "é") { bad += 1 }
    main_ok(failures, bad, wide_of(cases.len()), "UTF-8 mal formé : Err(InvalidUtf8) et is_normalized faux")
    let mut empty: i64 = 0
    if unicode::nfc("").unwrap() != "" || unicode::nfd("").unwrap() != "" || unicode::nfkc("").unwrap() != "" || unicode::nfkd("").unwrap() != "" { empty += 1 }
    if !unicode::is_nfc("") || !unicode::is_nfd("") || !unicode::is_nfkc("") || !unicode::is_nfkd("") || !unicode::eq_normalized("", "") { empty += 1 }
    if unicode::nfc("abc").unwrap() != "abc" || !unicode::is_nfc("abc") || !unicode::is_nfd("abc") { empty += 1 }
    main_ok(failures, empty, 3, "texte vide et ASCII")
}

fn check_vectors(failures: &mut i64) {
    let mut bad: i64 = 0
    let acute_e: string = unhex("65cc81")
    if unicode::nfc(&acute_e).unwrap() != "é" { bad += 1 }
    if unicode::nfd("é").unwrap() != unhex("65cc81") { bad += 1 }
    if unicode::nfkc("ﬁ").unwrap() != "fi" || unicode::nfc("ﬁ").unwrap() != "ﬁ" { bad += 1 }
    if unicode::nfkd("²").unwrap() != "2" || unicode::nfkc("①").unwrap() != "1" { bad += 1 }
    if unicode::nfc("Å").unwrap() != "Å" { bad += 1 }
    if unicode::eq_normalized("é", &acute_e) != true || unicode::eq_normalized("e", "é") { bad += 1 }
    if unicode::eq_normalized("ﬁ", "fi") || !unicode::eq_normalized_form("ﬁ", "fi", Form::Nfkc) { bad += 1 }
    // ordre canonique : ccc 230 (U+0301) après ccc 220 (U+0316) quel que soit l'ordre d'entrée
    let unordered: string = unhex("61cc81cc96")
    if unicode::nfd(&unordered).unwrap() != unhex("61cc96cc81") { bad += 1 }
    if unicode::nfc(&unordered).unwrap() != unhex("c3a1cc96") { bad += 1 }
    // exclusions de composition : U+0958 (devanagari QA) reste décomposé en NFC
    let qa: string = unhex("e0a598")
    if unicode::nfc(&qa).unwrap() != unhex("e0a495e0a4bc") { bad += 1 }
    // singleton : U+212B (angström) devient U+00C5 en NFC
    let angstrom: string = unhex("e284ab")
    let a_ring: string = unhex("c385")
    if unicode::nfc(&angstrom).unwrap() != a_ring { bad += 1 }
    if unicode::is_nfc(&angstrom) || !unicode::is_nfc(&a_ring) { bad += 1 }
    // deux marques de même classe gardent leur ordre relatif
    let two_marks: string = unhex("61cc81cc82")
    if unicode::nfd(&two_marks).unwrap() != two_marks { bad += 1 }
    // une marque seule en tête reste telle quelle
    let lone: string = unhex("cc81")
    if unicode::nfc(&lone).unwrap() != lone { bad += 1 }
    main_ok(failures, bad, 14, "vecteurs de normalisation (accents, ordre canonique, exclusions, singletons)")
}

// Entrées hostiles et grandes : marques empilées, 1 Mo, expansion maximale.
fn check_large(failures: &mut i64) {
    let mut bad: i64 = 0
    // 1 Mo de « e » + accent aigu : NFC donne 2 octets par paire
    let pairs: string = repeat_hex("65cc81", 349525)
    let composed: string = unicode::nfc(&pairs).unwrap()
    if mem.str_len(&composed) != 349525 * 2 || unicode::decode_at(&composed, 0).cp != 233 { bad += 1 }
    if unicode::is_nfc(&pairs) || !unicode::is_nfd(&pairs) || !unicode::is_nfc(&composed) || unicode::is_nfd(&composed) { bad += 1 }
    if unicode::nfd(&composed).unwrap() != pairs { bad += 1 }
    if !unicode::eq_normalized(&pairs, &composed) { bad += 1 }
    main_ok(failures, bad, 4, "1 Mo : e + U+0301 répété (NFC, NFD, is_normalized)")

    // « a » + (U+0301 U+0316) × 150 000 : l'ordre canonique met tous les U+0316 (classe 220)
    // avant les U+0301 (classe 230) ; un tri quadratique mettrait des heures
    let mut bad2: i64 = 0
    let mut sb = text::StringBuilder::from("a")
    let unit_pairs: string = repeat_hex("cc81cc96", 150000)
    sb.push_str(&unit_pairs)
    let stacked: string = sb.to_string()
    let mut want = text::StringBuilder::from("a")
    let low_marks: string = repeat_hex("cc96", 150000)
    let high_marks: string = repeat_hex("cc81", 150000)
    want.push_str(&low_marks)
    want.push_str(&high_marks)
    let sorted: string = unicode::nfd(&stacked).unwrap()
    if sorted != want.to_string() { bad2 += 1 }
    if unicode::is_nfd(&stacked) || !unicode::is_nfd(&sorted) { bad2 += 1 }
    // NFC : le premier U+0301 se compose avec « a » (le U+0316 qui précède ne le bloque pas)
    let mut want_c = text::StringBuilder::from("á")
    let high_less: string = repeat_hex("cc81", 149999)
    want_c.push_str(&low_marks)
    want_c.push_str(&high_less)
    if unicode::nfc(&stacked).unwrap() != want_c.to_string() { bad2 += 1 }
    main_ok(failures, bad2, 3, "marques empilées (tri canonique linéaire, 600 Ko)")

    // expansion maximale : U+FDFA se décompose en 18 points de code (compatibilité)
    let mut bad3: i64 = 0
    let bismillah: string = repeat_hex("efb7ba", 100000)
    let wide: string = unicode::nfkd(&bismillah).unwrap()
    if mem.str_len(&wide) != 100000 * @@FDFA_LEN@@ || unicode::char_count(&wide) != 100000 * 18 { bad3 += 1 }
    if unicode::nfd(&bismillah).unwrap() != bismillah || !unicode::is_nfd(&bismillah) || unicode::is_nfkd(&bismillah) { bad3 += 1 }
    let compat: string = unicode::nfkc(&bismillah).unwrap()
    if mem.str_len(&compat) != 100000 * @@FDFA_NFKC_LEN@@ { bad3 += 1 }
    main_ok(failures, bad3, 3, "expansion NFKD × 12 (U+FDFA ×100 000)")

    // Hangul : 1 Mo de jamos LVT (9 octets) → 3 octets par syllabe
    let mut bad4: i64 = 0
    let jamo: string = repeat_hex("@@JAMO_LVT@@", 116508)
    let syllables: string = unicode::nfc(&jamo).unwrap()
    if mem.str_len(&syllables) != 116508 * 3 || unicode::decode_at(&syllables, 0).cp != @@SYLLABLE@@ { bad4 += 1 }
    if unicode::nfd(&syllables).unwrap() != jamo { bad4 += 1 }
    main_ok(failures, bad4, 2, "Hangul : 116 508 syllabes en jamos (NFC / NFD)")

    // 1 Mo d'ASCII : rien à faire, rendu identique
    let mut bad5: i64 = 0
    let ascii: string = repeat_hex("6162636465666768", 131072)
    if !unicode::is_nfc(&ascii) || !unicode::is_nfkd(&ascii) || unicode::nfkc(&ascii).unwrap() != ascii || unicode::nfd(&ascii).unwrap() != ascii { bad5 += 1 }
    main_ok(failures, bad5, 1, "1 Mo d'ASCII")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check_vectors(&mut failures)
    check_errors(&mut failures)
    check_hangul(&mut failures)
    check_python(&mut failures)
    check_official(&mut failures)
    check_large(&mut failures)
    return finish(failures)
}
'''


def gen_norm(ucd):
    fd = "\ufdfa"
    toks = {
        "LV_T": hx("\uac00\u11a8"), "LVT": hx("\uac01"), "LVT_T": hx("\uac01\u11a8"), "L_V": hx("\u1100\u1161"),
        "LV": hx("\uac00"), "V_ALONE": hx("\u1161"), "L_L": hx("\u1100\u1100"), "L_T": hx("\u1100\u11a8"),
        "FDFA_LEN": str(len(unicodedata.normalize("NFKD", fd).encode())),
        "FDFA_NFKC_LEN": str(len(unicodedata.normalize("NFKC", fd).encode())),
        "JAMO_LVT": hx("\u1112\u1161\u11ab"), "SYLLABLE": str(ord(unicodedata.normalize("NFC", "\u1112\u1161\u11ab"))),
    }
    src = (HELPERS + NORM_MAIN).replace("use std::unicode;", "use std::unicode;\nuse std::unicode::Form;")
    src = src.replace("@@OFFICIAL@@", nova_str(";".join(official_normalization(ucd)))).replace("@@PYTHON@@", nova_str(";".join(norm_rows())))
    for k, v in toks.items():
        src = src.replace("@@%s@@" % k, v)
    return src
# ------------------------------------------------------------ segmentation --

def fetch_official(ucd):
    """Télécharge, s'ils manquent, les trois fichiers de test officiels dans `ucd`
    (le dossier se nomme d'après la version : `ucd/17.0.0`)."""
    version = os.path.basename(os.path.normpath(ucd))
    for name, sub in (("NormalizationTest.txt", ""), ("GraphemeBreakTest.txt", "auxiliary/"), ("WordBreakTest.txt", "auxiliary/")):
        path = os.path.join(ucd, sub, name)
        if os.path.exists(path):
            continue
        os.makedirs(os.path.dirname(path), exist_ok=True)
        url = "https://www.unicode.org/Public/%s/ucd/%s%s" % (version, sub, name)
        print("téléchargement", url, file=sys.stderr)
        with urllib.request.urlopen(url, timeout=120) as r, open(path, "wb") as f:
            f.write(r.read())


def official_breaks(ucd, name):
    rows = []
    for line in open(os.path.join(ucd, "auxiliary", name), encoding="utf-8"):
        line = line.split("#")[0].strip()
        if not line:
            continue
        cps, breaks, off = [], [], 0
        for t in line.split():
            if t == "\u00f7":
                breaks.append(off)
            elif t == "\u00d7":
                pass
            else:
                c = int(t, 16)
                cps.append(chr(c))
                off += len(chr(c).encode("utf-8", "surrogatepass"))
        rows.append("%s,%s" % (hx("".join(cps)), " ".join(map(str, breaks))))
    return rows


# (genre, texte, segments attendus) : g = graphemes, w = word_segments, W = words ; écrits à la main
SEG_VECTORS = [
    ("g", "", []), ("g", "abc", ["a", "b", "c"]), ("g", "e\u0301", ["e\u0301"]), ("g", "\r\n", ["\r\n"]), ("g", "\n\r", ["\n", "\r"]),
    ("g", "a\r\nb", ["a", "\r\n", "b"]), ("g", "\u0001\u0301", ["\u0001", "\u0301"]),
    ("g", "🇫🇷🇩🇪", ["🇫🇷", "🇩🇪"]), ("g", "🇫🇷🇩", ["🇫🇷", "🇩"]), ("g", "🇫", ["🇫"]), ("g", "a🇫🇷b", ["a", "🇫🇷", "b"]),
    ("g", "👨\u200d👩\u200d👧", ["👨\u200d👩\u200d👧"]), ("g", "👨\u200d", ["👨\u200d"]), ("g", "a\u200d👩", ["a\u200d", "👩"]),
    ("g", "👍🏽", ["👍🏽"]), ("g", "\u2764\ufe0f\u200d🔥", ["\u2764\ufe0f\u200d🔥"]),
    ("g", "한국", ["한", "국"]), ("g", "\u1100\u1161\u11a8", ["\u1100\u1161\u11a8"]), ("g", "\u1100\u1100\u1161\u11a8\u11a8", ["\u1100\u1100\u1161\u11a8\u11a8"]),
    ("g", "\uac00\u11a8", ["\uac00\u11a8"]), ("g", "\u1161\u1100", ["\u1161", "\u1100"]),
    ("g", "\u0915\u094d\u0937", ["\u0915\u094d\u0937"]), ("g", "\u0928\u093f", ["\u0928\u093f"]),
    ("g", "\u0915\u094d\u0937\u094d\u0924", ["\u0915\u094d\u0937\u094d\u0924"]), ("g", "\u0915\u0937", ["\u0915", "\u0937"]),
    ("g", "\u0600a", ["\u0600a"]), ("g", "a\u0903", ["a\u0903"]), ("g", "\u0e01\u0e33", ["\u0e01\u0e33"]),
    ("g", "a\u200db", ["a\u200d", "b"]), ("g", "\u0308a", ["\u0308", "a"]),
    ("w", "Hello, world! 123 3.14 can't a.b", ["Hello", ",", " ", "world", "!", " ", "123", " ", "3.14", " ", "can't", " ", "a.b"]),
    ("W", "Hello, world! 123 3.14 can't a.b", ["Hello", "world", "123", "3.14", "can't", "a.b"]),
    ("w", "", []), ("W", "", []), ("W", " ,;", []), ("w", "  ", ["  "]), ("w", "a  b", ["a", "  ", "b"]),
    ("w", "日本語", ["日", "本", "語"]), ("w", "カタカナ", ["カタカナ"]), ("w", "foo_bar", ["foo_bar"]), ("w", "3,000.50", ["3,000.50"]),
    ("w", "a-b", ["a", "-", "b"]), ("w", "don\u2019t", ["don\u2019t"]), ("w", "e\u0301a", ["e\u0301a"]), ("w", "\u05d0\"\u05d1", ["\u05d0\"\u05d1"]),
    ("w", "a\r\nb", ["a", "\r\n", "b"]), ("w", "a\nb", ["a", "\n", "b"]), ("w", "1a2b", ["1a2b"]), ("w", "a:b", ["a:b"]), ("w", "1:2", ["1", ":", "2"]),
    ("w", "🇫🇷🇩🇪", ["🇫🇷", "🇩🇪"]), ("w", "a\u200d", ["a\u200d"]), ("w", "\u2603 \u2603", ["\u2603", " ", "\u2603"]),
    ("W", "naïve café — l'été", ["naïve", "café", "l'été"]), ("W", "x_y z-w", ["x_y", "z", "w"]), ("W", "３ＡＢ", ["３ＡＢ"]),
    ("W", "日本語 text", ["日", "本", "語", "text"]),
]


SEG_MAIN = r'''
fn wide_of(count: usize) -> i64 {
    return try_as<i64>(count).unwrap()
}

fn fail(bad: &mut i64, label: &str, n: i64) {
    *bad += 1
    if *bad < 6 {
        show(label, n)
    }
}

// « 0 1 3 6 » -> [0, 1, 3, 6]
fn positions(field: &str) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new()
    let parts: Vec<string> = text::split(field, " ")
    let mut i: usize = 0
    while i < parts.len() {
        out.push(to_usize(int_of(parts.get(i))))
        i += 1
    }
    return out
}

fn same(a: &Vec<usize>, b: &Vec<usize>) -> bool {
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

fn join(parts: &Vec<string>, separator: &str) -> string {
    let mut sb = text::StringBuilder::new()
    let mut i: usize = 0
    while i < parts.len() {
        if i > 0 {
            sb.push_str(separator)
        }
        sb.push_str(parts.get(i))
        i += 1
    }
    return sb.to_string()
}

// GraphemeBreakTest.txt et WordBreakTest.txt officiels (UCD 17).
fn check_official(failures: &mut i64) {
    let g: Vec<string> = text::split(@@GRAPHEME@@, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < g.len() {
        let f: Vec<string> = text::split(g.get(i), ",")
        let s: string = unhex(f.get(0))
        let want: Vec<usize> = positions(f.get(1))
        let got: Vec<usize> = unicode::grapheme_boundaries(&s)
        if !same(&got, &want) { fail(&mut bad, "grapheme_boundaries", wide_of(i)) }
        let parts: Vec<string> = unicode::graphemes(&s)
        if parts.len() != want.len() - 1 || join(&parts, "") != s || unicode::grapheme_count(&s) != parts.len() { fail(&mut bad, "graphemes", wide_of(i)) }
        i += 1
    }
    main_ok(failures, bad, wide_of(g.len()), "GraphemeBreakTest.txt officiel")
    let w: Vec<string> = text::split(@@WORD@@, ";")
    let mut bad2: i64 = 0
    let mut j: usize = 0
    while j < w.len() {
        let f: Vec<string> = text::split(w.get(j), ",")
        let s: string = unhex(f.get(0))
        let want: Vec<usize> = positions(f.get(1))
        let got: Vec<usize> = unicode::word_boundaries(&s)
        if !same(&got, &want) { fail(&mut bad2, "word_boundaries", wide_of(j)) }
        let parts: Vec<string> = unicode::word_segments(&s)
        if parts.len() != want.len() - 1 || join(&parts, "") != s { fail(&mut bad2, "word_segments", wide_of(j)) }
        j += 1
    }
    main_ok(failures, bad2, wide_of(w.len()), "WordBreakTest.txt officiel")
}

// Vecteurs écrits à la main : g = graphemes, w = word_segments, W = words.
fn check_vectors(failures: &mut i64) {
    let rows: Vec<string> = text::split(@@VECTORS@@, ";")
    let mut bad: i64 = 0
    let mut i: usize = 0
    while i < rows.len() {
        let f: Vec<string> = text::split(rows.get(i), ",")
        let kind: u8 = text::byte_at(f.get(0), 0)
        let s: string = unhex(f.get(1))
        let want: string = unhex(f.get(2))
        let mut got: Vec<string> = Vec::new()
        if kind == 103 {
            got = unicode::graphemes(&s)
        } else if kind == 119 {
            got = unicode::word_segments(&s)
        } else {
            got = unicode::words(&s)
        }
        let joined: string = join(&got, "|")
        if joined != want {
            bad += 1
            print("  vecteur", wide_of(i), "obtenu", f.get(2))
            print("  ", f.get(1), "->", joined)
        }
        i += 1
    }
    main_ok(failures, bad, wide_of(rows.len()), "vecteurs : amas de graphèmes, segments de mots, mots")
}

fn repeat_hex(piece: &str, times: usize) -> string {
    let unit: string = unhex(piece)
    let mut sb = text::StringBuilder::with_capacity(times * mem.str_len(&unit))
    let mut i: usize = 0
    while i < times {
        sb.push_str(&unit)
        i += 1
    }
    return sb.to_string()
}

fn last_of(v: &Vec<usize>) -> usize {
    return *v.get(v.len() - 1)
}

// Entrées de 1 Mo : aucune ne doit coûter plus qu'un parcours linéaire.
fn check_large(failures: &mut i64) {
    let mut bad: i64 = 0
    let ascii: string = repeat_hex("61", 1048576)
    let g: Vec<usize> = unicode::grapheme_boundaries(&ascii)
    if g.len() != 1048577 || last_of(&g) != 1048576 { bad += 1 }
    let w: Vec<usize> = unicode::word_boundaries(&ascii)
    if w.len() != 2 || last_of(&w) != 1048576 { bad += 1 }
    let spaced: string = repeat_hex("61626320", 262144)
    if unicode::word_boundaries(&spaced).len() != 2 * 262144 + 1 || unicode::words(&spaced).len() != 262144 { bad += 1 }
    // 131 072 drapeaux (indicateurs régionaux par paires, 1 Mo) : une frontière toutes les 8 octets
    let flags: string = repeat_hex("f09f87abf09f87b7", 131072)
    let gf: Vec<usize> = unicode::grapheme_boundaries(&flags)
    if gf.len() != 131073 || *gf.get(1) != 8 || *gf.get(2) != 16 { bad += 1 }
    // un amas géant : « a » + 500 000 accents (GB9), puis une chaîne ZWJ de 1 Mo
    let mut sb = text::StringBuilder::from("a")
    let acutes: string = repeat_hex("cc81", 500000)
    sb.push_str(&acutes)
    let marks: string = sb.to_string()
    if unicode::grapheme_count(&marks) != 1 { bad += 1 }
    let mut zw = text::StringBuilder::from("👨")
    let joiners: string = repeat_hex("e2808df09f91a9", 100000)
    zw.push_str(&joiners)
    let family: string = zw.to_string()
    if unicode::grapheme_count(&family) != 1 || unicode::string_width(&family) != 2 { bad += 1 }
    // conjointe indienne : KA (virama KA) × 100 000 est un seul amas (GB9c)
    let mut dv = text::StringBuilder::from("क")
    let viramas: string = repeat_hex("e0a58de0a495", 100000)
    dv.push_str(&viramas)
    let conjunct: string = dv.to_string()
    if unicode::grapheme_count(&conjunct) != 1 { bad += 1 }
    // octets invalides : un point de code isolé chacun
    let junk: string = repeat_hex("ff", 1048576)
    let gj: Vec<usize> = unicode::grapheme_boundaries(&junk)
    let wj: Vec<usize> = unicode::word_boundaries(&junk)
    if gj.len() != 1048577 || wj.len() != 1048577 { bad += 1 }
    if unicode::words(&junk).len() != 0 { bad += 1 }
    main_ok(failures, bad, 9, "entrées de 1 Mo : amas géants, drapeaux, octets invalides, mots")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    check_vectors(&mut failures)
    check_official(&mut failures)
    check_large(&mut failures)
    return finish(failures)
}
'''


def gen_seg(ucd):
    rows = []
    for kind, s, segs in SEG_VECTORS:
        rows.append("%s,%s,%s" % (kind, hx(s) or "", hx("|".join(segs))))
    src = HELPERS + SEG_MAIN
    return src.replace("@@GRAPHEME@@", nova_str(";".join(official_breaks(ucd, "GraphemeBreakTest.txt")))) \
        .replace("@@WORD@@", nova_str(";".join(official_breaks(ucd, "WordBreakTest.txt")))) \
        .replace("@@VECTORS@@", nova_str(";".join(rows)))


# ------------------------------------------------------------------- main --

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--ucd", default=os.path.join("ucd", "17.0.0"))
    ap.add_argument("--out", default="tests")
    ap.add_argument("only", nargs="*", help="noms (sans extension) des seuls tests à régénérer")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    fetch_official(args.ucd)
    jobs = [("unicode_utf8.nx", gen_utf8), ("unicode_proprietes.nx", gen_props), ("unicode_casse.nx", gen_case_test),
            ("unicode_normalisation.nx", lambda: gen_norm(args.ucd)), ("unicode_segmentation.nx", lambda: gen_seg(args.ucd))]
    for name, fn in jobs:
        if args.only and name[:-3] not in args.only:
            continue
        text_ = fn()
        with open(os.path.join(args.out, name), "w", encoding="utf-8") as f:
            f.write(text_)
        print(name, len(text_), "octets", file=sys.stderr)


if __name__ == "__main__":
    main()
