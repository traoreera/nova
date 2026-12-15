//! V2.7 — objets-interface : `&dyn I`, `&mut dyn I`, coercion `&T → &dyn I`,
//! appel par vtable, objet-sûreté, absence de taille, ownership à travers la
//! coercion. Le style négatif (programme à *rejeter*) compte autant que le positif.

use nova_frontend::ownership::analyze;
use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;
use nova_frontend::types;

fn diagnostics(source: &str) -> Vec<String> {
    let file = SourceFile::new("test.nova", source.to_string());
    let output = parse(&file);
    assert!(
        output.diagnostics.is_empty(),
        "syntaxe : {:?}",
        output.diagnostics
    );
    let (program, mut diags) = resolve::collect(&output.file);
    let (type_diags, env) = types::check_typed(&output.file, &program);
    diags.extend(type_diags);
    if diags.is_empty() {
        diags.extend(analyze(&file, &output.file, Some(&env), Some(&program)).diagnostics);
    }
    diags.iter().map(|d| d.cause.clone()).collect()
}

fn accepte(source: &str) {
    let errors = diagnostics(source);
    assert!(errors.is_empty(), "{errors:?}");
}

fn rejette(source: &str, fragment: &str) {
    let errors = diagnostics(source);
    assert!(
        errors.iter().any(|e| e.contains(fragment)),
        "attendu un diagnostic contenant {fragment:?}, obtenu {errors:?}"
    );
}

const BASE: &str = r#"
interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
    fn describe(&self) -> i64 { return 100 }
    fn consume(self) -> f64 { return 1.0 }
    fn pick<T>(&self, x: T) -> T { return x }
    fn same(&self, other: &Self) -> bool { return true }
}

struct Circle { r: f64 }
struct Rock { w: f64 }

impl Shape for Circle {
    fn area(&self) -> f64 { return self.r * 3.0 }
    fn scale(&mut self, k: f64) { self.r = self.r * k }
}

fn area_of(s: &dyn Shape) -> f64 { return s.area() }
fn grow(s: &mut dyn Shape) { s.scale(2.0) }
"#;

fn avec_base(suite: &str) -> String {
    format!("{BASE}\n{suite}")
}

// ---------------------------------------------------------------- positifs

#[test]
fn reference_vers_objet_interface_en_argument() {
    accepte(&avec_base(
        r#"
fn main() {
    let mut c = Circle { r: 1.0 }
    let a = area_of(&c)
    grow(&mut c)
    let b = area_of(&mut c)
}
"#,
    ));
}

#[test]
fn let_avec_annotation_et_appel_de_methode() {
    accepte(&avec_base(
        r#"
fn main() {
    let c = Circle { r: 1.0 }
    let d: &dyn Shape = &c
    let a: f64 = d.area()
    let n: i64 = d.describe()
}
"#,
    ));
}

#[test]
fn objet_interface_dans_un_champ_un_retour_et_une_option() {
    accepte(&avec_base(
        r#"
struct Holder<'a> { shape: &'a dyn Shape }
fn pick<'a>(a: &'a Circle) -> &'a dyn Shape { return a }
fn main() {
    let c = Circle { r: 1.0 }
    let h = Holder { shape: &c }
    let a = h.shape.area()
    let o: Option<&dyn Shape> = Some(&c)
    let p: Option<&dyn Shape> = None
}
"#,
    ));
}

#[test]
fn coercion_depuis_un_parametre_borne() {
    accepte(&avec_base(
        r#"
fn via<T: Shape>(x: &T) -> f64 {
    let d: &dyn Shape = x
    return d.area()
}
fn main() {
    let c = Circle { r: 1.0 }
    let a = via(&c)
}
"#,
    ));
}

#[test]
fn interface_generique_en_objet() {
    accepte(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}
struct Meters { v: i64 }
impl Convert<i64> for Meters { fn convert(&self) -> i64 { return self.v } }
fn conv(c: &dyn Convert<i64>) -> i64 { return c.convert() }
fn main() {
    let m = Meters { v: 3 }
    let n: i64 = conv(&m)
}
"#,
    );
}

