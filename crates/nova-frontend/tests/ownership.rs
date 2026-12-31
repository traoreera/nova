use nova_frontend::ownership::analyze;
use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;
use nova_frontend::types;

fn check(source: &str) -> Vec<String> {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(
        output.diagnostics.is_empty(),
        "erreurs de syntaxe inattendues : {:?}",
        output.diagnostics
    );
    analyze(&file, &output.file, None, None)
        .diagnostics
        .iter()
        .map(|d| d.cause.clone())
        .collect()
}

fn check_drops(source: &str) -> Vec<Vec<String>> {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(output.diagnostics.is_empty());
    analyze(&file, &output.file, None, None)
        .drops
        .iter()
        .map(|d| d.names.clone())
        .collect()
}

fn check_typed(source: &str) -> Vec<String> {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(
        output.diagnostics.is_empty(),
        "erreurs de syntaxe inattendues : {:?}",
        output.diagnostics
    );
    let (program, mut diags) = resolve::collect(&output.file);
    let (type_diags, env) = types::check_typed(&output.file, &program);
    diags.extend(type_diags);
    diags.extend(analyze(&file, &output.file, Some(&env), Some(&program)).diagnostics);
    diags.iter().map(|d| d.cause.clone()).collect()
}

#[test]
fn scalaire_copiable_ne_se_deplace_pas() {
    let errors = check(
        r#"
fn f() -> i64 {
    let x = 1
    let y = x
    return x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deplacement_puis_utilisation_est_une_erreur() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn f() -> string {
    let s = make()
    let t = s
    return s
}
"#,
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("déplacement"), "{errors:?}");
}

#[test]
fn double_deplacement_est_une_erreur() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn f() {
    let a = make()
    let b = a
    let c = a
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déplacement")),
        "{errors:?}"
    );
}

#[test]
fn argument_dappel_deplace_la_valeur() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn consume(s: string) {}
fn f() {
    let s = make()
    consume(s)
    let t = s
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déplacement")),
        "{errors:?}"
    );
}

#[test]
fn affectation_variable_immutable_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    let x = 1
    x = 2
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("'mut'")), "{errors:?}");
}

#[test]
fn affectation_parametre_est_une_erreur() {
    let errors = check(
        r#"
fn f(x: i64) {
    x = 2
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("'mut'")), "{errors:?}");
}

#[test]
fn affectation_mut_est_acceptee() {
    let errors = check(
        r#"
fn f() {
    let mut x = 1
    x = 2
    x += 3
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_mutable_sur_immutable_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    let x = 1
    let r = &mut x
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("'mut'")), "{errors:?}");
}

#[test]
fn emprunt_mutable_sur_mut_est_accepte() {
    let errors = check(
        r#"
fn f() {
    let mut x = 1
    let r = &mut x
    *r = 2
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn utilisation_pendant_emprunt_mutable_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    let mut x = 1
    let r = &mut x
    x = 5
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

#[test]
fn emprunt_partage_pendant_emprunt_mutable_est_une_erreur() {
    let errors = check(
        r#"
fn f() {
    let mut x = 1
    let r = &mut x
    let s = &x
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("emprunt mutable")),
        "{errors:?}"
    );
}

#[test]
fn emprunt_temporaire_expire_fin_appel() {
    let errors = check(
        r#"
fn touch(x: &mut i64) {}
fn f() {
    let mut x = 1
    touch(&mut x)
    x = 5
    let y = x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deplacement_conditionnel_puis_utilisation_est_une_erreur() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn f(c: bool) {
    let s = make()
    if c {
        let t = s
    }
    let u = s
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("déplacé")), "{errors:?}");
}

#[test]
fn deplacement_dans_les_deux_branches_est_detecte() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn f(c: bool) {
    let s = make()
    if c {
        let t = s
    } else {
        let u = s
    }
    let v = s
}
"#,
    );
    // 's' est déplacé sur les deux chemins : MaybeMoved ou Moved, mais
    // l'utilisation suivante doit être refusée
    assert!(errors.iter().any(|e| e.contains("déplac")), "{errors:?}");
}

#[test]
fn retour_reference_locale_est_une_erreur() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn f() -> &i64 {
    let x = 1
    return &x
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("référence")), "{errors:?}");
}

