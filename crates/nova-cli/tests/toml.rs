//! `std::toml` (nova.md §23.41) : TOML 1.0, exemples officiels, fichiers de configuration réalistes, cas invalides, aller-retour et entrées hostiles.

mod support;

const ANALYSE_ET_ECRITURE_TOML: &str = r####"
// Tests de `std::toml` : exemples de la spécification TOML 1.0.0, configurations
// réelles, cas invalides, aller-retour et bornes.
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;
use std::toml;
use std::toml::Toml;

// Dans les textes de test, `§` représente un guillemet `"` (évite `\"` partout).
// `push_str` à croissance géométrique (celui de la std réalloue au plus juste : quadratique
// sous un détecteur d'erreurs mémoire).
fn add(out: &mut StringBuilder, value: &str) {
    let need: usize = out.bytes.len + mem.str_len(value)
    if need > out.bytes.cap {
        let mut grown: usize = out.bytes.cap * 2
        if grown < need {
            grown = need
        }
        out.bytes.reserve(grown)
    }
    out.push_str(value)
}

fn q(source: &str) -> string {
    let parts: Vec<string> = text::split(source, "§")
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < parts.len() {
        if i > 0 {
            out.push_byte(34)
        }
        add(&mut out, parts.get(i))
        i += 1
    }
    return out.to_string()
}

fn repeat(piece: &str, times: usize) -> string {
    let mut out = StringBuilder::with_capacity(times * mem.str_len(piece))
    let mut i: usize = 0
    while i < times {
        add(&mut out, piece)
        i += 1
    }
    return out.to_string()
}

// Le document, ou une table vide après avoir affiché l'erreur.
fn must(input: &str) -> Toml {
    let source: string = q(input)
    match toml::parse(&source) {
        Ok(doc) => { return doc },
        Err(e) => {
            print("  erreur :", e.describe())
            return Toml::table()
        },
    }
    return Toml::table()
}

fn accepts(input: &str) -> bool {
    let source: string = q(input)
    match toml::parse(&source) {
        Ok(doc) => { return true },
        Err(e) => {
            print("  erreur :", e.describe())
            return false
        },
    }
    return false
}

// Vrai si l'analyse échoue avec un message contenant `part`.
fn rejects(input: &str, part: &str) -> bool {
    let source: string = q(input)
    match toml::parse(&source) {
        Ok(doc) => {
            print("  accepté :", doc.to_string())
            return false
        },
        Err(e) => {
            if text::contains(&e.message, part) {
                return true
            }
            print("  erreur :", e.describe())
            return false
        },
    }
    return false
}

fn rejects_at(input: &str, part: &str, line: usize, column: usize) -> bool {
    let source: string = q(input)
    match toml::parse(&source) {
        Ok(doc) => {
            print("  accepté :", doc.to_string())
            return false
        },
        Err(e) => {
            if e.line == line && e.column == column && text::contains(&e.message, part) {
                return true
            }
            print("  erreur :", e.describe())
            return false
        },
    }
    return false
}

fn str_is(doc: &Toml, path: &str, want: &str) -> bool {
    match doc.get_str(path) {
        Some(value) => {
            if value == want {
                return true
            }
            print("  ", path, "=", value)
            return false
        },
        None => {
            print("  absent :", path)
            return false
        },
    }
    return false
}

// Le texte `source` donne `path = want`.
fn has_str(source: &str, path: &str, want: &str) -> bool {
    let doc: Toml = must(source)
    return str_is(&doc, path, want)
}

fn int_is(doc: &Toml, path: &str, want: i64) -> bool {
    match doc.get_i64(path) {
        Some(value) => {
            if value == want {
                return true
            }
            print("  ", path, "=", value)
            return false
        },
        None => {
            print("  absent :", path)
            return false
        },
    }
    return false
}

fn float_is(doc: &Toml, path: &str, want: f64) -> bool {
    match doc.get(path) {
        Some(value) => {
            match value {
                Float(f) => { return *f == want },
                _ => { return false },
            }
        },
        None => { return false },
    }
    return false
}

fn bool_is(doc: &Toml, path: &str, want: bool) -> bool {
    match doc.get_bool(path) {
        Some(value) => { return value == want },
        None => { return false },
    }
    return false
}

fn dt_is(doc: &Toml, path: &str, want: &str) -> bool {
    match doc.get(path) {
        Some(value) => {
            match value.as_datetime() {
                Some(d) => {
                    if d == want {
                        return true
                    }
                    print("  ", path, "=", d)
                    return false
                },
                None => { return false },
            }
        },
        None => { return false },
    }
    return false
}

fn len_is(doc: &Toml, path: &str, want: usize) -> bool {
    match doc.get(path) {
        Some(value) => { return value.len() == want },
        None => { return false },
    }
    return false
}

// L'analyse, l'écriture et une seconde analyse donnent des arbres égaux, et
// l'écriture du second arbre est celle du premier.
fn round_trips(input: &str) -> bool {
    let source: string = q(input)
    match toml::parse(&source) {
        Ok(first) => {
            let written: string = first.to_string()
            match toml::parse(&written) {
                Ok(second) => {
                    if !first.equals(&second) {
                        print("  écrit :", written)
                        return false
                    }
                    if second.to_string() != written {
                        print("  réécrit :", second.to_string())
                        return false
                    }
                    return true
                },
                Err(e) => {
                    print("  relecture :", e.describe())
                    print("  écrit :", written)
                    return false
                },
            }
        },
        Err(e) => {
            print("  erreur :", e.describe())
            return false
        },
    }
    return false
}

// Les deux textes donnent des arbres égaux.
fn trees_equal(a: &str, b: &str) -> bool {
    let left: Toml = must(a)
    let right: Toml = must(b)
    return left.equals(&right)
}

// Le texte `source`, relu puis réécrit, donne exactement `expected`.
fn writes(source: &str, expected: &str) -> bool {
    let doc: Toml = must(source)
    let written: string = doc.to_string()
    if written == expected {
        return true
    }
    print("  écrit :", written)
    return false
}

fn same_tree(a: &str, b: &str) -> bool {
    let left: Toml = must(a)
    let right: Toml = must(b)
    return left.equals(&right) && left.len() > 0
}

// ----- exemples de la spécification -----

fn exemple(failures: &mut i64) {
    let source: string = q("# This is a TOML document\n\ntitle = §TOML Example§\n\n[owner]\nname = §Tom Preston-Werner§\ndob = 1979-05-27T07:32:00-08:00\n\n[database]\nenabled = true\nports = [ 8000, 8001, 8002 ]\ndata = [ [§delta§, §phi§], [3.14] ]\ntemp_targets = { cpu = 79.5, case = 72.0 }\n\n[servers]\n\n[servers.alpha]\nip = §10.0.0.1§\nrole = §frontend§\n\n[servers.beta]\nip = §10.0.0.2§\nrole = §backend§\n")
    let doc: Toml = must(&source)
    check(failures, str_is(&doc, "title", "TOML Example"), "exemple : titre")
    check(failures, str_is(&doc, "owner.name", "Tom Preston-Werner"), "exemple : owner.name")
    check(failures, dt_is(&doc, "owner.dob", "1979-05-27T07:32:00-08:00"), "exemple : dob")
    check(failures, bool_is(&doc, "database.enabled", true), "exemple : booléen")
    check(failures, int_is(&doc, "database.ports.2", 8002), "exemple : tableau d'entiers")
    check(failures, str_is(&doc, "database.data.0.1", "phi"), "exemple : tableaux imbriqués")
    check(failures, float_is(&doc, "database.data.1.0", 3.14), "exemple : flottant imbriqué")
    check(failures, float_is(&doc, "database.temp_targets.cpu", 79.5), "exemple : table en ligne")
    check(failures, float_is(&doc, "database.temp_targets.case", 72.0), "exemple : 72.0 est un flottant")
    check(failures, str_is(&doc, "servers.alpha.ip", "10.0.0.1"), "exemple : servers.alpha")
    check(failures, str_is(&doc, "servers.beta.role", "backend"), "exemple : servers.beta")
    check(failures, doc.len() == 4, "exemple : quatre clés à la racine")
    check(failures, doc.key_at(0).unwrap() == "title" && doc.key_at(3).unwrap() == "servers", "exemple : ordre des clés conservé")
    check(failures, round_trips(&source), "exemple : aller-retour")
    check(failures, doc.get("servers.gamma").is_none() && doc.get("database.ports.3").is_none(), "exemple : chemins absents")
}

fn cles(failures: &mut i64) {
    let source: string = q("key = §value§\nbare_key = §value§\nbare-key = §value§\n1234 = §value§\n\n§127.0.0.1§ = §value§\n§character encoding§ = §value§\n§ʎǝʞ§ = §value§\n'key2' = §value§\n'quoted §value§' = §value§\n\n§§ = §blank§\n")
    let doc: Toml = must(&source)
    check(failures, str_is(&doc, "key", "value") && str_is(&doc, "bare_key", "value") && str_is(&doc, "bare-key", "value") && str_is(&doc, "1234", "value"), "clés nues")
    check(failures, doc.field("127.0.0.1").is_some() && doc.field("character encoding").is_some() && doc.field("ʎǝʞ").is_some(), "clés entre guillemets")
    check(failures, doc.field("key2").is_some() && doc.field("quoted \"value\"").is_some(), "clés littérales")
    check(failures, doc.field("").is_some(), "clé vide entre guillemets valide")
    check(failures, doc.get("127.0.0.1").is_none(), "get découpe aux points, field non")
    check(failures, round_trips(&source), "clés : aller-retour")

    let dotted: string = q("name = §Orange§\nphysical.color = §orange§\nphysical.shape = §round§\nsite.§google.com§ = true\n")
    let d: Toml = must(&dotted)
    check(failures, str_is(&d, "physical.color", "orange") && str_is(&d, "physical.shape", "round"), "clés pointées")
    check(failures, d.get("site").unwrap().field("google.com").unwrap().as_bool().unwrap(), "clé pointée avec un point quoté")

    let spaced: string = String.from("fruit.name = \"banana\"\nfruit. color = \"yellow\"\nfruit . flavor = \"banana\"\n")
    let s: Toml = must(&spaced)
    check(failures, str_is(&s, "fruit.name", "banana") && str_is(&s, "fruit.color", "yellow") && str_is(&s, "fruit.flavor", "banana"), "espaces autour des points")

    let tables: string = String.from("fruit.apple.smooth = true\nfruit.orange = 2\n")
    let t: Toml = must(&tables)
    check(failures, bool_is(&t, "fruit.apple.smooth", true), "clés pointées imbriquées")
    check(failures, same_tree("a.b = 1\na.c = 2\n", "[a]\nb = 1\nc = 2\n"), "clés pointées = table")
    check(failures, same_tree("[fruit]\napple.color = \"red\"\napple.taste.sweet = true\n[fruit.apple.texture]\nsmooth = true\n", "fruit = { apple = { color = \"red\", taste = { sweet = true }, texture = { smooth = true } } }\n"), "sous-table d'une table pointée")
    check(failures, rejects("[x]\n[x.y.z.w]\n[x]\n", "déjà définie"), "[x] après [x] explicite")
    check(failures, accepts("[x.y.z.w]\n[x]\n"), "[x.y.z.w] puis [x] autorisé")
    check(failures, accepts("[a.b]\nc = 1\n[a]\nd = 2\n"), "sous-table avant la table parente")
}

