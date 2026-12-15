//! V2.7 — interfaces et bornes génériques : syntaxe, conformité des `impl`,
//! bornes aux sites d'appel, méthodes sur un paramètre de type borné, méthodes
//! par défaut, `impl` pour types primitifs, et ownership à travers ces appels.
//! Le style négatif (un programme qui doit être *rejeté*) compte autant que le
//! positif.

use nova_frontend::ownership::analyze;
use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;
use nova_frontend::types;

/// Tous les diagnostics (resolve + types + ownership) d'un programme.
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

const SHAPE: &str = r#"
interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
}

struct Circle { r: f64 }
struct Square { s: f64 }

impl Shape for Circle {
    fn area(&self) -> f64 { return self.r * self.r * 3.0 }
    fn scale(&mut self, k: f64) { self.r = self.r * k }
}

impl Shape for Square {
    fn area(&self) -> f64 { return self.s * self.s }
    fn scale(&mut self, k: f64) { self.s = self.s * k }
}
"#;

fn avec_shape(suite: &str) -> String {
    format!("{SHAPE}\n{suite}")
}

// ---------------------------------------------------------------- positifs

#[test]
fn interface_et_impl_sont_acceptes() {
    accepte(SHAPE);
}

#[test]
fn fonction_generique_bornee_est_acceptee() {
    accepte(&avec_shape(
        r#"
fn total<T: Shape>(a: &T, b: &T) -> f64 {
    return a.area() + b.area()
}
fn grow<T: Shape>(x: &mut T) {
    x.scale(2.0)
}
fn main() {
    let mut c = Circle { r: 1.0 }
    let d = Circle { r: 2.0 }
    let t = total(&c, &d)
    grow(&mut c)
}
"#,
    ));
}

#[test]
fn appel_direct_de_methode_d_interface_sur_un_type_concret() {
    accepte(&avec_shape(
        r#"
fn main() {
    let c = Circle { r: 1.0 }
    let a: f64 = c.area()
}
"#,
    ));
}

#[test]
fn bornes_multiples_avec_plus() {
    accepte(&avec_shape(
        r#"
interface Named {
    fn id(&self) -> i64
}
impl Named for Circle {
    fn id(&self) -> i64 { return 7 }
}
fn describe<T: Shape + Named>(x: &T) -> f64 {
    let n: i64 = x.id()
    return x.area()
}
fn main() {
    let c = Circle { r: 1.0 }
    let d = describe(&c)
}
"#,
    ));
}

#[test]
fn borne_sur_un_impl_generique() {
    accepte(&avec_shape(
        r#"
struct Holder<T> { item: T }
impl<T: Shape> Holder<T> {
    fn area_of_item(&self) -> f64 {
        return self.item.area()
    }
}
fn main() {
    let h = Holder { item: Square { s: 2.0 } }
    let a: f64 = h.area_of_item()
}
"#,
    ));
}

#[test]
fn interface_generique_avec_argument_de_type() {
    accepte(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}
struct Meters { v: f64 }
impl Convert<i64> for Meters {
    fn convert(&self) -> i64 { return 3 }
}
fn use_it<T: Convert<i64>>(x: &T) -> i64 {
    return x.convert()
}
fn main() {
    let m = Meters { v: 1.5 }
    let n: i64 = use_it(&m)
}
"#,
    );
}

#[test]
fn impl_pour_type_primitif() {
    accepte(
        r#"
interface Double {
    fn double(&self) -> Self
}
impl Double for i64 {
    fn double(&self) -> i64 { return *self * 2 }
}
fn twice<T: Double>(x: &T) -> T {
    return x.double()
}
fn main() {
    let a: i64 = 21
    let b: i64 = twice(&a)
    let c: i64 = a.double()
}
"#,
    );
}

#[test]
fn methodes_par_defaut_sont_heritees() {
    accepte(
        r#"
interface Ord {
    fn less(&self, other: &Self) -> bool
    fn greater(&self, other: &Self) -> bool {
        return other.less(self)
    }
}
impl Ord for i64 {
    fn less(&self, other: &i64) -> bool { return *self < *other }
}
fn main() {
    let a: i64 = 1
    let b: i64 = 2
    let g: bool = a.greater(&b)
}
"#,
    );
}

