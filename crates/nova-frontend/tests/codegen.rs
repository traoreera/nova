use nova_frontend::codegen;
use nova_frontend::hir;
use nova_frontend::mir;
use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;
use nova_frontend::types;

fn generate(source: &str) -> Result<String, String> {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(
        output.diagnostics.is_empty(),
        "syntaxe : {:?}",
        output.diagnostics
    );
    let (program, _) = resolve::collect(&output.file);
    let (diags, env) = types::check_typed(&output.file, &program);
    assert!(diags.is_empty(), "types : {diags:?}");
    let hir = hir::lower(&output.file);
    let module = mir::lower(&hir, &env, &program);
    codegen::generate(&module, &program, &env).map_err(|e| e.message)
}

#[test]
fn programme_scalaire_genere_ir() {
    let ir = generate(
        r#"
fn add(a: i64, b: i64) -> i64 {
    return a + b
}
fn main() -> i64 {
    let x = add(1, 2)
    let y = x * 3
    return y
}
"#,
    )
    .expect("codegen");
    assert!(
        ir.contains("define i64 @nova.add(i64 %a, i64 %b, ptr %nova_exc_out)"),
        "{ir}"
    );
    assert!(
        ir.contains("define i64 @nova_main(ptr %nova_exc_out)"),
        "{ir}"
    );
    assert!(ir.contains("call i64 @nova.add"), "{ir}");
    assert!(ir.contains("ret i64"), "{ir}");
}