fn chaines(failures: &mut i64) {
    let basic: string = q("str = §I'm a string. \\§You can quote me\\§. Name\\tJos\\u00E9\\nLocation\\tSF.§\n")
    let doc: Toml = must(&basic)
    check(failures, str_is(&doc, "str", "I'm a string. \"You can quote me\". Name\tJosé\nLocation\tSF."), "chaîne basique et échappements")

    let multi: string = q("str1 = §§§\nRoses are red\nViolets are blue§§§\n")
    check(failures, has_str(&multi, "str1", "Roses are red\nViolets are blue"), "multiligne : premier saut de ligne ignoré")
    let crlf: string = q("str1 = §§§\r\nRoses are red\r\nViolets are blue§§§\r\n")
    check(failures, has_str(&crlf, "str1", "Roses are red\nViolets are blue"), "multiligne CRLF devient LF")

    let folded: string = q("str1 = §The quick brown fox jumps over the lazy dog.§\n\nstr2 = §§§\nThe quick brown \\\n\n\n  fox jumps over \\\n    the lazy dog.§§§\n\nstr3 = §§§\\\n       The quick brown \\\n       fox jumps over \\\n       the lazy dog.\\\n       §§§\n")
    let f: Toml = must(&folded)
    check(failures, str_is(&f, "str2", "The quick brown fox jumps over the lazy dog."), "multiligne : barre inverse de fin de ligne")
    check(failures, str_is(&f, "str3", "The quick brown fox jumps over the lazy dog."), "multiligne : barre inverse après le délimiteur")
    check(failures, has_str("s = §§§a \\   \n   b§§§\n", "s", "a b"), "barre inverse puis espaces puis saut de ligne")

    let quotes: string = q("str4 = §§§Here are two quotation marks: §§. Simple enough.§§§\nstr5 = §§§Here are three quotation marks: §§\\§.§§§\nstr6 = §§§Here are fifteen quotation marks: §§\\§§§\\§§§\\§§§\\§§§\\§.§§§\nstr7 = §§§§This,§ she said, §is just a pointless statement.§§§§\n")
    let g: Toml = must(&quotes)
    check(failures, str_is(&g, "str4", "Here are two quotation marks: \"\". Simple enough."), "multiligne : deux guillemets")
    check(failures, str_is(&g, "str5", "Here are three quotation marks: \"\"\"."), "multiligne : trois guillemets échappés")
    check(failures, str_is(&g, "str6", "Here are fifteen quotation marks: \"\"\"\"\"\"\"\"\"\"\"\"\"\"\"."), "multiligne : quinze guillemets")
    check(failures, str_is(&g, "str7", "\"This,\" she said, \"is just a pointless statement.\""), "multiligne : guillemets au bord")
    check(failures, rejects("s = §§§three: §§§.§§§\n", "attendu"), "trois guillemets non échappés")

    let literal: string = String.from("winpath  = 'C:\\Users\\nodejs\\templates'\nwinpath2 = '\\\\ServerX\\admin$\\system32\\'\nquoted   = 'Tom \"Dubs\" Preston-Werner'\nregex    = '<\\i\\c*\\s*>'\n")
    let l: Toml = must(&literal)
    check(failures, str_is(&l, "winpath", "C:\\Users\\nodejs\\templates"), "littérale : barres inverses")
    check(failures, str_is(&l, "winpath2", "\\\\ServerX\\admin$\\system32\\"), "littérale : se termine par une barre")
    check(failures, str_is(&l, "quoted", "Tom \"Dubs\" Preston-Werner"), "littérale : guillemets")
    check(failures, str_is(&l, "regex", "<\\i\\c*\\s*>"), "littérale : expression régulière")

    let ml: string = String.from("regex2 = '''I [dw]on't need \\d{2} apples'''\nlines  = '''\nThe first newline is\ntrimmed in raw strings.\n   All other whitespace\n   is preserved.\n'''\nquot15 = '''Here are fifteen quotation marks: \"\"\"\"\"\"\"\"\"\"\"\"\"\"\"'''\napos15 = \"Here are fifteen apostrophes: '''''''''''''''\"\nstr = ''''That,' she said, 'is still pointless.''''\n")
    let m: Toml = must(&ml)
    check(failures, str_is(&m, "regex2", "I [dw]on't need \\d{2} apples"), "multiligne littérale")
    check(failures, str_is(&m, "lines", "The first newline is\ntrimmed in raw strings.\n   All other whitespace\n   is preserved.\n"), "multiligne littérale : espaces conservés")
    check(failures, str_is(&m, "quot15", "Here are fifteen quotation marks: \"\"\"\"\"\"\"\"\"\"\"\"\"\"\""), "littérale multiligne : guillemets")
    check(failures, str_is(&m, "apos15", "Here are fifteen apostrophes: '''''''''''''''"), "apostrophes dans une basique")
    check(failures, str_is(&m, "str", "'That,' she said, 'is still pointless.'"), "multiligne littérale : apostrophes au bord")
    check(failures, rejects("a = '''fifteen: ''''''''''''''''''\n", "trop de guillemets"), "quinze apostrophes dans une littérale multiligne")

    let escapes: string = q("a = §\\b\\t\\n\\f\\r\\§\\\\§\nb = §\\u00e9\\u65E5\\U0001F600§\nc = §\\u0000§\nd = §tab\there§\n")
    let e: Toml = must(&escapes)
    let mut want = StringBuilder::new()
    want.push_byte(8)
    want.push_byte(9)
    want.push_byte(10)
    want.push_byte(12)
    want.push_byte(13)
    want.push_byte(34)
    want.push_byte(92)
    let want_text: string = want.to_string()
    check(failures, str_is(&e, "a", &want_text), "tous les échappements courts")
    check(failures, str_is(&e, "b", "é日😀"), "échappements \\u et \\U")
    let nul: string = e.get_str("c").unwrap()
    check(failures, mem.str_len(&nul) == 1 && text::byte_at(&nul, 0) == 0, "\\u0000 donne un octet nul")
    check(failures, str_is(&e, "d", "tab\there"), "tabulation brute dans une chaîne")
    check(failures, round_trips(&escapes), "échappements : aller-retour")

    // chaînes invalides
    check(failures, rejects("a = §abc\n", "non terminée"), "chaîne non terminée")
    check(failures, rejects("a = §abc\ndef§\n", "non terminée"), "saut de ligne dans une chaîne basique")
    check(failures, rejects("a = 'abc\n", "non terminée"), "littérale non terminée")
    check(failures, rejects("a = §§§abc\n", "non terminée"), "multiligne non terminée")
    check(failures, rejects("a = '''abc\n", "non terminée"), "multiligne littérale non terminée")
    check(failures, rejects("a = §\\x41§\n", "séquence d'échappement invalide"), "\\x refusé en 1.0")
    check(failures, rejects("a = §\\e§\n", "séquence d'échappement invalide"), "\\e refusé en 1.0")
    check(failures, rejects("a = §\\u12§\n", "échappement"), "\\u trop court")
    check(failures, rejects("a = §\\u12G4§\n", "échappement"), "\\u non hexadécimal")
    check(failures, rejects("a = §\\uD800§\n", "point de code"), "substitut isolé")
    check(failures, rejects("a = §\\U00110000§\n", "point de code"), "hors de Unicode")
    check(failures, rejects("a = §\\U0000DFFF§\n", "point de code"), "substitut bas")
    check(failures, rejects("a = §x\\ y§\n", "séquence d'échappement invalide"), "barre inverse puis espace dans une ligne")
    check(failures, rejects("a = §§§x\\ y§§§\n", "séquence d'échappement invalide"), "barre inverse puis espace dans une multiligne")
    check(failures, rejects("a = 'it''s'\n", "fin de ligne"), "deux littérales collées")
    check(failures, rejects("a = \"x\0y\"\n", "contrôle"), "octet nul brut dans une chaîne")
    check(failures, rejects("a = # x\0y\n", "valeur"), "commentaire à la place d'une valeur")
    check(failures, rejects("# x\0y\n", "contrôle"), "octet nul brut dans un commentaire")
    let mut del = StringBuilder::from("a = \"x")
    del.push_byte(127)
    add(&mut del, "y\"\n")
    let del_text: string = del.to_string()
    check(failures, rejects(&del_text, "contrôle"), "DEL brut dans une chaîne")
}

fn entiers(failures: &mut i64) {
    let source: string = String.from("int1 = +99\nint2 = 42\nint3 = 0\nint4 = -17\nint5 = 1_000\nint6 = 5_349_221\nint7 = 53_49_221\nint8 = 1_2_3_4_5\nhex1 = 0xDEADBEEF\nhex2 = 0xdeadbeef\nhex3 = 0xdead_beef\noct1 = 0o01234567\noct2 = 0o755\nbin1 = 0b11010110\nzero = -0\nplus = +0\nmax = 9223372036854775807\nmin = -9223372036854775808\nhexmax = 0x7FFFFFFFFFFFFFFF\nbinzero = 0b0000\nhexlead = 0x00ff\n")
    let doc: Toml = must(&source)
    check(failures, int_is(&doc, "int1", 99) && int_is(&doc, "int2", 42) && int_is(&doc, "int3", 0) && int_is(&doc, "int4", -17), "entiers décimaux")
    check(failures, int_is(&doc, "int5", 1000) && int_is(&doc, "int6", 5349221) && int_is(&doc, "int7", 5349221) && int_is(&doc, "int8", 12345), "entiers avec _")
    check(failures, int_is(&doc, "hex1", 3735928559) && int_is(&doc, "hex2", 3735928559) && int_is(&doc, "hex3", 3735928559), "hexadécimal")
    check(failures, int_is(&doc, "oct1", 342391) && int_is(&doc, "oct2", 493), "octal")
    check(failures, int_is(&doc, "bin1", 214), "binaire")
    check(failures, int_is(&doc, "zero", 0) && int_is(&doc, "plus", 0), "+0 et -0")
    let lowest: i64 = -9223372036854775807 - 1
    check(failures, int_is(&doc, "max", 9223372036854775807) && int_is(&doc, "min", lowest), "bornes de i64")
    check(failures, int_is(&doc, "hexmax", 9223372036854775807), "0x7FFF…")
    check(failures, int_is(&doc, "binzero", 0) && int_is(&doc, "hexlead", 255), "zéros de tête après le préfixe")
    check(failures, round_trips(&source), "entiers : aller-retour")

    check(failures, rejects("a = 9223372036854775808\n", "hors limites"), "i64::MAX + 1")
    check(failures, rejects("a = -9223372036854775809\n", "hors limites"), "i64::MIN - 1")
    check(failures, rejects("a = 0x8000000000000000\n", "hors limites"), "0x8000…")
    check(failures, rejects("a = 0xFFFFFFFFFFFFFFFFFF\n", "hors limites"), "hexadécimal trop long")
    check(failures, rejects("a = 0b1111111111111111111111111111111111111111111111111111111111111111\n", "hors limites"), "binaire de 64 bits")
    check(failures, rejects("a = 99999999999999999999999999999\n", "hors limites"), "décimal énorme")
    check(failures, rejects("a = 0123\n", "zéro non significatif"), "zéro de tête")
    check(failures, rejects("a = 00\n", "zéro non significatif"), "00")
    check(failures, rejects("a = +01\n", "zéro non significatif"), "+01")
    check(failures, rejects("a = 0_1\n", "zéro non significatif"), "0_1")
    check(failures, rejects("a = 1__0\n", "mal placé"), "1__0")
    check(failures, rejects("a = _1\n", "valeur invalide"), "_1 n'est pas un nombre")
    check(failures, rejects("a = 1_\n", "mal placé"), "1_")
    check(failures, rejects("a = +_1\n", "chiffre attendu"), "+_1")
    check(failures, rejects("a = 1_000_\n", "mal placé"), "1_000_")
    check(failures, rejects("a = +\n", "nombre invalide"), "signe seul")
    check(failures, rejects("a = -\n", "nombre invalide"), "moins seul")
    check(failures, rejects("a = +0x1\n", "valeur invalide"), "signe devant 0x")
    check(failures, rejects("a = 0x\n", "chiffre attendu"), "0x sans chiffre")
    check(failures, rejects("a = 0xg\n", "hors de la base"), "0xg")
    check(failures, rejects("a = 0b2\n", "hors de la base"), "0b2")
    check(failures, rejects("a = 0o8\n", "hors de la base"), "0o8")
    check(failures, rejects("a = 0x_1\n", "mal placé"), "0x_1")
    check(failures, rejects("a = 0x1_\n", "mal placé"), "0x1_")
    check(failures, rejects("a = 0X1\n", "valeur invalide"), "0X majuscule")
    check(failures, rejects("a = 1 2\n", "fin de ligne"), "deux nombres")
    check(failures, rejects("a = 12abc\n", "valeur invalide"), "12abc")
}