#[test]
fn impl_generique_conditionnel_satisfait_la_borne() {
    accepte(&avec_shape(
        r#"
struct Pair<T> { first: T, second: T }
impl<T: Shape> Shape for Pair<T> {
    fn area(&self) -> f64 { return self.first.area() + self.second.area() }
    fn scale(&mut self, k: f64) {
        self.first.scale(k)
        self.second.scale(k)
    }
}
fn total<S: Shape>(s: &S) -> f64 { return s.area() }
fn main() {
    let p = Pair { first: Circle { r: 1.0 }, second: Circle { r: 2.0 } }
    let t = total(&p)
}
"#,
    ));
}

// ---------------------------------------------------------------- négatifs

#[test]
fn methode_requise_manquante() {
    rejette(
        r#"
interface Shape {
    fn area(&self) -> f64
    fn scale(&mut self, k: f64)
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn area(&self) -> f64 { return self.r }
}
"#,
        "méthode requise 'scale'",
    );
}

#[test]
fn methode_etrangere_a_l_interface() {
    rejette(
        r#"
interface Shape {
    fn area(&self) -> f64
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn area(&self) -> f64 { return self.r }
    fn perimeter(&self) -> f64 { return 0.0 }
}
"#,
        "n'appartient pas à l'interface",
    );
}

#[test]
fn type_de_retour_non_conforme() {
    rejette(
        r#"
interface Shape {
    fn area(&self) -> f64
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn area(&self) -> i64 { return 1 }
}
"#,
        "ne respecte pas l'interface",
    );
}

#[test]
fn type_de_parametre_non_conforme() {
    rejette(
        r#"
interface Shape {
    fn scale(&mut self, k: f64)
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn scale(&mut self, k: i64) { }
}
"#,
        "paramètre 1",
    );
}

#[test]
fn receveur_non_conforme() {
    rejette(
        r#"
interface Shape {
    fn scale(&mut self, k: f64)
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn scale(&self, k: f64) { }
}
"#,
        "receveur",
    );
}

#[test]
fn nombre_de_parametres_non_conforme() {
    rejette(
        r#"
interface Shape {
    fn scale(&mut self, k: f64)
}
struct Circle { r: f64 }
impl Shape for Circle {
    fn scale(&mut self) { }
}
"#,
        "paramètre(s) attendu(s)",
    );
}

#[test]
fn interface_inconnue() {
    rejette(
        r#"
struct Circle { r: f64 }
impl Fantome for Circle {
    fn area(&self) -> f64 { return 1.0 }
}
"#,
        "interface 'Fantome' inconnue",
    );
}

#[test]
fn arite_des_arguments_de_l_interface() {
    rejette(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}
struct Meters { v: f64 }
impl Convert for Meters {
    fn convert(&self) -> i64 { return 3 }
}
"#,
        "argument(s) de type",
    );
}

#[test]
fn borne_non_satisfaite_a_l_appel() {
    rejette(
        &avec_shape(
            r#"
struct Rock { w: f64 }
fn total<T: Shape>(a: &T) -> f64 { return a.area() }
fn main() {
    let r = Rock { w: 1.0 }
    let t = total(&r)
}
"#,
        ),
        "n'implémente pas l'interface 'Shape'",
    );
}

#[test]
fn borne_non_satisfaite_par_un_primitif() {
    rejette(
        &avec_shape(
            r#"
fn total<T: Shape>(a: &T) -> f64 { return a.area() }
fn main() {
    let n: i64 = 3
    let t = total(&n)
}
"#,
        ),
        "n'implémente pas l'interface 'Shape'",
    );
}

#[test]
fn methode_sur_parametre_sans_borne() {
    rejette(
        &avec_shape(
            r#"
fn total<T>(a: &T) -> f64 { return a.area() }
"#,
        ),
        "introuvable sur le paramètre de type 'T'",
    );
}

