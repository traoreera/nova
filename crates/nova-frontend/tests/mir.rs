use nova_frontend::hir;
use nova_frontend::mir::{self, MirStatement, Terminator};
use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;

fn lower_fn(source: &str, name: &str) -> mir::MirFunction {
    let file = SourceFile::new("test.nx", source.to_string());
    let output = parse(&file);
    assert!(
        output.diagnostics.is_empty(),
        "erreurs de syntaxe : {:?}",
        output.diagnostics
    );
    let hir = hir::lower(&output.file);
    let (program, _) = resolve::collect(&output.file);
    let (_, env) = nova_frontend::types::check_typed(&output.file, &program);
    let module = mir::lower(&hir, &env, &program);
    module
        .functions
        .into_iter()
        .find(|f| f.name == name)
        .expect("fonction introuvable")
}

fn drops_of(block: &mir::BasicBlock) -> Vec<String> {
    block
        .statements
        .iter()
        .filter_map(|s| match s {
            MirStatement::Drop { name } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn return_explicite_detruit_avant_sortie() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn f() -> string {
    let s = make()
    let t = make()
    return s
}
"#,
        "f",
    );
    // `s` est déplacé par le return (pas de Drop) ; `t` est détruit
    // dans le bloc de sortie avant le Return
    let ret = f
        .blocks
        .iter()
        .find(|b| matches!(&b.terminator, Terminator::Return { value: Some(_) }))
        .expect("bloc return avec valeur");
    let drops = drops_of(ret);
    assert!(drops.contains(&"t".to_string()), "{drops:?}");
    assert!(!drops.contains(&"s".to_string()), "{drops:?}");
}

#[test]
fn scalaire_non_detruit() {
    let f = lower_fn(
        r#"
fn f() {
    let x = 1
    return
}
"#,
        "f",
    );
    for block in &f.blocks {
        assert!(drops_of(block).is_empty(), "{:?}", block.statements);
    }
}

#[test]
fn if_produit_branche_et_joint() {
    let f = lower_fn(
        r#"
fn f(c: bool) {
    if c {
        let a = g()
    } else {
        let b = h()
    }
}
fn g() -> string { return "" }
fn h() -> string { return "" }
"#,
        "f",
    );
    let branches = f
        .blocks
        .iter()
        .filter(|b| matches!(b.terminator, Terminator::Branch { .. }))
        .count();
    assert_eq!(branches, 1);
    // le bloc then doit terminer par Goto vers un join commun
    let gotos = f
        .blocks
        .iter()
        .filter(|b| matches!(b.terminator, Terminator::Goto(_)))
        .count();
    assert!(
        gotos >= 3,
        "{:?}",
        f.blocks.iter().map(|b| &b.terminator).collect::<Vec<_>>()
    );
}

#[test]
fn while_boucle_arriere() {
    let f = lower_fn(
        r#"
fn f(c: bool) {
    while c {
        let s = make()
    }
}
fn make() -> string { return "" }
"#,
        "f",
    );
    // le corps doit sauter vers l'en-tête (back-edge)
    let has_back_edge = f.blocks.iter().any(|b| {
        matches!(b.terminator, Terminator::Goto(t) if f.blocks.iter().enumerate().any(|(i, _)| {
            // le goto doit cibler le bloc d'en-tête qui contient le Branch
            f.blocks[t].terminator_is_branch() && i < t
        }))
    });
    assert!(
        has_back_edge,
        "{:?}",
        f.blocks.iter().map(|b| &b.terminator).collect::<Vec<_>>()
    );
    // 's' détruit en fin de corps
    assert!(f
        .blocks
        .iter()
        .any(|b| drops_of(b).contains(&"s".to_string())));
}

#[test]
fn for_desucres_avec_increment_et_sorties() {
    let f = lower_fn(
        r#"
fn f() {
    for i in 0..10 {
        if i == 5 {
            break
        }
        if i == 3 {
            continue
        }
    }
}
"#,
        "f",
    );
    // au moins un Assign __i = __i + 1
    let has_increment = f.blocks.iter().any(|b| {
        b.statements
            .iter()
            .any(|s| matches!(s, MirStatement::Assign { .. }))
    });
    assert!(has_increment);
    // des Goto existent pour break/continue
    assert!(f
        .blocks
        .iter()
        .any(|b| matches!(b.terminator, Terminator::Goto(_))));
}

#[test]
fn match_produit_switch() {
    let f = lower_fn(
        r#"
enum Choice { First, Second(i64) }
fn f(c: Choice) {
    match c {
        Choice::First => {},
        Choice::Second(x) => { let y = x },
    }
}
"#,
        "f",
    );
    assert!(f
        .blocks
        .iter()
        .any(|b| matches!(b.terminator, Terminator::Switch { .. })));
}

#[test]
fn try_produit_dispatch_except() {
    let f = lower_fn(
        r#"
fn f() {
    try {
        let s = make()
        raise "boom"
    }
    except {
        let t = make()
    }
}
fn make() -> string { return "" }
"#,
        "f",
    );
    assert!(f
        .blocks
        .iter()
        .any(|b| matches!(b.terminator, Terminator::SwitchType { .. })));
    assert!(f
        .blocks
        .iter()
        .any(|b| matches!(b.terminator, Terminator::Raise { .. })));
}

#[test]
fn drops_imbrication_ordre_inverse() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn f() {
    let a = make()
    unsafe {
        let b = make()
    }
    return
}
"#,
        "f",
    );
    // dans le bloc du `return` : a détruit (b déjà détruit à la sortie
    // du bloc unsafe interne)
    let ret = f
        .blocks
        .iter()
        .find(|b| {
            matches!(b.terminator, Terminator::Return { .. })
                && drops_of(b).contains(&"a".to_string())
        })
        .expect("bloc return détruisant a");
    let drops = drops_of(ret);
    assert!(drops.contains(&"a".to_string()), "{drops:?}");
    // un bloc contient Drop b avant Drop a ? non : b meurt avant, dans son bloc
    assert!(f
        .blocks
        .iter()
        .any(|b| drops_of(b).contains(&"b".to_string())));
}