fn flottants(failures: &mut i64) {
    let source: string = String.from("flt1 = +1.0\nflt2 = 3.1415\nflt3 = -0.01\nflt4 = 5e+22\nflt5 = 1e06\nflt6 = -2E-2\nflt7 = 6.626e-34\nflt8 = 224_617.445_991_228\nzero = 0e0\nnegzero = -0.0\nbig = 1.7976931348623157e308\ntiny = 5e-324\nexpu = 1e1_0\nsp1 = inf\nsp2 = +inf\nsp3 = -inf\nsp4 = nan\nsp5 = +nan\nsp6 = -nan\n")
    let doc: Toml = must(&source)
    check(failures, float_is(&doc, "flt1", 1.0) && float_is(&doc, "flt2", 3.1415) && float_is(&doc, "flt3", -0.01), "flottants simples")
    check(failures, float_is(&doc, "flt4", 5.0e22) && float_is(&doc, "flt5", 1000000.0) && float_is(&doc, "flt6", -0.02), "exposants")
    check(failures, float_is(&doc, "flt7", 6.626e-34) && float_is(&doc, "flt8", 224617.445991228), "petits et groupés")
    check(failures, float_is(&doc, "zero", 0.0) && float_is(&doc, "big", 1.7976931348623157e308) && float_is(&doc, "tiny", 5e-324), "extrêmes")
    check(failures, float_is(&doc, "expu", 10000000000.0), "souligné dans l'exposant")
    check(failures, doc.get("flt1").unwrap().as_i64().is_none() && doc.get("flt1").unwrap().as_f64().is_some(), "un flottant n'est pas un entier")
    let inf: f64 = doc.get_f64("sp1").unwrap()
    let ninf: f64 = doc.get_f64("sp3").unwrap()
    check(failures, inf > 1.0e308 && doc.get_f64("sp2").unwrap() == inf && ninf < -1.0e308, "infinis")
    let nan: f64 = doc.get_f64("sp4").unwrap()
    check(failures, nan != nan && doc.get_f64("sp5").unwrap() != doc.get_f64("sp5").unwrap() && doc.get_f64("sp6").unwrap() != doc.get_f64("sp6").unwrap(), "nan")
    let written: string = doc.to_string()
    check(failures, text::contains(&written, "negzero = -0.0") && text::contains(&written, "sp1 = inf") && text::contains(&written, "sp3 = -inf") && text::contains(&written, "sp4 = nan"), "écriture des cas spéciaux")
    check(failures, text::contains(&written, "flt1 = 1.0") && text::contains(&written, "zero = 0.0"), "un flottant entier garde `.0`")
    check(failures, round_trips(&source), "flottants : aller-retour")

    check(failures, rejects("a = .7\n", "valeur invalide"), ".7")
    check(failures, rejects("a = 7.\n", "chiffre attendu"), "7.")
    check(failures, rejects("a = 3.e+20\n", "chiffre attendu"), "3.e+20")
    check(failures, rejects("a = 1e\n", "chiffre attendu"), "1e")
    check(failures, rejects("a = 1e+\n", "chiffre attendu"), "1e+")
    check(failures, rejects("a = 1.5e1.5\n", "valeur invalide"), "exposant décimal")
    check(failures, rejects("a = 03.14\n", "zéro non significatif"), "03.14")
    check(failures, rejects("a = 1_.5\n", "mal placé"), "1_.5")
    check(failures, rejects("a = 1._5\n", "chiffre attendu"), "1._5")
    check(failures, rejects("a = 1.5_\n", "mal placé"), "1.5_")
    check(failures, rejects("a = 1e400\n", "hors limites"), "dépassement d'exposant")
    check(failures, rejects("a = Inf\n", "valeur invalide"), "Inf majuscule")
    check(failures, rejects("a = NaN\n", "valeur invalide"), "NaN majuscule")
    check(failures, rejects("a = infinity\n", "valeur invalide"), "infinity")
    check(failures, rejects("a = +-1\n", "chiffre attendu"), "+-1")
    check(failures, rejects("a = 1..5\n", "chiffre attendu"), "1..5")
    check(failures, rejects("a = 1.5.5\n", "valeur invalide"), "1.5.5")
}

fn booleens(failures: &mut i64) {
    let doc: Toml = must("bool1 = true\nbool2 = false\n")
    check(failures, bool_is(&doc, "bool1", true) && bool_is(&doc, "bool2", false), "booléens")
    check(failures, doc.get("bool1").unwrap().as_i64().is_none(), "un booléen n'est pas un entier")
    check(failures, rejects("a = True\n", "valeur invalide"), "True")
    check(failures, rejects("a = TRUE\n", "valeur invalide"), "TRUE")
    check(failures, rejects("a = tru\n", "valeur invalide"), "tru")
    check(failures, rejects("a = trueish\n", "valeur invalide"), "trueish")
    check(failures, rejects("a = true false\n", "fin de ligne"), "deux booléens")
}

fn dates(failures: &mut i64) {
    let source: string = String.from("odt1 = 1979-05-27T07:32:00Z\nodt2 = 1979-05-27T00:32:00-07:00\nodt3 = 1979-05-27T00:32:00.999999-07:00\nodt4 = 1979-05-27 07:32:00Z\nodt5 = 1979-05-27t07:32:00z\nldt1 = 1979-05-27T07:32:00\nldt2 = 1979-05-27T00:32:00.999999\nldt3 = 1979-05-27 07:32:00\nld1 = 1979-05-27\nlt1 = 07:32:00\nlt2 = 00:32:00.999999\nleap = 2024-02-29\nsecond60 = 1990-12-31T23:59:60Z\nplus = 2000-01-01T00:00:00+05:30\n")
    let doc: Toml = must(&source)
    check(failures, dt_is(&doc, "odt1", "1979-05-27T07:32:00Z") && dt_is(&doc, "odt2", "1979-05-27T00:32:00-07:00") && dt_is(&doc, "odt3", "1979-05-27T00:32:00.999999-07:00"), "dates avec décalage")
    check(failures, dt_is(&doc, "odt4", "1979-05-27 07:32:00Z") && dt_is(&doc, "odt5", "1979-05-27t07:32:00z"), "séparateur espace, t et z minuscules")
    check(failures, dt_is(&doc, "ldt1", "1979-05-27T07:32:00") && dt_is(&doc, "ldt3", "1979-05-27 07:32:00"), "date-heure locale")
    check(failures, dt_is(&doc, "ld1", "1979-05-27") && dt_is(&doc, "leap", "2024-02-29"), "date locale")
    check(failures, dt_is(&doc, "lt1", "07:32:00") && dt_is(&doc, "lt2", "00:32:00.999999"), "heure locale")
    check(failures, dt_is(&doc, "second60", "1990-12-31T23:59:60Z"), "seconde intercalaire")
    check(failures, doc.get("odt1").unwrap().datetime_kind().unwrap() == "offset-date-time", "forme : décalage")
    check(failures, doc.get("ldt1").unwrap().datetime_kind().unwrap() == "local-date-time", "forme : date-heure locale")
    check(failures, doc.get("ld1").unwrap().datetime_kind().unwrap() == "local-date", "forme : date locale")
    check(failures, doc.get("lt1").unwrap().datetime_kind().unwrap() == "local-time", "forme : heure locale")
    check(failures, doc.get("odt1").unwrap().as_str().is_none() && doc.get("ld1").unwrap().as_i64().is_none(), "une date n'est ni chaîne ni entier")
    let three: Toml = Toml::Int(3)
    check(failures, three.datetime_kind().is_none() && three.as_unix_seconds().is_none(), "datetime_kind : autres valeurs")
    check(failures, doc.get("odt1").unwrap().as_unix_seconds().unwrap() == 296638320, "unix : 1979-05-27T07:32:00Z")
    check(failures, doc.get("odt2").unwrap().as_unix_seconds().unwrap() == 296638320, "unix : même instant avec -07:00")
    check(failures, doc.get("odt3").unwrap().as_unix_seconds().unwrap() == 296638320, "unix : fraction ignorée")
    check(failures, doc.get("plus").unwrap().as_unix_seconds().unwrap() == 946684800 - 19800, "unix : +05:30")
    check(failures, doc.get("ldt1").unwrap().as_unix_seconds().is_none() && doc.get("ld1").unwrap().as_unix_seconds().is_none(), "unix : pas pour les dates locales")
    let epoch: Toml = must("t = 1970-01-01T00:00:00Z\nneg = 1969-12-31T23:59:59Z\n")
    check(failures, epoch.get("t").unwrap().as_unix_seconds().unwrap() == 0 && epoch.get("neg").unwrap().as_unix_seconds().unwrap() == -1, "unix : époque")
    check(failures, round_trips(&source), "dates : aller-retour")
    let in_array: Toml = must("d = [1979-05-27, 07:32:00, 1979-05-27 07:32:00Z]\n")
    check(failures, len_is(&in_array, "d", 3), "dates dans un tableau")

    check(failures, rejects("a = 1979-13-01\n", "date-heure invalide"), "mois 13")
    check(failures, rejects("a = 1979-00-10\n", "date-heure invalide"), "mois 0")
    check(failures, rejects("a = 1979-04-31\n", "date-heure invalide"), "31 avril")
    check(failures, rejects("a = 1979-02-29\n", "date-heure invalide"), "29 février non bissextile")
    check(failures, rejects("a = 1900-02-29\n", "date-heure invalide"), "29 février 1900")
    check(failures, rejects("a = 1979-05-00\n", "date-heure invalide"), "jour 0")
    check(failures, rejects("a = 1979-05-27T24:00:00Z\n", "date-heure invalide"), "heure 24")
    check(failures, rejects("a = 1979-05-27T07:60:00Z\n", "date-heure invalide"), "minute 60")
    check(failures, rejects("a = 1979-05-27T07:32:61Z\n", "date-heure invalide"), "seconde 61")
    check(failures, rejects("a = 1979-05-27T07:32Z\n", "date-heure invalide"), "secondes absentes (1.1)")
    check(failures, rejects("a = 07:32\n", "date-heure invalide"), "heure sans secondes")
    check(failures, rejects("a = 1979-05-27T07:32:00+24:00\n", "date-heure invalide"), "décalage 24 h")
    check(failures, rejects("a = 1979-05-27T07:32:00+01:60\n", "date-heure invalide"), "décalage 60 min")
    check(failures, rejects("a = 1979-05-27T07:32:00+0100\n", "date-heure invalide"), "décalage sans deux-points")
    check(failures, rejects("a = 1979-05-27T07:32:00.Z\n", "date-heure invalide"), "fraction vide")
    check(failures, rejects("a = 1979-05-27T\n", "date-heure invalide"), "T sans heure")
    check(failures, rejects("a = 1979-05-27X07:32:00\n", "date-heure invalide"), "séparateur X")
    check(failures, rejects("a = 79-05-27\n", "valeur invalide"), "année sur deux chiffres")
    check(failures, rejects("a = 1979-5-27\n", "date-heure invalide"), "mois sur un chiffre")
    check(failures, accepts("a = 1979-05-27 \n"), "date suivie d'une espace en fin de ligne")
    check(failures, accepts("a = 1979-05-27 # commentaire\n"), "date suivie d'un commentaire")
    check(failures, rejects("a = 1979-05-27 07:32\n", "date-heure invalide"), "date, espace puis heure invalide")
}