#[test]
fn methode_hors_des_bornes_du_parametre() {
    rejette(
        &avec_shape(
            r#"
interface Named {
    fn id(&self) -> i64
}
fn total<T: Shape>(a: &T) -> i64 { return a.id() }
"#,
        ),
        "introuvable sur le paramètre de type 'T'",
    );
}

#[test]
fn methode_mut_sur_reference_partagee_bornee() {
    rejette(
        &avec_shape(
            r#"
fn grow<T: Shape>(x: &T) {
    x.scale(2.0)
}
"#,
        ),
        "&mut self",
    );
}

#[test]
fn mauvais_argument_dans_un_appel_d_interface() {
    rejette(
        &avec_shape(
            r#"
fn grow<T: Shape>(x: &mut T) {
    x.scale(true)
}
"#,
        ),
        "type inattendu pour argument",
    );
}

#[test]
fn borne_d_impl_non_satisfaite() {
    rejette(
        &avec_shape(
            r#"
struct Holder<T> { item: T }
impl<T: Shape> Holder<T> {
    fn area_of_item(&self) -> f64 { return self.item.area() }
}
struct Rock { w: f64 }
fn main() {
    let h = Holder { item: Rock { w: 1.0 } }
    let a: f64 = h.area_of_item()
}
"#,
        ),
        "n'implémente pas l'interface 'Shape'",
    );
}

#[test]
fn impl_conditionnel_dont_la_borne_manque() {
    rejette(
        &avec_shape(
            r#"
struct Pair<T> { first: T, second: T }
impl<T: Shape> Shape for Pair<T> {
    fn area(&self) -> f64 { return self.first.area() + self.second.area() }
    fn scale(&mut self, k: f64) { }
}
struct Rock { w: f64 }
fn total<S: Shape>(s: &S) -> f64 { return s.area() }
fn main() {
    let p = Pair { first: Rock { w: 1.0 }, second: Rock { w: 2.0 } }
    let t = total(&p)
}
"#,
        ),
        "n'implémente pas l'interface 'Shape'",
    );
}

#[test]
fn methode_par_defaut_qui_n_existe_pas_dans_l_impl() {
    // la méthode par défaut appelle `less`, que l'impl oublie : rejeté, et le
    // diagnostic vise la méthode requise manquante
    rejette(
        r#"
interface Ord {
    fn less(&self, other: &Self) -> bool
    fn greater(&self, other: &Self) -> bool {
        return other.less(self)
    }
}
struct V { n: i64 }
impl Ord for V {
    fn greater(&self, other: &V) -> bool { return false }
}
"#,
        "méthode requise 'less'",
    );
}

// --------------------------------------------------------------- ownership

#[test]
fn deplacer_deux_fois_un_parametre_borne_est_refuse() {
    rejette(
        &avec_shape(
            r#"
fn eat<T: Shape>(x: T) { }
fn twice<T: Shape>(x: T) {
    eat(x)
    eat(x)
}
"#,
        ),
        "après son déplacement",
    );
}

#[test]
fn emprunt_mutable_pendant_un_appel_d_interface_est_exclusif() {
    rejette(
        &avec_shape(
            r#"
fn main() {
    let mut c = Circle { r: 1.0 }
    let r = &mut c
    let a: f64 = c.area()
    r.scale(2.0)
}
"#,
        ),
        "mutablement emprunté pendant l'appel de 'area'",
    );
}

#[test]
fn reference_renvoyee_par_une_methode_d_interface_emprunte_le_receveur() {
    // `first(&self) -> &i64` : tant que `r` vit, `c` ne peut être modifié
    rejette(
        r#"
interface Holder {
    fn first(&self) -> &i64
}
struct Cell { v: i64 }
impl Holder for Cell {
    fn first(&self) -> &i64 { return &self.v }
}
fn peek<'a, T: Holder>(x: &'a T) -> &'a i64 {
    return x.first()
}
fn main() {
    let mut c = Cell { v: 1 }
    let r = peek(&c)
    c.v = 5
    let z: i64 = *r
}
"#,
        "emprunt",
    );
}