#[test]
fn methode_par_defaut_qui_prend_un_objet_interface() {
    accepte(
        r#"
interface Shape {
    fn area(&self) -> f64
    fn combine(&self, other: &dyn Shape) -> f64 { return self.area() + other.area() }
}
struct Circle { r: f64 }
impl Shape for Circle { fn area(&self) -> f64 { return self.r } }
fn main() {
    let a = Circle { r: 1.0 }
    let b = Circle { r: 2.0 }
    let t: f64 = a.combine(&b)
}
"#,
    );
}

// ---------------------------------------------------------------- négatifs

#[test]
fn type_qui_n_implemente_pas_l_interface() {
    rejette(
        &avec_base("fn main() { let r = Rock { w: 1.0 }\n let a = area_of(&r) }"),
        "n'implémente pas l'interface 'Shape' : coercion vers 'dyn Shape' impossible",
    );
}

#[test]
fn reference_partagee_vers_objet_mutable() {
    rejette(
        &avec_base("fn main() { let c = Circle { r: 1.0 }\n grow(&c) }"),
        "exige `&mut`",
    );
}

#[test]
fn methode_mutante_sur_objet_partage() {
    rejette(
        &avec_base("fn f(s: &dyn Shape) { s.scale(2.0) }"),
        "(&mut self) sur une référence partagée",
    );
}

#[test]
fn objet_interface_par_valeur_n_a_pas_de_taille() {
    for source in [
        "fn f(s: dyn Shape) { }",
        "fn f() -> dyn Shape { return 1 }",
        "struct H { s: dyn Shape }",
    ] {
        rejette(&avec_base(source), "n'a pas de taille connue");
    }
    rejette(
        &avec_base("fn main() { let c = Circle { r: 1.0 }\n let d: dyn Shape = c }"),
        "n'a pas de taille connue",
    );
    // ni l'option d'un objet nu
    rejette(
        &avec_base("fn f(v: Option<dyn Shape>) { }"),
        "n'a pas de taille connue",
    );
}

#[test]
fn methodes_non_objet_surs_ne_sont_pas_appelables() {
    for (call, name) in [
        ("s.consume()", "consume"),
        ("s.pick(1)", "pick"),
        ("s.same(s)", "same"),
    ] {
        rejette(
            &avec_base(&format!("fn f(s: &dyn Shape) {{ let x = {call} }}")),
            &format!("la méthode '{name}' n'est pas appelable sur 'dyn Shape'"),
        );
    }
}

#[test]
fn methode_inconnue_et_interface_inconnue() {
    rejette(
        &avec_base("fn f(s: &dyn Shape) { let x = s.nope() }"),
        "méthode 'nope' introuvable sur 'dyn Shape'",
    );
    rejette(
        &avec_base("fn f(s: &dyn Fantome) { }"),
        "interface 'Fantome' inconnue",
    );
}

#[test]
fn mauvais_nombre_d_arguments_d_interface() {
    rejette(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}
fn f(c: &dyn Convert) { }
"#,
        "attend 1 argument(s) de type, 0 fourni(s)",
    );
}

// --------------------------------------------------------------- ownership

#[test]
fn reference_pendante_a_travers_une_coercion() {
    rejette(
        &avec_base(
            r#"
fn escape<'a>() -> &'a dyn Shape {
    let c = Circle { r: 1.0 }
    return &c
}
"#,
        ),
        "ne provient pas d'une durée de vie liée à la signature",
    );
}

#[test]
fn modification_pendant_qu_un_objet_interface_emprunte() {
    rejette(
        &avec_base(
            r#"
fn main() {
    let mut c = Circle { r: 1.0 }
    let a: &dyn Shape = &c
    c.r = 5.0
    let x = a.area()
}
"#,
        ),
        "pendant qu'il est emprunté",
    );
}

#[test]
fn deux_emprunts_mutables_d_objets_interface() {
    rejette(
        &avec_base(
            r#"
fn main() {
    let mut c = Circle { r: 1.0 }
    let a: &mut dyn Shape = &mut c
    let b: &mut dyn Shape = &mut c
    a.scale(2.0)
    b.scale(2.0)
}
"#,
        ),
        "mutablement emprunté",
    );
}