fn tableaux(failures: &mut i64) {
    let source: string = String.from("integers = [ 1, 2, 3 ]\ncolors = [ \"red\", \"yellow\", \"green\" ]\nnested_arrays_of_ints = [ [ 1, 2 ], [3, 4, 5] ]\nnested_mixed_array = [ [ 1, 2 ], [\"a\", \"b\", \"c\"] ]\nstring_array = [ \"all\", 'strings', \"\"\"are the same\"\"\", '''type''' ]\nnumbers = [ 0.1, 0.2, 0.5, 1, 2, 5 ]\ncontributors = [\n  \"Foo Bar <foo@example.com>\",\n  { name = \"Baz Qux\", email = \"bazqux@example.com\", url = \"https://example.com/bazqux\" }\n]\nintegers2 = [\n  1, 2, 3\n]\nintegers3 = [\n  1,\n  2, # this is ok\n]\nempty = []\nspaced = [   ]\ncommented = [ # début\n  1, # un\n  # seul\n  2 ]\ntrailing = [1,]\nmixed = [1, \"a\", true, 1979-05-27, [1], { a = 1 }]\n")
    let doc: Toml = must(&source)
    check(failures, len_is(&doc, "integers", 3) && int_is(&doc, "integers.1", 2), "tableau d'entiers")
    check(failures, str_is(&doc, "colors.2", "green"), "tableau de chaînes")
    check(failures, int_is(&doc, "nested_arrays_of_ints.1.2", 5), "tableaux imbriqués")
    check(failures, str_is(&doc, "nested_mixed_array.1.2", "c") && int_is(&doc, "nested_mixed_array.0.0", 1), "tableaux imbriqués de types différents")
    check(failures, len_is(&doc, "string_array", 4) && str_is(&doc, "string_array.2", "are the same") && str_is(&doc, "string_array.3", "type"), "quatre sortes de chaînes")
    check(failures, len_is(&doc, "numbers", 6) && float_is(&doc, "numbers.0", 0.1) && int_is(&doc, "numbers.3", 1), "entiers et flottants mélangés")
    check(failures, str_is(&doc, "contributors.0", "Foo Bar <foo@example.com>") && str_is(&doc, "contributors.1.name", "Baz Qux"), "chaîne et table en ligne mélangées")
    check(failures, len_is(&doc, "integers2", 3) && len_is(&doc, "integers3", 2), "tableaux sur plusieurs lignes")
    check(failures, len_is(&doc, "empty", 0) && len_is(&doc, "spaced", 0) && doc.get("empty").unwrap().is_array(), "tableaux vides")
    check(failures, len_is(&doc, "commented", 2) && len_is(&doc, "trailing", 1), "commentaires et virgule finale")
    check(failures, len_is(&doc, "mixed", 6) && doc.get("mixed.5.a").unwrap().as_i64().unwrap() == 1, "types variés dans un tableau")
    check(failures, doc.at(0).is_some() && doc.at(99).is_none(), "at sur une table")
    check(failures, round_trips(&source), "tableaux : aller-retour")

    check(failures, rejects("a = [1,,2]\n", "valeur invalide"), "deux virgules")
    check(failures, rejects("a = [,]\n", "valeur invalide"), "virgule seule")
    check(failures, rejects("a = [1 2]\n", "`,` ou `]`"), "sans virgule")
    check(failures, rejects("a = [1, 2\n", "non terminé"), "tableau non terminé")
    check(failures, rejects("a = [1, 2", "non terminé"), "tableau non terminé en fin de texte")
    check(failures, rejects("a = [\n", "non terminé"), "tableau ouvert")
    check(failures, rejects("a = [1, 2]]\n", "fin de ligne"), "crochet en trop")
    check(failures, rejects("a = [1, ]x\n", "fin de ligne"), "texte après le tableau")
    check(failures, rejects("a = [1 # x\n", "non terminé"), "commentaire dans un tableau non terminé")
}

fn tables(failures: &mut i64) {
    let source: string = String.from("[table-1]\nkey1 = \"some string\"\nkey2 = 123\n\n[table-2]\nkey1 = \"another string\"\nkey2 = 456\n\n[dog.\"tater.man\"]\ntype.name = \"pug\"\n\n[a.b.c]            # this is best practice\nx = 1\n[ d.e.f ]          # same as [d.e.f]\ny = 2\n[ g .  h  . i ]    # same as [g.h.i]\nz = 3\n[ j . \"ʞ\" . 'l' ]  # same as [j.\"ʞ\".'l']\nw = 4\n\n[x] # defining a super-table afterward is ok\n[x.y.z.w]\n")
    let doc: Toml = must(&source)
    check(failures, str_is(&doc, "table-1.key1", "some string") && int_is(&doc, "table-2.key2", 456), "tables simples")
    check(failures, doc.get("dog").unwrap().field("tater.man").unwrap().get("type.name").unwrap().as_str().unwrap() == "pug", "table avec un point quoté")
    check(failures, int_is(&doc, "a.b.c.x", 1) && int_is(&doc, "d.e.f.y", 2) && int_is(&doc, "g.h.i.z", 3), "tables pointées, espaces autour des points")
    check(failures, doc.get("j").unwrap().field("ʞ").unwrap().field("l").unwrap().get("w").unwrap().as_i64().unwrap() == 4, "clés entre guillemets dans un en-tête")
    check(failures, doc.get("x.y.z.w").unwrap().is_table() && doc.get("x.y.z.w").unwrap().len() == 0, "table vide")
    check(failures, round_trips(&source), "tables : aller-retour")
    check(failures, same_tree("[a.b]\nc = 1\n[a]\nd = 2\n", "[a]\nd = 2\n[a.b]\nc = 1\n"), "ordre des tables sans effet sur l'arbre")
    check(failures, same_tree("# commentaire\n[a] # fin\nb = 1 # un\n", "a.b = 1\n"), "commentaires sans effet")
    check(failures, same_tree("[a]\r\nb = 1\r\n", "[a]\nb = 1\n"), "fins de ligne CRLF")
    check(failures, accepts("\n\n  \n# rien\n"), "document sans valeur")
    check(failures, accepts(""), "document vide")
    check(failures, must("").len() == 0 && must("").is_table(), "document vide : table vide")
    check(failures, accepts("a = 1"), "dernière ligne sans saut de ligne")
    check(failures, accepts("[a]"), "en-tête sans saut de ligne")
    check(failures, accepts("a = 1 # sans saut de ligne"), "commentaire final")
    let bom: string = text_with_bom("a = 1\n")
    check(failures, accepts(&bom), "BOM de tête ignoré")

    // tables en ligne
    let inline: string = String.from("name = { first = \"Tom\", last = \"Preston-Werner\" }\npoint = { x = 1, y = 2 }\nanimal = { type.name = \"pug\" }\nempty = {}\nspaced = {   }\nnested = { a = { b = { c = 1 } }, d = [ { e = 1 }, { e = 2 } ] }\nwith.dots = { x.y = 1, x.z = 2 }\n")
    let i: Toml = must(&inline)
    check(failures, str_is(&i, "name.first", "Tom") && str_is(&i, "name.last", "Preston-Werner"), "table en ligne")
    check(failures, int_is(&i, "point.y", 2) && int_is(&i, "point.x", 1), "table en ligne : valeurs")
    check(failures, str_is(&i, "animal.type.name", "pug"), "table en ligne : clé pointée")
    check(failures, len_is(&i, "empty", 0) && len_is(&i, "spaced", 0), "tables en ligne vides")
    check(failures, int_is(&i, "nested.a.b.c", 1) && int_is(&i, "nested.d.1.e", 2), "tables en ligne imbriquées")
    check(failures, int_is(&i, "with.dots.x.z", 2), "clé pointée vers une table en ligne")
    check(failures, round_trips(&inline), "tables en ligne : aller-retour")
    check(failures, rejects("a = { b = 1,}\n", "virgule finale"), "virgule finale")
    check(failures, rejects("a = { b = 1\n", "non terminée"), "table en ligne non terminée")
    check(failures, rejects("a = { b = 1", "non terminée"), "table en ligne non terminée en fin de texte")
    check(failures, rejects("a = { b = 1 c = 2 }\n", "`,` ou `}`"), "sans virgule")
    check(failures, rejects("a = { b = 1,\n c = 2 }\n", "clé attendue"), "saut de ligne dans une table en ligne")
    check(failures, rejects("a = {\n b = 1 }\n", "clé attendue"), "saut de ligne après l'accolade")
    check(failures, rejects("a = { b = 1, b = 2 }\n", "dupliquée"), "clé dupliquée dans une table en ligne")
    check(failures, rejects("a = { b = 1, b.c = 2 }\n", "pas une table"), "valeur puis clé pointée")
    check(failures, rejects("a = { b.c = 1, b = 2 }\n", "dupliquée"), "clé pointée puis valeur")
    check(failures, rejects("a = { , }\n", "clé attendue"), "virgule seule")
    check(failures, rejects("a = { b = }\n", "valeur invalide"), "valeur absente")
    check(failures, rejects("a = { = 1 }\n", "clé attendue"), "clé absente")
    check(failures, rejects("a = { b = 1 }\n[a.c]\nd = 1\n", "déjà définie"), "une table en ligne ne s'étend pas par un en-tête")
    check(failures, rejects("a = { b = 1 }\na.c = 2\n", "pas une table"), "une table en ligne ne s'étend pas par une clé pointée")
    check(failures, rejects("a = { b = 1 }\n[a]\n", "déjà définie"), "une table en ligne ne se redéfinit pas")
    check(failures, rejects("a = { b = 1 }\n[[a]]\n", "déjà définie"), "une table en ligne n'est pas un tableau de tables")
}