#[test]
fn reference_renvoyee_par_une_methode_d_interface_sans_conflit() {
    accepte(
        r#"
interface Holder {
    fn first(&self) -> &i64
}
struct Cell { v: i64 }
impl Holder for Cell {
    fn first(&self) -> &i64 { return &self.v }
}
fn peek<'a, T: Holder>(x: &'a T) -> &'a i64 {
    return x.first()
}
fn main() {
    let mut c = Cell { v: 1 }
    let r = peek(&c)
    let z: i64 = *r
    c.v = 5
}
"#,
    );
}

/// Diagnostics de `resolve::collect` seuls (les erreurs de déclaration).
fn declaration(source: &str) -> Vec<String> {
    let file = SourceFile::new("test.nova", source.to_string());
    let output = parse(&file);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    let (_, diags) = resolve::collect(&output.file);
    diags.iter().map(|d| d.cause.clone()).collect()
}

#[test]
fn impl_inherent_sur_un_primitif_est_accepte() {
    accepte(
        r#"
impl i64 {
    fn double(&self) -> i64 { return *self * 2 }
}
fn main() {
    let a: i64 = 21
    let b: i64 = a.double()
}
"#,
    );
}

#[test]
fn fonction_associee_sans_receveur_est_declarable_dans_une_interface() {
    let errors = declaration(
        r#"
interface Maker {
    fn make() -> Self
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn impl_pour_une_reference_ou_un_tableau_est_refuse() {
    let errors = declaration(
        r#"
interface Show {
    fn show(&self) -> i64
}
impl Show for &i64 {
    fn show(&self) -> i64 { return 1 }
}
impl Show for [i64; 3] {
    fn show(&self) -> i64 { return 2 }
}
"#,
    );
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.contains("ne peut cibler qu'un struct, un enum ou un type primitif"))
            .count(),
        2,
        "{errors:?}"
    );
    // et plus aucune fonction libre fantôme `show`
    assert!(
        !errors.iter().any(|e| e.contains("déjà définie")),
        "{errors:?}"
    );
}

#[test]
fn interface_declaree_deux_fois_est_refusee() {
    let errors = declaration(
        r#"
interface Shape {
    fn area(&self) -> f64
}
interface Shape {
    fn perimeter(&self) -> f64
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déclaration en double")),
        "{errors:?}"
    );
}

#[test]
fn methode_declaree_deux_fois_dans_une_interface_est_refusee() {
    let errors = declaration(
        r#"
interface Shape {
    fn area(&self) -> f64
    fn area(&self) -> f64
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déclarée deux fois")),
        "{errors:?}"
    );
}

// ---------------------------------------------------------------- surcharge

const DISPLAY_DEBUG: &str = r#"
interface Display {
    fn fmt(&self) -> i64
    fn twice(&self) -> i64 { return self.fmt() * 2 }
}
interface Debug {
    fn fmt(&self) -> i64
}
struct Item { v: i64 }
impl Display for Item { fn fmt(&self) -> i64 { return 1 } }
impl Debug for Item { fn fmt(&self) -> i64 { return 2 } }
"#;

#[test]
fn deux_interfaces_peuvent_partager_un_nom_de_methode() {
    accepte(DISPLAY_DEBUG);
}

#[test]
fn appel_direct_ambigu_est_refuse_avec_une_aide() {
    rejette(
        &format!("{DISPLAY_DEBUG}\nfn main() {{ let it = Item {{ v: 1 }}\n let a = it.fmt() }}"),
        "méthode 'fmt' ambiguë sur 'Item'",
    );
}

#[test]
fn appel_qualifie_leve_l_ambiguite() {
    accepte(&format!(
        r#"{DISPLAY_DEBUG}
fn main() {{
    let it = Item {{ v: 1 }}
    let a: i64 = Display::fmt(&it)
    let b: i64 = Debug::fmt(&it)
}}
"#
    ));
}

#[test]
fn les_bornes_choisissent_l_interface() {
    accepte(&format!(
        r#"{DISPLAY_DEBUG}
fn show<T: Display>(x: &T) -> i64 {{ return x.fmt() }}
fn dbg<T: Debug>(x: &T) -> i64 {{ return x.fmt() }}
fn main() {{
    let it = Item {{ v: 1 }}
    let a = show(&it)
    let b = dbg(&it)
}}
"#
    ));
}

#[test]
fn deux_bornes_qui_partagent_la_methode_sont_ambigues() {
    rejette(
        &format!("{DISPLAY_DEBUG}\nfn both<T: Display + Debug>(x: &T) -> i64 {{ return x.fmt() }}"),
        "ambiguë sur le paramètre de type 'T'",
    );
    accepte(&format!(
        "{DISPLAY_DEBUG}\nfn both<T: Display + Debug>(x: &T) -> i64 {{ return Display::fmt(x) + Debug::fmt(x) }}"
    ));
}

#[test]
fn la_methode_inherente_prime_sur_celle_d_une_interface() {
    accepte(
        r#"
interface Show {
    fn show(&self) -> f64
}
struct Item { v: i64 }
impl Item {
    fn show(&self) -> i64 { return self.v }
}
impl Show for Item {
    fn show(&self) -> f64 { return 1.5 }
}
fn main() {
    let it = Item { v: 1 }
    let a: i64 = it.show()
    let b: f64 = Show::show(&it)
}
"#,
    );
}

#[test]
fn appel_qualifie_sur_un_type_qui_n_implemente_pas_l_interface() {
    rejette(
        &format!(
            "{DISPLAY_DEBUG}\nstruct Rock {{ w: i64 }}\nfn main() {{ let r = Rock {{ w: 1 }}\n let a = Display::fmt(&r) }}"
        ),
        "n'implémente pas l'interface 'Display'",
    );
}

#[test]
fn meme_interface_avec_deux_arguments_pour_un_type() {
    let base = r#"
interface Convert<T> {
    fn convert(&self) -> T
}
struct Meters { v: i64 }
impl Convert<i64> for Meters { fn convert(&self) -> i64 { return self.v } }
impl Convert<bool> for Meters { fn convert(&self) -> bool { return self.v > 0 } }
fn as_int<T: Convert<i64>>(x: &T) -> i64 { return x.convert() }
fn as_bool<T: Convert<bool>>(x: &T) -> bool { return x.convert() }
"#;
    accepte(&format!(
        "{base}\nfn main() {{ let m = Meters {{ v: 3 }}\n let a: i64 = as_int(&m)\n let b: bool = as_bool(&m) }}"
    ));
    // sans borne qui précise l'argument, l'appel direct reste ambigu
    rejette(
        &format!("{base}\nfn main() {{ let m = Meters {{ v: 3 }}\n let a = m.convert() }}"),
        "ambiguë",
    );
    // et l'interface qualifiée seule ne choisit pas entre ses deux instances
    rejette(
        &format!(
            "{base}\nfn main() {{ let m = Meters {{ v: 3 }}\n let a = Convert::convert(&m) }}"
        ),
        "implémentée plusieurs fois",
    );
}

#[test]
fn borne_dont_l_argument_n_est_pas_implemente() {
    rejette(
        r#"
interface Convert<T> {
    fn convert(&self) -> T
}
struct Meters { v: i64 }
impl Convert<i64> for Meters { fn convert(&self) -> i64 { return self.v } }
fn as_bool<T: Convert<bool>>(x: &T) -> bool { return x.convert() }
fn main() {
    let m = Meters { v: 3 }
    let b = as_bool(&m)
}
"#,
        "n'implémente pas l'interface 'Convert'",
    );
}

#[test]
fn impl_en_double_de_la_meme_interface_est_refuse() {
    let errors = declaration(
        r#"
interface Show {
    fn show(&self) -> i64
}
struct Item { v: i64 }
impl Show for Item { fn show(&self) -> i64 { return 1 } }
impl Show for Item { fn show(&self) -> i64 { return 2 } }
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("déjà définie pour ce type par une autre implémentation")),
        "{errors:?}"
    );
}

#[test]
fn methode_declaree_deux_fois_dans_un_impl_est_refusee() {
    let errors = declaration(
        r#"
struct Item { v: i64 }
impl Item {
    fn get(&self) -> i64 { return 1 }
    fn get(&self) -> i64 { return 2 }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("déjà définie pour ce type")),
        "{errors:?}"
    );
}

// ------------------------------------------------------------------- where

/// Diagnostics de syntaxe d'un programme (la clause `where` s'analyse au parseur).
fn syntaxe(source: &str) -> Vec<String> {
    let file = SourceFile::new("test.nova", source.to_string());
    parse(&file)
        .diagnostics
        .iter()
        .map(|d| d.cause.clone())
        .collect()
}

#[test]
fn where_equivaut_aux_bornes_en_ligne() {
    // `where` sur une fonction, sur un `impl`, sur plusieurs lignes, plusieurs bornes
    accepte(&avec_shape(
        r#"
interface Named {
    fn id(&self) -> i64
}
impl Named for Circle { fn id(&self) -> i64 { return 7 } }

fn describe<T>(x: &T) -> f64 where T: Shape + Named {
    let n: i64 = x.id()
    return x.area()
}

fn multi<A, B>(a: &A, b: &B) -> f64
where
    A: Shape,
    B: Shape + Named,
{
    return a.area() + b.area()
}

struct Holder<T> { item: T }

impl<T> Holder<T> where T: Shape {
    fn area_of(&self) -> f64 { return self.item.area() }
}

struct Pair<T> { a: T, b: T }

impl<T> Shape for Pair<T>
where
    T: Shape
{
    fn area(&self) -> f64 { return self.a.area() + self.b.area() }
    fn scale(&mut self, k: f64) { self.a.scale(k) }
}

fn main() {
    let c = Circle { r: 1.0 }
    let x = describe(&c)
    let y = multi(&c, &c)
    let h = Holder { item: Circle { r: 2.0 } }
    let z = h.area_of()
}
"#,
    ));
}

#[test]
fn where_est_verifie_comme_une_borne() {
    // la borne posée par `where` est exigée à l'appel
    rejette(
        &avec_shape(
            r#"
struct Rock { w: f64 }
fn total<T>(a: &T) -> f64 where T: Shape { return a.area() }
fn main() {
    let r = Rock { w: 1.0 }
    let t = total(&r)
}
"#,
        ),
        "n'implémente pas l'interface 'Shape'",
    );
    // et sans elle, la méthode n'existe pas sur `T`
    rejette(
        &avec_shape("fn total<T>(a: &T) -> f64 { return a.area() }"),
        "introuvable sur le paramètre de type 'T'",
    );
}

#[test]
fn where_sur_un_parametre_inconnu_est_refuse() {
    let errors = syntaxe("fn f<T>(x: &T) where U: Shape { }");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("paramètre de type 'U' inconnu dans la clause `where`")),
        "{errors:?}"
    );
}

