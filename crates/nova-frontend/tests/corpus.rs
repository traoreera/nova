use nova_frontend::parser::parse;
use nova_frontend::source::SourceFile;

fn check(source: &str) -> Vec<String> {
    let file = SourceFile::new("corpus.nx", source);
    let output = parse(&file);
    output.diagnostics.iter().map(|d| d.render(&file)).collect()
}

fn assert_accepted(name: &str, source: &str) {
    let diagnostics = check(source);
    assert!(
        diagnostics.is_empty(),
        "{name} devrait être accepté, diagnostics:\n{}",
        diagnostics.join("\n")
    );
}

fn assert_rejected(name: &str, source: &str) {
    let diagnostics = check(source);
    assert!(!diagnostics.is_empty(), "{name} devrait être rejeté");
}

// ----- C01-C08 : acceptés -----

#[test]
fn c01_declarations_blocks_precedence() {
    assert_accepted(
        "C01",
        r#"fn calculate() -> i32 {
    let result = 1 + 2 * 3
    return result
}
"#,
    );
}

#[test]
fn c02_generic_params_call_and_comparison() {
    assert_accepted(
        "C02",
        r#"fn identity<T>(value: T) -> T {
    return value
}

fn compare(left: i32, right: i32) -> bool {
    let same = identity<i32>(left)
    return same < right
}
"#,
    );
}

#[test]
fn c03_nested_generics_and_shift() {
    assert_accepted(
        "C03",
        r#"fn nested<T>(value: T) -> T {
    return make<Outer<Inner>>(value)
}

fn shift(value: u32) -> u32 {
    return value >> 1
}
"#,
    );
}

#[test]
fn c04_newlines_in_lists() {
    assert_accepted(
        "C04",
        r#"struct Point {
    x: i32
    y: i32
}

fn sum(
    left: i32,
    right: i32,
) -> i32 {
    return left + right
}

fn make_point() -> Point {
    return Point { x: sum(1, 2), y: 3 }
}
"#,
    );
}

#[test]
fn c05_parenthesized_struct_literal_in_header() {
    assert_accepted(
        "C05",
        r#"fn check() -> bool {
    if (Point { x: 0, y: 0 }).x == 0 {
        return true
    } else {
        return false
    }
}
"#,
    );
}

#[test]
fn c06_else_and_except_attachment() {
    assert_accepted(
        "C06",
        r#"struct Error {
    code: i32,
}

fn fail() {
    raise Error { code: 1 }
}

fn handle() {
    if true {
        fail()
    } else {
        return
    }

    try {
        fail()
    }
    except Error as error {
        let code = error.code
    }
    except {
        return
    }
}
"#,
    );
}

#[test]
fn c07_imports_attributes_methods_arrays_controls_async() {
    assert_accepted(
        "C07",
        r#"use core::ffi as ffi;

@repr(C)
struct CPoint {
    x: i32,
}

@extern("C")
unsafe fn c_abs(value: i32) -> i32

enum Choice {
    First,
    Second(i32),
}

struct Buffer<T> {
    values: [T; 4],
}

impl<T> Buffer<T> {
    fn first(&self) -> &T {
        return &self.values[0]
    }
}

async fn load() -> i32 {
    return await ready(1)
}

fn control(value: bool) {
    let values = [1, 2, 3]
    let mut index = 0
    while index < 3 {
        if value {
            continue
        }
        index += 1
    }
    for item in 0..3 {
        if item == 2 {
            break
        }
        match item {
            0 => { let selected = true }
            1 => item
            _ => { return }
        }
    }
    match Choice::Second(1) {
        Choice::Second(payload) => { let selected = payload }
        Choice::First => { return }
    }
    unsafe {}
}
"#,
    );
}

#[test]
fn rust_style_module_declarations_and_item_imports_parse() {
    assert_accepted(
        "modules",
        r#"mod services;
use services::database::query as run_query;

fn main() -> i32 {
    return run_query()
}
"#,
    );
}

// ----- R01-R11 : rejetés -----

#[test]
fn r01_invalid_escape_is_lexical_error() {
    let file = SourceFile::new(
        "corpus.nx",
        "fn invalid_escape() {\n    let text = \"\\q\"\n}\n",
    );
    let output = parse(&file);
    assert!(
        output
            .diagnostics
            .iter()
            .any(|d| d.phase == nova_frontend::diagnostic::DiagnosticPhase::Lexical),
        "R01 devrait produire une erreur lexicale"
    );
}

#[test]
fn r02_semicolon_rejected() {
    assert_rejected("R02", "fn semicolon() {\n    let value = 1;\n}\n");
}

#[test]
fn legacy_module_header_and_dotted_paths_are_rejected() {
    assert_rejected("R09", "module legacy\nfn main() {}\n");
    assert_rejected("R10", "use core.ffi as ffi\n");
    assert_rejected("R11", "use core::ffi as ffi\n");
}

#[test]
fn r03_split_expression_rejected() {
    assert_rejected(
        "R03",
        "fn split_expression() {\n    let value = 1 +\n        2\n}\n",
    );
}

