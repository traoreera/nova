//! `std::csv` (nova.md §23.40) : RFC 4180, options, erreurs situées, aller-retour sur des champs piégeux et bornes contre les entrées hostiles.

mod support;

const LECTURE_ET_ECRITURE_CSV: &str = r####"
// Tests de `std::csv` : lecture, écriture, table, erreurs et bornes.
use std::collections::vec::Vec;
use std::csv;
use std::csv::Options;
use std::csv::Table;
use std::text;
use std::text::StringBuilder;

// Lignes décrites par un texte compact : lignes séparées par `~`, champs par `|`.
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

fn mk(spec: &str) -> Vec<Vec<string>> {
    let mut rows: Vec<Vec<string>> = Vec::new()
    let lines: Vec<string> = text::split(spec, "~")
    let mut i: usize = 0
    while i < lines.len() {
        rows.push(text::split(lines.get(i), "|"))
        i += 1
    }
    return rows
}

fn rows_eq(a: &Vec<Vec<string>>, b: &Vec<Vec<string>>) -> bool {
    if a.len() != b.len() {
        return false
    }
    let mut i: usize = 0
    while i < a.len() {
        let x: &Vec<string> = a.get(i)
        let y: &Vec<string> = b.get(i)
        if x.len() != y.len() {
            return false
        }
        let mut j: usize = 0
        while j < x.len() {
            if x.get(j) != y.get(j) {
                return false
            }
            j += 1
        }
        i += 1
    }
    return true
}

fn show(rows: &Vec<Vec<string>>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < rows.len() {
        out.push_byte(91)
        let r: &Vec<string> = rows.get(i)
        let mut j: usize = 0
        while j < r.len() {
            if j > 0 {
                out.push_byte(124)
            }
            add(&mut out, r.get(j))
            j += 1
        }
        out.push_byte(93)
        i += 1
    }
    return out.to_string()
}

// Vrai si `input` se lit en `spec`.
fn reads(input: &str, spec: &str) -> bool {
    match csv::parse(input) {
        Ok(rows) => {
            let want: Vec<Vec<string>> = mk(spec)
            if rows_eq(&rows, &want) {
                return true
            }
            print("  lu :", show(&rows))
            return false
        },
        Err(e) => {
            print("  erreur :", e.describe())
            return false
        },
    }
    return false
}

fn reads_nothing(input: &str) -> bool {
    match csv::parse(input) {
        Ok(rows) => { return rows.len() == 0 },
        Err(e) => { return false },
    }
    return false
}

