use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;
use nova_frontend::types;

fn check(source: &str) -> Vec<String> {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(
        output.diagnostics.is_empty(),
        "syntaxe : {:?}",
        output.diagnostics
    );
    let (program, resolve_diags) = resolve::collect(&output.file);
    assert!(resolve_diags.is_empty(), "resolve : {resolve_diags:?}");
    types::check(&output.file, &program)
        .iter()
        .map(|d| d.cause.clone())
        .collect()
}

#[test]
fn programme_simple_accepte() {
    let errors = check(
        r#"
fn add(a: i32, b: i32) -> i32 {
    return a + b
}
fn main() {
    let x = add(1, 2)
    let y: i64 = x as i64
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn type_incompatible_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    let x: i32 = "texte"
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
}

#[test]
fn condition_non_bool_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    if 42 {
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("booléen") || e.contains("condition")),
        "{errors:?}"
    );
}

#[test]
fn return_manquant_est_une_erreur() {
    let errors = check(
        r#"
fn f() -> i32 {
    let x = 1
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("retourner")), "{errors:?}");
}

#[test]
fn arithmetique_types_melanges_est_une_erreur() {
    let errors = check(
        r#"
fn f() -> i32 {
    return 1 + 2.5
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
}

#[test]
fn struct_litteral_verifie_champs() {
    let errors = check(
        r#"
struct Point { x: i32, y: i32 }
fn f() {
    let p = Point { x: 1, y: 2 }
    let q = Point { x: 1 }
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("manquant")), "{errors:?}");
}

#[test]
fn appel_mauvais_nombre_arguments() {
    let errors = check(
        r#"
fn add(a: i32, b: i32) -> i32 { return a + b }
fn f() {
    let x = add(1)
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("argument")), "{errors:?}");
}

#[test]
fn match_non_exhaustif_est_une_erreur() {
    let errors = check(
        r#"
enum Choice { First, Second(i64) }
fn f(c: Choice) {
    match c {
        Choice::First => {},
    }
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("exhaustif")), "{errors:?}");
}

#[test]
fn match_exhaustif_accepte() {
    let errors = check(
        r#"
enum Choice { First, Second(i64) }
fn f(c: Choice) {
    match c {
        Choice::First => {},
        Choice::Second(x) => { let y = x },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn await_hors_async_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    let x = await g()
}
async fn g() -> i32 { return 1 }
"#,
    );
    assert!(errors.iter().any(|e| e.contains("await")), "{errors:?}");
}

#[test]
fn block_on_accepte_une_future_et_retourne_son_type() {
    let errors = check(
        r#"
async fn value() -> i32 { return 1 }
fn main() -> i32 { return block_on(value()) }
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn block_on_rejette_une_valeur_qui_n_est_pas_une_future() {
    let errors = check(
        r#"
fn main() -> i32 { return block_on(1) }
"#,
    );
    assert!(errors.iter().any(|e| e.contains("Future<T>")), "{errors:?}");
}

#[test]
fn async_rejette_les_references_capturees_par_la_future() {
    let errors = check(
        r#"
async fn read(value: &i32) -> i32 { return *value }
fn main() -> i32 { return 0 }
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("valeurs non transférables")),
        "{errors:?}"
    );
}

#[test]
fn async_verifie_le_type_de_retour_du_corps() {
    let errors = check(
        r#"
async fn wrong() -> i32 { return true }
fn main() {}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type inattendu")),
        "{errors:?}"
    );
}

#[test]
fn appel_extern_hors_unsafe_est_une_erreur() {
    let errors = check(
        r#"
@extern("C")
fn puts(text: *const u8) -> i32
fn f() {
    let r = puts(c"x")
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("unsafe")), "{errors:?}");
}

#[test]
fn methode_resolue_sur_type() {
    let errors = check(
        r#"
struct Counter { n: i32 }
impl Counter {
    fn bump(&mut self) -> i32 {
        self.n = self.n + 1
        return self.n
    }
}
fn f() {
    let mut c = Counter { n: 0 }
    let v = c.bump()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn conversion_perdante_interdite() {
    let errors = check(
        r#"
fn f() -> i64 {
    let x: i64 = 300i16 as i64
    return x
}
"#,
    );
    // i16→i64 est un élargissement : accepté
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deref_assign_sur_reference_partage_est_une_erreur() {
    let errors = check(
        r#"
fn f(p: &i64) -> i64 {
    *p = 1
    return 0
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("non mutable")),
        "{errors:?}"
    );
}

#[test]
fn affectation_champ_sur_reference_partage_est_une_erreur() {
    let errors = check(
        r#"
struct S { x: i64 }
fn f(p: &S) -> i64 {
    p.x = 1
    return 0
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("non mutable")),
        "{errors:?}"
    );
}

#[test]
fn affectation_champ_sur_reference_mutable_est_acceptee() {
    let errors = check(
        r#"
struct S { x: i64 }
fn f(p: &mut S) -> i64 {
    p.x = 1
    return p.x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn appel_unsafe_fn_hors_unsafe_est_une_erreur() {
    let errors = check(
        r#"
unsafe fn danger() -> i64 { return 0 }
fn main() -> i64 {
    return danger()
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("hors bloc unsafe")),
        "{errors:?}"
    );
}

#[test]
fn dereferencement_pointeur_brut_hors_unsafe_est_une_erreur() {
    // déréférencement refusé hors unsafe
    let errors = check(
        r#"
fn main() -> i32 {
    let p = c"x"
    let b = *p
    return 0
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("pointeur brut")),
        "{errors:?}"
    );
    // autorisé dans une unsafe fn (corps unsafe) et un bloc unsafe
    let errors = check(
        r#"
unsafe fn first(p: *const u8) -> u8 {
    return *p
}
fn main() -> i32 {
    let p = c"x"
    unsafe {
        let b = *p
        let c = first(p)
    }
    return 0
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn conversion_adresse_pointeur_brut_hors_unsafe_est_une_erreur() {
    // &T -> *const T : « conversion depuis une adresse » (§1689), unsafe requis
    let errors = check(
        r#"
fn main() -> i64 {
    let v = 1i64
    let p: *const i64 = &v
    return 0
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("adresse")), "{errors:?}");
    let errors = check(
        r#"
fn main() -> i64 {
    let v = 1i64
    unsafe {
        let p: *const i64 = &v
    }
    return 0
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
    // &T -> *mut T refusé : référence partagée vers pointeur mutable
    let errors = check(
        r#"
fn main() -> i64 {
    let v = 1i64
    unsafe {
        let p: *mut i64 = &v
    }
    return 0
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
    // les conversions de pointeurs avec `as` sont interdites (§1659)
    let errors = check(
        r#"
fn main() -> i64 {
    let v = 1i64
    let p = (&v) as *const i64
    return 0
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("non définie")),
        "{errors:?}"
    );
}

#[test]
fn extern_signature_non_abi_est_une_erreur() {
    let errors = check(
        r#"
@extern("C")
fn bad(s: string) -> i32
fn main() -> i32 { return 0 }
"#,
    );
    assert!(errors.iter().any(|e| e.contains("ABI C")), "{errors:?}");
}

#[test]
fn abi_c_rejette_char_unicode_et_references() {
    let errors = check(
        r#"
@extern("C")
fn takes_char(value: char)
@export("C")
fn takes_reference(value: &i32) {}
fn main() -> i32 { return 0 }
"#,
    );
    assert_eq!(
        errors
            .iter()
            .filter(|error| error.contains("ABI C"))
            .count(),
        2,
        "{errors:?}"
    );
}

#[test]
fn abi_c_accepte_les_structures_repr_c_par_pointeur_et_core_ffi() {
    let errors = check(
        r#"
use core::ffi as ffi;
@repr(C)
struct Packet { code: ffi::c_int }
@extern("C")
unsafe fn consume(packet: *const Packet) -> ffi::c_int
fn main() -> i32 { return 0 }
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn repr_c_rejette_les_champs_non_compatibles_avec_c() {
    let errors = check(
        r#"
@repr(C)
struct InvalidPacket { name: string }
fn main() -> i32 { return 0 }
"#,
    );
    assert!(
        errors.iter().any(|error| error.contains("layout C")),
        "{errors:?}"
    );
}

#[test]
fn align_doit_etre_une_puissance_de_deux() {
    let file = SourceFile::new(
        "test.nx",
        "@align(3)\nstruct Packet { code: i32 }\n".to_string(),
    );
    let output = parse(&file);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    let (_program, diagnostics) = resolve::collect(&output.file);
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.cause.contains("puissance de deux")),
        "{diagnostics:?}"
    );
}

#[test]
fn attributs_invalides_sont_rejetes() {
    let file = SourceFile::new(
        "test.nx",
        r#"
@foo("C")
fn a() -> i32 { return 1 }
@extern("Rust")
fn b(x: i32) -> i32
@export("C")
@export("C")
fn c() -> i32 { return 2 }
"#
        .to_string(),
    );
    let output = parse(&file);
    let (_program, diags) = resolve::collect(&output.file);
    let causes: Vec<String> = diags.iter().map(|d| d.cause.clone()).collect();
    assert!(causes.iter().any(|c| c.contains("inconnu")), "{causes:?}");
    assert!(causes.iter().any(|c| c.contains("argument")), "{causes:?}");
    assert!(causes.iter().any(|c| c.contains("dupliqué")), "{causes:?}");
}

#[test]
fn attribut_link_exige_un_nom_de_bibliotheque_et_extern() {
    let file = SourceFile::new(
        "test.nx",
        r#"
@extern("C")
@link("m")
fn cbrt(x: f64) -> f64
@extern("C")
@link("")
fn a(x: f64) -> f64
@extern("C")
@link("../m -lc")
fn b(x: f64) -> f64
@extern("C")
@link(m)
fn c(x: f64) -> f64
@link("m")
fn d() -> i32 { return 1 }
"#
        .to_string(),
    );
    let output = parse(&file);
    let (_program, diags) = resolve::collect(&output.file);
    let causes: Vec<String> = diags.iter().map(|d| d.cause.clone()).collect();
    let noms = causes
        .iter()
        .filter(|c| c.contains("@link attend le nom d'une bibliothèque"))
        .count();
    assert_eq!(noms, 3, "{causes:?}");
    assert!(
        causes
            .iter()
            .any(|c| c.contains("@link exige une fonction @extern")),
        "{causes:?}"
    );
    assert_eq!(causes.len(), 4, "{causes:?}");
}

#[test]
fn async_capture_pointeur_brut_est_rejetee() {
    let errors = check(
        r#"
async fn use_pointer(pointer: *const i32) -> i32 {
    return 0
}
fn main() -> i32 { return 0 }
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("transférable")),
        "{errors:?}"
    );
}

#[test]
fn async_capture_structurelle_pointeur_brut_est_rejetee() {
    let errors = check(
        r#"
struct PointerBox { pointer: *const i32 }
async fn use_box(value: PointerBox) -> i32 { return 0 }
fn main() -> i32 { return 0 }
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("transférable")),
        "{errors:?}"
    );
}

#[test]
fn spawn_rejette_un_argument_non_future() {
    let errors = check(
        r#"
fn main() -> i32 { return block_on(spawn(42)) }
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("spawn exige Future<T>")),
        "{errors:?}"
    );
}

#[test]
fn async_emprunt_local_ne_franchit_pas_la_frontiere_du_pool() {
    let errors = check(
        r#"
async fn answer() -> i32 {
    let value = 42
    let reference = &value
    return value
}
fn main() -> i32 { return 0 }
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn try_as_exige_un_type_explicite_et_un_argument_numerique() {
    let errors = check(
        r#"
fn f() -> i64 {
    let x: i64 = 300
    let r = try_as<u8>(x)
    let s = try_as(x)
    return 0
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("exige un argument de type explicite")),
        "{errors:?}"
    );
}

#[test]
fn try_as_accepte_float_vers_i128() {
    let errors = check(
        r#"
fn f() -> i64 {
    let x: f64 = 1.0
    let y = try_as<i128>(x)
    return 0
}
"#,
    );
    assert!(
        !errors
            .iter()
            .any(|e| e.contains("try_as conversion numérique non supportée")),
        "{errors:?}"
    );
}

#[test]
fn parametre_de_type_non_infere_est_une_erreur() {
    let errors = check(
        r#"
fn make<T>() -> T {
    return make<T>()
}
fn main() -> i64 {
    let x = make()
    return 0
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("paramètre de type") || e.contains("non inféré")),
        "{errors:?}"
    );
}

#[test]
fn generique_inference_et_explicite_acceptes() {
    let errors = check(
        r#"
struct Box<T> {
    v: T
}
impl<T> Box<T> {
    fn new(v: T) -> Box<T> {
        return Box { v: v }
    }
    fn get(&self) -> &T {
        return &self.v
    }
}
fn identity<T>(v: T) -> T {
    return v
}
fn main() -> i64 {
    let b = Box::new(5i64)
    let g = Box { v: String.from("x") }
    let i = identity<i64>(3)
    let j = identity(4i32)
    print(*b.get())
    print(*g.get())
    print(j)
    return i
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn generique_argument_de_type_incompatible_est_une_erreur() {
    let errors = check(
        r#"
fn identity<T>(v: T) -> T {
    return v
}
fn takes_i64(x: i64) -> i64 {
    return x
}
fn main() -> i64 {
    let s = String.from("x")
    return takes_i64(identity(s))
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
}

#[test]
fn type_récursif_par_valeur_rejeté() {
    let errors = check(
        r#"
enum Tree {
    Leaf(i64),
    Node(Tree, i64, Tree)
}
fn main() -> i64 { return 0 }
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("récursif par valeur")),
        "{errors:?}"
    );
}

#[test]
fn récursion_mutuelle_par_valeur_rejetée() {
    let errors = check(
        r#"
struct A { b: B }
struct B { a: A }
fn main() -> i64 { return 0 }
"#,
    );
    assert_eq!(errors.len(), 2, "{errors:?}");
}

#[test]
fn récursion_par_indirection_acceptée() {
    let errors = check(
        r#"
struct A { b: *const B }
struct B { a: *const A }
enum L {
    End,
    Cons(i64, *const L)
}
fn main() -> i64 { return 0 }
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn self_dans_signature_de_methode_est_resolu() {
    let errors = check(
        r#"
struct Point {
    x: i64,
    y: i64
}
impl Point {
    fn new(x: i64, y: i64) -> Self {
        return Point { x: x, y: y }
    }
    fn dup(&self) -> Self {
        return Point { x: self.x, y: self.y }
    }
    fn translate(self, dx: i64) -> Self {
        return Point { x: self.x + dx, y: self.y }
    }
}
fn main() -> i64 {
    let p = Point::new(1, 2)
    let q = p.dup()
    let r = q.translate(10)
    return r.x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn self_dans_type_de_retour_reference_est_resolu() {
    let errors = check(
        r#"
struct Box2 {
    v: i64
}
impl Box2 {
    fn get(&self) -> &i64 {
        return &self.v
    }
    fn other(&self) -> &Self {
        return self
    }
}
fn main() -> i64 {
    let b = Box2 { v: 3 }
    return *b.get()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn impl_sur_type_genérique_imbriqué() {
    // `impl<T, E> Option<Result<T, E>>` : les paramètres de l'impl
    // sont liés dans les arguments internes du type `self`
    // (`self_form`), pas positionnellement sur les arguments externes.
    let errors = check(
        r#"
impl<T, E> Option<Result<T, E>> {
    fn transpose(self) -> Result<Option<T>, E> {
        match self {
            Some(r) => {
                match r {
                    Ok(v) => { return Ok(Some(v)) },
                    Err(e) => { return Err(e) },
                }
            },
            None => { return Ok(None) },
        }
    }
}
fn main() -> i64 {
    let inner: Result<i64, i64> = Ok(3i64)
    let x: Option<Result<i64, i64>> = Some(inner)
    let t = x.transpose()
    match t {
        Ok(v) => { return 0 },
        Err(e) => { return 1 },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn panic_est_divergent() {
    // `panic(...)` compte comme un chemin qui ne revient pas :
    // une fonction peut se terminer par panic sans `return`
    let errors = check(
        r#"
fn f() -> i64 {
    panic("stop")
}
fn main() -> i64 {
    return f()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn panic_refuse_les_types_non_textuels() {
    let errors = check(
        r#"
fn f() -> i64 {
    panic(42i64)
    return 0
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("panic")), "{errors:?}");
}

// ----- V2.2 : inférence par type attendu, littéraux génériques, unsafe -----

/// Conteneur générique minimal : `new()` n'a aucun argument, donc `T` ne
/// peut venir que du type attendu par le contexte d'appel.
const BUF: &str = r#"
struct Buf<T> {
    ptr: *mut T,
    len: usize,
}

impl<T> Buf<T> {
    fn new() -> Buf<T> {
        unsafe {
            let p: *mut T = mem.cast<T>(mem.alloc(1))
            return Buf { ptr: p, len: 0 }
        }
    }

    fn with_len(len: usize) -> Buf<T> {
        let mut b: Buf<T> = Buf::new()
        b.len = len
        return b
    }
}
"#;

fn check_with_buf(body: &str) -> Vec<String> {
    check(&format!("{BUF}\n{body}"))
}

#[test]
fn type_attendu_d_une_annotation_infere_le_parametre_d_un_appel_sans_argument() {
    let errors = check_with_buf(
        r#"
fn main() {
    let b: Buf<i64> = Buf::new()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn type_de_retour_infere_le_parametre_d_un_appel_sans_argument() {
    let errors = check_with_buf(
        r#"
fn make() -> Buf<u8> {
    return Buf::new()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn type_d_un_champ_infere_le_parametre_d_un_appel_sans_argument() {
    let errors = check_with_buf(
        r#"
struct Holder {
    inner: Buf<i32>,
}

fn make() -> Holder {
    return Holder { inner: Buf::new() }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn type_d_un_argument_infere_le_parametre_d_un_appel_sans_argument() {
    let errors = check_with_buf(
        r#"
fn consume(b: Buf<f64>) {
}

fn main() {
    consume(Buf::new())
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn appel_sans_argument_ni_type_attendu_reste_une_erreur() {
    let errors = check_with_buf(
        r#"
fn main() {
    let b = Buf::new()
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("non inféré")),
        "attendu une erreur d'inférence : {errors:?}"
    );
}

#[test]
fn type_attendu_n_efface_pas_une_incompatibilite() {
    let errors = check_with_buf(
        r#"
fn main() {
    let a: Buf<i64> = Buf::new()
    let b: Buf<i32> = a
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type inattendu")),
        "Buf<i64> ne doit pas s'affecter à Buf<i32> : {errors:?}"
    );
}

#[test]
fn les_arguments_priment_sur_le_type_attendu() {
    // `T` est lié par l'argument (`i64`) : l'annotation `Buf<i32>` doit
    // alors être refusée, pas silencieusement adoptée.
    let errors = check(
        r#"
struct Cell<T> {
    value: T,
}

impl<T> Cell<T> {
    fn of(value: T) -> Cell<T> {
        return Cell { value: value }
    }
}

fn main() {
    let c: Cell<i32> = Cell::of(5i64)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type inattendu")),
        "{errors:?}"
    );
}

#[test]
fn litteral_de_struct_generique_infere_t_a_travers_un_pointeur_brut() {
    // `ptr: *mut i64` lie `T`, et `len: 0` adopte `usize` (champ concret)
    let errors = check_with_buf(
        r#"
fn main() {
    unsafe {
        let p: *mut i64 = mem.cast<i64>(mem.alloc(8))
        let b = Buf { ptr: p, len: 0 }
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn litteral_entier_adopte_le_type_d_un_parametre_concret_d_une_fonction_generique() {
    // `with_len(len: usize)` : `2` doit être `usize`, pas `i32`
    let errors = check_with_buf(
        r#"
fn main() {
    let b: Buf<i64> = Buf::with_len(2)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn return_dans_un_bloc_unsafe_garantit_le_retour() {
    let errors = check(
        r#"
fn one() -> i32 {
    unsafe {
        return 1
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn bloc_unsafe_sans_return_ne_garantit_pas_le_retour() {
    let errors = check(
        r#"
fn one() -> i32 {
    unsafe {
        let x = 1
    }
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("sans retourner")),
        "{errors:?}"
    );
}

// ----- builtins mem.str_* : ponts octets <-> chaînes -----

#[test]
fn mem_str_len_et_str_ptr_sont_utilisables_hors_unsafe() {
    let errors = check(
        r#"
fn size(text: &str) -> usize {
    let p: *const u8 = mem.str_ptr(text)
    return mem.str_len(text)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn mem_str_from_raw_exige_unsafe() {
    let errors = check(
        r#"
fn view(p: *const u8, n: usize) -> &str {
    return mem.str_from_raw(p, n)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("mémoire brute")),
        "{errors:?}"
    );
}

#[test]
fn mem_str_len_refuse_un_non_texte() {
    let errors = check(
        r#"
fn size(n: i64) -> usize {
    return mem.str_len(n)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("attend une chaîne")),
        "{errors:?}"
    );
}

#[test]
fn mem_string_from_raw_retourne_une_string_possedee() {
    let errors = check(
        r#"
fn copy(p: *const u8, n: usize) -> string {
    unsafe {
        return mem.string_from_raw(p, n)
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- appels de méthode sur un champ, un indice ou un résultat d'appel -----

const COUNTER: &str = r#"
struct Counter {
    n: i64,
}

impl Counter {
    fn bump(&mut self) {
        self.n += 1
    }

    fn get(&self) -> i64 {
        return self.n
    }

    fn into_n(self) -> i64 {
        return self.n
    }

    fn peek(&self) -> &i64 {
        return &self.n
    }
}

struct Holder {
    c: Counter,
}

struct Outer {
    h: Holder,
}

fn make() -> Counter {
    return Counter { n: 0 }
}
"#;

fn check_with_counter(body: &str) -> Vec<String> {
    check(&format!("{COUNTER}\n{body}"))
}

#[test]
fn methode_sur_un_champ_est_typee() {
    let errors = check_with_counter(
        r#"
fn f(h: &mut Holder) -> i64 {
    h.c.bump()
    return h.c.get()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_sur_un_chemin_de_champs_profond_est_typee() {
    let errors = check_with_counter(
        r#"
fn f(o: &mut Outer) -> i64 {
    o.h.c.bump()
    return o.h.c.get()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_a_self_par_valeur_sur_un_resultat_d_appel_est_typee() {
    let errors = check_with_counter(
        r#"
fn f() -> i64 {
    return make().into_n()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_rendant_une_reference_sur_une_valeur_temporaire_est_refusee() {
    // la référence rendue pendrait vers la temporaire, détruite après l'appel
    let errors = check_with_counter(
        r#"
fn f() -> i64 {
    let r = make().peek()
    return *r
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("valeur temporaire")),
        "{errors:?}"
    );
}

#[test]
fn methode_par_reference_sur_une_valeur_temporaire_sans_reference_rendue_est_acceptee() {
    // `&self`/`&mut self` empruntent la temporaire le temps de l'appel
    let errors = check_with_counter(
        r#"
fn f() -> i64 {
    make().bump()
    return make().get()
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_inconnue_sur_un_champ_est_une_erreur() {
    let errors = check_with_counter(
        r#"
fn f(h: &mut Holder) {
    h.c.missing()
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("introuvable")),
        "{errors:?}"
    );
}

#[test]
fn erreur_du_receveur_ne_masque_pas_celles_des_arguments() {
    let errors = check_with_counter(
        r#"
fn f(h: &mut Holder) {
    h.nothing.bump(undefined_name)
}
"#,
    );
    assert!(
        errors.len() >= 2,
        "le champ inconnu ET l'argument inconnu doivent être signalés : {errors:?}"
    );
}

#[test]
fn le_type_attendu_fixe_le_payload_d_une_variante() {
    // `Some(42)` dans `-> Option<i64>` : le littéral prend `i64`, pas `i32`
    let errors = check(
        r#"
fn f() -> Option<i64> {
    return Some(42)
}

fn g() -> Result<u8, i64> {
    return Ok(7)
}

fn h() {
    let x: Option<i64> = Some(5)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn le_type_attendu_d_une_variante_refuse_un_payload_incompatible() {
    let errors = check(
        r#"
fn f() -> Option<i64> {
    return Some(1.5)
}
"#,
    );
    assert!(!errors.is_empty(), "Some(1.5) n'est pas un Option<i64>");
}

// ----- mem.hash / mem.equal : hachage et égalité structurels -----

#[test]
fn mem_hash_et_equal_acceptent_les_cles_usuelles() {
    let errors = check(
        r#"
struct Point {
    x: i32,
    y: i32,
    tag: &str,
}

enum Shape {
    Dot,
    Circle(i64),
}

fn probe(a: &i64, s: &string, p: &Point, e: &Shape, v: & &str, t: &[i32; 3]) -> bool {
    let h1: u64 = mem.hash<i64>(a)
    let h2: u64 = mem.hash<string>(s)
    let h3: u64 = mem.hash<Point>(p)
    let h4: u64 = mem.hash<Shape>(e)
    let h5: u64 = mem.hash<&str>(v)
    let h6: u64 = mem.hash<[i32; 3]>(t)
    return mem.equal<i64>(a, a)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn mem_hash_refuse_un_flottant_et_nomme_le_type() {
    let errors = check(
        r#"
fn probe(x: &f64) -> u64 {
    return mem.hash<f64>(x)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("n'est pas hachable") && e.contains("f64")),
        "{errors:?}"
    );
}

#[test]
fn mem_hash_refuse_un_agregat_qui_contient_un_flottant() {
    let errors = check(
        r#"
struct Sample {
    id: i64,
    weight: f64,
}

fn probe(s: &Sample) -> u64 {
    return mem.hash<Sample>(s)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("n'est pas hachable") && e.contains("f64")),
        "le champ f64 doit être désigné : {errors:?}"
    );
}

#[test]
fn mem_hash_refuse_les_references_et_les_pointeurs() {
    let errors = check(
        r#"
fn by_ref(r: & &i64) -> u64 {
    return mem.hash<&i64>(r)
}

fn by_ptr(p: &*mut i64) -> u64 {
    return mem.hash<*mut i64>(p)
}
"#,
    );
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.contains("n'est pas hachable"))
            .count(),
        2,
        "{errors:?}"
    );
}

#[test]
fn mem_hash_exige_un_argument_de_type_et_une_reference() {
    let errors = check(
        r#"
fn probe(a: i64) -> u64 {
    return mem.hash(a)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("argument de type")),
        "{errors:?}"
    );
    let errors = check(
        r#"
fn probe(a: i64) -> u64 {
    return mem.hash<i64>(a)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type inattendu")),
        "la clé se passe par référence : {errors:?}"
    );
}

#[test]
fn mem_hash_dans_un_corps_generique_est_verifie_a_l_instanciation() {
    // `K` est opaque dans le gabarit : le vérificateur ne peut pas juger
    let errors = check(
        r#"
fn digest<K>(key: &K) -> u64 {
    return mem.hash<K>(key)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- emprunt d'une valeur temporaire -----

#[test]
fn emprunt_d_un_litteral_prend_le_type_attendu() {
    let errors = check(
        r#"
fn peek(x: &i64) -> i64 {
    return *x
}

fn main() {
    let a = peek(&5)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_d_un_temporaire_non_copiable_est_refuse() {
    let errors = check(
        r#"
fn touch(s: &string) -> i64 {
    return 1
}

fn main() {
    let a = touch(&String.from("abc"))
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("valeur temporaire non copiable")),
        "{errors:?}"
    );
}

// ----- syntaxe `&&`, arithmétique littérale, noms de liaisons uniques -----

#[test]
fn double_reference_se_lit_comme_deux_references() {
    let errors = check(
        r#"
fn deref(r: &&i64) -> i64 {
    return **r
}

fn main() {
    let n: i64 = 5
    let once: &i64 = &n
    let twice: &&i64 = &&n
    let a = deref(&once)
    let b = deref(twice)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn arithmetique_litterale_prend_le_type_attendu() {
    let errors = check(
        r#"
fn peek(x: &i64) -> i64 {
    return *x
}

fn main() {
    let big: i64 = 3000000000 * 2
    let shifted: u64 = 1 << 40
    let masked: u8 = 255 & 15
    let viewed = peek(&(4 * 7919))
    let ratio: f64 = 1.5 * 2.0
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn arithmetique_litterale_n_ecrase_pas_une_incompatibilite() {
    // le type attendu ne sert qu'aux littéraux : une variable `i32` reste `i32`
    let errors = check(
        r#"
fn main() {
    let a: i32 = 1
    let b: i64 = a + 2
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type inattendu")),
        "{errors:?}"
    );
}

#[test]
fn liaisons_de_meme_nom_et_de_types_differents_se_distinguent() {
    // avant : le TypeEnv plat gardait la dernière déclaration pour tout `x`
    let errors = check(
        r#"
fn main() {
    let x = 1
    let y: i32 = x
    if y == 1 {
        let x = String.from("inner")
        let t: string = x
    }
    let x = 2.5
    let z: f64 = x
    match Some(3) {
        Some(x) => { let w: i32 = x },
        None => { },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn nom_renomme_n_apparait_pas_dans_les_diagnostics() {
    // la seconde déclaration est renommée `x·2` en interne ; le message
    // montre le nom écrit par l'utilisateur
    let errors = check(
        r#"
fn main() {
    let x = 1
    let x = String.from("b")
    let y: i64 = x
}
"#,
    );
    assert!(
        errors.iter().all(|e| !e.contains('·')),
        "marque interne visible : {errors:?}"
    );
    assert!(!errors.is_empty(), "string n'est pas i64");
}

// ----- V2.5 : pointeurs de fonction `fn(A) -> R` -----

const FNS: &str = r#"
fn double(x: i64) -> i64 {
    return x * 2
}

fn is_big(x: i64) -> bool {
    return x > 5
}

fn greet(name: &str) {
    print(name)
}
"#;

fn check_fns(body: &str) -> Vec<String> {
    check(&format!("{FNS}\n{body}"))
}

#[test]
fn fonction_nommee_a_le_type_pointeur_de_fonction() {
    let errors = check_fns(
        r#"
fn apply(f: fn(i64) -> i64, x: i64) -> i64 {
    return f(x)
}

fn main() {
    let f: fn(i64) -> i64 = double
    let g = is_big
    let h: fn(&str) = greet
    let a = apply(double, 3)
    let b: bool = g(a)
    h("x")
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn pointeur_de_fonction_dans_struct_tableau_et_retour() {
    let errors = check_fns(
        r#"
struct Op {
    run: fn(i64) -> i64,
}

fn pick(flag: bool) -> fn(i64) -> i64 {
    return double
}

fn main() {
    let op = Op { run: double }
    let a = (op.run)(1)
    let table = [double, double]
    let b = table[0](2)
    let c = pick(true)(3)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn signature_incompatible_est_refusee() {
    let errors = check_fns(
        r#"
fn main() {
    let f: fn(i32) -> i32 = double
    let g: fn(i64) -> bool = double
    let h: fn(i64, i64) -> i64 = double
}
"#,
    );
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.contains("type inattendu pour initialisation"))
            .count(),
        3,
        "{errors:?}"
    );
}

#[test]
fn appel_indirect_verifie_arite_et_types() {
    let errors = check_fns(
        r#"
fn main() {
    let f: fn(i64) -> i64 = double
    let a = f(1, 2)
    let b = f("x")
    let c = f()
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("attend 1 argument(s), 2 fourni(s)")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("attend 1 argument(s), 0 fourni(s)")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("type inattendu pour argument")),
        "{errors:?}"
    );
}

#[test]
fn liaison_locale_de_type_fn_masque_une_fonction_de_meme_nom() {
    let errors = check_fns(
        r#"
fn run(x: i64) -> i64 {
    return x + 100
}

fn main() {
    let run: fn(i64) -> i64 = double
    let r: i64 = run(1)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn les_types_generiques_se_deduisent_des_pointeurs_de_fonction() {
    let errors = check_fns(
        r#"
fn compose<A, B, C>(f: fn(A) -> B, g: fn(B) -> C, x: A) -> C {
    return g(f(x))
}

fn fold<A, T>(init: A, items: T, f: fn(A, T) -> A) -> A {
    return init
}

fn add(a: i64, b: i64) -> i64 {
    return a + b
}

fn main() {
    let c: bool = compose(double, is_big, 4)
    let total: i64 = fold(0, 5, add)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn litteral_sans_suffixe_ne_lie_pas_un_parametre_generique_avant_un_pointeur_de_fonction() {
    // `fold(0, …)` : `A` vient de `add: fn(i64, i64) -> i64`, pas du `0` (i32)
    let errors = check(
        r#"
fn add(a: i64, b: i64) -> i64 {
    return a + b
}

fn fold<A>(init: A, f: fn(A, i64) -> A) -> A {
    return f(init, 1)
}

fn main() {
    let total: i64 = fold(0, add)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn generique_extern_async_unsafe_et_sans_corps_ne_sont_pas_des_valeurs() {
    for (decl, name) in [
        ("fn ident<T>(x: T) -> T {\n    return x\n}", "ident"),
        ("async fn job() -> i32 {\n    return 1\n}", "job"),
        ("unsafe fn raw() -> i32 {\n    return 1\n}", "raw"),
    ] {
        let errors = check(&format!("{decl}\nfn main() {{\n    let f = {name}\n}}\n"));
        assert!(
            errors
                .iter()
                .any(|e| e.contains("ne peut pas être utilisée comme valeur")),
            "{name} : {errors:?}"
        );
    }
}

#[test]
fn rappels_c_extern_fn_distincts_des_pointeurs_nova() {
    let prelude = r#"
@export("C")
fn c_double(x: i32) -> i32 {
    return x * 2
}
fn nova_double(x: i32) -> i32 {
    return x * 2
}
@extern("C")
fn c_apply(f: extern fn(i32) -> i32, x: i32) -> i32
fn nova_apply(f: fn(i32) -> i32, x: i32) -> i32 {
    return f(x)
}
"#;
    // une fonction @export a pour valeur un `extern fn`, appelable en unsafe
    let ok = check(&format!(
        "{prelude}fn main() {{\n    let f = c_double\n    let mut r: i32 = 0\n    unsafe {{ r = f(2) + c_apply(f, 3) }}\n}}\n"
    ));
    assert!(ok.is_empty(), "{ok:?}");
    // appel hors unsafe
    let errors = check(&format!(
        "{prelude}fn main() {{\n    let f = c_double\n    let r = f(2)\n}}\n"
    ));
    assert!(
        errors
            .iter()
            .any(|e| e.contains("appel d'un pointeur de fonction C hors bloc unsafe")),
        "{errors:?}"
    );
    // un pointeur NOVA ne remplace pas un rappel C, ni l'inverse
    for body in [
        "    let mut r: i32 = 0\n    unsafe { r = c_apply(nova_double, 3) }\n",
        "    let r = nova_apply(c_double, 3)\n",
    ] {
        let errors = check(&format!("{prelude}fn main() {{\n{body}}}\n"));
        assert!(
            errors.iter().any(|e| e.contains("extern fn(i32) -> i32")),
            "{body} : {errors:?}"
        );
    }
    // l'ABI C refuse un `fn` NOVA et un rappel à composante non C
    for decl in [
        "@extern(\"C\")\nfn take(f: fn(i32) -> i32) -> i32\n",
        "@extern(\"C\")\nfn take(f: extern fn(string) -> i32) -> i32\n",
    ] {
        let errors = check(&format!("{decl}fn main() {{\n}}\n"));
        assert!(!errors.is_empty(), "{decl} : {errors:?}");
    }
}

#[test]
fn pointeurs_de_fonction_ne_se_comparent_ni_ne_se_hachent() {
    let errors = check_fns(
        r#"
fn main() {
    let f = double
    let g = double
    let same = f == g
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("opérandes scalaires")),
        "{errors:?}"
    );
    let errors = check_fns(
        r#"
fn probe(f: &fn(i64) -> i64) -> u64 {
    return mem.hash<fn(i64) -> i64>(f)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("n'est pas hachable")),
        "{errors:?}"
    );
}

#[test]
fn types_fn_s_affichent_lisiblement() {
    let errors = check_fns(
        r#"
fn main() {
    let f: fn(i64, bool) -> i64 = double
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("au lieu de 'fn(i64, bool) -> i64'")),
        "{errors:?}"
    );
}

#[test]
fn raise_refuse_un_type_non_scalaire() {
    let errors = check(
        r#"
fn f() {
    raise "boom"
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("raise exige un type scalaire")),
        "{errors:?}"
    );
}

#[test]
fn motif_imbrique_dans_une_variante_est_accepte() {
    let errors = check(
        r#"
enum Inner { A, B(i64) }
enum Outer { Wrap(Inner) }
fn f(o: Outer) -> i64 {
    match o {
        Wrap(B(0)) => {
            return 0
        }
        Wrap(B(x)) => {
            return x
        }
        Wrap(A) => {
            return 1
        }
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn motif_imbrique_non_exhaustif_nomme_le_cas_manquant() {
    let errors = check(
        r#"
fn f(r: Result<Option<i64>, i64>) {
    match r {
        Ok(Some(x)) => print(x)
        Err(e) => print(e)
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("match non exhaustif sur 'Result'")),
        "{errors:?}"
    );
}

#[test]
fn motif_imbrique_sur_un_champ_qui_n_est_pas_un_enum_est_refuse() {
    let errors = check(
        r#"
fn f(o: Option<i64>) {
    match o {
        Some(Ok(x)) => print(x)
        Some("a") => print(1)
        _ => print(0)
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("'Ok' n'est pas une variante du champ de type 'i64'")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("motif littéral incompatible avec le champ de type 'i64'")),
        "{errors:?}"
    );
    assert!(
        !errors.iter().any(|e| e.contains("nom inconnu")),
        "{errors:?}"
    );
}

#[test]
fn motif_de_structure_cite_tous_les_champs_ou_finit_par_points() {
    let errors = check(
        r#"
struct Point { x: i64, y: i64 }
fn f(p: Point) {
    match p {
        Point { x } => print(x)
        Point { x, z, .. } => print(x)
    }
}
fn g(p: Point) -> i64 {
    match p {
        Point { x: 0, y } => {
            return y
        }
        Point { x, .. } => {
            return x
        }
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("motif de 'Point' sans les champs 'y'")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("la structure 'Point' n'a pas de champ 'z'")),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 2, "{errors:?}");
}

#[test]
fn bras_garde_ne_compte_pas_pour_l_exhaustivite() {
    let errors = check(
        r#"
fn f(o: Option<i64>) {
    match o {
        Some(x) if x > 0 => print(x)
        None => print(0)
    }
}
fn g(o: Option<i64>) {
    match o {
        Some(x) if x => print(x)
        _ => print(0)
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("match non exhaustif sur 'Option'")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("la garde d'un bras doit être un bool, pas 'i64'")),
        "{errors:?}"
    );
}

#[test]
fn decomposer_par_valeur_une_structure_avec_destructeur_est_refuse() {
    let errors = check(
        r#"
struct Res { id: i64, nom: string }
impl Res {
    fn drop(&mut self) {
        print(self.id)
    }
}
fn f(r: Res) {
    match r {
        Res { id, nom } => print(id, nom)
    }
}
fn g(r: &Res) {
    match r {
        Res { id: 3, nom } => print(*nom)
        Res { .. } => print(0)
    }
}
"#,
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("impossible de décomposer par valeur 'Res'"),
        "{errors:?}"
    );
}

#[test]
fn motif_traverse_un_champ_reference() {
    let errors = check(
        r#"
struct Point { x: i64, y: i64 }
fn f(o: Option<&Option<i64>>, p: Option<&Point>) -> i64 {
    match o {
        Some(Some(7)) => print(7)
        Some(Some(n)) => print(*n)
        Some(None) => print(0)
        None => print(0)
    }
    match p {
        Some(Point { x: 0, y }) => {
            return *y
        }
        Some(Point { x, .. }) => {
            return *x
        }
        None => {
            return 0
        }
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

fn check_full(source: &str) -> Vec<nova_frontend::diagnostic::Diagnostic> {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    let (program, _) = resolve::collect(&output.file);
    types::check(&output.file, &program)
}

#[test]
fn litteral_par_defaut_incompatible_explique_l_annotation() {
    // §22.6 : `let s = 1` reste `i32` même si `s` sert plus loin comme
    // `i64` ; le diagnostic doit expliquer pourquoi et comment corriger
    let diags = check_full(
        r#"
fn pick(a: &i64) -> i64 {
    return *a
}
fn main() {
    let s = 1
    let x = 2
    let x = 5
    let n = pick(&s) + pick(&x)
}
"#,
    );
    assert_eq!(diags.len(), 2, "{diags:?}");
    let help0 = diags[0].help.as_deref().unwrap_or("");
    assert!(
        help0.contains("'s' a pris le type 'i32' par défaut"),
        "{help0}"
    );
    assert!(help0.contains("let s: i64"), "{help0}");
    // liaison masquée : le nom affiché est celui de la source
    let help1 = diags[1].help.as_deref().unwrap_or("");
    assert!(help1.contains("let x: i64"), "{help1}");
}

#[test]
fn incompatibilite_sans_litteral_par_defaut_n_ajoute_pas_d_aide() {
    let diags = check_full(
        r#"
fn pick(a: &i64) -> i64 {
    return *a
}
fn main() {
    let s: i32 = 1
    let n = pick(&s)
}
"#,
    );
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(diags[0].help.is_none(), "{diags:?}");
}

#[test]
fn motif_emprunte_lie_des_references_vers_les_champs() {
    // sujet `&E` : `n` est `&i64`, `s` est `&string` ; sujet `&mut E` : `&mut`
    let errors = check(
        r#"
enum E {
    Num(i64),
    Name(string),
}
fn val(e: &E) -> i64 {
    let mut r: i64 = 0
    match e {
        Num(n) => {
            let x: &i64 = n
            r = *x
        }
        Name(s) => {
            let t: &string = s
            r = 1
        }
    }
    return r
}
fn bump(e: &mut E) {
    match e {
        Num(n) => {
            let m: &mut i64 = n
            *m = *m + 1
        }
        _ => {}
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn motif_emprunte_exhaustivite_verifiee_a_travers_la_reference() {
    let errors = check(
        r#"
fn f(o: &Option<i64>) -> i64 {
    match o {
        Some(v) => { return *v }
    }
    return 0
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("match non exhaustif sur 'Option'")),
        "{errors:?}"
    );
}

#[test]
fn mem_is_null_est_permis_hors_unsafe_sur_un_pointeur() {
    let errs = check(
        r#"
fn f(p: *mut u8) -> bool {
    return mem.is_null(p)
}
"#,
    );
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn mem_is_null_refuse_ce_qui_n_est_pas_un_pointeur() {
    let errs = check(
        r#"
fn f(x: i64) -> bool {
    return mem.is_null(x)
}
"#,
    );
    assert!(!errs.is_empty(), "un entier n'est pas un pointeur");
}

#[test]
fn longueur_d_une_reference_de_string_est_acceptee() {
    let errs = check(
        r#"
fn f(s: &string) -> usize {
    return mem.str_len(s)
}
"#,
    );
    assert!(errs.is_empty(), "{errs:?}");
}

// ----- texte : comparaison et vue `&string` → `&str` -----

#[test]
fn comparaison_de_textes_est_acceptee() {
    let errors = check(
        r#"
fn f(a: string, b: &str, c: &string) -> bool {
    return a == "x" && a != b && b < "y" && *c >= a && c == b && "a" <= "b"
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn comparaison_d_un_texte_et_d_un_entier_est_refusee() {
    let errors = check(
        r#"
fn f(a: string) -> bool {
    return a == 1
}
"#,
    );
    assert!(!errors.is_empty(), "un texte ne se compare pas à un entier");
}

#[test]
fn reference_de_string_devient_une_vue_str() {
    let errors = check(
        r#"
fn len(text: &str) -> usize {
    return mem.str_len(text)
}

fn f(s: string, m: &mut string) -> usize {
    let v: &str = &s
    return len(&s) + len(v) + len(m)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn vue_str_ne_devient_pas_une_reference_de_string() {
    let errors = check(
        r#"
fn own(text: &string) -> usize {
    return mem.str_len(text)
}

fn f(v: &str) -> usize {
    return own(v)
}
"#,
    );
    assert!(!errors.is_empty(), "&str n'est pas une &string");
}

#[test]
fn variante_inconnue_au_premier_niveau_d_un_match_est_une_erreur() {
    // `Some(n)` sur un `Result` passait le typage et n'échouait qu'au codegen ;
    // `Rien` (initiale majuscule) devenait une liaison attrape-tout
    let errors = check(
        r#"
enum Res {
    Bon(i64),
    Mauvais(i64),
}
fn f() -> Res {
    return Res::Bon(1)
}
fn main() {
    match f() {
        Some(n) => print(n)
        Rien => print(0)
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("'Some' n'est pas une variante de 'Res'")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("'Rien' n'est pas une variante de 'Res'")),
        "{errors:?}"
    );
}

#[test]
fn fonction_generique_comme_valeur_instanciee_par_le_type_attendu() {
    let prelude = r#"
fn ident<T>(x: T) -> T {
    return x
}
fn appliquer(f: fn(i64) -> i64, x: i64) -> i64 {
    return f(x)
}
"#;
    let ok = check(&format!(
        "{prelude}fn main() {{\n    let f: fn(i64) -> i64 = ident\n    let r = appliquer(ident, f(2))\n}}\n"
    ));
    assert!(ok.is_empty(), "{ok:?}");
    // sans type attendu, l'instance ne peut pas être choisie
    let errors = check(&format!("{prelude}fn main() {{\n    let f = ident\n}}\n"));
    assert!(
        errors
            .iter()
            .any(|e| e.contains("son instance doit venir du type attendu")),
        "{errors:?}"
    );
}

#[test]
fn motif_de_plage_vide_ou_incompatible_est_une_erreur() {
    let errors = check(
        r#"
fn f(n: i64, c: char, s: &str) {
    match n {
        5..5 => { return }
        9..=2 => { return }
        'a'..'z' => { return }
        3..=3 => { return }
        _ => { return }
    }
    match c {
        1..3 => { return }
        _ => { return }
    }
    match s {
        1..3 => { return }
        _ => { return }
    }
    match n {
        1..=3 => { return }
    }
}
"#,
    );
    assert_eq!(
        errors,
        vec![
            "plage de motif vide",
            "plage de motif vide",
            "motif de plage incompatible avec le type 'i64'",
            "motif de plage incompatible avec le type 'char'",
            "motif de plage incompatible avec le type '&str'",
            "match non exhaustif : clause '_' requise pour ce type",
        ]
    );
}

#[test]
fn types_inconnus_refuses_sans_diagnostic_en_cascade() {
    let errors = check(
        r#"
struct S<T> {
    a: T,
    b: Absent,
}

enum E {
    A(Manque),
}

fn f<U>(x: Inconnu, u: U) -> Autre {
    let z: Troisieme = 3
    let ok: Option<U> = None
    try {
        print(1)
    }
    except Cinq as e {
        print(2)
    }
    return x
}
"#,
    );
    assert_eq!(
        errors,
        vec![
            "type inconnu 'Absent'",
            "type inconnu 'Manque'",
            "type inconnu 'Autre'",
            "type inconnu 'Inconnu'",
            "type inconnu 'Troisieme'",
            "type inconnu 'Cinq'",
        ]
    );
}

// ----- inférence depuis les bornes (nova.md §23.47) -----

#[test]
fn parametre_libre_deduit_de_la_borne_d_un_argument() {
    // `A` n'apparaît pas dans les arguments : l'unique `impl Source<i64> for
    // Compteur` le donne
    let errors = check(
        r#"
interface Source<T> {
    fn next(&mut self) -> Option<T>
}

struct Compteur { n: i64 }

impl Source<i64> for Compteur {
    fn next(&mut self) -> Option<i64> {
        return None
    }
}

fn premier<I: Source<A>, A>(it: I) -> Option<A> {
    let mut x = it
    return x.next()
}

fn main() -> i32 {
    let c = Compteur { n: 5 }
    let r: Option<i64> = premier(c)
    let s = premier(Compteur { n: 6 })
    match s {
        Some(v) => { let w: i64 = v },
        None => {},
    }
    return 0
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn impl_d_interface_a_parametre_du_meme_nom_que_l_interface() {
    // `impl<T> Source<&T> for Vue<T>` : le `T` de l'interface et celui de
    // l'`impl` ne se confondent pas (les méthodes par défaut gardent `Vue<T>`)
    let errors = check(
        r#"
interface Source<T> {
    fn next(&mut self) -> Option<T>

    fn compte(self) -> usize {
        let mut it = self
        let mut n: usize = 0
        while true {
            match it.next() {
                Some(_) => { n += 1 },
                None => { break },
            }
        }
        return n
    }
}

struct Vue<T> {
    items: &Vec<T>,
    pos: usize,
}

struct Vec<T> {
    ptr: *mut T,
    len: usize,
}

impl<T> Vec<T> {
    fn get(&self, i: usize) -> &T {
        return mem.read<T>(self.ptr, i)
    }
}

impl<T> Source<&T> for Vue<T> {
    fn next(&mut self) -> Option<&T> {
        return None
    }
}
"#,
    );
    // le type retourné par la méthode par défaut est `usize` : la conformité de
    // l'`impl` ne doit produire aucune erreur de signature
    assert!(
        !errors
            .iter()
            .any(|e| e.contains("ne respecte pas l'interface")),
        "{errors:?}"
    );
}

#[test]
fn litteral_a_gauche_prend_le_type_de_l_operande_de_droite() {
    // §23.53 : `48 + d` (d: u64) sans type attendu ne retombe plus sur `i32`
    let errors = check(
        r#"
fn f(d: u64, b: u8, n: i64) -> u64 {
    let e = 48 + d
    let g = 1 + b
    let h = 0 < n
    return e
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deux_operandes_de_types_differents_restent_refuses() {
    let errors = check(
        r#"
fn f(d: u64, n: i64) -> u64 {
    let e = d + n
    return d
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("même type numérique")),
        "{errors:?}"
    );
}