fn text_with_bom(rest: &str) -> string {
    let mut out = StringBuilder::new()
    out.push_code_point(65279)
    add(&mut out, rest)
    return out.to_string()
}

fn bom_error() -> string {
    return text_with_bom("a = 1\nb = \n")
}

fn tableaux_de_tables(failures: &mut i64) {
    let source: string = String.from("[[products]]\nname = \"Hammer\"\nsku = 738594937\n\n[[products]]  # empty table within the array\n\n[[products]]\nname = \"Nail\"\nsku = 284758393\n\ncolor = \"gray\"\n")
    let doc: Toml = must(&source)
    check(failures, len_is(&doc, "products", 3), "trois produits")
    check(failures, str_is(&doc, "products.0.name", "Hammer") && int_is(&doc, "products.0.sku", 738594937), "premier produit")
    check(failures, doc.get("products.1").unwrap().is_table() && doc.get("products.1").unwrap().len() == 0, "table vide dans le tableau")
    check(failures, str_is(&doc, "products.2.color", "gray"), "troisième produit")
    check(failures, round_trips(&source), "tableau de tables : aller-retour")
    let written: string = doc.to_string()
    check(failures, text::contains(&written, "[[products]]") && !text::contains(&written, "products = ["), "écrit en `[[products]]`")

    let nested: string = String.from("[[fruits]]\nname = \"apple\"\n\n[fruits.physical]  # subtable\ncolor = \"red\"\nshape = \"round\"\n\n[[fruits.varieties]]  # nested array of tables\nname = \"red delicious\"\n\n[[fruits.varieties]]\nname = \"granny smith\"\n\n\n[[fruits]]\nname = \"banana\"\n\n[[fruits.varieties]]\nname = \"plantain\"\n")
    let n: Toml = must(&nested)
    check(failures, len_is(&n, "fruits", 2), "deux fruits")
    check(failures, str_is(&n, "fruits.0.physical.color", "red") && len_is(&n, "fruits.0.varieties", 2), "sous-table et sous-tableau du premier")
    check(failures, str_is(&n, "fruits.0.varieties.1.name", "granny smith"), "deuxième variété")
    check(failures, str_is(&n, "fruits.1.name", "banana") && len_is(&n, "fruits.1.varieties", 1) && n.get("fruits.1.physical").is_none(), "le deuxième fruit n'a pas la sous-table du premier")
    check(failures, round_trips(&nested), "tableaux de tables imbriqués : aller-retour")
    check(failures, same_tree("points = [ { x = 1, y = 2, z = 3 }, { x = 7, y = 8, z = 9 }, { x = 2, y = 4, z = 8 } ]\n", "[[points]]\nx = 1\ny = 2\nz = 3\n[[points]]\nx = 7\ny = 8\nz = 9\n[[points]]\nx = 2\ny = 4\nz = 8\n"), "tableau de tables en ligne = `[[…]]`")

    // cas invalides de la spécification
    check(failures, rejects("[fruit.physical]\ncolor = \"red\"\n\n[[fruit]]\nname = \"apple\"\n", "déjà défini comme table"), "tableau de tables sur une table existante")
    check(failures, rejects("fruits = []\n\n[[fruits]]\n", "déjà définie avec une valeur"), "ajout à un tableau statique")
    check(failures, rejects("fruits = []\n\n[fruits.physical]\n", "déjà définie avec une valeur"), "sous-table d'un tableau statique")
    check(failures, rejects("[[fruits]]\nname = \"a\"\n\n[fruits]\nx = 1\n", "déjà défini comme tableau de tables"), "table sur un tableau de tables")
    check(failures, rejects("[[fruits]]\n[[fruits.varieties]]\n[fruits.varieties]\n", "déjà défini comme tableau de tables"), "table sur un sous-tableau de tables")
    check(failures, rejects("a = 1\n[[a]]\n", "déjà définie avec une valeur"), "tableau de tables sur une valeur")
    check(failures, rejects("[[a]]\nb = 1\n[[a]]\nb = 2\nb = 3\n", "dupliquée"), "clé dupliquée dans le second élément")
    check(failures, accepts("[[a]]\nb = 1\n[[a]]\nb = 2\n"), "la même clé dans deux éléments")
    check(failures, accepts("[[a]]\n[a.b]\nc = 1\n[[a]]\n[a.b]\nc = 2\n"), "la même sous-table dans deux éléments")
    check(failures, rejects("[[a]]\n[a.b]\n[a.b]\n", "déjà définie"), "sous-table redéfinie dans un élément")
    check(failures, rejects("[[]]\n", "clé attendue"), "[[]]")
    check(failures, rejects("[[a]\n", "`]]` attendu"), "[[a]")
    check(failures, rejects("[a]]\n", "fin de ligne"), "[a]]")
    check(failures, rejects("[ [a]]\n", "clé attendue"), "[ [a]]")
    check(failures, rejects("[[a] ]\n", "`]]` attendu"), "[[a] ]")
}

fn structure_invalide(failures: &mut i64) {
    check(failures, rejects("name = \"Tom\"\nname = \"Pradyun\"\n", "clé dupliquée"), "clé dupliquée")
    check(failures, rejects("spelling = \"favorite\"\n\"spelling\" = \"favourite\"\n", "clé dupliquée"), "clé dupliquée, une fois quotée")
    check(failures, rejects("a = 1\na.b = 2\n", "pas une table"), "valeur puis clé pointée")
    check(failures, rejects("[a]\n[a]\n", "déjà définie"), "table définie deux fois")
    check(failures, rejects("[a]\nb = 1\n[a]\nc = 2\n", "déjà définie"), "table redéfinie avec des clés")
    check(failures, rejects("[a.b]\n[a]\n[a.b]\n", "déjà définie"), "sous-table redéfinie après la table")
    check(failures, rejects("a = 1\n[a]\n", "déjà définie avec une valeur"), "table sur une valeur")
    check(failures, rejects("[a]\nb = 1\n[a.b]\n", "déjà définie avec une valeur"), "sous-table sur une valeur")
    check(failures, rejects("[a]\nb = 1\n[a.b.c]\n", "déjà définie avec une valeur"), "chemin à travers une valeur")
    check(failures, rejects("fruit.apple.color = \"red\"\nfruit.apple = 1\n", "dupliquée"), "valeur sur une table pointée")
    check(failures, rejects("fruit.apple = 1\nfruit.apple.color = \"red\"\n", "pas une table"), "table pointée sur une valeur")
    check(failures, rejects("fruit.apple.color = \"red\"\n[fruit.apple]\n", "déjà définie"), "en-tête sur une table définie par clés pointées")
    check(failures, rejects("fruit.apple.taste.sweet = true\n[fruit.apple.taste]\n", "déjà définie"), "en-tête sur une sous-table pointée")
    check(failures, accepts("[fruit]\napple.color = \"red\"\napple.taste.sweet = true\n[fruit.apple.texture]\nsmooth = true\n"), "sous-table d'une table pointée")
    check(failures, rejects("[fruit]\napple.color = \"red\"\n[fruit.apple]\n", "déjà définie"), "[fruit.apple] après des clés pointées")
    check(failures, rejects("[a.b.c]\nz = 9\n[a]\nb.c.t = 1\n", "déjà définie"), "clés pointées vers une table définie par en-tête (toml-test)")
    check(failures, rejects("[a.b.c.d]\nz = 9\n[a]\nb.c.d.k.t = 1\n", "déjà définie"), "clés pointées à travers une table d'en-tête (toml-test)")
    check(failures, accepts("[a.b.c]\n[a]\nb.x = 1\n"), "clé pointée à travers une table implicite")
    check(failures, rejects("[a.b.c]\n[a]\nb.x = 1\n[a.b]\n", "déjà définie"), "puis [a.b] est refusé")
    check(failures, rejects("[a]\nb.c = 1\n[a.b]\n", "déjà définie"), "en-tête sur une table pointée")
    check(failures, rejects("[a]\nb.c = 1\n[x]\n[a]\nd = 1\n", "déjà définie"), "section rouverte")
    check(failures, rejects("key = # INVALID\n", "valeur attendue"), "valeur absente")
    check(failures, rejects("key =\n", "valeur attendue"), "= puis rien")
    check(failures, rejects("key =", "valeur attendue"), "= en fin de texte")
    check(failures, rejects("first = \"Tom\" last = \"Preston-Werner\"\n", "fin de ligne"), "deux paires sur une ligne")
    check(failures, rejects("= \"no key name\"\n", "clé attendue"), "clé absente")
    check(failures, rejects("a\n", "`=` attendu"), "clé seule")
    check(failures, rejects("a b = 1\n", "`=` attendu"), "clé avec une espace")
    check(failures, rejects("a. = 1\n", "clé attendue"), "point final dans une clé")
    check(failures, rejects(".a = 1\n", "clé attendue"), "point initial")
    check(failures, rejects("a..b = 1\n", "clé attendue"), "deux points")
    check(failures, rejects("[]\n", "clé attendue"), "en-tête vide")
    check(failures, rejects("[a.]\n", "clé attendue"), "[a.]")
    check(failures, rejects("[.a]\n", "clé attendue"), "[.a]")
    check(failures, rejects("[a..b]\n", "clé attendue"), "[a..b]")
    check(failures, rejects("[a b]\n", "`]` attendu"), "[a b]")
    check(failures, rejects("[a\n", "`]` attendu"), "[a sans crochet")
    check(failures, rejects("[a] b = 1\n", "fin de ligne"), "paire après un en-tête")
    check(failures, rejects("é = 1\n", "clé attendue"), "clé nue non ASCII")
    check(failures, rejects("a-b.c d = 1\n", "`=` attendu"), "espace dans une clé pointée")
    check(failures, rejects("\"\"\"a\"\"\" = 1\n", "`=` attendu"), "clé multiligne")
    check(failures, rejects("a = 1\r\nb = 2\rc = 3\n", "retour chariot"), "retour chariot isolé")
    check(failures, rejects("a = 1 # x\ry\n", "retour chariot"), "retour chariot dans un commentaire")
    check(failures, rejects("a = 1\n$b = 2\n", "clé attendue"), "caractère inattendu")
    check(failures, rejects("a = @\n", "valeur invalide"), "valeur inattendue")
    check(failures, rejects("a = 1\n\tb = 2 c\n", "fin de ligne"), "reste de ligne")
    check(failures, accepts("a=1\n"), "sans espaces autour du =")
    check(failures, accepts("  a  =  1  \n\t[b]\t\n\tc\t=\t2\n"), "espaces et tabulations")
}