#[test]
fn branche_conditionnelle_generee() {
    let ir = generate(
        r#"
fn f(c: bool) -> i64 {
    if c {
        return 1
    } else {
        return 0
    }
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("br i1"), "{ir}");
}

#[test]
fn boucle_while_generee() {
    let ir = generate(
        r#"
fn f() -> i64 {
    let mut i = 0i64
    while i < 10 {
        i = i + 1
    }
    return i
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("icmp slt"), "{ir}");
}

#[test]
fn match_chemins_qualifies() {
    // `C::A` / `C::B(v)` : variantes qualifiées dans les motifs
    let ir = generate(
        r#"
enum C { A, B(i64) }
fn f(c: C) -> i64 {
    match c {
        C::A => { return 1 },
        C::B(v) => { return v },
    }
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("icmp eq i64 %etag"), "{ir}");
}

#[test]
fn match_variante_avant_liaison() {
    // une variante sans payload écrite en identifiant (`A =>`) doit
    // dispatcher sur le tag, pas servir de fourre-tout ; dans le corps
    // du bras, `A` doit rester le constructeur (pas une liaison)
    let ir = generate(
        r#"
enum E { A, B(i64) }
fn f(x: E) -> E {
    match x {
        A => { return A },
        B(v) => { return B(v) },
    }
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("icmp eq i64 %etag"), "{ir}");
}

#[test]
fn types_exacts_et_defauts() {
    // littéral non suffixé → i32 ; i64 explicite → i64
    let ir = generate(
        r#"
fn f() -> i64 {
    let x = 40
    let y = 2i64
    return y + x as i64
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("alloca i32"), "{ir}");
    assert!(ir.contains("alloca i64"), "{ir}");
    assert!(ir.contains("sext i32"), "{ir}");
}

#[test]
fn match_sur_literals_genere_switch() {
    let ir = generate(
        r#"
fn f(x: i64) -> i64 {
    match x {
        0 => { return 10 },
        1 => { return 20 },
        _ => { return 30 },
    }
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("switch i64"), "{ir}");
    assert!(ir.contains("i64 0, label"), "{ir}");
    assert!(ir.contains("i64 1, label"), "{ir}");
}

#[test]
fn try_except_genere_dispatch() {
    let ir = generate(
        r#"
fn f() -> i64 {
    try {
        raise 42i64
    }
    except i64 as e {
        return e
    }
    return 0
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("@strcmp"), "{ir}");
    assert!(ir.contains("insertvalue { ptr, i64 }"), "{ir}");
    assert!(ir.contains("extractvalue { ptr, i64 }"), "{ir}");
}

#[test]
fn struct_literal_et_acces() {
    let ir = generate(
        r#"
struct Point { x: i64, y: i64 }
fn f() -> i64 {
    let p = Point { x: 1, y: 2 }
    return p.x + p.y
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("insertvalue { i64, i64 }"), "{ir}");
    assert!(ir.contains("extractvalue { i64, i64 }"), "{ir}");
}

#[test]
fn align_structure_est_preserve_sur_alloca() {
    let ir = generate(
        r#"
@align(64)
struct CacheLine { value: i64 }
fn read(line: CacheLine) -> i64 {
    let copy = CacheLine { value: line.value }
    return copy.value
}
"#,
    )
    .expect("codegen");
    assert!(ir.matches("alloca { i64 }, align 64").count() >= 2, "{ir}");
}

#[test]
fn propagation_exception_detruit_les_locaux_avant_le_retour() {
    let ir = generate(
        r#"
fn fail() { raise 7i64 }
fn caller() {
    let owned = String.from("owned")
    fail()
}
fn main() -> i64 {
    try {
        caller()
    }
    except i64 as error { return error }
    return 0
}
"#,
    )
    .expect("codegen");
    let caller = ir
        .split("define void @nova.caller(ptr %nova_exc_out) {")
        .nth(1)
        .expect("caller function")
        .split("\n}\n")
        .next()
        .expect("caller function body");
    let free = caller
        .find("call void @free(ptr")
        .expect("drop on error path");
    let propagate = caller
        .find("store { ptr, i64 } %call_exc_pair")
        .expect("exception propagated");
    assert!(
        free < propagate,
        "local destruction must precede propagation: {caller}"
    );
}

#[test]
fn methode_self_generee() {
    let ir = generate(
        r#"
struct Counter { n: i64 }
impl Counter {
    fn new() -> Counter {
        return Counter { n: 0 }
    }
    fn inc(self) -> Counter {
        return Counter { n: self.n + 1 }
    }
}
fn f() -> i64 {
    let c = Counter.new()
    return c.inc().n
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("define i64 @nova.f(ptr %nova_exc_out)"), "{ir}");
    assert!(ir.contains("@nova.Counter_new"), "{ir}");
    assert!(ir.contains("@nova.Counter_inc"), "{ir}");
}

#[test]
fn print_builtin_genere_printf() {
    let ir = generate(
        r#"
fn main() -> void {
    print("val:", 42, true, 'x')
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("declare i32 @printf(ptr, ...)"), "{ir}");
    assert!(ir.contains("@.nova_fmt_i"), "{ir}");
    assert!(ir.contains("@.nova_fmt_s"), "{ir}");
    // `printf` est variadique : l'appel doit porter la signature `(ptr, ...)`,
    // sinon l'appelant ne renseigne pas `%al` et un `double` est lu au hasard
    assert!(
        ir.contains("call i32 (ptr, ...) @printf(ptr @.nova_fmt_nl)"),
        "{ir}"
    );
    assert!(!ir.contains("call i32 @printf("), "{ir}");
    // main → void : wrapper C retournant 0
    assert!(
        ir.contains("define void @nova_main(ptr %nova_exc_out)"),
        "{ir}"
    );
    assert!(
        ir.contains("define i32 @main(i32 %argc, ptr %argv)"),
        "{ir}"
    );
}

#[test]
fn print_main_i64_wrapper() {
    let ir = generate(
        r#"
fn main() -> i64 {
    print("bye")
    return 42
}
"#,
    )
    .expect("codegen");
    assert!(
        ir.contains("define i64 @nova_main(ptr %nova_exc_out)"),
        "{ir}"
    );
    assert!(ir.contains("trunc i64 %r to i32"), "{ir}");
}

#[test]
fn divisions_emettent_checks_de_trap() {
    let ir = generate(
        r#"
fn f(a: i64, b: i64) -> i64 {
    return a / b + a % b
}
fn g(a: u32, b: u32) -> u32 {
    return a / b
}
fn h(a: i64, n: i64) -> i64 {
    return a << n
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("call void @nova_rt_sdiv"), "{ir}");
    assert!(ir.contains("call void @nova_rt_udiv"), "{ir}");
    assert!(ir.contains("call void @nova_rt_shift"), "{ir}");
    assert!(ir.contains("sdiv i64"), "{ir}");
    assert!(ir.contains("udiv i32"), "{ir}");
    assert!(ir.contains("srem i64"), "{ir}");
}

#[test]
fn string_from_genere_alloc() {
    let ir = generate(
        r#"
fn f() -> string {
    return String.from("abc")
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("call ptr @nova_rt_alloc"), "{ir}");
    // &str = {ptr,i64} : la longueur est extraite, pas strlen
    assert!(ir.contains("extractvalue { ptr, i64 }"), "{ir}");
    assert!(ir.contains("call ptr @memcpy"), "{ir}");
    assert!(
        ir.contains("define { ptr, i64 } @nova.f(ptr %nova_exc_out)"),
        "{ir}"
    );
}

#[test]
fn string_drop_libere() {
    let ir = generate(
        r#"
fn f() -> void {
    let s = String.from("abc")
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("call void @free(ptr"), "{ir}");
}

#[test]
fn tableaux_et_index_genere() {
    let ir = generate(
        r#"
fn f() -> i64 {
    let mut a = [10i64, 20, 30]
    a[1] = 99
    return a[0] + a[1] + a[2]
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("[3 x i64]"), "{ir}");
    assert!(ir.contains("call void @nova_rt_bounds"), "{ir}");
    assert!(ir.contains("getelementptr [3 x i64]"), "{ir}");
}

#[test]
fn drop_relatif_libere_les_elements() {
    let ir = generate(
        r#"
fn f() -> void {
    let a = [String.from("x"), String.from("y")]
    print(a[0])
}
"#,
    )
    .expect("codegen");
    // deux buffers libérés (un par élément) + le print n'a pas
    // consommé le tableau
    assert!(ir.matches("call void @free").count() >= 2, "{ir}");
}

#[test]
fn option_result_et_question() {
    let ir = generate(
        r#"
fn div(a: i64, b: i64) -> Result<i64, string> {
    if b == 0 {
        return Err(String.from("zero"))
    }
    return Ok(a / b)
}
fn chain() -> Result<i64, string> {
    let a = div(20, 2)?
    let b = div(10, 0)?
    return Ok(a + b)
}
"#,
    )
    .expect("codegen");
    assert!(
        ir.contains("insertvalue { i64, i64, { ptr, i64 } }"),
        "{ir}"
    );
    assert!(ir.contains("icmp eq i64"), "{ir}");
    assert!(ir.contains("ret { i64, i64, { ptr, i64 } }"), "{ir}");
}

#[test]
fn match_sur_variantes() {
    let ir = generate(
        r#"
fn f(o: Option<i64>) -> i64 {
    match o {
        Some(v) => { return v }
        None => { return -1i64 }
    }
    return 0i64
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("extractvalue"), "{ir}");
    assert!(ir.contains("mvchk"), "{ir}");
}

#[test]
fn enum_utilisateur_generique() {
    let ir = generate(
        r#"
enum Shape<T> {
    Circle(T),
    Square(T, T),
    Empty,
}
fn area(s: Shape<i64>) -> i64 {
    match s {
        Circle(r) => { return r * r * 3i64 }
        Square(a, b) => { return a * b }
        Empty => { return 0i64 }
    }
    return 0i64
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("{ i64, i64, i64, i64 }"), "{ir}");
}

#[test]
fn references_emprunts_et_dereferencement() {
    let ir = generate(
        r#"
fn bump(p: &mut i64) -> i64 {
    *p = *p + 1
    return *p
}
fn read(p: &i64) -> i64 {
    return *p
}
struct P { x: i64, y: i64 }
fn main() -> i64 {
    let mut x = 10i64
    let m = &mut x
    *m = *m + 5
    let r = &x
    return read(r) + bump(&mut x)
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("load ptr, ptr"), "{ir}");
    assert!(ir.contains("define i64 @nova.bump(ptr"), "{ir}");
    assert!(ir.contains("define i64 @nova.read(ptr"), "{ir}");
}

#[test]
fn affectation_champ_et_methode_self() {
    let ir = generate(
        r#"
struct P { x: i64, y: i64 }
impl P {
    fn sum(&self) -> i64 {
        return self.x + self.y
    }
    fn scale(&mut self, k: i64) {
        self.x = self.x * k
    }
}
fn main() -> i64 {
    let mut p = P { x: 1, y: 2 }
    p.x = 10
    p.scale(3)
    return p.sum()
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("define i64 @nova.P_sum(ptr"), "{ir}");
    assert!(ir.contains("define void @nova.P_scale(ptr"), "{ir}");
}

#[test]
fn extern_emet_une_declaration_sans_corps() {
    let ir = generate(
        r#"
@extern("C")
fn abs(x: i32) -> i32
fn main() -> i32 {
    let mut r: i32 = 0
    unsafe {
        r = abs(-3)
    }
    return r
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("declare i32 @abs(i32)"), "{ir}");
    assert!(!ir.contains("define i32 @abs("), "{ir}");
    assert!(ir.contains("call i32 @abs"), "{ir}");
}

#[test]
fn export_emet_le_symbole_c() {
    let ir = generate(
        r#"
@export("C")
fn nova_double(x: i64) -> i64 {
    return x * 2
}
fn main() -> i64 {
    return nova_double(21)
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("define i64 @nova_double(i64"), "{ir}");
}

#[test]
fn unsafe_fn_et_bloc_unsafe_generent_du_code() {
    let ir = generate(
        r#"
unsafe fn read(p: *const i64) -> i64 {
    return *p
}
fn main() -> i64 {
    let v = 42i64
    let mut r: i64 = 0
    unsafe {
        let p: *const i64 = &v
        r = read(p)
    }
    return r
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("define i64 @nova.read(ptr"), "{ir}");
    assert!(ir.contains("load i64, ptr"), "{ir}");
}

#[test]
fn async_future_est_lazy_et_block_on_extrait_resultat() {
    let ir = generate(
        r#"
async fn answer() -> i32 {
    return 42
}
async fn relay() -> i32 {
    return await answer()
}
fn main() -> i32 {
    return block_on(relay())
}
"#,
    )
    .expect("codegen async");

    assert!(ir.contains("define ptr @nova.answer()"), "{ir}");
    assert!(
        ir.contains("define internal i1 @nova_async_poll_answer"),
        "{ir}"
    );
    assert!(ir.contains("call i32 @nova_async_body_answer"), "{ir}");
    assert!(ir.contains("call i32 @nova_async_body_relay"), "{ir}");
    assert!(ir.contains("call ptr @nova_rt_fiber_create"), "{ir}");
    assert!(ir.contains("call void @nova_rt_fiber_resume"), "{ir}");
    assert!(ir.contains("call void @nova_rt_fiber_yield"), "{ir}");
}

#[test]
fn try_as_entier_vers_u8_genere_checks() {
    let ir = generate(
        r#"
fn main() -> i64 {
    let v: i64 = 42
    let r = try_as<u8>(v)
    let mut out: i64 = 0
    match r {
        Result::Ok(x) => { out = x as i64 },
        Result::Err(_) => { out = 255i64 },
    }
    return out
}
"#,
    )
    .expect("codegen try_as");
    assert!(
        ir.contains("icmp sge i64") || ir.contains("icmp sge i8"),
        "{ir}"
    );
    assert!(
        ir.contains("icmp ule i64") || ir.contains("icmp sle i64"),
        "{ir}"
    );
    assert!(ir.contains("phi"), "{ir}");
}

#[test]
fn try_as_float_vers_i64_genere_checks_exactitude() {
    let ir = generate(
        r#"
fn main() -> i64 {
    let v: f64 = 1.5
    let r = try_as<i64>(v)
    let mut out: i64 = 0
    match r {
        Ok(x) => { out = x }
        Err(_) => { out = 1i64 }
    }
    return out
}
"#,
    )
    .expect("codegen try_as float->int");
    assert!(ir.contains("fcmp ord double"), "{ir}");
    assert!(ir.contains("fcmp oeq double"), "{ir}");
    assert!(ir.contains("phi"), "{ir}");
}

#[test]
fn try_as_int_vers_f64_genere_roundtrip() {
    let ir = generate(
        r#"
fn main() -> i64 {
    let v: i64 = 42
    let r = try_as<f64>(v)
    let mut out: i64 = 0
    match r {
        Ok(_) => { out = 1i64 }
        Err(_) => { out = 0i64 }
    }
    return out
}
"#,
    )
    .expect("codegen try_as int->float");
    assert!(ir.contains("sitofp"), "{ir}");
    assert!(ir.contains("fptosi"), "{ir}");
}

#[test]
fn try_as_float_vers_int_emet_inexact_et_outrange() {
    let ir = generate(
        r#"
fn main() -> i64 {
    let v: f64 = 1.5
    let r = try_as<i64>(v)
    let mut out: i64 = 0
    match r {
        Ok(_) => { out = 0i64 }
        Err(_) => { out = 1i64 }
    }
    return out
}
"#,
    )
    .expect("codegen try_as float->int");
    // OutOfRange tag = 0, Inexact tag = 1 in ConversionError
    assert!(
        ir.contains("insertvalue { i64 } zeroinitializer, i64 0, 0"),
        "{ir}"
    );
    assert!(
        ir.contains("insertvalue { i64 } zeroinitializer, i64 1, 0"),
        "{ir}"
    );
}

#[test]
fn try_as_float_vers_i128_genere_checks() {
    let ir = generate(
        r#"
fn main() -> i64 {
    let v: f64 = 1.0
    let r = try_as<i128>(v)
    let mut out: i64 = 0
    match r {
        Ok(_) => { out = 1i64 }
        Err(_) => { out = 0i64 }
    }
    return out
}
"#,
    )
    .expect("codegen try_as float->i128");
    assert!(ir.contains("fptosi double"), "{ir}");
    assert!(ir.contains("to i128"), "{ir}");
    assert!(ir.contains("sitofp i128"), "{ir}");
}

#[test]
fn fonction_generique_monomorphisee() {
    let ir = generate(
        r#"
fn identity<T>(v: T) -> T {
    return v
}
fn main() -> i64 {
    let a = identity<i64>(21)
    let b = identity<i32>(7)
    print(b)
    return a
}
"#,
    )
    .expect("codegen générique");
    // une définition par combinaison de types, pas de gabarit générique
    assert!(ir.contains("define i64 @nova.identity_i64("), "{ir}");
    assert!(ir.contains("define i32 @nova.identity_i32("), "{ir}");
    assert!(!ir.contains("define i64 @nova.identity("), "{ir}");
    assert!(ir.contains("call i64 @nova.identity_i64"), "{ir}");
    assert!(ir.contains("call i32 @nova.identity_i32"), "{ir}");
}

#[test]
fn struct_et_impl_generiques_monomorphises() {
    let ir = generate(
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
fn main() -> i64 {
    let b = Box::new(5i64)
    let g = Box::new(String.from("x"))
    print(*b.get())
    print(*g.get())
    return 0
}
"#,
    )
    .expect("codegen struct générique");
    assert!(ir.contains("define { i64 } @nova.Box_new_i64("), "{ir}");
    assert!(
        ir.contains("define { { ptr, i64 } } @nova.Box_new_string("),
        "{ir}"
    );
    assert!(ir.contains("define ptr @nova.Box_get_i64("), "{ir}");
    assert!(ir.contains("define ptr @nova.Box_get_string("), "{ir}");
    assert!(ir.contains("call { i64 } @nova.Box_new_i64"), "{ir}");
}

#[test]
fn methode_generique_avec_propre_parametre() {
    let ir = generate(
        r#"
struct Box<T> {
    v: T
}
impl<T> Box<T> {
    fn pick<U>(&self, a: U, b: U) -> U {
        return a
    }
}
fn main() -> i64 {
    let b = Box { v: 1i64 }
    return b.pick(2i64, 3i64)
}
"#,
    )
    .expect("codegen méthode générique");
    // impl param T=i64 + méthode param U=i64
    assert!(ir.contains("define i64 @nova.Box_pick_i64_i64("), "{ir}");
}

#[test]
fn self_dans_les_signatures_genere_des_appels_corrects() {
    let ir = generate(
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
}
fn main() -> i64 {
    let p = Point::new(1, 2)
    let q = p.dup()
    return q.x
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("@nova.Point_new"), "{ir}");
    assert!(ir.contains("@nova.Point_dup"), "{ir}");
    assert!(ir.contains("call"), "{ir}");
}

#[test]
fn comparaisons_float_utilisent_fcmp() {
    // les prédicats ordonnés (olt, ogt, oeq…) sont des instructions
    // `fcmp`, pas `icmp` — LLVM rejetait l'IR sinon
    let ir = generate(
        r#"
fn f(a: f64, b: f64) -> bool {
    if a < b {
        return a == b
    }
    return a != b
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("fcmp olt double"), "{ir}");
    assert!(ir.contains("fcmp oeq double"), "{ir}");
    assert!(ir.contains("fcmp une double"), "{ir}");
    assert!(!ir.contains("icmp o"), "{ir}");
}

#[test]
fn panic_genere_le_tag_reserve() {
    let ir = generate(
        r#"
fn f() -> i64 {
    panic("boom")
}
"#,
    )
    .expect("codegen");
    assert!(ir.contains("@panic"), "{ir}");
    assert!(ir.contains("insertvalue { ptr, i64 }"), "{ir}");
}

#[test]
fn comparaisons_non_signees_utilisent_les_predicats_u() {
    // régression : `200u8 < 7u8` était évalué en signé (`-56 < 7`)
    let ir = generate(
        r#"
fn lt_u(a: u8, b: u8) -> bool { return a < b }
fn le_u(a: u32, b: u32) -> bool { return a <= b }
fn gt_u(a: u64, b: u64) -> bool { return a > b }
fn ge_u(a: usize, b: usize) -> bool { return a >= b }
fn lt_s(a: i32, b: i32) -> bool { return a < b }
fn main() -> void { }
"#,
    )
    .expect("codegen");
    assert!(ir.contains("icmp ult i8"), "{ir}");
    assert!(ir.contains("icmp ule i32"), "{ir}");
    assert!(ir.contains("icmp ugt i64"), "{ir}");
    assert!(ir.contains("icmp uge i64"), "{ir}");
    // les signés gardent les prédicats signés
    assert!(ir.contains("icmp slt i32"), "{ir}");
}

#[test]
fn guillemets_et_antislash_d_un_litteral_sont_echappes_en_hexadecimal() {
    let ir = generate(
        r#"
fn main() -> i32 {
    print("a \"b\" \\ c")
    return 0
}
"#,
    )
    .expect("génération");
    // LLVM ne connaît que `\XX` : un `\"` fermerait la constante
    assert!(ir.contains(r#"c"a \22b\22 \5C c\00""#), "{ir}");
}

/// Un `alloca` émis dans une boucle réserverait de la pile à chaque tour
/// (débordement sur une longue boucle) : tous sont remontés dans le bloc
/// d'entrée, avant la première instruction de branchement.
#[test]
fn allocas_remontes_dans_le_bloc_d_entree() {
    let ir = generate(
        r#"
struct Pair {
    a: i64,
    b: i64,
}
fn make(n: i64) -> Pair {
    return Pair { a: n, b: n + 1 }
}
fn main() -> i64 {
    let mut total: i64 = 0
    let mut i: i64 = 0
    while i < 1000 {
        let p = make(i)
        let q = p.a + p.b
        total = total + q
        i = i + 1
    }
    return total
}
"#,
    )
    .expect("codegen");
    let mut in_function = false;
    let mut branched = false;
    let mut checked = 0;
    for line in ir.lines() {
        if line.starts_with("define ") {
            in_function = true;
            branched = false;
        } else if line.starts_with('}') {
            in_function = false;
        } else if in_function {
            let trimmed = line.trim_start();
            if trimmed.starts_with("br ") || trimmed.starts_with("switch ") {
                branched = true;
            }
            if line.contains(" = alloca ") {
                checked += 1;
                assert!(!branched, "alloca hors du bloc d'entrée : {line}\n{ir}");
            }
        }
    }
    assert!(checked > 0, "aucun alloca vu :\n{ir}");
}