#[test]
fn where_de_methode_sur_un_parametre_d_impl_est_refuse_avec_une_aide() {
    let errors = syntaxe(
        r#"
struct Holder<T> { item: T }
impl<T> Holder<T> {
    fn show(&self) where T: Shape { }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("paramètre de l'`impl` : la borne se pose sur l'`impl`")),
        "{errors:?}"
    );
}

#[test]
fn where_n_accepte_que_des_bornes_sur_un_parametre() {
    // `Vec<T>: Shape` n'est pas une borne de paramètre
    let errors = syntaxe("fn f<T>(x: &T) where Vec<T>: Shape { }");
    assert!(!errors.is_empty(), "devrait être refusé");
}

#[test]
fn where_est_un_mot_reserve() {
    let errors = syntaxe("fn f() { let where: i64 = 1 }");
    assert!(
        !errors.is_empty(),
        "`where` ne peut plus nommer une variable"
    );
}

// ------------------------------------------------------ fonctions associées

const ZERO: &str = r#"
interface Zero {
    fn zero() -> Self
    fn is_zero(&self) -> bool
}
struct Meters { v: i64 }
impl Zero for i64 {
    fn zero() -> i64 { return 0 }
    fn is_zero(&self) -> bool { return *self == 0 }
}
impl Zero for Meters {
    fn zero() -> Meters { return Meters { v: 0 } }
    fn is_zero(&self) -> bool { return self.v == 0 }
}
"#;