fn positions(failures: &mut i64) {
    check(failures, rejects_at("a = 1\nb = \n", "valeur attendue", 2, 5), "valeur attendue : ligne 2, colonne 5")
    check(failures, rejects_at("a = 1\nb = 2\na = 3\n", "dupliquée", 3, 1), "clé dupliquée : début de la clé")
    check(failures, rejects_at("a = 1\n  x.y = 2\n  x.y = 3\n", "dupliquée", 3, 3), "clé dupliquée indentée")
    check(failures, rejects_at("[a]\n[b]\n[a]\n", "déjà définie", 3, 1), "en-tête redéfini : début de l'en-tête")
    check(failures, rejects_at("a = \"abc\n", "non terminée", 1, 5), "chaîne non terminée : guillemet ouvrant")
    check(failures, rejects_at("x = 1\ny = \"\"\"abc\n\ndef\n", "non terminée", 2, 5), "multiligne non terminée : délimiteur ouvrant")
    check(failures, rejects_at("a = [1,\n2,\n", "non terminé", 1, 5), "tableau non terminé : crochet ouvrant")
    check(failures, rejects_at("a = 1\nb = 2 3\n", "fin de ligne", 2, 7), "reste de ligne")
    check(failures, rejects_at("a = 12x\n", "valeur invalide", 1, 5), "début du mot invalide")
    check(failures, rejects_at("é = 1\n", "clé attendue", 1, 1), "caractère non ASCII en début de clé")
    check(failures, rejects_at("a = \"é\" x\n", "fin de ligne", 1, 9), "colonne en caractères après un accent")
    check(failures, rejects_at("a = \"日本語\"\nb = 2 x\n", "fin de ligne", 2, 7), "ligne 2 après du texte multioctet")
    check(failures, rejects_at("a = \"\\q\"\n", "échappement", 1, 6), "échappement invalide : position de la barre inverse")
    check(failures, rejects_at("a = 1\r\nb = \r\n", "valeur attendue", 2, 5), "CRLF : une seule ligne par fin de ligne")
    let bom: string = bom_error()
    check(failures, rejects_at(&bom, "valeur attendue", 2, 5), "BOM : colonnes comptées après lui")
    let mut bad = StringBuilder::from("a = \"ok\"\nb = \"")
    bad.push_byte(255)
    add(&mut bad, "\"\n")
    let bad_text: string = bad.to_string()
    check(failures, rejects_at(&bad_text, "UTF-8 invalide", 2, 6), "UTF-8 invalide : position")
    match toml::parse("a = 1\nb = \n") {
        Ok(doc) => { check(failures, false, "describe") },
        Err(e) => { check(failures, e.describe() == "valeur attendue (ligne 2, colonne 5)", "describe") },
    }
}

fn cargo_toml() -> string {
    return String.from("[package]\nname = \"nova\"\nversion = \"0.1.0\"\nedition = \"2021\"\nauthors = [\"Awa Diop <awa@example.com>\", \"Kofi Mensah <kofi@example.com>\"]\ndescription = \"Compilateur expérimental\"\nlicense = \"MIT OR Apache-2.0\"\nrepository = \"https://github.com/example/nova\"\nkeywords = [\"compiler\", \"llvm\"]\nrust-version = \"1.75\"\n\n[workspace]\nmembers = [\"crates/*\"]\nresolver = \"2\"\n\n[dependencies]\nserde = { version = \"1.0\", features = [\"derive\"] }\ntokio = { version = \"1\", features = [\"full\"], optional = true }\nclap = \"4.4\"\nregex = { git = \"https://github.com/rust-lang/regex\", branch = \"master\" }\n\n[dependencies.log]\nversion = \"0.4\"\ndefault-features = false\n\n[dev-dependencies]\ncriterion = \"0.5\"\n\n[target.'cfg(windows)'.dependencies]\nwinapi = \"0.3\"\n\n[target.x86_64-unknown-linux-gnu]\nlinker = \"clang\"\n\n[features]\ndefault = [\"std\"]\nstd = []\nfull = [\"std\", \"dep:tokio\"]\n\n[profile.release]\nopt-level = 3\nlto = true\ncodegen-units = 1\npanic = \"abort\"\nstrip = true\n\n[[bin]]\nname = \"nova\"\npath = \"src/main.rs\"\n\n[[bin]]\nname = \"novalsp\"\npath = \"src/lsp.rs\"\nrequired-features = [\"full\"]\n\n[[bench]]\nname = \"speed\"\nharness = false\n\n[lints.rust]\nunsafe_code = \"forbid\"\n")
}

fn pyproject_toml() -> string {
    return String.from("[build-system]\nrequires = [\"setuptools>=61.0\", \"wheel\"]\nbuild-backend = \"setuptools.build_meta\"\n\n[project]\nname = \"exemple-paquet\"\nversion = \"1.2.3\"\ndescription = \"Un paquet d'exemple\"\nreadme = \"README.md\"\nrequires-python = \">=3.9\"\nlicense = { text = \"MIT\" }\nauthors = [\n    { name = \"Awa Diop\", email = \"awa@example.com\" },\n    { name = \"Kofi Mensah\" },\n]\nclassifiers = [\n    \"Programming Language :: Python :: 3\",\n    \"License :: OSI Approved :: MIT License\",  # trailing comma\n]\ndependencies = [\n    \"requests>=2.28\",\n    'numpy; python_version >= \"3.9\"',\n]\n\n[project.optional-dependencies]\ndev = [\"pytest>=7\", \"black\", \"mypy\"]\ndocs = [\"sphinx\"]\n\n[project.urls]\nHomepage = \"https://example.com\"\n\"Bug Tracker\" = \"https://example.com/issues\"\n\n[project.scripts]\nexemple = \"exemple.cli:main\"\n\n[tool.setuptools.packages.find]\nwhere = [\"src\"]\n\n[tool.black]\nline-length = 88\ntarget-version = [\"py39\", \"py310\"]\ninclude = '\\.pyi?$'\nexclude = '''\n/(\n    \\.git\n  | \\.venv\n  | build\n)/\n'''\n\n[tool.pytest.ini_options]\nminversion = \"7.0\"\naddopts = \"-ra -q\"\ntestpaths = [\"tests\"]\n\n[tool.mypy]\nstrict = true\npython_version = \"3.9\"\n\n[[tool.mypy.overrides]]\nmodule = [\"numpy.*\"]\nignore_missing_imports = true\n")
}

fn configurations(failures: &mut i64) {
    let cargo: string = cargo_toml()
    let c: Toml = must(&cargo)
    check(failures, str_is(&c, "package.name", "nova") && str_is(&c, "package.edition", "2021") && str_is(&c, "package.description", "Compilateur expérimental"), "Cargo.toml : package")
    check(failures, str_is(&c, "package.authors.1", "Kofi Mensah <kofi@example.com>") && len_is(&c, "package.keywords", 2), "Cargo.toml : tableaux de chaînes")
    check(failures, str_is(&c, "dependencies.serde.version", "1.0") && str_is(&c, "dependencies.serde.features.0", "derive"), "Cargo.toml : dépendance en table en ligne")
    check(failures, bool_is(&c, "dependencies.tokio.optional", true) && str_is(&c, "dependencies.clap", "4.4"), "Cargo.toml : dépendances")
    check(failures, str_is(&c, "dependencies.log.version", "0.4") && bool_is(&c, "dependencies.log.default-features", false), "Cargo.toml : [dependencies.log]")
    check(failures, c.get("dependencies").unwrap().len() == 5, "Cargo.toml : cinq dépendances")
    check(failures, c.get("target").unwrap().field("cfg(windows)").unwrap().get("dependencies.winapi").unwrap().as_str().unwrap() == "0.3", "Cargo.toml : [target.'cfg(windows)'.dependencies]")
    check(failures, str_is(&c, "target.x86_64-unknown-linux-gnu.linker", "clang"), "Cargo.toml : cible avec des tirets")
    check(failures, len_is(&c, "features.std", 0) && str_is(&c, "features.full.1", "dep:tokio"), "Cargo.toml : features")
    check(failures, int_is(&c, "profile.release.opt-level", 3) && bool_is(&c, "profile.release.lto", true) && str_is(&c, "profile.release.panic", "abort"), "Cargo.toml : profil")
    check(failures, len_is(&c, "bin", 2) && str_is(&c, "bin.0.name", "nova") && str_is(&c, "bin.1.required-features.0", "full"), "Cargo.toml : [[bin]]")
    check(failures, bool_is(&c, "bench.0.harness", false) && str_is(&c, "lints.rust.unsafe_code", "forbid"), "Cargo.toml : [[bench]] et lints")
    check(failures, round_trips(&cargo), "Cargo.toml : aller-retour")
    let written: string = c.to_string()
    check(failures, text::contains(&written, "[[bin]]") && text::contains(&written, "[target.\"cfg(windows)\".dependencies]"), "Cargo.toml : réécriture")

    let py: string = pyproject_toml()
    let p: Toml = must(&py)
    check(failures, str_is(&p, "build-system.build-backend", "setuptools.build_meta") && str_is(&p, "build-system.requires.0", "setuptools>=61.0"), "pyproject.toml : build-system")
    check(failures, str_is(&p, "project.name", "exemple-paquet") && str_is(&p, "project.requires-python", ">=3.9") && str_is(&p, "project.license.text", "MIT"), "pyproject.toml : project")
    check(failures, len_is(&p, "project.authors", 2) && str_is(&p, "project.authors.0.email", "awa@example.com") && p.get("project.authors.1.email").is_none(), "pyproject.toml : auteurs")
    check(failures, len_is(&p, "project.classifiers", 2) && str_is(&p, "project.dependencies.1", "numpy; python_version >= \"3.9\""), "pyproject.toml : dépendances et littérale avec guillemets")
    check(failures, str_is(&p, "project.optional-dependencies.dev.2", "mypy") && str_is(&p, "project.urls.Bug Tracker", "") == false, "pyproject.toml : extras")
    check(failures, p.get("project.urls").unwrap().field("Bug Tracker").unwrap().as_str().unwrap() == "https://example.com/issues", "pyproject.toml : clé avec une espace")
    check(failures, str_is(&p, "project.scripts.exemple", "exemple.cli:main") && str_is(&p, "tool.setuptools.packages.find.where.0", "src"), "pyproject.toml : tables profondes")
    check(failures, int_is(&p, "tool.black.line-length", 88) && str_is(&p, "tool.black.include", "\\.pyi?$"), "pyproject.toml : littérale avec barre inverse")
    check(failures, str_is(&p, "tool.black.exclude", "/(\n    \\.git\n  | \\.venv\n  | build\n)/\n"), "pyproject.toml : multiligne littérale")
    check(failures, str_is(&p, "tool.pytest.ini_options.addopts", "-ra -q") && bool_is(&p, "tool.mypy.strict", true), "pyproject.toml : outils")
    check(failures, str_is(&p, "tool.mypy.overrides.0.module.0", "numpy.*") && bool_is(&p, "tool.mypy.overrides.0.ignore_missing_imports", true), "pyproject.toml : [[tool.mypy.overrides]]")
    check(failures, round_trips(&py), "pyproject.toml : aller-retour")
    // les deux textes, collés, ne partagent aucune table
    let both: string = String.from("a = 1\n")
    check(failures, accepts(&both), "texte minimal")
}