#[test]
fn r04_chained_comparisons_rejected() {
    assert_rejected(
        "R04",
        "fn chained(left: i32, middle: i32, right: i32) -> bool {\n    return left < middle < right\n}\n",
    );
}

#[test]
fn r05_unparenthesized_struct_literal_in_header() {
    assert_rejected(
        "R05",
        "fn unparenthesized() -> bool {\n    if Point { x: 0, y: 0 }.x == 0 {\n        return true\n    }\n    return false\n}\n",
    );
}

#[test]
fn r06_detached_else_rejected() {
    assert_rejected(
        "R06",
        "fn detached_else(value: bool) {\n    if value {\n        return\n    }\n    else {\n        return\n    }\n}\n",
    );
}

#[test]
fn r07_detached_except_rejected() {
    assert_rejected(
        "R07",
        "fn detached_except() {\n    try { fail() } except Error { return }\n}\n",
    );
}

#[test]
fn r08_wildcard_binding_rejected() {
    assert_rejected("R08", "fn wildcard_binding() {\n    let _ = 1\n}\n");
}

// ----- S01-S03 : syntaxiquement valides -----

#[test]
fn s01_type_error_is_not_syntax() {
    assert_accepted(
        "S01",
        "fn invalid_addition() {\n    let value = true + 1\n}\n",
    );
}

#[test]
fn s02_await_in_sync_fn_is_not_syntax() {
    assert_accepted("S02", "fn invalid_await() {\n    let value = await 1\n}\n");
}

#[test]
fn s03_duplicate_field_is_not_syntax() {
    assert_accepted(
        "S03",
        "struct Point {\n    x: i32,\n}\n\nfn duplicate_field() {\n    let point = Point { x: 1, x: 2 }\n}\n",
    );
}

// ----- cas supplémentaires de robustesse -----

#[test]
fn precedence_and_associativity() {
    assert_accepted(
        "précédences",
        r#"fn ops(a: i32, b: i32, c: i32) -> i32 {
    let x = a + b * c - a / b % c
    let y = a << 2 >> 1 | b & c ^ a
    let z = !flag && -n + ~m * -p
    return x
}
"#,
    );
}

#[test]
fn generic_call_requires_paren() {
    // 'f < T > (x)' avec '<...>' suivi de '(' est un appel générique
    assert_accepted(
        "appel générique",
        "fn f<T>(x: T) -> T { return x }\nfn g() { let a = f<i32>(1) }\n",
    );
    // 'a < b' reste une comparaison
    assert_accepted(
        "comparaison",
        "fn g(a: i32, b: i32) -> bool { return a < b }\n",
    );
}

#[test]
fn type_forms() {
    assert_accepted(
        "types",
        r#"struct Wrap<T> {
    inner: T,
}
fn refs(a: &i32, b: &mut str, c: &'static [u8; 4], d: *const i8, e: *mut void, f: Option<Result<i32, E>>, g: string, h: str, i: Self) -> &T {
    return a
}
"#,
    );
}

#[test]
fn else_if_chain() {
    assert_accepted(
        "else if",
        r#"fn f(x: i32) -> i32 {
    if x == 0 {
        return 0
    } else if x == 1 {
        return 1
    } else {
        return 2
    }
}
"#,
    );
}

#[test]
fn postfix_operators() {
    assert_accepted(
        "postfix",
        r#"fn f() -> i32 {
    let a = make()?.field[0]
    let b = value as i64
    let c = opt?
    return a
}
"#,
    );
}

#[test]
fn multiline_call_and_array() {
    assert_accepted(
        "listes multilignes",
        r#"fn f() {
    let xs = [
        1,
        2,
    ]
    call(
        first,
        second,
    )
}
"#,
    );
}

#[test]
fn statements_on_one_line_rejected() {
    assert_rejected(
        "deux instructions même ligne",
        "fn f() {\n    let a = 1 let b = 2\n}\n",
    );
}

#[test]
fn match_trailing_comma() {
    assert_accepted(
        "match virgule",
        "fn f(x: i32) {\n    match x {\n        0 => { return },\n        _ => { return },\n    }\n}\n",
    );
}

#[test]
fn motifs_de_plage_et_litteraux_negatifs_acceptes() {
    assert_accepted(
        "plages",
        r#"fn f(n: i64, c: char) {
    match n {
        -10..0 => { return }
        0 => { return }
        1..=9 => { return }
        -1 => { return }
        _ => { return }
    }
    match c {
        'a'..='z' => { return }
        _ => { return }
    }
}
"#,
    );
}

#[test]
fn bornes_de_plage_invalides_rejetees() {
    assert_rejected(
        "plage flottante",
        r#"fn f(x: f64) {
    match x {
        1.5..3 => { return }
        _ => { return }
    }
}
"#,
    );
    assert_rejected(
        "bornes de natures différentes",
        r#"fn f(n: i64) {
    match n {
        1..'c' => { return }
        _ => { return }
    }
}
"#,
    );
    assert_rejected(
        "borne de fin manquante",
        r#"fn f(n: i64) {
    match n {
        1.. => { return }
        _ => { return }
    }
}
"#,
    );
    assert_rejected(
        "signe sans littéral",
        r#"fn f(n: i64) {
    match n {
        -x => { return }
        _ => { return }
    }
}
"#,
    );
}