#[test]
fn retour_reference_self_est_accepte() {
    let errors = check(
        r#"
struct S { v: i64 }
impl S {
    fn get(&self) -> &i64 {
        return &self.v
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn sites_de_destruction_en_ordre_inverse() {
    let drops = check_drops(
        r#"
fn make() -> string { return "" }
struct P { x: i64 }
fn f() {
    let a = make()
    let b = 1
    let c = P { x: 1 }
}
"#,
    );
    assert_eq!(drops, vec![vec!["c".to_string(), "a".to_string()]]);
}

#[test]
fn sites_de_destruction_par_bloc() {
    let drops = check_drops(
        r#"
fn make() -> string { return "" }
fn f(c: bool) {
    let a = make()
    if c {
        let b = make()
    }
}
"#,
    );
    // bloc if : [b] ; bloc fonction : [a]
    assert!(drops.contains(&vec!["b".to_string()]));
    assert!(drops.contains(&vec!["a".to_string()]));
}

#[test]
fn methode_mut_self_sur_recepteur_non_mut_est_refusee() {
    let errors = check_typed(
        r#"
struct S { v: i64 }
impl S {
    fn set(&mut self, x: i64) {
        self.v = x
    }
}
fn f() {
    let s = S { v: 1 }
    s.set(2)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("non mutable") || e.contains("&mut self")),
        "{errors:?}"
    );
}

#[test]
fn methode_mut_self_sur_recepteur_mut_est_acceptee() {
    let errors = check_typed(
        r#"
struct S { v: i64 }
impl S {
    fn set(&mut self, x: i64) {
        self.v = x
    }
}
fn f() {
    let mut s = S { v: 1 }
    s.set(2)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn self_par_valeur_non_copiable_deplace_le_recepteur() {
    let errors = check_typed(
        r#"
struct S { v: i64 }
impl S {
    fn consume(self) -> i64 {
        return self.v
    }
}
fn make() -> S { return S { v: 1 } }
fn f() {
    let s = make()
    let a = s.consume()
    let b = s.consume()
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("déplac")), "{errors:?}");
}

#[test]
fn retour_reference_self_par_valeur_est_refuse() {
    let errors = check_typed(
        r#"
struct S { v: i64 }
impl S {
    fn bad(self) -> &i64 {
        return &self.v
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("référence") || e.contains("locale")),
        "{errors:?}"
    );
}

#[test]
fn retour_reference_param_ref_est_accepte() {
    let errors = check_typed(
        r#"
fn id<'a>(x: &'a i64) -> &'a i64 {
    return x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deplacement_pendant_emprunt_partage_est_une_erreur() {
    // `r = &a` vit jusqu'à la fin du bloc : déplacer `a` laisserait
    // `r` pendant — doit être rejeté.
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let a = String.from("x")
    let r = &a
    let b = a
    return 0
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

#[test]
fn deplacement_apres_fin_du_scope_emprunt_est_accepte() {
    // l'emprunt meurt avec son bloc : le déplacement ultérieur est sain
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let a = String.from("x")
    if true {
        let r = &a
        print(r)
    }
    let b = a
    return 0
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_partage_meurt_apres_dernier_usage() {
    // NLL : `r` n'est plus utilisé après `read_it(r)` — `x` redevient
    // assignable alors que le scope de `r` court encore
    let errors = check_typed(
        r#"
fn read_it(r: &i64) -> i64 { return *r }
fn main() -> i64 {
    let mut x = 41i64
    let r = &x
    let v = read_it(r)
    x = 100i64
    return v + x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_mut_meurt_avant_mutation_directe() {
    let errors = check_typed(
        r#"
struct Pair { a: i64, b: i64 }
fn main() -> i64 {
    let mut p = Pair { a: 1i64, b: 2i64 }
    let r = &mut p
    r.a = 10i64
    p.b = 20i64
    return p.a + p.b
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_rejeté_tant_que_porteur_vivant() {
    // `r` est utilisé après `&mut x` : l'emprunt partagé est encore
    // vivant, le mutable doit être refusé
    let errors = check_typed(
        r#"
fn use_it(r: &i64) -> i64 { return *r }
fn main() -> i64 {
    let mut x = 1i64
    let r = &x
    let m = &mut x
    return use_it(r) + *m
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

#[test]
fn porteurs_propages_a_travers_les_appels() {
    // `s` reçoit la référence retournée par `id_ref` : tant que `s`
    // vit, l'emprunt sur `x` vit ; après son dernier usage, `x`
    // redevient assignable
    let errors = check_typed(
        r#"
fn id_ref<'a>(r: &'a i64) -> &'a i64 { return r }
fn main() -> i64 {
    let mut x = 3i64
    let r = &x
    let s = id_ref(r)
    let t = *s
    x = 9i64
    return t + x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deplacement_apres_dernier_usage_emprunt() {
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let mut x = 1i64
    let r = &mut x
    *r = 5i64
    let y = x
    return y
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn usage_dans_une_boucle_empeche_la_fin_d_emprunt() {
    // `r` est utilisé dans le corps de la boucle : l'emprunt doit
    // rester vivant (itérations suivantes) — rejet conservateur
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let mut x = 1i64
    let r = &mut x
    while x < 10i64 {
        *r = *r + 1i64
        x = x + 1i64
    }
    return x
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

#[test]
fn emprunt_declare_dans_une_boucle_meurt_a_son_dernier_usage() {
    // `nova.md` §23.19 : une liaison déclarée dans le corps d'une boucle
    // est neuve à chaque itération ; son emprunt finit à son dernier
    // usage, la mutation qui suit dans la même itération est acceptée
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let mut x = 1i64
    let mut i = 0i64
    while i < 3i64 {
        let r = &x
        let v = *r
        x = v + 1i64
        i = i + 1i64
    }
    return x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_pris_avant_une_boucle_meurt_apres_la_boucle() {
    // un usage dans une boucle prolonge l'emprunt jusqu'à la fin de cette
    // boucle seulement : la mutation qui suit la boucle est acceptée
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let mut x = 1i64
    let r = &x
    let mut i = 0i64
    let mut s = 0i64
    while i < 3i64 {
        s = s + *r
        i = i + 1i64
    }
    x = s
    return x
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_de_boucle_externe_reste_vivant_dans_une_boucle_interne() {
    // `r`, déclaré dans la boucle externe, est lu dans la boucle
    // interne : il reste vivant pendant toute la boucle interne
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let mut x = 1i64
    let mut i = 0i64
    while i < 3i64 {
        let r = &mut x
        let mut j = 0i64
        while j < 2i64 {
            x = 5i64
            *r = *r + 1i64
            j = j + 1i64
        }
        i = i + 1i64
    }
    return x
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

#[test]
fn reemprunt_meme_cible_avec_porteur_vivant_rejete() {
    // `r` est réutilisé après la réaffectation : l'ancien emprunt
    // sur `x` est encore vivant quand on tente `&mut x` à nouveau
    let errors = check_typed(
        r#"
fn main() -> i64 {
    let mut x = 1i64
    let mut r = &mut x
    *r = 5i64
    r = &mut x
    *r = 7i64
    return x
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

// ----- V2.2 : valeurs neuves génériques et mémoire brute -----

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
}
"#;

#[test]
fn valeur_construite_sans_reference_peut_etre_retournee_par_une_fonction_generique() {
    // `new() -> Buf<T>` retourne un littéral dont aucun champ ne porte de
    // référence suivie (un pointeur brut n'en est pas une)
    let errors = check_typed(BUF);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn appel_statique_generique_sans_argument_est_une_valeur_neuve() {
    // `Buf::new()` n'a aucun paramètre : rien ne peut y entrer comme
    // référence, donc la liaison peut être retournée
    let errors = check_typed(&format!(
        r#"{BUF}
fn fresh<T>() -> Buf<T> {{
    let b: Buf<T> = Buf::new()
    return b
}}
"#
    ));
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn mem_read_n_a_pas_d_origine_suivie() {
    // la valeur lue en mémoire brute ne dépend d'aucun emprunt
    let errors = check_typed(
        r#"
fn first<T>(p: *mut T) -> Option<T> {
    unsafe {
        return Some(mem.read<T>(p, 0))
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn reemprunt_d_un_pointeur_brut_peut_etre_retourne_avec_la_reference_du_receveur() {
    // `&*mem.addr(...)` : durée de vie non bornée, liée à `&self` par la
    // signature (comme `&*ptr` en Rust)
    let errors = check_typed(&format!(
        r#"{BUF}
impl<T> Buf<T> {{
    fn first(&self) -> &T {{
        unsafe {{
            return &*mem.addr<T>(self.ptr, 0)
        }}
    }}
}}
"#
    ));
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn fonction_generique_ne_peut_toujours_pas_retourner_une_reference_locale() {
    // garde-fou : les assouplissements ci-dessus ne doivent pas ouvrir
    // le retour d'une référence vers un local
    let errors = check(
        r#"
fn bad<T>(x: &T) -> &T {
    let local: i64 = 5
    return &local
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("durée de vie")),
        "retour d'une référence locale accepté : {errors:?}"
    );
}

#[test]
fn fonction_generique_ne_peut_pas_retourner_un_agregat_qui_porte_une_reference_locale() {
    let errors = check(
        r#"
struct Holder<T> {
    value: T,
}

fn bad<T>(seed: T) -> Holder<&i64> {
    let local: i64 = 5
    return Holder { value: &local }
}
"#,
    );
    assert!(
        !errors.is_empty(),
        "un agrégat portant &local ne doit pas être retourné : {errors:?}"
    );
}

#[test]
fn methode_statique_propage_l_origine_de_ses_arguments() {
    // le résumé de `W::wrap` est maintenant retrouvé sous `Type::méthode` :
    // l'origine de l'argument (`&local`) doit continuer à remonter au retour
    let errors = check(
        r#"
struct W<T> {
    v: T,
}

impl<T> W<T> {
    fn wrap<'a>(r: &'a T) -> &'a T {
        return r
    }
}

fn bad<'a, T>(x: &'a T) -> &'a T {
    let local: i64 = 1
    return W::wrap(&local)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("la référence retournée ne provient pas")),
        "l'emprunt d'un local doit être rejeté à travers W::wrap : {errors:?}"
    );
}

#[test]
fn methode_statique_accepte_l_origine_liee_a_la_signature() {
    let errors = check(
        r#"
struct W<T> {
    v: T,
}

impl<T> W<T> {
    fn wrap<'a>(r: &'a T) -> &'a T {
        return r
    }
}

fn good<'a, T>(x: &'a T) -> &'a T {
    return W::wrap(x)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- appels de méthode sur un champ : les règles ne se contournent pas -----

const BAG: &str = r#"
struct Bag {
    items: Buf,
    opt: Option<i64>,
}

struct Buf {
    n: i64,
}

impl Buf {
    fn push(&mut self, x: i64) {
        self.n += x
    }

    fn len(&self) -> i64 {
        return self.n
    }
}

impl Bag {
    fn add(&mut self, x: i64) {
        self.items.push(x)
    }
}
"#;

fn check_bag(body: &str) -> Vec<String> {
    check_typed(&format!("{BAG}\n{body}"))
}

#[test]
fn methode_mut_sur_un_champ_d_une_liaison_mutable_est_acceptee() {
    let errors = check_bag(
        r#"
fn main() {
    let mut bag = Bag { items: Buf { n: 0 }, opt: None }
    bag.items.push(1)
    bag.add(2)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_mut_sur_un_champ_a_travers_une_reference_mutable_est_acceptee() {
    // `b: &mut Bag` accorde la mutabilité du champ, sans `let mut b`
    let errors = check_bag(
        r#"
fn fill(b: &mut Bag) {
    b.items.push(1)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_mut_sur_un_champ_d_une_liaison_non_mutable_est_refusee() {
    let errors = check_bag(
        r#"
fn main() {
    let bag = Bag { items: Buf { n: 0 }, opt: None }
    bag.items.push(1)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("non mutable")),
        "{errors:?}"
    );
}

#[test]
fn methode_mut_sur_un_champ_a_travers_une_reference_partagee_est_refusee() {
    let errors = check_bag(
        r#"
fn fill(b: &Bag) {
    b.items.push(1)
}

impl Bag {
    fn bad(&self) {
        self.items.push(1)
    }
}
"#,
    );
    assert_eq!(
        errors.iter().filter(|e| e.contains("non mutable")).count(),
        2,
        "{errors:?}"
    );
}

#[test]
fn self_par_valeur_sur_un_champ_non_copiable_est_un_deplacement_partiel() {
    // `consume(self)` sur `h.t` sortirait le champ de `h` : interdit
    let errors = check_typed(
        r#"
struct Token {
    id: i64,
}

impl Token {
    fn consume(self) -> i64 {
        return self.id
    }
}

struct Holder {
    t: Token,
}

fn main() {
    let h = Holder { t: Token { id: 1 } }
    let x = h.t.consume()
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déplacement partiel")),
        "{errors:?}"
    );
}

#[test]
fn self_par_valeur_sur_une_liaison_entiere_reste_un_deplacement_total() {
    // la forme simple `t.consume()` déplace `t` : l'utiliser ensuite est refusé
    let errors = check_typed(
        r#"
struct Token {
    id: i64,
}

impl Token {
    fn consume(self) -> i64 {
        return self.id
    }
}

fn main() {
    let t = Token { id: 1 }
    let a = t.consume()
    let b = t.consume()
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("après son déplacement")),
        "{errors:?}"
    );
}

#[test]
fn methode_sur_un_champ_apres_deplacement_de_la_liaison_est_refusee() {
    let errors = check_bag(
        r#"
fn main() {
    let mut bag = Bag { items: Buf { n: 0 }, opt: None }
    let moved = bag
    bag.items.push(1)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("après son déplacement")),
        "{errors:?}"
    );
}

#[test]
fn methode_mut_sur_un_champ_emprunte_est_refusee() {
    let errors = check_bag(
        r#"
fn main() {
    let mut bag = Bag { items: Buf { n: 0 }, opt: None }
    let r = &bag.items
    bag.items.push(1)
    print(r.len())
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déjà emprunté")),
        "{errors:?}"
    );
}

#[test]
fn condition_de_boucle_n_emprunte_pas_le_corps() {
    // `while b.len() > 0 { b.push(..) }` : l'emprunt partagé de la
    // condition est temporaire et ne doit pas bloquer l'appel mutable
    let errors = check_bag(
        r#"
fn drain(b: &mut Buf) {
    while b.len() > 0 {
        b.push(-1)
    }
}

fn drain_field(bag: &mut Bag) {
    while bag.items.len() > 0 {
        bag.items.push(-1)
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn condition_de_if_n_emprunte_pas_les_branches() {
    let errors = check_bag(
        r#"
fn grow(b: &mut Buf) {
    if b.len() == 0 {
        b.push(1)
    } else {
        b.push(2)
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn emprunt_persistant_reste_vivant_dans_le_corps_d_une_boucle() {
    // garde-fou : seuls les emprunts TEMPORAIRES de la condition sont
    // libérés ; un `let r = &…` pris avant la boucle et réutilisé dedans
    // continue de bloquer la mutation
    let errors = check_bag(
        r#"
fn main() {
    let mut b = Buf { n: 3 }
    let r = &b
    while r.len() > 0 {
        b.push(-1)
    }
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déjà emprunté")),
        "{errors:?}"
    );
}

// ----- emprunts persistés : seul un porteur capable de détenir une référence -----

const FINDER: &str = r#"
struct Table {
    n: i64,
}

impl Table {
    fn find(&self, key: &i64) -> usize {
        return 0
    }

    fn put(&mut self, key: i64) {
        self.n += key
    }

    fn first(&self, key: &i64) -> &i64 {
        return &self.n
    }
}
"#;

fn check_finder(body: &str) -> Vec<String> {
    check_typed(&format!("{FINDER}\n{body}"))
}

#[test]
fn liaison_scalaire_ne_retient_pas_les_emprunts_de_son_initialiseur() {
    // `i: usize` ne peut rien emprunter : `key` redevient disponible
    let errors = check_finder(
        r#"
fn main() {
    let mut t = Table { n: 0 }
    let key: i64 = 4
    let i: usize = t.find(&key)
    t.put(key)
    print(i)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn assignation_scalaire_ne_retient_pas_les_emprunts_de_la_valeur() {
    let errors = check_finder(
        r#"
fn main() {
    let mut t = Table { n: 0 }
    let key: i64 = 4
    let mut i: usize = 0
    i = t.find(&key)
    t.put(key)
    print(i)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn liaison_referencee_continue_de_retenir_l_emprunt() {
    // garde-fou : `r` porte une référence issue de `t` ; `t.put` doit
    // rester refusé tant que `r` est utilisé ensuite
    let errors = check_finder(
        r#"
fn main() {
    let mut t = Table { n: 0 }
    let key: i64 = 4
    let r = t.first(&key)
    t.put(1)
    print(*r)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("emprunté")),
        "l'emprunt de t par r doit rester actif : {errors:?}"
    );
}

#[test]
fn reference_elidee_en_sortie_se_lie_au_receveur_pas_a_la_cle() {
    // `first(&self, key: &i64) -> &i64` : la référence retournée vient de
    // `self`, pas de `key` — `key` peut être modifié ensuite
    let errors = check_finder(
        r#"
fn main() {
    let t = Table { n: 7 }
    let mut key: i64 = 4
    let r = t.first(&key)
    key = 5
    print(*r)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- la référence retournée par une méthode retient le receveur -----

const SLOT: &str = r#"
struct Slot {
    n: i64,
}

impl Slot {
    fn peek(&self) -> &i64 {
        return &self.n
    }

    fn bump(&mut self) -> &mut i64 {
        self.n += 1
        return &mut self.n
    }

    fn put(&mut self, k: i64) {
        self.n += k
    }
}
"#;

fn check_slot(body: &str) -> Vec<String> {
    check_typed(&format!("{SLOT}\n{body}"))
}

#[test]
fn reference_retournee_par_une_methode_interdit_la_mutation_du_receveur() {
    // le modèle de `let r = v.get(0); v.push(1); *r` : après `push` le
    // tampon peut avoir été réalloué, `r` pendrait
    let errors = check_slot(
        r#"
fn main() {
    let mut s = Slot { n: 1 }
    let r = s.peek()
    s.put(2)
    print(*r)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déjà emprunté")),
        "{errors:?}"
    );
}

#[test]
fn reference_retournee_par_une_methode_meurt_a_son_dernier_usage() {
    // NLL : `r` n'est plus utilisée avant `put`, l'emprunt est terminé
    let errors = check_slot(
        r#"
fn main() {
    let mut s = Slot { n: 1 }
    let r = s.peek()
    print(*r)
    s.put(2)
    print(s.n)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn reference_mutable_retournee_par_une_methode_interdit_toute_lecture() {
    let errors = check_slot(
        r#"
fn main() {
    let mut s = Slot { n: 1 }
    let m = s.bump()
    let r = s.peek()
    *m = 5
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("mutablement emprunté")),
        "{errors:?}"
    );
}

#[test]
fn reference_retournee_par_un_appel_sur_un_champ_retient_la_racine() {
    let errors = check_slot(
        r#"
struct Holder {
    slot: Slot,
}

fn main() {
    let mut h = Holder { slot: Slot { n: 1 } }
    let r = h.slot.peek()
    h.slot.put(2)
    print(*r)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déjà emprunté")),
        "{errors:?}"
    );
}

#[test]
fn resultat_scalaire_d_une_methode_ne_retient_pas_le_receveur() {
    // `n: i64` est copié hors de `peek` : aucune référence ne subsiste
    let errors = check_slot(
        r#"
fn main() {
    let mut s = Slot { n: 1 }
    let n: i64 = *s.peek()
    s.put(2)
    print(n)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- `match` : l'emprunt du scrutinee ne vit que dans les bras qui lient une référence -----

const FINDER_MUT: &str = r#"
struct Cell {
    n: i64,
}

impl Cell {
    fn find(&mut self, k: i64) -> Option<&mut i64> {
        if k == 0 {
            return None
        }
        return Some(&mut self.n)
    }

    fn peek(&self, k: i64) -> Option<&i64> {
        if k == 0 {
            return None
        }
        return Some(&self.n)
    }

    fn put(&mut self, k: i64) {
        self.n += k
    }
}
"#;

fn check_cell(body: &str) -> Vec<String> {
    check_typed(&format!("{FINDER_MUT}\n{body}"))
}

#[test]
fn bras_none_peut_modifier_le_proprietaire_d_un_scrutinee_expression() {
    // le modèle de `match m.get_mut(&k) { Some(c) => .., None => m.insert(..) }`
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    match c.find(1) {
        Some(slot) => { *slot += 1 },
        None => { c.put(5) },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn bras_none_peut_modifier_le_proprietaire_d_un_scrutinee_liaison() {
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    let r = c.find(1)
    match r {
        Some(slot) => { *slot += 1 },
        None => { c.put(5) },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn bras_some_dont_la_reference_est_encore_utilisee_garde_l_emprunt() {
    // garde-fou : `slot` est utilisée après `put` → l'emprunt est toujours vivant
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    match c.find(1) {
        Some(slot) => {
            c.put(5)
            *slot += 1
        },
        None => { },
    }
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déjà emprunté")),
        "{errors:?}"
    );
}

#[test]
fn bras_some_modifie_le_proprietaire_apres_le_dernier_usage_de_la_reference() {
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    match c.find(1) {
        Some(slot) => {
            *slot += 1
            c.put(5)
        },
        None => { },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn scrutinee_encore_cite_dans_un_bras_garde_l_emprunt() {
    // `r` est relu dans le bras : son porteur ne peut pas mourir avant
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    let r = c.peek(1)
    match r {
        Some(v) => { print(*v) },
        None => {
            c.put(5)
            print(r)
        },
    }
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("déjà emprunté")),
        "{errors:?}"
    );
}

#[test]
fn scrutinee_liaison_utilisee_apres_le_match_garde_l_emprunt() {
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    let r = c.peek(0)
    match r {
        Some(v) => { print(*v) },
        None => { },
    }
    c.put(5)
    print(r)
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
}

// ----- un conteneur de références retient ce qu'on y range -----

const GENERIC_BAG: &str = r#"
struct Bag<T> {
    first: T,
    count: i64,
}

impl<T> Bag<T> {
    fn put(&mut self, value: T) {
        self.first = value
    }

    fn peek(&self) -> &T {
        return &self.first
    }
}
"#;

fn check_generic_bag(body: &str) -> Vec<String> {
    check_typed(&format!("{GENERIC_BAG}\n{body}"))
}

#[test]
fn reference_rangee_dans_un_conteneur_ne_peut_pas_survivre_a_son_referent() {
    let errors = check_generic_bag(
        r#"
fn main() {
    let outer: i64 = 1
    let mut bag = Bag { first: &outer, count: 0 }
    if bag.count == 0 {
        let inner: i64 = 5
        bag.put(&inner)
    }
    print(bag.count)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("sort de sa portée propriétaire")),
        "{errors:?}"
    );
}

#[test]
fn reference_rangee_d_un_referent_de_meme_portee_est_acceptee() {
    let errors = check_generic_bag(
        r#"
fn main() {
    let a: i64 = 1
    let b: i64 = 2
    let mut bag = Bag { first: &a, count: 0 }
    bag.put(&b)
    print(**bag.peek())
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn referent_emprunte_par_un_conteneur_ne_peut_pas_etre_modifie() {
    let errors = check_generic_bag(
        r#"
fn main() {
    let mut a: i64 = 1
    let b: i64 = 2
    let mut bag = Bag { first: &b, count: 0 }
    bag.put(&a)
    a = 9
    print(bag.count)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("pendant qu'il est emprunté")),
        "{errors:?}"
    );
}

#[test]
fn referent_redevient_modifiable_apres_le_dernier_usage_du_conteneur() {
    let errors = check_generic_bag(
        r#"
fn main() {
    let mut a: i64 = 1
    let b: i64 = 2
    let mut bag = Bag { first: &b, count: 0 }
    bag.put(&a)
    print(bag.count)
    a = 9
    print(a)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn conteneur_de_valeurs_sans_reference_ne_retient_rien() {
    // `Bag<i64>` ne peut contenir aucune référence : `x` reste libre
    let errors = check_generic_bag(
        r#"
fn main() {
    let mut x: i64 = 1
    let mut bag: Bag<i64> = Bag { first: 0, count: 0 }
    bag.put(x)
    x = 2
    print(x)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn lecture_d_une_reference_rangee_herite_des_origines_du_conteneur() {
    // `*bag.peek()` rend le `&i64` rangé : son origine est `a`, vivante ici
    let errors = check_generic_bag(
        r#"
fn main() {
    let a: i64 = 1
    let bag = Bag { first: &a, count: 0 }
    let r: &i64 = *bag.peek()
    print(*r)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn conteneur_qui_retient_un_local_ne_peut_pas_etre_retourne() {
    let errors = check_generic_bag(
        r#"
fn make<'a>(seed: &'a i64) -> Bag<&'a i64> {
    let local: i64 = 3
    let mut bag = Bag { first: seed, count: 0 }
    bag.put(&local)
    return bag
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
}

#[test]
fn methode_mut_ne_range_pas_une_reference_anonyme_lue_seulement() {
    // `key: &K` n'est que lue pendant l'appel : rien n'est retenu
    let errors = check_typed(
        r#"
struct Reg {
    n: i64,
}

impl Reg {
    fn touch(&mut self, key: &i64) {
        self.n += *key
    }
}

fn main() {
    let mut r = Reg { n: 0 }
    let mut k: i64 = 1
    r.touch(&k)
    k = 2
    print(k)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- emprunt en deux phases, variable de motif jamais utilisée -----

#[test]
fn argument_qui_lit_le_receveur_est_accepte_emprunt_en_deux_phases() {
    // `c.put(c.size())` : l'argument lit `c` avant que l'emprunt mutable
    // du receveur ne soit pris
    let errors = check_typed(
        r#"
struct Counter {
    n: i64,
}

impl Counter {
    fn size(&self) -> i64 {
        return self.n
    }

    fn put(&mut self, k: i64) {
        self.n += k
    }
}

fn main() {
    let mut c = Counter { n: 1 }
    c.put(c.size())
    c.put(c.size() + c.size())
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn argument_qui_retient_une_reference_mutable_du_receveur_reste_refuse() {
    // garde-fou : `c.find(1)` rend une `&mut` vivante vers `c` ; la passer à
    // une méthode `&mut self` de `c` est un double emprunt mutable
    let errors = check_typed(
        r#"
struct Cell {
    n: i64,
}

impl Cell {
    fn find(&mut self, k: i64) -> Option<&mut i64> {
        return Some(&mut self.n)
    }

    fn merge(&mut self, other: Option<&mut i64>) {
        self.n += 1
    }
}

fn main() {
    let mut c = Cell { n: 0 }
    c.merge(c.find(1))
}
"#,
    );
    assert!(errors.iter().any(|e| e.contains("emprunté")), "{errors:?}");
}

#[test]
fn variable_de_motif_jamais_utilisee_ne_retient_pas_l_emprunt() {
    let errors = check_cell(
        r#"
fn main() {
    let mut c = Cell { n: 0 }
    match c.find(1) {
        Some(unused) => { c.put(5) },
        None => { },
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn resultat_scalaire_d_une_methode_libere_le_receveur_a_la_fin_de_l_appel() {
    // `print(a, b)` : les deux appels `&mut self` successifs ne se bloquent pas
    let errors = check_typed(
        r#"
struct Queue {
    n: i64,
}

impl Queue {
    fn take(&mut self) -> i64 {
        self.n -= 1
        return self.n
    }
}

fn main() {
    let mut q = Queue { n: 10 }
    let total = q.take() + q.take()
    print(q.take(), q.take())
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ----- V2.5 : appels par pointeur de fonction -----

#[test]
fn resultat_d_un_appel_indirect_derive_de_ses_arguments() {
    // `return f(v)` dans une fonction générique : l'origine vient de `v`
    let errors = check_typed(
        r#"
fn apply<T, U>(v: T, f: fn(T) -> U) -> U {
    return f(v)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn appel_indirect_ne_peut_pas_faire_echapper_un_local() {
    // `f` peut rendre sa référence d'entrée : `&local` ne sort pas de la fonction
    let errors = check_typed(
        r#"
fn pass<'a>(r: &'a i64) -> &'a i64 {
    return r
}

fn leak<'a>(f: fn(&i64) -> &i64, x: &'a i64) -> &'a i64 {
    let local: i64 = 1
    return f(&local)
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("la référence retournée ne provient pas")),
        "{errors:?}"
    );
}

#[test]
fn pointeur_de_fonction_est_copiable() {
    let errors = check_typed(
        r#"
fn double(x: i64) -> i64 {
    return x * 2
}

fn main() {
    let f: fn(i64) -> i64 = double
    let g = f
    let a = f(1)
    let b = g(2)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ---------------------------------------------------------------------------
// Motifs empruntés : `match` sur `&E` / `&mut E` lie des références vers les
// champs ; le sujet reste emprunté tant qu'une liaison est vivante.
// ---------------------------------------------------------------------------

#[test]
fn motif_emprunte_accepte_lecture_puis_modification_apres_le_match() {
    let errors = check_typed(
        r#"
fn main() -> i32 {
    let mut o: Option<i64> = Some(1)
    match &o {
        Some(v) => { print(*v) }
        None => {}
    }
    o = None
    match &mut o {
        Some(v) => { *v = 5 }
        None => { o = Some(9) }
    }
    return 0
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn motif_emprunte_mutable_interdit_d_affecter_le_sujet() {
    let errors = check_typed(
        r#"
fn main() -> i32 {
    let mut o: Option<i64> = Some(1)
    match &mut o {
        Some(v) => {
            o = None
            *v = 2
        }
        None => {}
    }
    return 0
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("affectation de 'o' pendant qu'il est emprunté")),
        "{errors:?}"
    );
}

#[test]
fn motif_emprunte_partage_interdit_d_affecter_le_sujet() {
    let errors = check_typed(
        r#"
fn main() -> i32 {
    let mut o: Option<i64> = Some(1)
    match &o {
        Some(v) => {
            o = None
            print(*v)
        }
        None => {}
    }
    return 0
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("affectation de 'o' pendant qu'il est emprunté")),
        "{errors:?}"
    );
}

#[test]
fn motif_emprunte_partage_interdit_d_ecrire_a_travers_la_liaison() {
    let errors = check_typed(
        r#"
fn main() -> i32 {
    let o: Option<i64> = Some(1)
    match &o {
        Some(v) => { *v = 3 }
        None => {}
    }
    return 0
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("affectation à travers une référence non mutable")),
        "{errors:?}"
    );
}

#[test]
fn motif_emprunte_ne_laisse_pas_fuir_une_reference_vers_une_locale() {
    let errors = check_typed(
        r#"
fn f() -> &i64 {
    let o: Option<i64> = Some(1)
    match &o {
        Some(v) => { return v }
        None => {}
    }
    panic("x")
}
"#,
    );
    assert!(!errors.is_empty(), "{errors:?}");
}

#[test]
fn comparer_deux_string_ne_les_deplace_pas() {
    let errs = check(
        r#"
fn main() {
    let a: string = String.from("a")
    let b: string = String.from("b")
    let same = a == b
    let before = a < b
    print(a, b, same, before)
}
"#,
    );
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn vue_str_d_une_string_la_garde_empruntee() {
    let errs = check(
        r#"
fn take(s: string) {
}

fn main() {
    let s: string = String.from("a")
    let v: &str = &s
    take(s)
    print(v)
}
"#,
    );
    assert!(
        errs.iter().any(|e| e.contains("emprunt")),
        "déplacer `s` pendant que la vue vit doit être refusé : {errs:?}"
    );
}

#[test]
fn garde_de_match_ne_peut_pas_deplacer() {
    let errs = check_typed(
        r#"
fn consume(s: string) -> bool {
    return true
}

fn f(o: Option<string>) {
    match o {
        Some(s) if consume(s) => print(1)
        _ => print(0)
    }
}
"#,
    );
    assert!(
        errs.iter()
            .any(|e| e.contains("la garde d'un bras ne peut pas déplacer 's'")),
        "{errs:?}"
    );
}

#[test]
fn garde_qui_lit_puis_corps_qui_deplace_est_accepte() {
    let errs = check_typed(
        r#"
fn consume(s: string) -> bool {
    return true
}

fn f(o: Option<string>) {
    match o {
        Some(s) if s == "x" => {
            consume(s)
        }
        Some(s) => print(s)
        None => print(0)
    }
}
"#,
    );
    assert!(errs.is_empty(), "{errs:?}");
}

// §23.9 — réemprunt implicite d'un `&mut` passé en argument

const ACC: &str = r#"
struct Acc {
    n: i64
}

fn add(a: &mut Acc, k: i64) {
    a.n = a.n + k
}

fn both(a: &mut Acc, b: &mut Acc) {
    a.n = b.n
}

fn pass<'a>(a: &'a mut Acc) -> &'a mut Acc {
    return a
}
"#;

#[test]
fn reference_mutable_passee_en_argument_est_reempruntee() {
    let errs = check_typed(&format!(
        "{ACC}
fn f(a: &mut Acc) {{
    add(a, 1)
    add(a, 2)
    a.n = a.n + 1
}}
"
    ));
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn reemprunt_dans_les_bras_d_un_match() {
    let errs = check_typed(&format!(
        "{ACC}
fn f(a: &mut Acc, o: &Option<i64>) {{
    match o {{
        Some(v) => {{
            add(a, *v)
            add(a, 1)
        }}
        None => add(a, 0)
    }}
    add(a, 5)
}}
"
    ));
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn meme_reference_mutable_passee_deux_fois_reste_refusee() {
    let errs = check_typed(&format!(
        "{ACC}
fn f(a: &mut Acc) {{
    both(a, a)
}}
"
    ));
    assert!(
        errs.iter()
            .any(|e| e.contains("utilisation de 'a' après son déplacement")),
        "{errs:?}"
    );
}

#[test]
fn reference_mutable_rendue_par_l_appel_reste_un_deplacement() {
    let errs = check_typed(&format!(
        "{ACC}
fn f(a: &mut Acc) {{
    let r = pass(a)
    add(a, 1)
    r.n = 2
}}
"
    ));
    assert!(
        errs.iter()
            .any(|e| e.contains("utilisation de 'a' après son déplacement")),
        "{errs:?}"
    );
}

#[test]
fn deplacement_dans_une_branche_qui_quitte_la_fonction_est_accepte() {
    // la branche `if` sort toujours de la fonction : après le `if`, `s`
    // n'a pas été déplacé sur le chemin qui continue
    let errors = check(
        r#"
fn make() -> string { return "" }
fn consume(s: string) {}
fn f(c: bool) -> i32 {
    let s = make()
    if c {
        consume(s)
        return 1
    }
    consume(s)
    return 0
}
fn g(c: i32) {
    let s = make()
    match c {
        0 => {
            consume(s)
            panic("zéro")
        }
        _ => {}
    }
    consume(s)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deplacement_dans_une_branche_qui_continue_reste_une_erreur() {
    let errors = check(
        r#"
fn make() -> string { return "" }
fn consume(s: string) {}
fn f(c: bool) {
    let s = make()
    while c {
        if c {
            consume(s)
            break
        }
    }
    consume(s)
}
fn g(c: bool) {
    let s = make()
    if c {
        consume(s)
    }
    consume(s)
}
"#,
    );
    assert_eq!(errors.len(), 2, "{errors:?}");
}

// ----- itérateurs génériques (nova.md §23.47) -----

const SOURCE_GENERIQUE: &str = r#"
interface Source<T> {
    fn next(&mut self) -> Option<T>
}

struct Tour<I, A> {
    inner: I,
    compte: usize,
}
"#;

#[test]
fn sortie_generique_par_valeur_ne_retient_pas_le_receveur() {
    // `self.inner.next()` rend `Option<A>` : `x` ne tient pas `self` emprunté,
    // le corps du bras peut lire et écrire `self.compte`
    let source = format!(
        "{SOURCE_GENERIQUE}{}",
        r#"
impl<I: Source<A>, A> Tour<I, A> {
    fn avancer(&mut self) -> Option<A> {
        match self.inner.next() {
            Some(x) => {
                let n: usize = self.compte
                self.compte = n + 1
                return Some(x)
            },
            None => { return None },
        }
        return None
    }
}
"#
    );
    let errors = check_typed(&source);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn deux_appels_successifs_a_travers_une_borne_sont_acceptes() {
    // le premier résultat reste vivant pendant le second appel : l'emprunt de
    // `self.gauche` ne l'accompagne pas
    let errors = check_typed(
        r#"
interface Source<T> {
    fn next(&mut self) -> Option<T>
}

struct Couple<I, J, A, B> {
    gauche: I,
    droite: J,
}

impl<I: Source<A>, J: Source<B>, A, B> Couple<I, J, A, B> {
    fn deux(&mut self) -> Option<A> {
        match self.gauche.next() {
            Some(a) => {
                match self.droite.next() {
                    Some(_) => { return Some(a) },
                    None => { return None },
                }
            },
            None => { return None },
        }
        return None
    }
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn sortie_structuree_garde_l_emprunt_du_receveur() {
    // `iter()` rend un type nommé qui garde un `&Vec<T>` : le vecteur reste
    // emprunté tant que l'itérateur vit
    let errors = check_typed(
        r#"
struct Vue<T> {
    items: &Vec<T>,
}

struct Vec<T> {
    ptr: *mut T,
    len: usize,
}

impl<T> Vec<T> {
    fn vue(&self) -> Vue<T> {
        return Vue { items: self }
    }

    fn ajouter(&mut self, v: T) {}
}

fn f(v: Vec<i64>) {
    let mut v = v
    let vue = v.vue()
    v.ajouter(1)
    let reste = vue
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("emprunté")),
        "emprunt attendu : {errors:?}"
    );
}

#[test]
fn champ_receveur_sans_reference_ne_retient_pas_l_argument() {
    // `p` est une référence, mais le champ receveur `vus: Tas<string>` ne
    // peut contenir aucune référence : `String.from(&nom)` n'emprunte plus
    // `nom` une fois l'appel fini, et `nom` peut être déplacé ensuite
    let errors = check_typed(
        r#"
struct Tas<T> {
    ptr: *mut T,
    len: usize,
}

impl<T> Tas<T> {
    fn ajouter(&mut self, v: T) {
        unsafe {
            mem.write(self.ptr, self.len, v)
        }
    }
}

struct Registre {
    vus: Tas<string>,
    noms: Tas<string>,
}

fn enregistrer(p: &mut Registre, nom: string) {
    p.vus.ajouter(String.from(&nom))
    p.noms.ajouter(nom)
}
"#,
    );
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn reference_vers_un_self_par_valeur_generique_est_refusee() {
    // `self` passé par valeur est détruit au retour : `&self.x` pointerait dans
    // une pile morte, même quand `T` pourrait porter des références (§22.8)
    let errors = check_typed(
        r#"
struct W<T> {
    x: T,
}

impl<T> W<T> {
    fn mauvais(self) -> &T {
        return &self.x
    }
}
"#,
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("ne provient pas d'une durée de vie liée à la signature")),
        "attendu : référence retournée refusée, obtenu {errors:?}"
    );
}

#[test]
fn reference_a_travers_un_champ_reference_d_un_self_par_valeur_reste_acceptee() {
    // `h.r` est une référence : `&h.r.n` emprunte son référent (durée `'a`),
    // pas le stockage de `h`
    let errors = check_typed(
        r#"
struct Cible {
    n: i64,
}

struct Porteur<'a> {
    r: &'a Cible,
}

fn lire<'a>(h: Porteur<'a>) -> &'a i64 {
    return &h.r.n
}
"#,
    );
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

// ---------------------------------------------------------------------------
// Emprunts par champ : deux chemins disjoints d'une même liaison ne se gênent
// pas, un chemin et son préfixe si.
// ---------------------------------------------------------------------------

const PAIRE: &str = r#"
struct Dedans {
    n: i64,
    m: i64,
}

struct Pilote {
    total: i64,
}

impl Pilote {
    fn ajoute(&mut self, k: i64) {
        self.total = self.total + k
    }

    fn lit(&self) -> i64 {
        return self.total
    }
}

struct Paire {
    a: Dedans,
    b: Dedans,
    c: Pilote,
    d: Pilote,
    t: [i64; 4],
}
"#;

fn avec_paire(corps: &str) -> String {
    format!("{PAIRE}\n{corps}\n")
}

#[test]
fn deux_champs_peuvent_etre_empruntes_mutablement_ensemble() {
    let errors = check_typed(&avec_paire(
        r#"
fn f() -> i64 {
    let mut p = Paire { a: Dedans { n: 1, m: 2 }, b: Dedans { n: 3, m: 4 }, c: Pilote { total: 0 }, d: Pilote { total: 0 }, t: [0, 0, 0, 0] }
    let x = &mut p.a
    let y = &mut p.b
    x.n = 10
    y.n = 20
    return p.a.n + p.b.n
}
"#,
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn deux_champs_d_un_champ_peuvent_etre_empruntes_ensemble() {
    let errors = check_typed(&avec_paire(
        r#"
fn f(p: &mut Paire) -> i64 {
    let x = &mut p.a.n
    let y = &mut p.a.m
    let z = &mut p.b
    *x = 1
    *y = 2
    z.n = 3
    return p.b.n
}
"#,
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn lire_ou_ecrire_un_champ_pendant_l_emprunt_mutable_d_un_autre() {
    let errors = check_typed(&avec_paire(
        r#"
fn f() -> i64 {
    let mut p = Paire { a: Dedans { n: 1, m: 2 }, b: Dedans { n: 3, m: 4 }, c: Pilote { total: 0 }, d: Pilote { total: 0 }, t: [0, 0, 0, 0] }
    let r = &mut p.a
    let lu = p.b.n
    p.b.m = 9
    r.n = lu
    return p.b.m
}
"#,
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn methodes_de_champs_distincts_pendant_un_emprunt_de_champ() {
    let errors = check_typed(&avec_paire(
        r#"
fn f() -> i64 {
    let mut p = Paire { a: Dedans { n: 1, m: 2 }, b: Dedans { n: 3, m: 4 }, c: Pilote { total: 0 }, d: Pilote { total: 0 }, t: [0, 0, 0, 0] }
    let r = &mut p.c
    p.d.ajoute(4)
    r.ajoute(5)
    return p.d.lit() + r.lit()
}
"#,
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn deux_emprunts_de_champs_dans_les_arguments_d_un_meme_appel() {
    let errors = check_typed(&avec_paire(
        r#"
fn somme(x: &mut Dedans, y: &mut Dedans) -> i64 {
    x.n = y.n + 1
    return x.n
}

fn f(p: &mut Paire) -> i64 {
    return somme(&mut p.a, &mut p.b)
}
"#,
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn un_emprunt_partage_n_empeche_pas_l_ecriture_d_un_autre_champ() {
    let errors = check_typed(&avec_paire(
        r#"
fn f(p: &mut Paire) -> i64 {
    let r = &p.a
    p.b.n = 7
    p.d.ajoute(1)
    return r.n + p.b.n
}
"#,
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

fn refuse(corps: &str, attendu: &str) {
    for errors in [check(&avec_paire(corps)), check_typed(&avec_paire(corps))] {
        assert!(
            errors.iter().any(|e| e.contains(attendu)),
            "attendu « {attendu} », obtenu {errors:?}"
        );
    }
}

fn refuse_type(corps: &str, attendu: &str) {
    let errors = check_typed(&avec_paire(corps));
    assert!(
        errors.iter().any(|e| e.contains(attendu)),
        "attendu « {attendu} », obtenu {errors:?}"
    );
}

const PAIRE_LOCALE: &str = "let mut p = Paire { a: Dedans { n: 1, m: 2 }, b: Dedans { n: 3, m: 4 }, c: Pilote { total: 0 }, d: Pilote { total: 0 }, t: [0, 0, 0, 0] }";

#[test]
fn le_meme_champ_ne_s_emprunte_pas_deux_fois_mutablement() {
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a\n    let y = &mut p.a\n    x.n = 1\n    y.n = 2\n    return 0\n}}"
        ),
        "'p' est déjà emprunté",
    );
}

#[test]
fn un_champ_emprunte_mutablement_ne_se_lit_pas_par_emprunt_partage() {
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a\n    let y = &p.a\n    x.n = 5\n    return y.n\n}}"
        ),
        "emprunt partagé de 'p' pendant un emprunt mutable",
    );
}

#[test]
fn la_liaison_entiere_recouvre_ses_champs() {
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a\n    let y = &p\n    x.n = 5\n    return y.b.n\n}}"
        ),
        "emprunt partagé de 'p' pendant un emprunt mutable",
    );
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let y = &p\n    let x = &mut p.a\n    x.n = 5\n    return y.b.n\n}}"
        ),
        "'p' est déjà emprunté",
    );
}

#[test]
fn un_champ_et_son_sous_champ_se_recouvrent() {
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a.n\n    let y = &mut p.a\n    *x = 5\n    y.m = 1\n    return 0\n}}"
        ),
        "'p' est déjà emprunté",
    );
}

#[test]
fn ecrire_un_champ_emprunte_est_refuse_meme_par_son_sous_champ() {
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a\n    p.a.n = 9\n    x.m = 5\n    return 0\n}}"
        ),
        "affectation de 'p' pendant qu'il est emprunté",
    );
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a.n\n    p.a = Dedans {{ n: 0, m: 0 }}\n    *x = 5\n    return 0\n}}"
        ),
        "affectation de 'p' pendant qu'il est emprunté",
    );
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.a\n    p = Paire {{ a: Dedans {{ n: 0, m: 0 }}, b: Dedans {{ n: 0, m: 0 }}, c: Pilote {{ total: 0 }}, d: Pilote {{ total: 0 }}, t: [0, 0, 0, 0] }}\n    x.n = 5\n    return 0\n}}"
        ),
        "affectation de 'p' pendant qu'il est emprunté",
    );
}

#[test]
fn une_methode_du_champ_emprunte_est_refusee() {
    refuse_type(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let r = &mut p.c\n    p.c.ajoute(4)\n    r.ajoute(5)\n    return 0\n}}"
        ),
        "'p' est déjà emprunté pour l'appel de 'ajoute'",
    );
}

#[test]
fn un_indice_emprunte_tout_le_tableau() {
    // `p.t[0]` et `p.t[1]` sont deux emplacements du même tableau : le chemin
    // s'arrête au tableau, ils se recouvrent
    refuse(
        &format!(
            "fn f() -> i64 {{\n    {PAIRE_LOCALE}\n    let x = &mut p.t[0]\n    let y = &p.t[1]\n    *x = 5\n    return *y\n}}"
        ),
        "emprunt partagé de 'p' pendant un emprunt mutable",
    );
}

#[test]
fn emprunt_mutable_d_un_champ_a_travers_une_reference_partagee_est_refuse() {
    let errors = check_typed(&avec_paire(
        r#"
fn f(p: &Paire) -> i64 {
    let x = &mut p.a
    x.n = 1
    return 0
}
"#,
    ));
    assert!(
        errors.iter().any(|e| e.contains("n'est pas déclaré 'mut'")),
        "attendu : emprunt mutable refusé, obtenu {errors:?}"
    );
}

#[test]
fn emprunt_mutable_de_la_reference_elle_meme_exige_mut() {
    // `&mut p` (la liaison, pas son référent) demande `let mut p`
    let errors = check_typed(&avec_paire(
        r#"
fn f(p: &mut Paire) -> i64 {
    let x = &mut p
    return 0
}
"#,
    ));
    assert!(
        errors.iter().any(|e| e.contains("n'est pas déclaré 'mut'")),
        "attendu : emprunt mutable refusé, obtenu {errors:?}"
    );
}

// ---------------------------------------------------------------------------
// Emprunts écrits comme arguments : relâchés à la fin de l'appel
// ---------------------------------------------------------------------------

const APPELS: &str = r#"
struct Cellule {
    n: i64,
}

struct Couple {
    a: Cellule,
    b: Cellule,
}

fn cumule(p: &mut Couple) -> i64 {
    p.a.n = p.a.n + 1
    return p.a.n + p.b.n
}

fn lit(p: &Couple) -> i64 {
    return p.a.n
}

fn deux(x: &mut Couple, y: &Couple) -> i64 {
    return x.a.n + y.a.n
}

fn garde<'a>(p: &'a mut Couple) -> &'a mut Cellule {
    return &mut p.a
}
"#;

fn avec_appels(corps: &str) -> String {
    format!("{APPELS}\n{corps}\n")
}

fn accepte_type(corps: &str) {
    let errors = check_typed(&avec_appels(corps));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

fn refuse_appels(corps: &str, attendu: &str) {
    let errors = check_typed(&avec_appels(corps));
    assert!(
        errors.iter().any(|e| e.contains(attendu)),
        "attendu « {attendu} », obtenu {errors:?}"
    );
}

const COUPLE_LOCAL: &str = "let mut p = Couple { a: Cellule { n: 1 }, b: Cellule { n: 2 } }";

#[test]
fn l_emprunt_d_un_argument_est_relache_a_la_fin_d_un_appel_scalaire() {
    // `p` est relu dans le même statement, après l'appel
    accepte_type(&format!(
        "fn f() -> i64 {{\n    {COUPLE_LOCAL}\n    print(cumule(&mut p), p.b.n)\n    return 0\n}}"
    ));
}

#[test]
fn deux_appels_scalaires_se_suivent_dans_une_meme_expression() {
    accepte_type(&format!(
        "fn f() -> i64 {{\n    {COUPLE_LOCAL}\n    let x = cumule(&mut p) + lit(&p)\n    let y = lit(&p) + cumule(&mut p)\n    return x + y\n}}"
    ));
}

#[test]
fn une_methode_a_resultat_scalaire_libere_aussi_ses_arguments() {
    accepte_type(&format!(
        r#"
impl Couple {{
    fn somme(&self, autre: &Couple) -> i64 {{
        return self.a.n + autre.a.n
    }}
}}

fn f() -> i64 {{
    {COUPLE_LOCAL}
    let mut q = Couple {{ a: Cellule {{ n: 5 }}, b: Cellule {{ n: 6 }} }}
    return q.somme(&p) + cumule(&mut p) + q.somme(&p)
}}"#
    ));
}

#[test]
fn les_deux_arguments_restent_emprunts_pendant_l_appel() {
    refuse_appels(
        &format!("fn f() -> i64 {{\n    {COUPLE_LOCAL}\n    return deux(&mut p, &p)\n}}"),
        "emprunt partagé de 'p' pendant un emprunt mutable",
    );
}

#[test]
fn deux_emprunts_mutables_du_meme_objet_dans_un_appel_restent_refuses() {
    refuse_appels(
        &format!(
            "fn f() -> i64 {{\n    {COUPLE_LOCAL}\n    return cumule(&mut p) + deux(&mut p, &mut p)\n}}"
        ),
        "'p' est déjà emprunté",
    );
}

#[test]
fn un_resultat_qui_porte_une_reference_garde_l_emprunt_de_l_argument() {
    // `garde` rend `&mut Cellule` : l'emprunt de `p` vit tant que `r`
    refuse_appels(
        &format!(
            "fn f() -> i64 {{\n    {COUPLE_LOCAL}\n    let r = garde(&mut p)\n    let k = lit(&p)\n    r.n = 3\n    return k\n}}"
        ),
        "emprunt partagé de 'p' pendant un emprunt mutable",
    );
}

#[test]
fn un_argument_range_dans_le_receveur_garde_son_emprunt() {
    // `bag.put(&a)` range la référence : `a` reste emprunté tant que `bag` vit
    let errors = check_generic_bag(
        r#"
fn main() {
    let mut a: i64 = 1
    let b: i64 = 2
    let mut bag = Bag { first: &b, count: 0 }
    bag.put(&a)
    a = 5
    print(bag.count)
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("'a'")),
        "attendu un refus sur 'a', obtenu {errors:?}"
    );
}

// `&mut c` dans une expression booléenne : chaque appel rend un `bool`, son
// emprunt ne dure pas au-delà de l'appel

const COMPTE: &str = r#"
struct Compte {
    n: i64,
}

fn essaie(c: &mut Compte, k: i64) -> bool {
    c.n = c.n + k
    return c.n > 2
}
"#;

#[test]
fn les_operandes_d_un_ou_ou_d_un_et_peuvent_emprunter_le_meme_objet() {
    let errors = check_typed(&format!(
        "{COMPTE}\nfn f() -> i64 {{\n    let mut c = Compte {{ n: 0 }}\n    if essaie(&mut c, 1) || essaie(&mut c, 2) || essaie(&mut c, 3) {{\n        print(c.n)\n    }}\n    let ok = essaie(&mut c, 4) && essaie(&mut c, 5)\n    print(ok)\n    return c.n\n}}"
    ));
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

// ---------------------------------------------------------------------------
// Réaffecter une référence pendant que son référent est emprunté
// ---------------------------------------------------------------------------

const NOEUD: &str = r#"
struct Noeud {
    val: i64,
    fin: bool,
}

impl Noeud {
    fn choisit<'a>(&'a self, autre: &'a Noeud) -> Option<&'a Noeud> {
        if self.fin {
            return None
        }
        return Some(autre)
    }

    fn lit<'a>(&'a self) -> &'a i64 {
        return &self.val
    }

    fn avance<'a>(&'a mut self) -> &'a mut Noeud {
        return self
    }
}
"#;

fn verifie_noeud(corps: &str) -> Vec<String> {
    check_typed(&format!("{NOEUD}\n{corps}\n"))
}

#[test]
fn une_reference_se_reaffecte_a_un_noeud_issu_d_un_appel_sur_elle() {
    // `node = next` : `next` vient de `node.choisit(b)`, qui emprunte `*node`
    let errors = verifie_noeud(
        r#"
fn parcours(a: &Noeud, b: &Noeud) -> i64 {
    let mut node = a
    let mut total: i64 = 0
    while true {
        total += node.val
        match node.choisit(b) {
            Some(next) => { node = next },
            None => { break },
        }
    }
    return total
}
"#,
    );
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn une_reference_reaffectee_laisse_vivre_ce_que_l_ancien_referent_a_prete() {
    let errors = verifie_noeud(
        r#"
fn f(a: &Noeud, b: &Noeud) -> i64 {
    let mut cur = a
    let r = cur.lit()
    cur = b
    return *r + cur.val
}
"#,
    );
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

#[test]
fn un_curseur_mutable_avance_en_se_reaffectant() {
    let errors = verifie_noeud(
        r#"
fn f(a: &mut Noeud) -> i64 {
    let mut cur = a
    let mut i: i64 = 0
    while i < 3 {
        cur = cur.avance()
        cur.val = cur.val + 1
        i += 1
    }
    return cur.val
}
"#,
    );
    assert!(errors.is_empty(), "inattendu : {errors:?}");
}

fn refuse_noeud(corps: &str, attendu: &str) {
    let errors = verifie_noeud(corps);
    assert!(
        errors.iter().any(|e| e.contains(attendu)),
        "attendu « {attendu} », obtenu {errors:?}"
    );
}

#[test]
fn ecrire_a_travers_la_reference_pendant_un_emprunt_du_referent_reste_refuse() {
    refuse_noeud(
        r#"
fn f(p: &mut Noeud) -> i64 {
    let r = p.lit()
    *p = Noeud { val: 9, fin: true }
    return *r
}
"#,
        "affectation de 'p' pendant qu'il est emprunté",
    );
}

#[test]
fn ecrire_un_champ_pendant_un_emprunt_du_referent_reste_refuse() {
    refuse_noeud(
        r#"
fn f(p: &mut Noeud) -> i64 {
    let r = p.lit()
    p.val = 5
    return *r
}
"#,
        "affectation de 'p' pendant qu'il est emprunté",
    );
}

#[test]
fn reaffecter_une_reference_dont_la_liaison_est_empruntee_reste_refuse() {
    // `&cur` emprunte la liaison `cur` elle-même, pas son référent
    refuse_noeud(
        r#"
fn f(a: &Noeud, b: &Noeud) -> i64 {
    let mut cur = a
    let r = &cur
    cur = b
    return (*r).val
}
"#,
        "affectation de 'cur' pendant qu'il est emprunté",
    );
}

#[test]
fn reaffecter_une_valeur_non_reference_empruntee_reste_refuse() {
    refuse_noeud(
        r#"
fn f() -> i64 {
    let mut n = Noeud { val: 1, fin: false }
    let r = n.lit()
    n = Noeud { val: 2, fin: false }
    return *r
}
"#,
        "affectation de 'n' pendant qu'il est emprunté",
    );
}