// Vrai si la lecture échoue à (line, column) avec un message contenant `part`.
fn fails_at(input: &str, part: &str, line: usize, column: usize) -> bool {
    match csv::parse(input) {
        Ok(rows) => {
            print("  accepté :", show(&rows))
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

fn fails_with(input: &str, options: &Options, part: &str) -> bool {
    match csv::parse_with(input, options) {
        Ok(rows) => {
            print("  accepté :", show(&rows))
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

// BOM UTF-8 suivi de `rest`.
fn with_bom(rest: &str) -> string {
    let mut out = StringBuilder::new()
    out.push_code_point(65279)
    add(&mut out, rest)
    return out.to_string()
}

fn same_as(rows: &Vec<Vec<string>>, spec: &str) -> bool {
    let want: Vec<Vec<string>> = mk(spec)
    return rows_eq(rows, &want)
}

fn w_with(spec: &str, options: &Options) -> Result<string, csv::CsvError> {
    let rows: Vec<Vec<string>> = mk(spec)
    return csv::write_with(&rows, options)
}

// Écriture d'un texte compact (voir `mk`).
fn w(spec: &str) -> string {
    let rows: Vec<Vec<string>> = mk(spec)
    return csv::write(&rows)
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

fn round_trips(rows: &Vec<Vec<string>>, options: &Options) -> bool {
    match csv::write_with(rows, options) {
        Ok(written) => {
            match csv::parse_with(&written, options) {
                Ok(back) => {
                    if rows_eq(rows, &back) {
                        return true
                    }
                    print("  écrit :", written)
                    print("  relu  :", show(&back))
                    return false
                },
                Err(e) => {
                    print("  relecture :", e.describe())
                    return false
                },
            }
        },
        Err(e) => {
            print("  écriture :", e.describe())
            return false
        },
    }
    return false
}

fn lecture_simple(failures: &mut i64) {
    check(failures, reads("a,b,c\n1,2,3\n", "a|b|c~1|2|3"), "deux lignes")
    check(failures, reads("a,b\n1,2", "a|b~1|2"), "dernière ligne sans fin de ligne")
    check(failures, reads("a,b\r\n1,2\r\n", "a|b~1|2"), "fins de ligne CRLF")
    check(failures, reads("a,b\r1,2\r", "a|b~1|2"), "fins de ligne CR isolées")
    check(failures, reads("a\nb\r\nc\rd", "a~b~c~d"), "fins de ligne mélangées")
    check(failures, reads_nothing(""), "texte vide : aucune ligne")
    check(failures, reads("\n", ""), "une ligne vide est une ligne d'un champ vide")
    check(failures, reads("a\n\nb\n", "a~~b"), "ligne vide au milieu conservée")
    check(failures, reads("a,b\n\n", "a|b~"), "seule la ligne après le dernier saut de ligne est ignorée")
    check(failures, reads("a", "a"), "un seul champ")
    check(failures, reads(",", "|"), "deux champs vides")
    check(failures, reads(",,\n", "||"), "trois champs vides")
    check(failures, reads("a,\n,b\n", "a|~|b"), "champ vide en fin et en début")
    check(failures, reads("a,", "a|"), "délimiteur final sans fin de ligne")
    check(failures, reads(" a , b ", " a | b "), "espaces conservés sans trim")
    check(failures, reads("été,日本\n", "été|日本"), "unicode")
}

fn lecture_guillemets(failures: &mut i64) {
    check(failures, reads("\"a\",\"b\"\n", "a|b"), "champs entre guillemets")
    check(failures, reads("\"a,b\",c\n", "a,b|c"), "délimiteur dans un champ quoté")
    check(failures, reads("\"say \"\"hi\"\"\",x\n", "say \"hi\"|x"), "guillemets doublés")
    check(failures, reads("\"\"\"\"\n", "\""), "un champ réduit à un guillemet")
    check(failures, reads("\"\"\n", ""), "champ quoté vide")
    check(failures, reads("\"\",\"\"\n", "|"), "deux champs quotés vides")
    check(failures, reads("\"a\nb\",c\n", "a\nb|c"), "saut de ligne dans un champ quoté")
    check(failures, reads("\"a\r\nb\",c\r\nd,e\r\n", "a\r\nb|c~d|e"), "CRLF dans un champ quoté conservé")
    check(failures, reads("\"a\rb\",c", "a\rb|c"), "CR isolé dans un champ quoté conservé")
    check(failures, reads("\"\n\"\n", "\n"), "champ quoté réduit à un saut de ligne")
    check(failures, reads("a,\"b\"", "a|b"), "champ quoté en dernier sans fin de ligne")
    check(failures, reads("\"a\"", "a"), "un champ quoté seul")
    check(failures, reads("1,\"2\",3\n", "1|2|3"), "mélange quoté et non quoté")
}

fn lecture_reglages(failures: &mut i64) {
    let bom_plain: string = with_bom("a,b\n1,2\n")
    check(failures, reads(&bom_plain, "a|b~1|2"), "BOM de tête ignoré")
    let bom_quoted: string = with_bom("\"a\",b\n")
    check(failures, reads(&bom_quoted, "a|b"), "BOM avant un champ quoté")
    let semicolon = Options::with_delimiter(59)
    match csv::parse_with("a;b,c\n\"x;y\";z\n", &semicolon) {
        Ok(rows) => { check(failures, same_as(&rows, "a|b,c~x;y|z"), "délimiteur point-virgule") },
        Err(e) => { check(failures, false, "délimiteur point-virgule") },
    }
    let tab = Options::with_delimiter(9)
    match csv::parse_with("a\tb c\td\n", &tab) {
        Ok(rows) => { check(failures, same_as(&rows, "a|b c|d"), "tabulation") },
        Err(e) => { check(failures, false, "tabulation") },
    }
    let mut single = Options::new()
    single.quote = 39
    match csv::parse_with("'a,b','it''s'\n", &single) {
        Ok(rows) => { check(failures, same_as(&rows, "a,b|it's"), "guillemet simple") },
        Err(e) => { check(failures, false, "guillemet simple") },
    }
    let mut trim = Options::new()
    trim.trim = true
    match csv::parse_with("  a  ,\t b b\t, \"c \" ,   \n x,y\n", &trim) {
        Ok(rows) => { check(failures, same_as(&rows, "a|b b|c |~x|y"), "trim : espaces autour des champs") },
        Err(e) => {
            print(e.describe())
            check(failures, false, "trim : espaces autour des champs")
        },
    }
    let mut skip = Options::new()
    skip.skip_empty_lines = true
    match csv::parse_with("a\n\n\r\nb\n\n", &skip) {
        Ok(rows) => { check(failures, same_as(&rows, "a~b"), "skip_empty_lines") },
        Err(e) => { check(failures, false, "skip_empty_lines") },
    }
    match csv::parse_with("a\n\"\"\n", &skip) {
        Ok(rows) => { check(failures, same_as(&rows, "a~"), "skip_empty_lines garde un champ quoté vide") },
        Err(e) => { check(failures, false, "skip_empty_lines garde un champ quoté vide") },
    }
}

fn lecture_erreurs(failures: &mut i64) {
    check(failures, fails_at("a,b\n\"x", "guillemet non fermé", 2, 1), "guillemet non fermé : position du guillemet ouvrant")
    check(failures, fails_at("a,\"x\ny\nz", "guillemet non fermé", 1, 3), "guillemet non fermé sur plusieurs lignes")
    check(failures, fails_at("a,b\nc\"d,e\n", "guillemet au milieu", 2, 2), "guillemet au milieu d'un champ")
    check(failures, fails_at("ab\"", "guillemet au milieu", 1, 3), "guillemet à la fin d'un champ non quoté")
    check(failures, fails_at(" \"a\"\n", "guillemet au milieu", 1, 2), "espace avant le guillemet ouvrant")
    check(failures, fails_at("\"a\"b,c\n", "après un champ entre guillemets", 1, 4), "texte après le guillemet fermant")
    check(failures, fails_at("\"a\" ,c\n", "après un champ entre guillemets", 1, 4), "espace après le guillemet fermant")
    check(failures, fails_at("x\n\"a\nb\"c", "après un champ entre guillemets", 3, 3), "ligne comptée à travers un champ quoté")
    check(failures, fails_at("éé,\"", "guillemet non fermé", 1, 4), "colonne en caractères")
    check(failures, fails_at("a\r\nb\r\n\"", "guillemet non fermé", 3, 1), "ligne comptée avec CRLF")
    check(failures, fails_at("a\rb\r\"", "guillemet non fermé", 3, 1), "ligne comptée avec CR")
    let mut strict = Options::new()
    strict.strict = true
    check(failures, fails_with("a,b\n1,2\n3\n", &strict, "nombre de champs incohérent : 1 au lieu de 2"), "strict : ligne trop courte")
    check(failures, fails_with("a,b\n1,2,3\n", &strict, "3 au lieu de 2"), "strict : ligne trop longue")
    match csv::parse_with("a,b\n1,2,3\n", &strict) {
        Ok(rows) => { check(failures, false, "strict : position") },
        Err(e) => { check(failures, e.line == 2 && e.column == 1, "strict : position de la ligne fautive") },
    }
    match csv::parse_with("a,b\n1,2\n\"x\"\"\ny\"\n", &strict) {
        Ok(rows) => { check(failures, false, "strict : une ligne avec un champ quoté multiligne") },
        Err(e) => { check(failures, e.line == 3, "strict : ligne de début de l'enregistrement fautif") },
    }
    match csv::parse_with("a,b\n1,2\n3,4\n", &strict) {
        Ok(rows) => { check(failures, rows.len() == 3, "strict : lignes cohérentes") },
        Err(e) => { check(failures, false, "strict : lignes cohérentes") },
    }
    // sans strict, les longueurs diffèrent librement
    check(failures, reads("a,b\n1\n1,2,3\n", "a|b~1~1|2|3"), "non strict : longueurs libres")
    let mut same = Options::new()
    same.quote = 44
    check(failures, fails_with("a", &same, "même octet"), "options : délimiteur égal au guillemet")
    let mut newline = Options::new()
    newline.delimiter = 10
    check(failures, fails_with("a", &newline, "saut de ligne"), "options : délimiteur saut de ligne")
    let mut wide = Options::new()
    wide.delimiter = 200
    check(failures, fails_with("a", &wide, "ASCII"), "options : délimiteur non ASCII")
    let one: Vec<Vec<string>> = mk("a")
    match csv::write_with(&one, &same) {
        Ok(text) => { check(failures, false, "write_with refuse des options invalides") },
        Err(e) => { check(failures, e.line == 0, "write_with refuse des options invalides") },
    }
    match csv::parse("a,\"b") {
        Ok(rows) => { check(failures, false, "describe") },
        Err(e) => { check(failures, e.describe() == "guillemet non fermé (ligne 1, colonne 3)", "describe") },
    }
}

fn ecriture(failures: &mut i64) {
    check(failures, w("a|b~c|d") == "a,b\nc,d\n", "écriture simple")
    check(failures, w("a,b|c") == "\"a,b\",c\n", "virgule : guillemets")
    check(failures, w("say \"hi\"|x") == "\"say \"\"hi\"\"\",x\n", "guillemets doublés")
    check(failures, w("a\nb|c") == "\"a\nb\",c\n", "saut de ligne : guillemets")
    check(failures, w("a\rb|c") == "\"a\rb\",c\n", "retour chariot : guillemets")
    check(failures, w(" a |b") == " a ,b\n", "espaces sans guillemets")
    check(failures, w("|") == ",\n", "deux champs vides")
    check(failures, w("") == "\"\"\n", "le champ vide unique est quoté")
    check(failures, w("a~~b") == "a\n\"\"\nb\n", "ligne d'un champ vide au milieu")
    check(failures, w("été|x") == "été,x\n", "unicode inchangé")
    let rows: Vec<Vec<string>> = Vec::new()
    check(failures, csv::write(&rows) == "", "aucune ligne : texte vide")
    let mut crlf = Options::new()
    crlf.crlf = true
    match w_with("a|b~c|d", &crlf) {
        Ok(text) => { check(failures, text == "a,b\r\nc,d\r\n", "écriture CRLF") },
        Err(e) => { check(failures, false, "écriture CRLF") },
    }
    let semicolon = Options::with_delimiter(59)
    match w_with("a;b|c,d~e", &semicolon) {
        Ok(text) => { check(failures, text == "\"a;b\";c,d\ne\n", "écriture avec `;`") },
        Err(e) => { check(failures, false, "écriture avec `;`") },
    }
    let mut trim = Options::new()
    trim.trim = true
    match w_with(" a|b |c", &trim) {
        Ok(text) => { check(failures, text == "\" a\",\"b \",c\n", "trim : espaces de bord quotés") },
        Err(e) => { check(failures, false, "trim : espaces de bord quotés") },
    }
    // le BOM n'est pas du texte : le premier champ qui le commence est quoté
    let defaults = Options::new()
    let bom_a: string = with_bom("a|b")
    let bom: Vec<Vec<string>> = mk(&bom_a)
    let expected: string = with_bom("a")
    let mut want = StringBuilder::from("\"")
    add(&mut want, &expected)
    add(&mut want, "\",b\n")
    let want_text: string = want.to_string()
    check(failures, csv::write(&bom) == want_text, "BOM en tête du premier champ quoté")
    check(failures, round_trips(&bom, &defaults), "BOM en tête du premier champ : aller-retour")
}

fn tricky() -> Vec<Vec<string>> {
    let mut rows: Vec<Vec<string>> = Vec::new()
    let mut a: Vec<string> = Vec::new()
    a.push(String.from("simple"))
    a.push(String.from("avec, virgule"))
    a.push(String.from("avec \"guillemets\""))
    a.push(String.from("deux\nlignes"))
    a.push(String.from("crlf\r\ninterne"))
    a.push(String.from("cr\rseul"))
    a.push(String.from(""))
    a.push(String.from(" espaces "))
    a.push(String.from("été 日本 😀"))
    a.push(String.from("\""))
    a.push(String.from("\"\""))
    a.push(String.from(",\n\",\r\n"))
    rows.push(a)
    let mut b: Vec<string> = Vec::new()
    b.push(String.from(""))
    rows.push(b)
    let mut c: Vec<string> = Vec::new()
    c.push(String.from(""))
    c.push(String.from(""))
    rows.push(c)
    let mut d: Vec<string> = Vec::new()
    d.push(String.from("\t"))
    d.push(String.from("a\tb"))
    rows.push(d)
    return rows
}

fn aller_retour(failures: &mut i64) {
    let rows: Vec<Vec<string>> = tricky()
    let defaults = Options::new()
    check(failures, round_trips(&rows, &defaults), "aller-retour : champs piégeux")
    let mut crlf = Options::new()
    crlf.crlf = true
    check(failures, round_trips(&rows, &crlf), "aller-retour : CRLF")
    let semicolon = Options::with_delimiter(59)
    check(failures, round_trips(&rows, &semicolon), "aller-retour : point-virgule")
    let tab = Options::with_delimiter(9)
    check(failures, round_trips(&rows, &tab), "aller-retour : tabulation")
    let mut single = Options::new()
    single.quote = 39
    check(failures, round_trips(&rows, &single), "aller-retour : guillemet simple")
    let mut trim = Options::new()
    trim.trim = true
    check(failures, round_trips(&rows, &trim), "aller-retour : trim")
    let mut skip = Options::new()
    skip.skip_empty_lines = true
    check(failures, round_trips(&rows, &skip), "aller-retour : skip_empty_lines")
    // un seul champ par ligne, y compris vide
    let mut single_col: Vec<Vec<string>> = Vec::new()
    let mut i: usize = 0
    while i < 4 {
        let mut one: Vec<string> = Vec::new()
        if i % 2 == 0 {
            one.push(String.from(""))
        } else {
            one.push(String.from("x"))
        }
        single_col.push(one)
        i += 1
    }
    check(failures, round_trips(&single_col, &skip), "aller-retour : colonne unique avec des vides")
    // le texte écrit se relit, et la relecture réécrit le même texte
    let written: string = csv::write(&rows)
    match csv::parse(&written) {
        Ok(back) => { check(failures, csv::write(&back) == written, "écrire(lire(écrire(x))) == écrire(x)") },
        Err(e) => { check(failures, false, "écrire(lire(écrire(x))) == écrire(x)") },
    }
    // texte réel : lire puis écrire donne le même texte quand il est minimal
    let canonical: string = String.from("id,nom,note\n1,\"Awa, la \"\"grande\"\"\",\"a\nb\"\n2,,\n")
    match csv::parse(&canonical) {
        Ok(back) => { check(failures, csv::write(&back) == canonical, "lire puis écrire : texte canonique inchangé") },
        Err(e) => { check(failures, false, "lire puis écrire : texte canonique inchangé") },
    }
}

fn table(failures: &mut i64) {
    match Table::parse("nom,age,ville\nAwa,31,Dakar\nKofi,12,\"Accra, GH\"\n") {
        Ok(t) => {
            check(failures, t.len() == 2, "table : deux lignes de données")
            check(failures, t.headers().len() == 3, "table : trois colonnes")
            check(failures, t.headers().get(1) == "age", "table : en-tête")
            check(failures, t.rows().len() == 2, "table : rows()")
            check(failures, t.column_index("ville").unwrap() == 2, "table : column_index")
            check(failures, t.column_index("absent").is_none(), "table : colonne inconnue")
            check(failures, t.get(0, "nom").unwrap() == "Awa", "table : get(0, nom)")
            check(failures, t.get(1, "ville").unwrap() == "Accra, GH", "table : champ quoté")
            check(failures, t.get(2, "nom").is_none(), "table : ligne absente")
            check(failures, t.get(0, "absent").is_none(), "table : colonne absente")
            check(failures, t.cell(1, 1).unwrap() == "12", "table : cell")
            check(failures, t.cell(1, 3).is_none(), "table : cell hors colonne")
            check(failures, t.to_string() == "nom,age,ville\nAwa,31,Dakar\nKofi,12,\"Accra, GH\"\n", "table : to_string")
        },
        Err(e) => { check(failures, false, "table : lecture") },
    }
    match Table::parse("a,b\n1\n") {
        Ok(t) => { check(failures, false, "table : ligne trop courte refusée") },
        Err(e) => { check(failures, e.line == 2 && text::contains(&e.message, "incohérent"), "table : ligne trop courte refusée") },
    }
    match Table::parse("") {
        Ok(t) => { check(failures, false, "table : texte vide refusé") },
        Err(e) => { check(failures, text::contains(&e.message, "en-têtes"), "table : texte vide refusé") },
    }
    match Table::parse("a,b\n") {
        Ok(t) => { check(failures, t.len() == 0 && t.headers().len() == 2, "table : en-tête seul") },
        Err(e) => { check(failures, false, "table : en-tête seul") },
    }
    let mut loose = Options::new()
    loose.delimiter = 59
    match Table::parse_with("a;b;c\n1\n1;2;3;4\n", &loose) {
        Ok(t) => {
            check(failures, t.get(0, "a").unwrap() == "1", "table souple : cellule présente")
            check(failures, t.get(0, "b").is_none(), "table souple : cellule absente d'une ligne courte")
            check(failures, t.rows().get(1).len() == 4, "table souple : ligne longue conservée")
        },
        Err(e) => { check(failures, false, "table souple") },
    }
    match Table::parse("x,x\n1,2\n") {
        Ok(t) => { check(failures, t.column_index("x").unwrap() == 0 && t.get(0, "x").unwrap() == "1", "table : en-têtes dupliqués, la première gagne") },
        Err(e) => { check(failures, false, "table : en-têtes dupliqués") },
    }
}

fn bornes(failures: &mut i64) {
    // un champ de 10 Mo : erreur nette, sans lire plus que la borne
    let big: string = repeat("a", 10000000)
    check(failures, fails_at(&big, "champ trop long", 1, 1), "champ de 10 Mo non quoté")
    let mut quoted = StringBuilder::new()
    quoted.push_byte(34)
    add(&mut quoted, &big)
    quoted.push_byte(34)
    let quoted_text: string = quoted.to_string()
    check(failures, fails_at(&quoted_text, "champ trop long", 1, 1), "champ de 10 Mo quoté")
    // un champ juste sous la borne passe
    let fits: string = repeat("b", 1048576)
    match csv::parse(&fits) {
        Ok(rows) => { check(failures, rows.len() == 1 && mem.str_len(rows.get(0).get(0)) == 1048576, "champ de 1 Mio accepté") },
        Err(e) => { check(failures, false, "champ de 1 Mio accepté") },
    }
    let over: string = repeat("b", 1048577)
    check(failures, fails_at(&over, "champ trop long", 1, 1), "champ de 1 Mio + 1 refusé")
    // un million de colonnes
    let columns: string = repeat(",", 1000000)
    check(failures, fails_at(&columns, "trop de champs", 1, 16385), "un million de colonnes")
    let mut few = Options::new()
    few.max_fields = 3
    check(failures, fails_with("a,b,c,d\n", &few, "trop de champs"), "max_fields réglable")
    match csv::parse_with("a,b,c\nd,e,f\n", &few) {
        Ok(rows) => { check(failures, rows.len() == 2, "max_fields : trois champs passent") },
        Err(e) => { check(failures, false, "max_fields : trois champs passent") },
    }
    // beaucoup de lignes
    let mut limited = Options::new()
    limited.max_rows = 100
    let lines: string = repeat("x\n", 101)
    check(failures, fails_with(&lines, &limited, "trop de lignes"), "max_rows")
    let ok_lines: string = repeat("x\n", 100)
    match csv::parse_with(&ok_lines, &limited) {
        Ok(rows) => { check(failures, rows.len() == 100, "max_rows : cent lignes passent") },
        Err(e) => { check(failures, false, "max_rows : cent lignes passent") },
    }
    let blank_lines: string = repeat("\n", 1000)
    check(failures, fails_with(&blank_lines, &limited, "trop de lignes"), "max_rows : lignes vides")
    // beaucoup de cellules sans dépasser ni les lignes ni les champs
    let mut cells = Options::new()
    cells.max_cells = 1000
    let grid: string = repeat("a,b,c,d,e\n", 201)
    check(failures, fails_with(&grid, &cells, "trop de cellules"), "max_cells")
    // une entrée de 8 Mo de guillemets ne boucle pas : le premier est un champ quoté non fermé ou vide
    let quotes: string = repeat("\"", 1000001)
    match csv::parse(&quotes) {
        Ok(rows) => { check(failures, false, "guillemets en nombre impair : erreur attendue") },
        Err(e) => { check(failures, text::contains(&e.message, "guillemet non fermé"), "guillemets en nombre impair") },
    }
    let many_quotes: string = repeat("\"", 8000001)
    check(failures, fails_at(&many_quotes, "champ trop long", 1, 1), "8 millions de guillemets : champ trop long")
    // un gros fichier valide : 100 000 lignes de cinq champs
    let mut table = StringBuilder::new()
    let mut i: i64 = 0
    while i < 100000 {
        let n: string = text::from_i64(i)
        add(&mut table, &n)
        add(&mut table, ",nom,\"a,b\",x y,\"q\"\"r\"\n")
        i += 1
    }
    let big_table: string = table.to_string()
    match csv::parse(&big_table) {
        Ok(rows) => {
            check(failures, rows.len() == 100000 && rows.get(99999).len() == 5, "100 000 lignes lues")
            check(failures, rows.get(99999).get(0) == "99999" && rows.get(5).get(4) == "q\"r", "contenu du gros fichier")
            check(failures, csv::write(&rows) == big_table, "gros fichier : lire puis écrire")
        },
        Err(e) => { check(failures, false, "100 000 lignes lues") },
    }
}

fn main() -> i32 {
    let mut failures: i64 = 0
    lecture_simple(&mut failures)
    lecture_guillemets(&mut failures)
    lecture_reglages(&mut failures)
    lecture_erreurs(&mut failures)
    ecriture(&mut failures)
    aller_retour(&mut failures)
    table(&mut failures)
    bornes(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn lecture_et_ecriture_csv() {
    support::verifier("csv_lecture_et_ecriture_csv", LECTURE_ET_ECRITURE_CSV);
}