#[test]
fn fonction_associee_d_interface_est_acceptee() {
    accepte(&format!(
        r#"{ZERO}
fn make<T: Zero>() -> T {{ return T::zero() }}
fn main() {{
    let a: i64 = make()
    let m: Meters = make()
    let z: Meters = Meters::zero()
    let n: i64 = i64::zero()
}}
"#
    ));
}

#[test]
fn fonction_associee_sur_parametre_non_borne() {
    rejette(
        &format!("{ZERO}\nfn make<T>() -> T {{ return T::zero() }}"),
        "fonction associée 'zero' introuvable sur le paramètre de type 'T'",
    );
}

#[test]
fn methode_a_receveur_appelee_comme_fonction_associee() {
    rejette(
        &format!("{ZERO}\nfn f<T: Zero>(x: &T) -> bool {{ return T::is_zero(x) }}"),
        "prend un receveur",
    );
}

#[test]
fn impl_dont_la_fonction_associee_a_un_receveur() {
    rejette(
        r#"
interface Zero {
    fn zero() -> Self
}
struct Meters { v: i64 }
impl Zero for Meters {
    fn zero(&self) -> Meters { return Meters { v: 0 } }
}
"#,
        "receveur",
    );
}

#[test]
fn impl_qui_oublie_la_fonction_associee() {
    rejette(
        r#"
interface Zero {
    fn zero() -> Self
}
struct Meters { v: i64 }
impl Zero for Meters {
}
"#,
        "méthode requise 'zero'",
    );
}