#[test]
fn break_traverse_portées_avec_drops() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn f() {
    let a = make()
    while true {
        let b = make()
        if true {
            break
        }
    }
    return
}
"#,
        "f",
    );
    // le break doit détruire b (portée if+while) puis sauter hors de boucle
    let break_block = f
        .blocks
        .iter()
        .find(|b| {
            matches!(b.terminator, Terminator::Goto(_)) && drops_of(b).contains(&"b".to_string())
        })
        .expect("bloc break avec drop b");
    assert!(!drops_of(break_block).contains(&"a".to_string()));
}

// petit helper pour le test while_back_edge
trait BranchCheck {
    fn terminator_is_branch(&self) -> bool;
}
impl BranchCheck for mir::BasicBlock {
    fn terminator_is_branch(&self) -> bool {
        matches!(self.terminator, Terminator::Branch { .. })
    }
}

#[test]
fn self_par_valeur_deplace_le_receiver() {
    // `a.consume()` avec `self` par valeur déplace `a` : aucun Drop{a}
    // ne doit être émis dans main (le drop a lieu dans consume).
    let f = lower_fn(
        r#"
struct Res { id: i64 }
impl Res {
    fn consume(self) -> i64 { return self.id }
}
fn main() -> i64 {
    let a = Res { id: 1i64 }
    return a.consume()
}
"#,
        "main",
    );
    let all_drops: Vec<String> = f.blocks.iter().flat_map(drops_of).collect();
    assert!(
        !all_drops.contains(&"a".to_string()),
        "Drop{{a}} émis alors que self par valeur le déplace : {all_drops:?}"
    );
}

#[test]
fn self_par_reference_ne_deplace_pas_le_receiver() {
    // `a.get()` avec `&self` : `a` reste vivant et est détruit en fin de scope.
    let f = lower_fn(
        r#"
struct Res { id: i64 }
impl Res {
    fn get(&self) -> i64 { return self.id }
}
fn main() -> i64 {
    let a = Res { id: 1i64 }
    return a.get()
}
"#,
        "main",
    );
    let all_drops: Vec<String> = f.blocks.iter().flat_map(drops_of).collect();
    assert!(
        all_drops.contains(&"a".to_string()),
        "Drop{{a}} manquant pour un receiver &self : {all_drops:?}"
    );
}

#[test]
fn deplacement_conditionnel_pose_un_drop_flag() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn eat(s: string) { }
fn f(c: bool) {
    let s = make()
    let t = make()
    if c {
        eat(s)
    }
}
"#,
        "f",
    );
    // `s` n'est déplacée que sur un chemin : flag ; `t` jamais : pas de flag
    assert_eq!(f.drop_flags, vec!["s".to_string()]);
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    assert!(all.iter().any(|s| matches!(
        s,
        MirStatement::SetDropFlag { name, value: false } if name == "s"
    )));
    assert!(all
        .iter()
        .any(|s| matches!(s, MirStatement::Drop { name } if name == "s")));
}