fn api_et_ecriture(failures: &mut i64) {
    let mut doc: Toml = Toml::table()
    doc.set("nom", Toml::text("nova"))
    doc.set("version", Toml::Int(2))
    doc.set("pi", Toml::Float(3.5))
    doc.set("actif", Toml::Bool(true))
    doc.set("depuis", Toml::Datetime(String.from("2026-12-30")))
    let mut tags: Toml = Toml::array()
    tags.push(Toml::text("a"))
    tags.push(Toml::Int(1))
    doc.set("tags", tags)
    let mut db: Toml = Toml::table()
    db.set("hote", Toml::text("localhost"))
    db.set("port", Toml::Int(5432))
    doc.set("db", db)
    let names: Vec<string> = doc.keys()
    check(failures, names.get(0) == "nom" && names.get(6) == "db", "construction : keys()")
    check(failures, doc.len() == 7 && doc.keys().len() == 7, "construction : clés dans l'ordre")
    check(failures, str_is(&doc, "db.hote", "localhost") && int_is(&doc, "tags.1", 1), "construction : accès")
    doc.set("version", Toml::Int(3))
    check(failures, int_is(&doc, "version", 3) && doc.len() == 7, "set remplace")
    let written: string = doc.to_string()
    check(failures, written == "nom = \"nova\"\nversion = 3\npi = 3.5\nactif = true\ndepuis = 2026-12-30\ntags = [\"a\", 1]\n\n[db]\nhote = \"localhost\"\nport = 5432\n", "écriture exacte d'un document construit")
    let back: Toml = must(&written)
    check(failures, back.equals(&doc), "relecture égale au document construit")
    check(failures, doc.get("db").unwrap().at(1).unwrap().as_i64().unwrap() == 5432 && doc.get("db").unwrap().key_at(0).unwrap() == "hote", "at et key_at sur une table")
    check(failures, doc.get("tags").unwrap().key_at(0).is_none() && doc.get("nom").unwrap().at(0).is_none() && doc.get("nom").unwrap().len() == 0, "at, key_at, len sur d'autres valeurs")
    check(failures, doc.get("nom").unwrap().keys().len() == 0 && doc.get("nom").unwrap().field("x").is_none(), "keys et field sur une chaîne")
    check(failures, doc.get("version").unwrap().as_f64().unwrap() == 3.0 && doc.get_f64("pi").unwrap() == 3.5 && doc.get_f64("nom").is_none(), "as_f64 : entier ou flottant")
    check(failures, doc.get_str("version").is_none() && doc.get_bool("version").is_none() && doc.get_i64("pi").is_none(), "accesseurs typés refusent les autres types")
    check(failures, doc.get("tags.-1").is_none() && doc.get("tags.x").is_none() && doc.get("tags.2").is_none() && doc.get("").is_none(), "chemins invalides")
    check(failures, doc.get("db.hote.x").is_none() && doc.get("nom.x").is_none(), "chemin à travers une valeur simple")

    // égalité
    check(failures, trees_equal("a = 1\nb = 2\n", "b = 2\na = 1\n"), "equals : l'ordre des clés ne compte pas")
    check(failures, !trees_equal("a = [1, 2]\n", "a = [2, 1]\n"), "equals : l'ordre d'un tableau compte")
    check(failures, !trees_equal("a = 1\n", "a = 1.0\n"), "equals : entier ≠ flottant")
    check(failures, !trees_equal("a = 0.0\n", "a = -0.0\n"), "equals : 0.0 ≠ -0.0")
    check(failures, trees_equal("a = nan\n", "a = -nan\n"), "equals : nan = nan")
    check(failures, !trees_equal("a = 1\n", "a = 1\nb = 2\n"), "equals : tailles différentes")
    check(failures, !trees_equal("a = 1\n", "b = 1\n"), "equals : clés différentes")
    check(failures, !trees_equal("a = \"x\"\n", "a = 'y'\n"), "equals : chaînes différentes")
    check(failures, !trees_equal("a = 1979-05-27\n", "a = \"1979-05-27\"\n"), "equals : date ≠ chaîne")

    // écriture
    check(failures, writes("a.b = 1\n", "[a]\nb = 1\n"), "écriture : clés pointées → table")
    check(failures, writes("x = { a = 1, b = [ { c = 2 } ] }\n", "[x]\na = 1\n\n[[x.b]]\nc = 2\n"), "écriture : tableaux de tables sous leur chemin")
    check(failures, writes("[a]\n[a.b]\n[a.b.c]\nd = 1\n", "[a]\n\n[a.b]\n\n[a.b.c]\nd = 1\n"), "écriture : tables imbriquées")
    check(failures, writes("§a b§ = 1\n§a.b§ = 2\n§§ = 3\n", "\"a b\" = 1\n\"a.b\" = 2\n\"\" = 3\n"), "écriture : clés entre guillemets")
    check(failures, writes("[[§a b§.c]]\nx = 1\n", "[\"a b\"]\n\n[[\"a b\".c]]\nx = 1\n"), "écriture : chemin entre guillemets d'un tableau de tables")
    check(failures, writes("a = [1, [2, 3], { b = 4 }]\n", "a = [1, [2, 3], { b = 4 }]\n"), "écriture : tableau mixte en ligne")
    check(failures, writes("a = [{ b = 1 }, 2]\n", "a = [{ b = 1 }, 2]\n"), "écriture : table dans un tableau mixte")
    check(failures, writes("a = []\nb = {}\n", "a = []\n\n[b]\n"), "écriture : tableau vide, table vide")
    check(failures, writes("", ""), "écriture : document vide")
    let five: Toml = Toml::Int(5)
    check(failures, five.to_string() == "5" && Toml::text("x").to_string() == "\"x\"", "écriture : valeur seule en ligne")
    check(failures, writes("s = '''a\nb'''\n", "s = \"a\\nb\"\n"), "écriture : multiligne → échappements")
    check(failures, writes("a = 1.5e300\nb = 1e-7\nc = 12345678901234567890.0\n", "a = 1.5e+300\nb = 1e-07\nc = 1.2345678901234567e+19\n"), "écriture : exposants")
}

// Un texte avec tous les octets de 1 à 127 : contrôles, guillemets, barres inverses.
fn tricky_string() -> string {
    let mut out = StringBuilder::new()
    let mut code: u32 = 1
    while code < 128 {
        out.push_code_point(code)
        code += 1
    }
    add(&mut out, "é日本😀\"\"\"'''\\\\ fin")
    out.push_byte(0)
    return out.to_string()
}

fn aller_retour(failures: &mut i64) {
    let mut doc: Toml = Toml::table()
    let tricky: string = tricky_string()
    doc.set("piégé", Toml::text(&tricky))
    doc.set("a b", Toml::text(&tricky))
    doc.set("a.b", Toml::Int(1))
    doc.set("", Toml::Int(2))
    doc.set("é", Toml::Int(3))
    doc.set("\"", Toml::Int(4))
    doc.set("\n", Toml::Int(5))
    doc.set("max", Toml::Int(9223372036854775807))
    doc.set("min", Toml::Int(-9223372036854775807 - 1))
    let mut floats: Toml = Toml::array()
    let zero: f64 = 0.0
    floats.push(Toml::Float(0.1))
    floats.push(Toml::Float(-0.0))
    floats.push(Toml::Float(1.0e300))
    floats.push(Toml::Float(1.0e-300))
    floats.push(Toml::Float(123456789012345678.0))
    floats.push(Toml::Float(5.0e-324))
    floats.push(Toml::Float(1.7976931348623157e308))
    floats.push(Toml::Float(100.0))
    floats.push(Toml::Float(1.0e15))
    floats.push(Toml::Float(1.0e16))
    floats.push(Toml::Float(-2.5))
    floats.push(Toml::Float(1.0 / zero))
    floats.push(Toml::Float(-1.0 / zero))
    floats.push(Toml::Float(zero / zero))
    doc.set("floats", floats)
    let mut dates: Toml = Toml::array()
    dates.push(Toml::Datetime(String.from("1979-05-27T07:32:00Z")))
    dates.push(Toml::Datetime(String.from("1979-05-27 07:32:00.5-07:00")))
    dates.push(Toml::Datetime(String.from("1979-05-27T07:32:00")))
    dates.push(Toml::Datetime(String.from("1979-05-27")))
    dates.push(Toml::Datetime(String.from("07:32:00.123")))
    doc.set("dates", dates)
    let mut nested: Toml = Toml::array()
    let mut inner: Toml = Toml::array()
    inner.push(Toml::Int(1))
    let mut table: Toml = Toml::table()
    table.set("k", Toml::array())
    table.set("t", Toml::table())
    inner.push(table)
    nested.push(inner)
    nested.push(Toml::array())
    doc.set("nested", nested)
    let mut aot: Toml = Toml::array()
    let mut e1: Toml = Toml::table()
    e1.set("x", Toml::Int(1))
    let mut sub: Toml = Toml::table()
    sub.set("y", Toml::text("z"))
    e1.set("sub", sub)
    let mut e2: Toml = Toml::table()
    e2.set("x", Toml::Int(2))
    aot.push(e1)
    aot.push(e2)
    doc.set("liste", aot)
    let written: string = doc.to_string()
    match toml::parse(&written) {
        Ok(back) => {
            check(failures, back.equals(&doc), "aller-retour : arbre construit à la main")
            check(failures, back.to_string() == written, "aller-retour : l'écriture est stable")
            check(failures, back.get_str("piégé").unwrap() == tricky, "aller-retour : octets 1 à 127, unicode, NUL")
            let lowest: i64 = -9223372036854775807 - 1
            check(failures, back.get_i64("min").unwrap() == lowest && back.get_i64("max").unwrap() == 9223372036854775807, "aller-retour : bornes de i64")
            check(failures, back.field("a.b").unwrap().as_i64().unwrap() == 1 && back.field("").unwrap().as_i64().unwrap() == 2 && back.field("\n").unwrap().as_i64().unwrap() == 5, "aller-retour : clés étranges")
            check(failures, back.get("floats").unwrap().len() == 14 && back.get("floats.4").unwrap().as_f64().unwrap() == 123456789012345678.0, "aller-retour : flottants")
        },
        Err(e) => {
            print("  relecture :", e.describe())
            check(failures, false, "aller-retour : arbre construit à la main")
        },
    }
    check(failures, text::contains(&written, "\\u0001") && text::contains(&written, "\\u007F") && text::contains(&written, "\\u0000"), "écriture : contrôles en \\uXXXX")
    check(failures, text::contains(&written, "é日本😀"), "écriture : unicode brut")
    check(failures, round_trips("title = §x§\n[a]\nb = [1, 2.5, §c§, true, 1979-05-27]\n[[a.d]]\ne = {f = 1, g = [{h = 2}]}\n[[a.d]]\n[a.d.i]\nj = 'k'\n"), "aller-retour : mélange")
}