#[test]
fn fonction_associee_hors_objet_interface() {
    // `zero()` n'a pas de receveur : elle ne figure pas dans une vtable
    rejette(
        &format!("{ZERO}\nfn f(x: &dyn Zero) {{ let y = x.zero() }}"),
        "n'est pas appelable sur 'dyn Zero'",
    );
}

#[test]
fn mauvais_nombre_d_arguments_d_une_fonction_associee() {
    rejette(
        &format!("{ZERO}\nfn main() {{ let m = Meters::zero(3) }}"),
        "attend 0 argument(s), 1 fourni(s)",
    );
}

// --------------------------------------------------------------- littéraux

const GENERIC_LITERALS: &str = r#"
fn id<T>(x: T) -> T { return x }
struct Wrapper<T> { inner: T }
impl<T> Wrapper<T> {
    fn new(inner: T) -> Wrapper<T> { return Wrapper { inner: inner } }
    fn pick<U>(&self, other: U) -> U { return other }
}
"#;

#[test]
fn litteral_nu_prend_le_type_attendu_du_resultat() {
    accepte(&format!(
        r#"{GENERIC_LITERALS}
fn main() {{
    let a: i64 = id(77)
    let b: u8 = id(200)
    let c: f64 = id(2.5)
    let w: Wrapper<i64> = Wrapper::new(5)
    let w2 = Wrapper::new(3)
    let d: i64 = w.pick(88)
}}
"#
    ));
}

#[test]
fn litteral_sans_type_attendu_reste_i32() {
    // sans contexte, `9` est un `i32` : on ne peut pas le ranger dans un i64
    rejette(
        &format!("{GENERIC_LITERALS}\nfn main() {{ let x = id(9)\n let y: i64 = x }}"),
        "type inattendu pour initialisation : 'i32' au lieu de 'i64'",
    );
}

#[test]
fn argument_type_prime_sur_le_type_attendu() {
    // un argument typé fixe `T` : le type attendu ne le contredit pas en silence
    rejette(
        &format!("{GENERIC_LITERALS}\nfn main() {{ let k: i32 = 4\n let a: i64 = id(k) }}"),
        "type inattendu",
    );
}

#[test]
fn litteral_incompatible_avec_le_type_attendu_est_refuse() {
    rejette(
        &format!("{GENERIC_LITERALS}\nfn main() {{ let s: string = id(5) }}"),
        "type inattendu",
    );
}