#[test]
fn deplacement_inconditionnel_sans_drop_flag() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn eat(s: string) { }
fn f() {
    let s = make()
    eat(s)
}
"#,
        "f",
    );
    assert!(f.drop_flags.is_empty());
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    assert!(!all
        .iter()
        .any(|s| matches!(s, MirStatement::SetDropFlag { .. })));
    assert!(!all
        .iter()
        .any(|s| matches!(s, MirStatement::Drop { name } if name == "s")));
}

#[test]
fn motif_emprunte_lie_par_adresse_sans_deplacer_le_sujet() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
enum E {
    Name(string),
    Empty,
}
fn f(e: &E) {
    match e {
        Name(s) => { }
        Empty => { }
    }
}
"#,
        "f",
    );
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    // le champ est lié par référence : ni extraction par valeur, ni sujet vidé,
    // ni destruction de la liaison (elle ne possède rien)
    assert!(all.iter().any(|s| matches!(
        s,
        MirStatement::LetVariantRef { name, field: 0, .. } if name == "s"
    )));
    assert!(!all.iter().any(|s| matches!(
        s,
        MirStatement::LetVariant { .. } | MirStatement::ForgetVariant { .. }
    )));
    assert!(!all
        .iter()
        .any(|s| matches!(s, MirStatement::Drop { name } if name == "s")));
}

#[test]
fn temporaire_passe_a_print_est_lie_puis_detruit() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn f() {
    print(make())
}
"#,
        "f",
    );
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    // `print` emprunte : la `string` temporaire est liée à une variable
    // cachée, détruite à la sortie de la portée
    let hidden = all
        .iter()
        .find_map(|s| match s {
            MirStatement::Let { name, .. } if name.starts_with("__nova_tmp") => Some(name.clone()),
            _ => None,
        })
        .expect("liaison cachée du temporaire");
    assert!(all
        .iter()
        .any(|s| matches!(s, MirStatement::Drop { name } if *name == hidden)));
}

#[test]
fn temporaire_scalaire_passe_a_print_n_est_pas_lie() {
    let f = lower_fn(
        r#"
fn n() -> i64 { return 1 }
fn f() {
    print(n())
}
"#,
        "f",
    );
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    assert!(!all
        .iter()
        .any(|s| matches!(s, MirStatement::Let { name, .. } if name.starts_with("__nova_tmp"))));
}

#[test]
fn longueur_d_une_chaine_ne_la_deplace_pas() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn f() -> usize {
    let s = make()
    let n: usize = mem.str_len(s)
    return n
}
"#,
        "f",
    );
    // `mem.str_len` lit la chaîne sans la consommer : elle reste à détruire
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    assert!(all
        .iter()
        .any(|s| matches!(s, MirStatement::Drop { name } if name == "s")));
}

#[test]
fn champ_d_un_temporaire_passe_a_print_lie_le_temporaire_entier() {
    let f = lower_fn(
        r#"
struct Pair {
    a: string,
    b: string,
}
fn make() -> Pair { return Pair { a: "", b: "" } }
fn f() {
    print(make().a)
}
"#,
        "f",
    );
    // la structure entière est liée puis détruite, pas seulement le champ lu
    let all: Vec<&MirStatement> = f.blocks.iter().flat_map(|b| &b.statements).collect();
    let hidden = all
        .iter()
        .find_map(|s| match s {
            MirStatement::Let { name, .. } if name.starts_with("__nova_tmp") => Some(name.clone()),
            _ => None,
        })
        .expect("liaison cachée du temporaire");
    assert!(all
        .iter()
        .any(|s| matches!(s, MirStatement::Drop { name } if *name == hidden)));
}

#[test]
fn valeur_du_return_calculee_avant_les_destructions() {
    let f = lower_fn(
        r#"
fn make() -> string { return "" }
fn len_of(s: &string) -> i64 { return 0 }
fn f() -> i64 {
    let s = make()
    return len_of(&s) + 1
}
"#,
        "f",
    );
    // `len_of(&s) + 1` lit `s` : la valeur est rangée (`LetReturn`) avant
    // le `Drop` de `s`, sinon elle lirait une chaîne libérée
    let ret = f
        .blocks
        .iter()
        .find(|b| matches!(&b.terminator, Terminator::Return { value: Some(_) }))
        .expect("bloc return avec valeur");
    let order: Vec<&str> = ret
        .statements
        .iter()
        .filter_map(|s| match s {
            MirStatement::LetReturn { .. } => Some("valeur"),
            MirStatement::Drop { name } if name == "s" => Some("drop"),
            _ => None,
        })
        .collect();
    assert_eq!(order, vec!["valeur", "drop"]);
}