fn fuzz(failures: &mut i64) {
    let cargo: string = cargo_toml()
    let total: usize = mem.str_len(&cargo)
    let mut crashed: bool = false
    let mut accepted: i64 = 0
    let mut refused: i64 = 0
    let mut inconsistent: i64 = 0
    let mut n: usize = 0
    while n < 3000 {
        // une copie du document avec un ou deux octets changés
        let at: usize = (n * 7919 + 13) % total
        let at2: usize = (n * 104729 + 7) % total
        let value: u8 = text::low_byte(try_as<u32>((n * 31 + 17) % 256).unwrap())
        let mut copy = StringBuilder::new()
        let mut i: usize = 0
        while i < total {
            if i == at {
                copy.push_byte(value)
            } else if i == at2 && n % 2 == 0 {
                copy.push_byte(34)
            } else {
                copy.push_byte(text::byte_at(&cargo, i))
            }
            i += 1
        }
        let mutated: string = copy.to_string()
        match toml::parse(&mutated) {
            Ok(doc) => {
                accepted += 1
                let written: string = doc.to_string()
                match toml::parse(&written) {
                    Ok(back) => {
                        if !back.equals(&doc) {
                            inconsistent += 1
                        }
                    },
                    Err(e) => { inconsistent += 1 },
                }
            },
            Err(e) => {
                refused += 1
                if e.line == 0 || e.column == 0 {
                    inconsistent += 1
                }
            },
        }
        n += 1
    }
    print("  fuzz :", accepted, "acceptés,", refused, "refusés")
    check(failures, inconsistent == 0, "fuzz : tout texte accepté se réécrit et se relit à l'identique, toute erreur est située")
    check(failures, refused > 100 && accepted > 100, "fuzz : les deux issues se produisent")
}

fn bornes(failures: &mut i64) {
    // imbrication
    let deep_open: string = repeat("[", 300)
    let deep_close: string = repeat("]", 300)
    let mut bomb = StringBuilder::from("a = ")
    add(&mut bomb, &deep_open)
    add(&mut bomb, &deep_close)
    bomb.push_byte(10)
    let bomb_text: string = bomb.to_string()
    check(failures, rejects(&bomb_text, "imbrication trop profonde"), "300 niveaux de tableaux")
    let never_closed: string = repeat("[", 1000000)
    let mut open_only = StringBuilder::from("a = ")
    add(&mut open_only, &never_closed)
    let open_only_text: string = open_only.to_string()
    check(failures, rejects(&open_only_text, "imbrication trop profonde"), "un million de crochets ouverts")
    let mut inline_bomb = StringBuilder::from("a = ")
    let mut k: usize = 0
    while k < 300 {
        add(&mut inline_bomb, "{b=")
        k += 1
    }
    inline_bomb.push_byte(49)
    let closers: string = repeat("}", 300)
    add(&mut inline_bomb, &closers)
    let inline_text: string = inline_bomb.to_string()
    check(failures, rejects(&inline_text, "imbrication trop profonde"), "300 niveaux de tables en ligne")
    let long_path: string = repeat("a.", 300)
    let mut header = StringBuilder::from("[")
    add(&mut header, &long_path)
    add(&mut header, "z]\n")
    let header_text: string = header.to_string()
    check(failures, rejects(&header_text, "imbrication trop profonde"), "en-tête de 301 segments")
    let mut dotted = StringBuilder::from(&long_path)
    add(&mut dotted, "z = 1\n")
    let dotted_text: string = dotted.to_string()
    check(failures, rejects(&dotted_text, "imbrication trop profonde"), "clé pointée de 301 segments")
    let mut array_headers = StringBuilder::new()
    let mut j: usize = 0
    while j < 300 {
        add(&mut array_headers, "[[a]]\n[a.b]\n")
        j += 1
    }
    let array_headers_text: string = array_headers.to_string()
    check(failures, accepts(&array_headers_text), "300 éléments successifs d'un tableau de tables")
    // 120 niveaux restent acceptés et se réécrivent
    let ok_open: string = repeat("[", 120)
    let ok_close: string = repeat("]", 120)
    let mut ok = StringBuilder::from("a = ")
    add(&mut ok, &ok_open)
    add(&mut ok, &ok_close)
    ok.push_byte(10)
    let ok_text: string = ok.to_string()
    check(failures, round_trips(&ok_text), "120 niveaux de tableaux : aller-retour")
    let ok_path: string = repeat("a.", 100)
    let mut ok_header = StringBuilder::from("[")
    add(&mut ok_header, &ok_path)
    add(&mut ok_header, "z]\nv = 1\n")
    let ok_header_text: string = ok_header.to_string()
    check(failures, round_trips(&ok_header_text), "en-tête de 101 segments : aller-retour")

    // grandes tailles
    let mut keys = StringBuilder::new()
    let mut i: i64 = 0
    while i < 100000 {
        let n: string = text::from_i64(i)
        keys.push_byte(107)
        add(&mut keys, &n)
        add(&mut keys, " = ")
        add(&mut keys, &n)
        keys.push_byte(10)
        i += 1
    }
    let keys_text: string = keys.to_string()
    match toml::parse(&keys_text) {
        Ok(doc) => {
            check(failures, doc.len() == 100000 && doc.get_i64("k99999").unwrap() == 99999 && doc.get_i64("k0").unwrap() == 0, "100 000 clés dans une table")
        },
        Err(e) => { check(failures, false, "100 000 clés dans une table") },
    }
    let mut dup = StringBuilder::from(&keys_text)
    add(&mut dup, "k77777 = 0\n")
    let dup_text: string = dup.to_string()
    check(failures, rejects_at(&dup_text, "dupliquée", 100001, 1), "clé dupliquée après 100 000 clés")
    let mut tables = StringBuilder::new()
    i = 0
    while i < 50000 {
        let n: string = text::from_i64(i)
        add(&mut tables, "[t")
        add(&mut tables, &n)
        add(&mut tables, "]\nv = ")
        add(&mut tables, &n)
        add(&mut tables, "\n[[x]]\ny = ")
        add(&mut tables, &n)
        tables.push_byte(10)
        i += 1
    }
    let tables_text: string = tables.to_string()
    match toml::parse(&tables_text) {
        Ok(doc) => {
            check(failures, doc.len() == 50001 && doc.get_i64("t49999.v").unwrap() == 49999 && doc.get("x").unwrap().len() == 50000, "50 000 tables et 50 000 éléments de tableau")
            check(failures, doc.get_i64("x.49999.y").unwrap() == 49999, "dernier élément du tableau de tables")
        },
        Err(e) => { check(failures, false, "50 000 tables et 50 000 éléments de tableau") },
    }
    let mut numbers = StringBuilder::from("a = [")
    i = 0
    while i < 200000 {
        let n: string = text::from_i64(i)
        add(&mut numbers, &n)
        add(&mut numbers, ", ")
        i += 1
    }
    add(&mut numbers, "]\n")
    let numbers_text: string = numbers.to_string()
    match toml::parse(&numbers_text) {
        Ok(doc) => { check(failures, doc.get("a").unwrap().len() == 200000 && doc.get_i64("a.199999").unwrap() == 199999, "tableau de 200 000 entiers") },
        Err(e) => { check(failures, false, "tableau de 200 000 entiers") },
    }
    let big: string = repeat("0123456789", 500000)
    let mut value = StringBuilder::from("s = \"")
    add(&mut value, &big)
    add(&mut value, "\"\n")
    let value_text: string = value.to_string()
    match toml::parse(&value_text) {
        Ok(doc) => { let got: string = doc.get_str("s").unwrap()
            check(failures, mem.str_len(&got) == 5000000, "chaîne de 5 Mo") },
        Err(e) => { check(failures, false, "chaîne de 5 Mo") },
    }
    let mut comment = StringBuilder::from("# ")
    add(&mut comment, &big)
    add(&mut comment, "\na = 1\n")
    let comment_text: string = comment.to_string()
    check(failures, accepts(&comment_text), "commentaire de 5 Mo")
    let mut open_string = StringBuilder::from("s = \"\"\"")
    add(&mut open_string, &big)
    let open_string_text: string = open_string.to_string()
    check(failures, rejects_at(&open_string_text, "non terminée", 1, 5), "multiligne de 5 Mo jamais fermée")
    let mut long_key = StringBuilder::new()
    add(&mut long_key, &big)
    add(&mut long_key, " = 1\n")
    let long_key_text: string = long_key.to_string()
    match toml::parse(&long_key_text) {
        Ok(doc) => { check(failures, doc.len() == 1, "clé de 5 Mo") },
        Err(e) => { check(failures, false, "clé de 5 Mo") },
    }
    let digits: string = repeat("9", 1000000)
    let mut huge_number = StringBuilder::from("a = ")
    add(&mut huge_number, &digits)
    huge_number.push_byte(10)
    let huge_text: string = huge_number.to_string()
    check(failures, rejects(&huge_text, "hors limites"), "entier d'un million de chiffres")
    // texte binaire
    let mut noise = StringBuilder::new()
    let mut seed: u32 = 12345
    let mut b: usize = 0
    while b < 65536 {
        seed = seed * 1103515245 + 12345
        noise.push_byte(text::low_byte((seed >> 16) & 255))
        b += 1
    }
    let noise_text: string = noise.to_string()
    match toml::parse(&noise_text) {
        Ok(doc) => { check(failures, true, "64 Kio d'octets aléatoires : réponse") },
        Err(e) => { check(failures, e.line >= 1 && e.column >= 1, "64 Kio d'octets aléatoires : erreur située") },
    }
}

fn main() -> i32 {
    let mut failures: i64 = 0
    exemple(&mut failures)
    cles(&mut failures)
    chaines(&mut failures)
    entiers(&mut failures)
    flottants(&mut failures)
    booleens(&mut failures)
    dates(&mut failures)
    tableaux(&mut failures)
    tables(&mut failures)
    tableaux_de_tables(&mut failures)
    structure_invalide(&mut failures)
    positions(&mut failures)
    configurations(&mut failures)
    api_et_ecriture(&mut failures)
    aller_retour(&mut failures)
    fuzz(&mut failures)
    bornes(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn analyse_et_ecriture_toml() {
    support::verifier("toml_analyse_et_ecriture_toml", ANALYSE_ET_ECRITURE_TOML);
}