// ----- littéraux entiers préfixés (nova.md §23.22) -----

#[test]
fn litteraux_hexadecimaux_octaux_binaires() {
    assert_accepted(
        "préfixes, séparateurs, suffixes, plage",
        r#"fn f(n: u8) -> u64 {
    let a = 0x428a2f98
    let b = 0XFF_ffu8
    let c = 0o777i64
    let d = 0b1010_1010
    let e = -0x10
    match n {
        0x00..0x80 => { return 0x1 }
        0b1000_0000..=0xff => { return 0o2 }
    }
}
"#,
    );
    for (nom, source, cause) in [
        (
            "préfixe seul",
            "fn f() { let a = 0x }",
            "littéral hexadécimal sans chiffre",
        ),
        (
            "binaire hors base",
            "fn f() { let a = 0b102 }",
            "chiffre invalide dans un littéral binaire",
        ),
        (
            "octal hors base",
            "fn f() { let a = 0o8 }",
            "chiffre invalide dans un littéral octal",
        ),
        (
            "lettre après le préfixe",
            "fn f() { let a = 0xZ }",
            "chiffre invalide dans un littéral hexadécimal",
        ),
        (
            "suffixe inconnu",
            "fn f() { let a = 0x1G }",
            "suffixe de littéral numérique invalide 'G'",
        ),
        (
            "pas de flottant hexadécimal",
            "fn f() { let a = 0x1.5 }",
            "attendu",
        ),
    ] {
        let diagnostics = check(source);
        assert!(
            diagnostics.iter().any(|d| d.contains(cause)),
            "{nom} : « {cause} » attendu, diagnostics :\n{}",
            diagnostics.join("\n")
        );
    }
}

// ----- boucle sur un itérateur (nova.md §23.47) -----

#[test]
fn for_sur_une_expression_sans_intervalle_est_accepte() {
    assert_accepted(
        "for-in",
        r#"fn f(it: i64) {
    for x in it {
        print(x)
    }
    for i in 0..3 {
        print(i)
    }
}"#,
    );
}

#[test]
fn for_sans_accolade_apres_l_iterable_est_rejete() {
    assert_rejected("for-in sans corps", "fn f(it: i64) {\n    for x in it\n}");
}

// ----- format (nova.md §23.48) : réécrit par le parseur -----

#[test]
fn format_avec_pieces_est_accepte() {
    assert_accepted(
        "format",
        r#"fn f(x: i64, nom: string) -> string {
    return format("a{}b{:>5}{nom}{0}{{z}}", x, 5)
}"#,
    );
}

#[test]
fn format_mal_forme_est_rejete() {
    for (nom, source) in [
        ("accolade ouvrante", "fn f(x: i64) { format(\"{\", x) }"),
        ("accolade fermante", "fn f(x: i64) { format(\"}\", x) }"),
        ("argument absent", "fn f(x: i64) { format(\"{} {}\", x) }"),
        ("argument inutilisé", "fn f(x: i64) { format(\"rien\", x) }"),
        ("nom invalide", "fn f(x: i64) { format(\"{a-b}\", x) }"),
        ("lu deux fois", "fn f(x: i64) { format(\"{0}{0}\", x + 1) }"),
    ] {
        assert_rejected(nom, source);
    }
}

#[test]
fn format_sans_chaine_litterale_reste_un_appel_ordinaire() {
    // `format` n'est réécrit que si le premier argument est un littéral texte
    assert_accepted("format ordinaire", "fn f(x: i64) { format(x) }");
}

// ----- `format` déclaré ou importé par l'utilisateur (nova.md §23.48) -----

#[test]
fn format_avec_chaine_malformee_est_refuse_sans_declaration_utilisateur() {
    // témoin : sans `fn format` dans le fichier, `{` seul est une erreur de syntaxe
    assert_rejected(
        "format malformé",
        r#"fn main() -> i32 {
    let s = format("{", 1)
    return 0
}
"#,
    );
}

#[test]
fn format_libre_de_l_utilisateur_n_est_pas_reecrit() {
    assert_accepted(
        "fn format libre",
        r#"fn format(modele: &str, n: i64) -> i64 {
    return n
}

fn main() -> i32 {
    let r: i64 = format("{", 1)
    return 0
}
"#,
    );
}

#[test]
fn format_importe_n_est_pas_reecrit() {
    assert_accepted(
        "use …::format",
        r#"use util::format;

fn main() -> i32 {
    let r = format("{", 1)
    return 0
}
"#,
    );
}

#[test]
fn methode_nommee_format_ne_desactive_pas_la_reecriture() {
    // `fn format(&self)` est une méthode : le `format("{", …)` libre reste réécrit
    assert_rejected(
        "méthode format",
        r#"struct S {
    n: i64,
}

impl S {
    fn format(&self) -> i64 {
        return self.n
    }
}

fn main() -> i32 {
    let s = format("{", 1)
    return 0
}
"#,
    );
}
