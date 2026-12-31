//! Collections ordonnées et ensembles (nova.md §23.38) : `HashSet`, `BTreeMap`/`BTreeSet` (AVL, équilibre vérifié), `BinaryHeap`, contre un modèle naïf.

mod support;

const ENSEMBLE_DE_HACHAGE: &str = r####"
use std::collections::hash_set::HashSet;
use std::collections::clone::Clone;
use std::collections::vec::Vec;

// ----- générateur pseudo-aléatoire à graine fixe (xorshift64) -----

struct Rng {
    state: u64,
}

fn rng_next(r: &mut Rng) -> u64 {
    let mut x: u64 = r.state
    x = x ^ (x << 13)
    x = x ^ (x >> 7)
    x = x ^ (x << 17)
    r.state = x
    return x
}

fn rng_below(r: &mut Rng, bound: i64) -> i64 {
    let x: u64 = rng_next(r)
    let b: u64 = try_as<u64>(bound).unwrap()
    return try_as<i64>(x % b).unwrap()
}

fn to_i64(n: usize) -> i64 {
    return try_as<i64>(n).unwrap()
}

// Ensemble des entiers de `lo` à `hi` (exclu) multiples de `step`.
fn multiples(lo: i64, hi: i64, step: i64) -> HashSet<i64> {
    let mut s: HashSet<i64> = HashSet::new()
    let mut i: i64 = lo
    while i < hi {
        if i % step == 0 {
            s.insert(i)
        }
        i += 1
    }
    return s
}

// Les éléments, triés.
fn sorted(s: &HashSet<i64>) -> Vec<i64> {
    let mut v: Vec<i64> = s.to_vec()
    v.sort()
    return v
}

// Le vecteur contient exactement `expected`, dans l'ordre.
fn is_exactly(v: &Vec<i64>, expected: &Vec<i64>) -> bool {
    if v.len() != expected.len() {
        return false
    }
    let mut i: usize = 0
    while i < v.len() {
        if *v.get(i) != *expected.get(i) {
            return false
        }
        i += 1
    }
    return true
}

struct Point {
    x: i64,
    y: i64,
}

impl Clone for Point {
    fn clone(&self) -> Point {
        return Point { x: self.x, y: self.y }
    }
}

enum Couleur {
    Rouge,
    Vert,
    Bleu(i64),
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== ensemble vide =====
    let mut e: HashSet<i64> = HashSet::new()
    let seven: i64 = 7
    check(&mut failures, e.len() == 0 && e.is_empty(), "vide : len / is_empty")
    check(&mut failures, !e.contains(&seven), "vide : contains faux")
    check(&mut failures, !e.remove(&seven), "vide : remove faux")
    check(&mut failures, e.slots() == 0, "vide : aucune case")
    let e2: HashSet<i64> = HashSet::new()
    check(&mut failures, e.is_subset(&e2) && e.is_superset(&e2) && e.is_disjoint(&e2), "vide : relations entre vides")
    check(&mut failures, e.union(&e2).len() == 0 && e.intersection(&e2).len() == 0 && e.difference(&e2).len() == 0, "vide : opérations entre vides")
    check(&mut failures, e.to_vec().len() == 0, "vide : to_vec")
    e.clear()
    check(&mut failures, e.len() == 0, "vide : clear")

    // ===== capacité initiale =====
    let mut roomy: HashSet<i64> = HashSet::with_capacity(1000)
    check(&mut failures, roomy.len() == 0 && roomy.insert(1) && roomy.contains(&1), "with_capacity : ensemble utilisable")
    let mut zero_cap: HashSet<i64> = HashSet::with_capacity(0)
    check(&mut failures, zero_cap.insert(2) && zero_cap.len() == 1, "with_capacity(0) : utilisable")

    // ===== doublons, absents =====
    let mut s: HashSet<i64> = HashSet::new()
    check(&mut failures, s.insert(5), "insert neuf rend true")
    check(&mut failures, !s.insert(5), "insert doublon rend false")
    check(&mut failures, s.len() == 1, "doublon ne change pas len")
    check(&mut failures, s.contains(&5) && !s.contains(&6), "contains présent / absent")
    check(&mut failures, !s.remove(&6), "remove absent rend false")
    check(&mut failures, s.remove(&5) && s.is_empty(), "remove présent rend true")
    check(&mut failures, !s.remove(&5), "second remove rend false")
    check(&mut failures, s.insert(5) && s.len() == 1, "réinsertion après retrait")

    // ===== 100 000 éléments =====
    let mut big: HashSet<i64> = HashSet::new()
    let mut i: i64 = 0
    let mut fresh: bool = true
    while i < 100000 {
        if !big.insert(i * 3) {
            fresh = false
        }
        i += 1
    }
    check(&mut failures, fresh && big.len() == 100000, "100000 insertions neuves")
    let mut found: bool = true
    let mut j: i64 = 0
    while j < 300000 {
        let present: bool = big.contains(&j)
        if present != (j % 3 == 0) {
            found = false
        }
        j += 1
    }
    check(&mut failures, found, "100000 : contains exact sur 300000 valeurs")
    let mut again: i64 = 0
    i = 0
    while i < 100000 {
        if !big.insert(i * 3) {
            again += 1
        }
        i += 1
    }
    check(&mut failures, again == 100000 && big.len() == 100000, "100000 : tous doublons au second passage")
    let mut removed: i64 = 0
    i = 0
    while i < 100000 {
        if i % 2 == 0 {
            if big.remove(&(i * 3)) {
                removed += 1
            }
        }
        i += 1
    }
    check(&mut failures, removed == 50000 && big.len() == 50000, "100000 : retrait de la moitié")
    let mut occupied: usize = 0
    let mut cell: usize = 0
    let mut all_odd: bool = true
    while cell < big.slots() {
        if big.occupied(cell) {
            occupied += 1
            let k: i64 = *big.key_at(cell)
            if (k / 3) % 2 != 1 {
                all_odd = false
            }
        }
        cell += 1
    }
    check(&mut failures, occupied == 50000 && all_odd, "parcours par cases : 50000 éléments, bons")
    big.clear()
    check(&mut failures, big.len() == 0 && !big.contains(&3), "clear")
    check(&mut failures, big.insert(3) && big.len() == 1, "réutilisable après clear")

    // ===== comparaison à un modèle (tableau de présence) =====
    let mut rng: Rng = Rng { state: 88172645463325252 }
    let mut hs: HashSet<i64> = HashSet::new()
    let mut present: Vec<bool> = Vec::new()
    let mut p: i64 = 0
    while p < 3000 {
        present.push(false)
        p += 1
    }
    let mut mism: i64 = 0
    let mut count: i64 = 0
    let mut op: i64 = 0
    while op < 60000 {
        let key: i64 = rng_below(&mut rng, 3000)
        let kind: i64 = rng_below(&mut rng, 3)
        let idx: usize = try_as<usize>(key).unwrap()
        if kind == 0 {
            let was: bool = *present.get(idx)
            if hs.insert(key) == was {
                mism += 1
            }
            if !was {
                count += 1
            }
            present.set(idx, true)
        } else if kind == 1 {
            let was: bool = *present.get(idx)
            if hs.remove(&key) != was {
                mism += 1
            }
            if was {
                count -= 1
            }
            present.set(idx, false)
        } else {
            if hs.contains(&key) != *present.get(idx) {
                mism += 1
            }
        }
        if to_i64(hs.len()) != count {
            mism += 1
        }
        op += 1
    }
    check(&mut failures, mism == 0, "modèle : 60000 opérations aléatoires concordent")

    // ===== opérations d'ensemble =====
    let a: HashSet<i64> = multiples(0, 30, 2)
    let b: HashSet<i64> = multiples(0, 30, 3)
    let u: HashSet<i64> = a.union(&b)
    let mut want: Vec<i64> = Vec::new()
    let mut n: i64 = 0
    while n < 30 {
        if n % 2 == 0 || n % 3 == 0 {
            want.push(n)
        }
        n += 1
    }
    let su: Vec<i64> = sorted(&u)
    check(&mut failures, is_exactly(&su, &want), "union : multiples de 2 ou 3 dans 0..30")
    let inter: HashSet<i64> = a.intersection(&b)
    check(&mut failures, inter.len() == 5, "intersection : multiples de 6 (5 éléments)")
    let mut want6: Vec<i64> = Vec::new()
    n = 0
    while n < 30 {
        if n % 6 == 0 {
            want6.push(n)
        }
        n += 1
    }
    let si: Vec<i64> = sorted(&inter)
    check(&mut failures, is_exactly(&si, &want6), "intersection : contenu exact")
    let diff: HashSet<i64> = a.difference(&b)
    check(&mut failures, diff.len() == 10 && !diff.contains(&6) && diff.contains(&4) && diff.contains(&28), "différence : pairs non multiples de 3")
    let sym: HashSet<i64> = a.symmetric_difference(&b)
    check(&mut failures, sym.len() == 15 + 10 - 2 * 5 && sym.contains(&4) && sym.contains(&3) && !sym.contains(&6), "différence symétrique")
    check(&mut failures, inter.is_subset(&a) && inter.is_subset(&b) && !a.is_subset(&b), "is_subset")
    check(&mut failures, a.is_superset(&inter) && !b.is_superset(&a), "is_superset")
    let odds: HashSet<i64> = a.difference(&b)
    let threes: HashSet<i64> = multiples(1, 30, 6)
    check(&mut failures, odds.is_disjoint(&threes) && !a.is_disjoint(&b), "is_disjoint")
    check(&mut failures, a.len() == 15 && b.len() == 10, "les opérandes restent inchangés")
    let copy: HashSet<i64> = a.clone_set()
    check(&mut failures, copy.len() == a.len() && copy.is_subset(&a) && a.is_subset(&copy), "clone_set égal à l'original")
    let ud: HashSet<i64> = a.union(&a)
    check(&mut failures, ud.len() == a.len(), "union d'un ensemble avec lui-même")

    // ===== textes (propriété, LeakSanitizer) =====
    let mut words: HashSet<string> = HashSet::new()
    words.insert(String.from("pomme"))
    words.insert(String.from("poire"))
    words.insert(String.from("pomme"))
    check(&mut failures, words.len() == 2, "textes : doublon ignoré")
    let pomme: string = String.from("pomme")
    let kiwi: string = String.from("kiwi")
    check(&mut failures, words.contains(&pomme) && !words.contains(&kiwi), "textes : contains par contenu")
    let mut others: HashSet<string> = HashSet::new()
    others.insert(String.from("poire"))
    others.insert(String.from("kiwi"))
    let both: HashSet<string> = words.union(&others)
    check(&mut failures, both.len() == 3 && both.contains(&kiwi), "textes : union")
    let shared: HashSet<string> = words.intersection(&others)
    let poire: string = String.from("poire")
    check(&mut failures, shared.len() == 1 && shared.contains(&poire), "textes : intersection")
    let only: HashSet<string> = words.difference(&others)
    check(&mut failures, only.len() == 1 && only.contains(&pomme), "textes : différence")
    check(&mut failures, words.remove(&pomme) && words.len() == 1, "textes : remove")
    let listed: Vec<string> = both.to_vec()
    check(&mut failures, listed.len() == 3, "textes : to_vec")
    let mut many: HashSet<string> = HashSet::new()
    let mut m: i64 = 0
    while m < 3000 {
        let mut text: string = String.from("clé-")
        text = join_num(text, m)
        many.insert(text)
        m += 1
    }
    check(&mut failures, many.len() == 3000, "textes : 3000 clés distinctes")

    // ===== structs et enums comme éléments =====
    let mut pts: HashSet<Point> = HashSet::new()
    pts.insert(Point { x: 1, y: 2 })
    pts.insert(Point { x: 2, y: 1 })
    check(&mut failures, !pts.insert(Point { x: 1, y: 2 }) && pts.len() == 2, "struct : doublon structurel")
    let probe: Point = Point { x: 2, y: 1 }
    check(&mut failures, pts.contains(&probe), "struct : contains")
    let pts2: HashSet<Point> = pts.clone_set()
    check(&mut failures, pts2.len() == 2 && pts2.is_subset(&pts), "struct : clone_set avec Clone du programme")
    let mut cols: HashSet<Couleur> = HashSet::new()
    cols.insert(Couleur::Rouge)
    cols.insert(Couleur::Vert)
    cols.insert(Couleur::Bleu(3))
    check(&mut failures, !cols.insert(Couleur::Bleu(3)) && cols.insert(Couleur::Bleu(4)) && cols.len() == 4, "enum : variantes et payloads distincts")
    let rouge: Couleur = Couleur::Rouge
    check(&mut failures, cols.contains(&rouge) && cols.remove(&rouge) && !cols.contains(&rouge), "enum : retrait d'une variante")

    // ===== caractères et booléens =====
    let mut cs: HashSet<char> = HashSet::new()
    cs.insert('a')
    cs.insert('b')
    cs.insert('a')
    check(&mut failures, cs.len() == 2, "char : doublon")
    let mut bs: HashSet<bool> = HashSet::new()
    bs.insert(true)
    bs.insert(false)
    bs.insert(true)
    check(&mut failures, bs.len() == 2, "bool : deux valeurs")

    return finish(failures)
}

// Ajoute les chiffres de `n` (≥ 0) à `text`.
fn join_num(text: string, n: i64) -> string {
    let mut out: string = text
    let mut digits: Vec<u8> = Vec::new()
    let mut v: i64 = n
    if v == 0 {
        digits.push(48)
    }
    while v > 0 {
        let d: u8 = try_as<u8>(v % 10).unwrap()
        digits.push(48 + d)
        v = v / 10
    }
    let mut sb: std::text::StringBuilder = std::text::StringBuilder::new()
    sb.push_str(&out)
    let mut j: usize = digits.len()
    while j > 0 {
        j -= 1
        sb.push_byte(*digits.get(j))
    }
    return sb.to_string()
}
"####;

const TABLE_ORDONNEE: &str = r####"
use std::cmp::Ord;
use std::collections::btree_map::BTreeMap;
use std::collections::btree_map::Entry;
use std::collections::btree_map::RankRange;
use std::collections::vec::Vec;

// ----- générateur pseudo-aléatoire à graine fixe (xorshift64) -----

struct Rng {
    state: u64,
}

fn rng_new(seed: u64) -> Rng {
    return Rng { state: seed }
}

fn rng_next(r: &mut Rng) -> u64 {
    let mut x: u64 = r.state
    x = x ^ (x << 13)
    x = x ^ (x >> 7)
    x = x ^ (x << 17)
    r.state = x
    return x
}

// Entier dans `0..bound` (bound > 0).
fn rng_below(r: &mut Rng, bound: i64) -> i64 {
    let x: u64 = rng_next(r)
    let b: u64 = try_as<u64>(bound).unwrap()
    return try_as<i64>(x % b).unwrap()
}

fn to_usize(n: i64) -> usize {
    return try_as<usize>(n).unwrap()
}

fn to_i64(n: usize) -> i64 {
    return try_as<i64>(n).unwrap()
}

// ----- bornes d'un arbre AVL -----

// Plus grande hauteur possible d'un AVL de `n` nœuds : la plus grande `h` telle
// que le plus petit AVL de hauteur `h` (N(h) = N(h-1) + N(h-2) + 1) a ≤ n nœuds.
fn max_avl_height(n: usize) -> i64 {
    let mut prev: i64 = 0
    let mut cur: i64 = 1
    let mut h: i64 = 1
    let target: i64 = to_i64(n)
    if target == 0 {
        return 0
    }
    while true {
        let next: i64 = cur + prev + 1
        if next > target {
            return h
        }
        prev = cur
        cur = next
        h += 1
    }
    return h
}

// floor(log2(n))
fn log2_floor(n: usize) -> i64 {
    let mut k: i64 = 0
    let mut v: usize = n
    while v > 1 {
        v = v / 2
        k += 1
    }
    return k
}

// Hauteur ≤ 1,45·log2(n+2) (marge entière : 145·(lg+1)/100) ET ≤ borne AVL exacte.
fn height_ok(h: i64, n: usize) -> bool {
    if h > max_avl_height(n) {
        return false
    }
    return h * 100 <= 145 * (log2_floor(n + 2) + 1)
}

// ----- modèle naïf : deux vecteurs triés -----

struct Model {
    keys: Vec<i64>,
    values: Vec<i64>,
}

fn model_new() -> Model {
    return Model { keys: Vec::new(), values: Vec::new() }
}

// Nombre de clés < k.
fn model_lower(m: &Model, k: i64) -> usize {
    let mut i: usize = 0
    while i < m.keys.len() && *m.keys.get(i) < k {
        i += 1
    }
    return i
}

// Nombre de clés <= k.
fn model_upper(m: &Model, k: i64) -> usize {
    let mut i: usize = 0
    while i < m.keys.len() && *m.keys.get(i) <= k {
        i += 1
    }
    return i
}

// Insère ; rend l'ancienne valeur (ou -1).
fn model_insert(m: &mut Model, k: i64, v: i64) -> i64 {
    let pos: usize = model_lower(&*m, k)
    if pos < m.keys.len() && *m.keys.get(pos) == k {
        let old: i64 = *m.values.get(pos)
        m.values.set(pos, v)
        return old
    }
    m.keys.push(0)
    m.values.push(0)
    let mut j: usize = m.keys.len() - 1
    while j > pos {
        let pk: i64 = *m.keys.get(j - 1)
        let pv: i64 = *m.values.get(j - 1)
        m.keys.set(j, pk)
        m.values.set(j, pv)
        j -= 1
    }
    m.keys.set(pos, k)
    m.values.set(pos, v)
    return -1
}

// Retire ; rend l'ancienne valeur (ou -1).
fn model_remove(m: &mut Model, k: i64) -> i64 {
    let pos: usize = model_lower(&*m, k)
    if pos >= m.keys.len() || *m.keys.get(pos) != k {
        return -1
    }
    let old: i64 = *m.values.get(pos)
    let mut j: usize = pos
    while j + 1 < m.keys.len() {
        let nk: i64 = *m.keys.get(j + 1)
        let nv: i64 = *m.values.get(j + 1)
        m.keys.set(j, nk)
        m.values.set(j, nv)
        j += 1
    }
    m.keys.pop()
    m.values.pop()
    return old
}

fn opt_or(o: Option<i64>, default: i64) -> i64 {
    return o.unwrap_or(default)
}

// La table et le modèle contiennent exactement les mêmes entrées, dans l'ordre.
fn same_content(t: &BTreeMap<i64, i64>, m: &Model) -> bool {
    if t.len() != m.keys.len() {
        return false
    }
    let mut i: usize = 0
    while i < m.keys.len() {
        if *t.key_at(i) != *m.keys.get(i) {
            return false
        }
        if *t.value_at(i) != *m.values.get(i) {
            return false
        }
        i += 1
    }
    return true
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== table vide =====
    let mut empty: BTreeMap<i64, i64> = BTreeMap::new()
    check(&mut failures, empty.len() == 0 && empty.is_empty(), "vide : len et is_empty")
    check(&mut failures, empty.get(&1).is_none(), "vide : get absent")
    check(&mut failures, empty.get_mut(&1).is_none(), "vide : get_mut absent")
    check(&mut failures, empty.remove(&1).is_none(), "vide : remove absent")
    check(&mut failures, !empty.contains_key(&1), "vide : contains_key")
    check(&mut failures, empty.first_key().is_none() && empty.last_key().is_none(), "vide : first_key/last_key")
    check(&mut failures, empty.pop_first().is_none() && empty.pop_last().is_none(), "vide : pop_first/pop_last")
    check(&mut failures, empty.lower_bound(&5) == 0 && empty.upper_bound(&5) == 0, "vide : lower/upper_bound")
    check(&mut failures, empty.rank_of(&5).is_none(), "vide : rank_of")
    check(&mut failures, empty.validate() && empty.tree_height() == 0, "vide : validate")
    let er: RankRange = empty.range(&0, &100)
    check(&mut failures, er.is_empty() && er.len() == 0, "vide : range vide")
    empty.clear()
    check(&mut failures, empty.len() == 0 && empty.validate(), "vide : clear sur vide")

    // ===== un seul élément, puis retrait =====
    let mut single: BTreeMap<i64, i64> = BTreeMap::new()
    check(&mut failures, single.insert(7, 70).is_none(), "un élément : insertion neuve")
    check(&mut failures, single.insert(7, 71).unwrap_or(0) == 70, "un élément : remplacement rend l'ancienne valeur")
    check(&mut failures, single.len() == 1 && opt_or(single.get(&7).map(deref_i64), 0) == 71, "un élément : valeur remplacée")
    check(&mut failures, single.remove(&7).unwrap_or(0) == 71 && single.is_empty() && single.validate(), "un élément : retrait")
    check(&mut failures, single.insert(8, 80).is_none() && single.len() == 1, "un élément : réinsertion après vidage")

    // ===== insertions croissantes (100 000) =====
    let n: usize = 100000
    let mut asc: BTreeMap<i64, i64> = BTreeMap::new()
    let mut i: i64 = 0
    let nn: i64 = to_i64(n)
    let mut all_new: bool = true
    while i < nn {
        if asc.insert(i, i * 2).is_some() {
            all_new = false
        }
        i += 1
    }
    check(&mut failures, all_new && asc.len() == n, "croissant : 100000 insertions neuves")
    check(&mut failures, asc.validate(), "croissant : invariants AVL")
    check(&mut failures, height_ok(asc.tree_height(), n), "croissant : hauteur logarithmique")
    check(&mut failures, *asc.first_key().unwrap() == 0 && *asc.last_key().unwrap() == nn - 1, "croissant : première et dernière clés")
    let mut sample_ok: bool = true
    let mut s: i64 = 0
    while s < nn {
        let r: usize = to_usize(s)
        if *asc.key_at(r) != s || *asc.value_at(r) != s * 2 {
            sample_ok = false
        }
        if opt_or(asc.get(&s).map(deref_i64), -1) != s * 2 {
            sample_ok = false
        }
        s += 997
    }
    check(&mut failures, sample_ok, "croissant : key_at/value_at/get par échantillon")
    check(&mut failures, asc.lower_bound(&50000) == 50000 && asc.upper_bound(&50000) == 50001, "croissant : lower/upper_bound")
    check(&mut failures, asc.lower_bound(&-3) == 0 && asc.lower_bound(&1000000) == n, "croissant : bornes hors étendue")

    // ===== insertions décroissantes (100 000) =====
    let mut desc: BTreeMap<i64, i64> = BTreeMap::new()
    let mut d: i64 = nn
    while d > 0 {
        d -= 1
        desc.insert(d, d + 1)
    }
    check(&mut failures, desc.len() == n && desc.validate(), "décroissant : taille et invariants")
    check(&mut failures, height_ok(desc.tree_height(), n), "décroissant : hauteur logarithmique")
    check(&mut failures, *desc.key_at(0) == 0 && *desc.key_at(n - 1) == nn - 1, "décroissant : extrémités")

    // ===== retrait de toutes sortes sur le grand arbre croissant =====
    let mut removed_ok: bool = true
    // les multiples de 3 (feuilles, nœuds internes, racine à un moment)
    let mut r3: i64 = 0
    while r3 < nn {
        if asc.remove(&r3).unwrap_or(-1) != r3 * 2 {
            removed_ok = false
        }
        r3 += 3
    }
    check(&mut failures, removed_ok, "retrait des multiples de 3 : valeurs rendues")
    check(&mut failures, asc.len() == n - 33334 && asc.validate(), "retrait des multiples de 3 : taille et invariants")
    check(&mut failures, height_ok(asc.tree_height(), asc.len()), "retrait des multiples de 3 : hauteur")
    check(&mut failures, asc.remove(&0).is_none() && asc.remove(&-5).is_none(), "retrait de clés absentes")
    // le plus petit et le plus grand en boucle
    let mut firsts: i64 = 0
    while firsts < 1000 {
        asc.pop_first()
        asc.pop_last()
        firsts += 1
    }
    check(&mut failures, asc.len() == n - 33334 - 2000 && asc.validate(), "pop_first/pop_last x1000 : invariants")
    // vider en ordre décroissant des rangs : toujours retirer la clé de rang 0
    let mut drained: i64 = 0
    let mut drained_sorted: bool = true
    let mut prev: i64 = -1
    while asc.len() > 0 {
        match asc.pop_first() {
            Some(e) => {
                match e {
                    Entry { key: k, value: v } => {
                        if k <= prev || v != k * 2 {
                            drained_sorted = false
                        }
                        prev = k
                    },
                }
            },
            None => {
            },
        }
        drained += 1
        if drained % 20000 == 0 {
            if !asc.validate() {
                drained_sorted = false
            }
        }
    }
    check(&mut failures, drained_sorted && asc.validate() && asc.tree_height() == 0, "vidage par pop_first : ordre croissant, valeurs, invariants")

    // ===== comparaison au modèle naïf : opérations aléatoires =====
    let mut rng: Rng = rng_new(88172645463325252)
    let mut tree: BTreeMap<i64, i64> = BTreeMap::new()
    let mut model: Model = model_new()
    let mut mismatch: i64 = 0
    let mut invalid: i64 = 0
    let mut op: i64 = 0
    while op < 30000 {
        let kind: i64 = rng_below(&mut rng, 100)
        let key: i64 = rng_below(&mut rng, 1200)
        if kind < 45 {
            let expected: i64 = model_insert(&mut model, key, op)
            let got: i64 = tree.insert(key, op).unwrap_or(-1)
            if got != expected {
                mismatch += 1
            }
        } else if kind < 75 {
            let expected: i64 = model_remove(&mut model, key)
            let got: i64 = tree.remove(&key).unwrap_or(-1)
            if got != expected {
                mismatch += 1
            }
        } else if kind < 85 {
            let pos: usize = model_lower(&model, key)
            let present: bool = pos < model.keys.len() && *model.keys.get(pos) == key
            let got: i64 = opt_or(tree.get(&key).map(deref_i64), -1)
            let mut expected: i64 = -1
            if present {
                expected = *model.values.get(pos)
            }
            if got != expected || tree.contains_key(&key) != present {
                mismatch += 1
            }
            let rank: Option<usize> = tree.rank_of(&key)
            if present {
                if rank.unwrap_or(999999) != pos {
                    mismatch += 1
                }
            } else {
                if rank.is_some() {
                    mismatch += 1
                }
            }
        } else if kind < 93 {
            if tree.lower_bound(&key) != model_lower(&model, key) || tree.upper_bound(&key) != model_upper(&model, key) {
                mismatch += 1
            }
            let hi: i64 = key + rng_below(&mut rng, 300)
            let rr: RankRange = tree.range(&key, &hi)
            let lo_rank: usize = model_lower(&model, key)
            let hi_rank: usize = model_lower(&model, hi)
            if rr.start != lo_rank || rr.end != hi_rank {
                mismatch += 1
            }
            let ri: RankRange = tree.range_inclusive(&key, &hi)
            if ri.start != lo_rank || ri.end != model_upper(&model, hi) {
                mismatch += 1
            }
        } else if kind < 96 {
            // modification en place
            if tree.len() > 0 {
                let r: usize = to_usize(rng_below(&mut rng, to_i64(tree.len())))
                let slot = tree.value_at_mut(r)
                *slot = op + 5000000
                model.values.set(r, op + 5000000)
            }
        } else {
            // get_or_insert : « incrémente ou crée »
            let c = tree.get_or_insert(key, 0)
            *c += 1
            let pos: usize = model_lower(&model, key)
            if pos < model.keys.len() && *model.keys.get(pos) == key {
                let cur: i64 = *model.values.get(pos)
                model.values.set(pos, cur + 1)
            } else {
                model_insert(&mut model, key, 1)
            }
        }
        if tree.len() != model.keys.len() {
            mismatch += 1
        }
        if op % 500 == 0 {
            if !tree.validate() {
                invalid += 1
            }
            if !height_ok(tree.tree_height(), tree.len()) {
                invalid += 1
            }
        }
        op += 1
    }
    check(&mut failures, mismatch == 0, "modèle : 30000 opérations aléatoires concordent")
    check(&mut failures, invalid == 0, "modèle : invariants et hauteur tous les 500 pas")
    check(&mut failures, same_content(&tree, &model), "modèle : contenu final identique")
    print("  (modèle : taille finale", tree.len(), ", hauteur", tree.tree_height(), ")")
    tree.clear()
    check(&mut failures, tree.len() == 0 && tree.validate() && tree.get(&5).is_none(), "clear après le scénario aléatoire")
    tree.insert(1, 1)
    check(&mut failures, tree.len() == 1 && tree.validate(), "réutilisation après clear")

    // ===== 100 000 clés aléatoires, doublons compris, puis retrait de tout =====
    let mut big: BTreeMap<i64, i64> = BTreeMap::new()
    let mut rng2: Rng = rng_new(2463534242)
    let mut inserted: i64 = 0
    let mut dup: i64 = 0
    while inserted < 100000 {
        let k: i64 = rng_below(&mut rng2, 1000003)
        if big.insert(k, inserted).is_some() {
            dup += 1
        }
        inserted += 1
    }
    check(&mut failures, to_i64(big.len()) + dup == 100000, "aléatoire 100000 : len + doublons = insertions")
    check(&mut failures, big.validate() && height_ok(big.tree_height(), big.len()), "aléatoire 100000 : invariants et hauteur")
    let mut sorted: bool = true
    let mut q: usize = 1
    while q < big.len() {
        if !(*big.key_at(q - 1) < *big.key_at(q)) {
            sorted = false
        }
        q += 1
    }
    check(&mut failures, sorted, "aléatoire 100000 : clés strictement croissantes par rang")
    // rejouer la même suite : chaque clé est présente, la première suppression réussit
    let mut rng3: Rng = rng_new(2463534242)
    let mut gone: i64 = 0
    let mut missing: i64 = 0
    let mut bad_height: i64 = 0
    let mut step: i64 = 0
    while step < 100000 {
        let k: i64 = rng_below(&mut rng3, 1000003)
        match big.remove(&k) {
            Some(_) => {
                gone += 1
            },
            None => {
                missing += 1
            },
        }
        if step % 10000 == 0 {
            if !big.validate() || !height_ok(big.tree_height(), big.len()) {
                bad_height += 1
            }
        }
        step += 1
    }
    check(&mut failures, big.len() == 0 && gone + missing == 100000 && missing == dup, "aléatoire 100000 : tout retiré (les doublons manquent à la seconde)")
    check(&mut failures, bad_height == 0 && big.validate(), "aléatoire 100000 : invariants pendant les retraits")

    // ===== formes de retrait explicites =====
    let mut shape: BTreeMap<i64, i64> = BTreeMap::new()
    let keys: Vec<i64> = shape_keys()
    let mut ki: usize = 0
    while ki < keys.len() {
        let k: i64 = *keys.get(ki)
        shape.insert(k, k * 10)
        ki += 1
    }
    check(&mut failures, shape.validate() && shape.len() == 15, "formes : arbre de 15 clés")
    check(&mut failures, shape.remove(&10).unwrap_or(0) == 100 && shape.validate(), "formes : retrait d'une feuille")
    check(&mut failures, shape.remove(&25).unwrap_or(0) == 250 && shape.validate(), "formes : retrait d'un nœud à un enfant ou deux")
    check(&mut failures, shape.remove(&30).unwrap_or(0) == 300 && shape.validate(), "formes : retrait d'un nœud interne")
    check(&mut failures, shape.remove(&50).unwrap_or(0) == 500 && shape.validate(), "formes : retrait de la racine")
    check(&mut failures, shape.remove(&50).is_none(), "formes : second retrait de la racine absent")
    let mut walk_ok: bool = true
    let mut prev_key: i64 = -1
    let mut w: usize = 0
    while w < shape.len() {
        let kk: i64 = *shape.key_at(w)
        if kk <= prev_key || *shape.value_at(w) != kk * 10 {
            walk_ok = false
        }
        prev_key = kk
        w += 1
    }
    check(&mut failures, walk_ok && shape.len() == 11, "formes : reste ordonné, valeurs intactes")
    let mut rm: usize = 0
    while shape.len() > 0 {
        // toujours retirer la racine
        let top: i64 = *shape.key_at(shape.len() / 2)
        if shape.remove(&top).is_none() || !shape.validate() {
            walk_ok = false
        }
        rm += 1
    }
    check(&mut failures, walk_ok && rm == 11, "formes : vidage par retraits du rang médian")

    return finish(failures)
}

fn deref_i64(v: &i64) -> i64 {
    return *v
}

fn shape_keys() -> Vec<i64> {
    // insertion en largeur d'un arbre parfait de 15 clés (10, 20, …, 150 mélangées)
    let mut v: Vec<i64> = Vec::new()
    v.push(50)
    v.push(30)
    v.push(70)
    v.push(20)
    v.push(40)
    v.push(60)
    v.push(80)
    v.push(10)
    v.push(25)
    v.push(35)
    v.push(45)
    v.push(55)
    v.push(65)
    v.push(75)
    v.push(85)
    return v
}
"####;

const TABLE_ORDONNEE_TYPES_VARIES: &str = r####"
use std::cmp::Ord;
use std::collections::btree_map::BTreeMap;
use std::collections::btree_map::Entry;
use std::collections::btree_map::RankRange;
use std::collections::vec::Vec;
use std::threading::Shared;
use std::threading::AtomicI64;
use std::text::StringBuilder;

// ----- générateur pseudo-aléatoire à graine fixe (xorshift64) -----

struct Rng {
    state: u64,
}

fn rng_new(seed: u64) -> Rng {
    return Rng { state: seed }
}

fn rng_next(r: &mut Rng) -> u64 {
    let mut x: u64 = r.state
    x = x ^ (x << 13)
    x = x ^ (x >> 7)
    x = x ^ (x << 17)
    r.state = x
    return x
}

// Entier dans `0..bound` (bound > 0).
fn rng_below(r: &mut Rng, bound: i64) -> i64 {
    let x: u64 = rng_next(r)
    let b: u64 = try_as<u64>(bound).unwrap()
    return try_as<i64>(x % b).unwrap()
}

fn to_usize(n: i64) -> usize {
    return try_as<usize>(n).unwrap()
}

fn to_i64(n: usize) -> i64 {
    return try_as<i64>(n).unwrap()
}

// ----- bornes d'un arbre AVL -----

// Plus grande hauteur possible d'un AVL de `n` nœuds : la plus grande `h` telle
// que le plus petit AVL de hauteur `h` (N(h) = N(h-1) + N(h-2) + 1) a ≤ n nœuds.
fn max_avl_height(n: usize) -> i64 {
    let mut prev: i64 = 0
    let mut cur: i64 = 1
    let mut h: i64 = 1
    let target: i64 = to_i64(n)
    if target == 0 {
        return 0
    }
    while true {
        let next: i64 = cur + prev + 1
        if next > target {
            return h
        }
        prev = cur
        cur = next
        h += 1
    }
    return h
}

// floor(log2(n))
fn log2_floor(n: usize) -> i64 {
    let mut k: i64 = 0
    let mut v: usize = n
    while v > 1 {
        v = v / 2
        k += 1
    }
    return k
}

// Hauteur ≤ 1,45·log2(n+2) (marge entière : 145·(lg+1)/100) ET ≤ borne AVL exacte.
fn height_ok(h: i64, n: usize) -> bool {
    if h > max_avl_height(n) {
        return false
    }
    return h * 100 <= 145 * (log2_floor(n + 2) + 1)
}

// ----- modèle naïf : deux vecteurs triés -----

struct Model {
    keys: Vec<i64>,
    values: Vec<i64>,
}

fn model_new() -> Model {
    return Model { keys: Vec::new(), values: Vec::new() }
}

// Nombre de clés < k.
fn model_lower(m: &Model, k: i64) -> usize {
    let mut i: usize = 0
    while i < m.keys.len() && *m.keys.get(i) < k {
        i += 1
    }
    return i
}

// Nombre de clés <= k.
fn model_upper(m: &Model, k: i64) -> usize {
    let mut i: usize = 0
    while i < m.keys.len() && *m.keys.get(i) <= k {
        i += 1
    }
    return i
}

// Insère ; rend l'ancienne valeur (ou -1).
fn model_insert(m: &mut Model, k: i64, v: i64) -> i64 {
    let pos: usize = model_lower(&*m, k)
    if pos < m.keys.len() && *m.keys.get(pos) == k {
        let old: i64 = *m.values.get(pos)
        m.values.set(pos, v)
        return old
    }
    m.keys.push(0)
    m.values.push(0)
    let mut j: usize = m.keys.len() - 1
    while j > pos {
        let pk: i64 = *m.keys.get(j - 1)
        let pv: i64 = *m.values.get(j - 1)
        m.keys.set(j, pk)
        m.values.set(j, pv)
        j -= 1
    }
    m.keys.set(pos, k)
    m.values.set(pos, v)
    return -1
}

// Retire ; rend l'ancienne valeur (ou -1).
fn model_remove(m: &mut Model, k: i64) -> i64 {
    let pos: usize = model_lower(&*m, k)
    if pos >= m.keys.len() || *m.keys.get(pos) != k {
        return -1
    }
    let old: i64 = *m.values.get(pos)
    let mut j: usize = pos
    while j + 1 < m.keys.len() {
        let nk: i64 = *m.keys.get(j + 1)
        let nv: i64 = *m.values.get(j + 1)
        m.keys.set(j, nk)
        m.values.set(j, nv)
        j += 1
    }
    m.keys.pop()
    m.values.pop()
    return old
}

fn opt_or(o: Option<i64>, default: i64) -> i64 {
    return o.unwrap_or(default)
}

// La table et le modèle contiennent exactement les mêmes entrées, dans l'ordre.
fn same_content(t: &BTreeMap<i64, i64>, m: &Model) -> bool {
    if t.len() != m.keys.len() {
        return false
    }
    let mut i: usize = 0
    while i < m.keys.len() {
        if *t.key_at(i) != *m.keys.get(i) {
            return false
        }
        if *t.value_at(i) != *m.values.get(i) {
            return false
        }
        i += 1
    }
    return true
}

// ----- parcours avec sonde -----

struct Probe {
    sum: Shared<AtomicI64>,
    count: Shared<AtomicI64>,
    last: Shared<AtomicI64>,
    bad: Shared<AtomicI64>,
}

fn probe_clone(p: &Probe) -> Probe {
    return Probe { sum: p.sum.clone(), count: p.count.clone(), last: p.last.clone(), bad: p.bad.clone() }
}

fn visit(k: &i64, v: &Probe) {
    let key: i64 = *k
    if key <= v.last.get().load() {
        v.bad.get().fetch_add(1)
    }
    v.last.get().store(key)
    v.sum.get().fetch_add(key)
    v.count.get().fetch_add(1)
}

// ----- types de clés personnalisés -----

struct Version {
    major: i64,
    minor: i64,
}

impl Ord for Version {
    fn less(&self, other: &Version) -> bool {
        if self.major != other.major {
            return self.major < other.major
        }
        return self.minor < other.minor
    }
}

fn main() -> i32 {
    let mut failures: i64 = 0
    // ===== bornes et intervalles sur 0,10,…,990 =====
    let mut grid: BTreeMap<i64, i64> = BTreeMap::new()
    let mut g: i64 = 0
    while g < 1000 {
        grid.insert(g, g)
        g += 10
    }
    check(&mut failures, grid.lower_bound(&5) == 1 && grid.lower_bound(&10) == 1 && grid.lower_bound(&0) == 0, "bornes : lower_bound")
    check(&mut failures, grid.lower_bound(&991) == 100 && grid.lower_bound(&-5) == 0, "bornes : lower_bound hors étendue")
    check(&mut failures, grid.upper_bound(&10) == 2 && grid.upper_bound(&9) == 1 && grid.upper_bound(&990) == 100, "bornes : upper_bound")
    let r1: RankRange = grid.range(&15, &55)
    check(&mut failures, r1.start == 2 && r1.end == 6 && r1.len() == 4, "range [15, 55[ = rangs 2..6")
    let r2: RankRange = grid.range_inclusive(&20, &50)
    check(&mut failures, r2.start == 2 && r2.end == 6, "range_inclusive [20, 50] = rangs 2..6")
    let r3r: RankRange = grid.range(&20, &50)
    check(&mut failures, r3r.start == 2 && r3r.end == 5, "range [20, 50[ = rangs 2..5")
    let r4: RankRange = grid.range(&500, &100)
    check(&mut failures, r4.is_empty() && r4.len() == 0, "range à bornes inversées = vide")
    let r5: RankRange = grid.range(&1000, &2000)
    check(&mut failures, r5.is_empty() && r5.start == 100, "range au-delà de la fin = vide")
    check(&mut failures, grid.rank_of(&130).unwrap_or(0) == 13 && grid.rank_of(&131).is_none(), "rank_of")
    // for_each et for_each_range avec sonde partagée
    let total: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let counter: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let last: Shared<AtomicI64> = Shared::new(AtomicI64::new(-1))
    let badc: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let base: Probe = Probe { sum: total.clone(), count: counter.clone(), last: last.clone(), bad: badc.clone() }
    let mut probed: BTreeMap<i64, Probe> = BTreeMap::new()
    let mut pk: i64 = 0
    while pk < 200 {
        probed.insert(pk * 5, probe_clone(&base))
        pk += 1
    }
    let visit_fn: fn(&i64, &Probe) = visit
    probed.for_each(visit_fn)
    check(&mut failures, counter.get().load() == 200 && badc.get().load() == 0, "for_each : 200 visites dans l'ordre")
    check(&mut failures, total.get().load() == 5 * 199 * 200 / 2, "for_each : somme des clés")
    counter.get().store(0)
    total.get().store(0)
    last.get().store(-1)
    probed.for_each_range(&100, &200, visit_fn)
    check(&mut failures, counter.get().load() == 20 && badc.get().load() == 0, "for_each_range [100, 200[ : 20 clés")
    check(&mut failures, total.get().load() == 100 + 105 + 110 + 115 + 120 + 125 + 130 + 135 + 140 + 145 + 150 + 155 + 160 + 165 + 170 + 175 + 180 + 185 + 190 + 195, "for_each_range : somme")
    counter.get().store(0)
    probed.for_each_range(&5000, &6000, visit_fn)
    probed.for_each_range(&200, &100, visit_fn)
    check(&mut failures, counter.get().load() == 0, "for_each_range sur intervalle vide ou hors étendue")

    // ===== get_mut, get_or_insert, pop_last =====
    let mut counts: BTreeMap<i64, i64> = BTreeMap::new()
    let mut c: i64 = 0
    while c < 1000 {
        let slot = counts.get_or_insert(c % 7, 0)
        *slot += 1
        c += 1
    }
    check(&mut failures, counts.len() == 7 && *counts.get(&0).unwrap() == 143 && *counts.get(&6).unwrap() == 142, "get_or_insert : comptage 1000 mod 7")
    match counts.get_mut(&3) {
        Some(v) => {
            *v = -1
        },
        None => {
        },
    }
    check(&mut failures, *counts.get(&3).unwrap() == -1, "get_mut modifie en place")
    match counts.pop_last() {
        Some(e) => {
            match e {
                Entry { key: k, value: v } => {
                    check(&mut failures, k == 6 && v == 142, "pop_last rend l'entrée de plus grande clé")
                },
            }
        },
        None => {
            check(&mut failures, false, "pop_last")
        },
    }

    // ===== clés et valeurs textes (destruction : LeakSanitizer) =====
    let mut words: BTreeMap<string, string> = BTreeMap::new()
    let names: Vec<string> = word_list()
    let mut wi: usize = 0
    while wi < names.len() {
        let w1: string = String.from(names.get(wi))
        let w2: string = String.from(names.get(wi))
        words.insert(w1, w2)
        wi += 1
    }
    check(&mut failures, words.len() == 8 && words.validate(), "textes : 8 mots distincts")
    check(&mut failures, *words.key_at(0) == "abricot" && *words.key_at(7) == "zebre", "textes : ordre lexicographique")
    let pom: string = String.from("pomme")
    check(&mut failures, words.contains_key(&pom), "textes : contains_key")
    let old: Option<string> = words.insert(String.from("pomme"), String.from("POMME"))
    check(&mut failures, old.is_some(), "textes : insert d'une clé existante rend l'ancienne valeur")
    check(&mut failures, *words.get(&pom).unwrap() == "POMME", "textes : nouvelle valeur")
    let gone_word: Option<string> = words.remove(&pom)
    check(&mut failures, gone_word.is_some() && words.len() == 7 && words.validate(), "textes : retrait")
    let lb: string = String.from("c")
    check(&mut failures, words.lower_bound(&lb) == 2, "textes : lower_bound d'un mot absent")
    let mut hello: i64 = 0
    while hello < 2000 {
        let mut b: StringBuilderLite = StringBuilderLite { n: hello }
        words.insert(b.render(), String.from("x"))
        hello += 1
    }
    check(&mut failures, words.validate() && words.len() == 2007, "textes : 2000 clés construites")
    while words.len() > 5 {
        words.pop_first()
        words.pop_last()
    }
    check(&mut failures, words.validate() && words.len() <= 5, "textes : pop_first/pop_last jusqu'à 5")

    // ===== type de clé du programme (Ord personnalisé) =====
    let mut versions: BTreeMap<Version, i64> = BTreeMap::new()
    versions.insert(Version { major: 2, minor: 0 }, 20)
    versions.insert(Version { major: 1, minor: 5 }, 15)
    versions.insert(Version { major: 1, minor: 10 }, 110)
    versions.insert(Version { major: 3, minor: 1 }, 31)
    check(&mut failures, versions.key_at(0).minor == 5 && versions.key_at(1).minor == 10 && versions.key_at(3).major == 3, "Ord personnalisé : ordre major puis minor")
    let probe: Version = Version { major: 1, minor: 7 }
    check(&mut failures, versions.lower_bound(&probe) == 1, "Ord personnalisé : lower_bound")
    let gone_v: Version = Version { major: 1, minor: 10 }
    check(&mut failures, versions.remove(&gone_v).unwrap_or(0) == 110, "Ord personnalisé : retrait")

    // ===== clés flottantes et caractères =====
    let mut floats: BTreeMap<f64, i64> = BTreeMap::new()
    floats.insert(2.5, 1)
    floats.insert(-1.0, 2)
    floats.insert(0.25, 3)
    check(&mut failures, *floats.key_at(0) == -1.0 && *floats.key_at(2) == 2.5 && floats.validate(), "clés f64 ordonnées")
    let mut chars: BTreeMap<char, i64> = BTreeMap::new()
    chars.insert('z', 1)
    chars.insert('a', 2)
    chars.insert('m', 3)
    check(&mut failures, *chars.key_at(0) == 'a' && *chars.key_at(2) == 'z', "clés char ordonnées")

    return finish(failures)
}


fn deref_i64(v: &i64) -> i64 {
    return *v
}

fn shape_keys() -> Vec<i64> {
    // insertion en largeur d'un arbre parfait de 15 clés (10, 20, …, 150 mélangées)
    let mut v: Vec<i64> = Vec::new()
    v.push(50)
    v.push(30)
    v.push(70)
    v.push(20)
    v.push(40)
    v.push(60)
    v.push(80)
    v.push(10)
    v.push(25)
    v.push(35)
    v.push(45)
    v.push(55)
    v.push(65)
    v.push(75)
    v.push(85)
    return v
}

fn word_list() -> Vec<string> {
    let mut v: Vec<string> = Vec::new()
    v.push(String.from("pomme"))
    v.push(String.from("abricot"))
    v.push(String.from("zebre"))
    v.push(String.from("citron"))
    v.push(String.from("banane"))
    v.push(String.from("figue"))
    v.push(String.from("kiwi"))
    v.push(String.from("mangue"))
    return v
}

struct StringBuilderLite {
    n: i64,
}

impl StringBuilderLite {
    // Chaîne décimale de `n`, complétée à 6 chiffres (ordre lexicographique = numérique).
    fn render(&mut self) -> string {
        let mut digits: Vec<u8> = Vec::new()
        let mut v: i64 = self.n
        let mut i: i64 = 0
        while i < 6 {
            let d: u8 = try_as<u8>(v % 10).unwrap()
            digits.push(48 + d)
            v = v / 10
            i += 1
        }
        let mut sb: StringBuilder = StringBuilder::new()
        let mut j: usize = digits.len()
        while j > 0 {
            j -= 1
            sb.push_byte(*digits.get(j))
        }
        return sb.to_string()
    }
}
"####;

const ENSEMBLE_ORDONNE: &str = r####"
use std::cmp::Ord;
use std::collections::btree_set::BTreeSet;
use std::collections::btree_map::RankRange;
use std::collections::clone::Clone;
use std::collections::vec::Vec;
use std::threading::Shared;
use std::threading::AtomicI64;

// ----- générateur pseudo-aléatoire à graine fixe (xorshift64) -----

struct Rng {
    state: u64,
}

fn rng_next(r: &mut Rng) -> u64 {
    let mut x: u64 = r.state
    x = x ^ (x << 13)
    x = x ^ (x >> 7)
    x = x ^ (x << 17)
    r.state = x
    return x
}

fn rng_below(r: &mut Rng, bound: i64) -> i64 {
    let x: u64 = rng_next(r)
    let b: u64 = try_as<u64>(bound).unwrap()
    return try_as<i64>(x % b).unwrap()
}

fn to_i64(n: usize) -> i64 {
    return try_as<i64>(n).unwrap()
}

fn to_usize(n: i64) -> usize {
    return try_as<usize>(n).unwrap()
}

// Les entiers de `lo` à `hi` (exclu) multiples de `step`.
fn multiples(lo: i64, hi: i64, step: i64) -> BTreeSet<i64> {
    let mut s: BTreeSet<i64> = BTreeSet::new()
    let mut i: i64 = lo
    while i < hi {
        if i % step == 0 {
            s.insert(i)
        }
        i += 1
    }
    return s
}

// L'ensemble contient exactement `expected` (trié), dans l'ordre des rangs.
fn is_exactly(s: &BTreeSet<i64>, expected: &Vec<i64>) -> bool {
    if s.len() != expected.len() {
        return false
    }
    let mut i: usize = 0
    while i < expected.len() {
        if *s.key_at(i) != *expected.get(i) {
            return false
        }
        i += 1
    }
    return true
}

// Élément portant une sonde partagée (pour `for_each`, sans fermeture).
struct Item {
    id: i64,
    sum: Shared<AtomicI64>,
    count: Shared<AtomicI64>,
    last: Shared<AtomicI64>,
    bad: Shared<AtomicI64>,
}

impl Ord for Item {
    fn less(&self, other: &Item) -> bool {
        return self.id < other.id
    }
}

fn make_item(id: i64, sum: &Shared<AtomicI64>, count: &Shared<AtomicI64>, last: &Shared<AtomicI64>, bad: &Shared<AtomicI64>) -> Item {
    return Item { id: id, sum: sum.clone(), count: count.clone(), last: last.clone(), bad: bad.clone() }
}

fn visit(item: &Item) {
    if item.id <= item.last.get().load() {
        item.bad.get().fetch_add(1)
    }
    item.last.get().store(item.id)
    item.sum.get().fetch_add(item.id)
    item.count.get().fetch_add(1)
}

struct Point {
    x: i64,
    y: i64,
}

impl Ord for Point {
    fn less(&self, other: &Point) -> bool {
        if self.x != other.x {
            return self.x < other.x
        }
        return self.y < other.y
    }
}

impl Clone for Point {
    fn clone(&self) -> Point {
        return Point { x: self.x, y: self.y }
    }
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== ensemble vide =====
    let mut e: BTreeSet<i64> = BTreeSet::new()
    let seven: i64 = 7
    check(&mut failures, e.len() == 0 && e.is_empty(), "vide : len / is_empty")
    check(&mut failures, !e.contains(&seven) && !e.remove(&seven), "vide : contains / remove faux")
    check(&mut failures, e.first().is_none() && e.last().is_none(), "vide : first / last")
    check(&mut failures, e.pop_first().is_none() && e.pop_last().is_none(), "vide : pop_first / pop_last")
    check(&mut failures, e.lower_bound(&seven) == 0 && e.upper_bound(&seven) == 0 && e.rank_of(&seven).is_none(), "vide : bornes et rang")
    let e2: BTreeSet<i64> = BTreeSet::new()
    check(&mut failures, e.is_subset(&e2) && e.is_superset(&e2) && e.is_disjoint(&e2), "vide : relations")
    check(&mut failures, e.union(&e2).len() == 0 && e.intersection(&e2).len() == 0 && e.difference(&e2).len() == 0 && e.symmetric_difference(&e2).len() == 0, "vide : opérations")
    check(&mut failures, e.to_vec().len() == 0, "vide : to_vec")
    let er: RankRange = e.range(&0, &10)
    check(&mut failures, er.is_empty(), "vide : range")
    e.clear()
    check(&mut failures, e.is_empty(), "vide : clear")

    // ===== doublons =====
    let mut s: BTreeSet<i64> = BTreeSet::new()
    check(&mut failures, s.insert(5) && s.insert(2) && s.insert(9), "insertions neuves")
    check(&mut failures, !s.insert(5) && !s.insert(2) && s.len() == 3, "doublons ignorés")
    check(&mut failures, *s.first().unwrap() == 2 && *s.last().unwrap() == 9, "first / last")
    check(&mut failures, s.contains(&5) && !s.contains(&6), "contains")
    check(&mut failures, !s.remove(&6) && s.remove(&5) && !s.remove(&5) && s.len() == 2, "remove présent / absent")
    check(&mut failures, s.pop_first().unwrap() == 2 && s.pop_last().unwrap() == 9 && s.is_empty(), "pop_first / pop_last")

    // ===== 100 000 éléments : croissants, décroissants, aléatoires =====
    let mut asc: BTreeSet<i64> = BTreeSet::new()
    let mut i: i64 = 0
    while i < 100000 {
        asc.insert(i)
        i += 1
    }
    check(&mut failures, asc.len() == 100000 && asc.map.validate(), "croissant : 100000 éléments, invariants")
    check(&mut failures, asc.map.tree_height() <= 24, "croissant : hauteur ≤ 24 (1,45·log2(100002) ≈ 24)")
    let mut desc: BTreeSet<i64> = BTreeSet::new()
    i = 100000
    while i > 0 {
        i -= 1
        desc.insert(i)
    }
    check(&mut failures, desc.len() == 100000 && desc.map.validate() && *desc.key_at(77777) == 77777, "décroissant : 100000 éléments")
    let mut rng: Rng = Rng { state: 2463534242 }
    let mut rnd: BTreeSet<i64> = BTreeSet::new()
    let mut dups: i64 = 0
    i = 0
    while i < 100000 {
        if !rnd.insert(rng_below(&mut rng, 500009)) {
            dups += 1
        }
        i += 1
    }
    check(&mut failures, to_i64(rnd.len()) + dups == 100000 && rnd.map.validate(), "aléatoire : len + doublons = 100000")
    let mut increasing: bool = true
    let mut q: usize = 1
    while q < rnd.len() {
        if !(*rnd.key_at(q - 1) < *rnd.key_at(q)) {
            increasing = false
        }
        q += 1
    }
    check(&mut failures, increasing, "aléatoire : strictement croissant par rang")
    // vider l'aléatoire par les deux bouts
    let mut ends_ok: bool = true
    while rnd.len() > 1 {
        let lo: i64 = rnd.pop_first().unwrap()
        let hi: i64 = rnd.pop_last().unwrap()
        if lo >= hi {
            ends_ok = false
        }
    }
    check(&mut failures, ends_ok && rnd.len() <= 1 && rnd.map.validate(), "aléatoire : vidage par les deux bouts")

    // ===== bornes et intervalles sur 0,10,…,990 =====
    let mut grid: BTreeSet<i64> = BTreeSet::new()
    let mut g: i64 = 0
    while g < 1000 {
        grid.insert(g)
        g += 10
    }
    check(&mut failures, grid.lower_bound(&5) == 1 && grid.lower_bound(&10) == 1 && grid.upper_bound(&10) == 2, "grille : lower/upper_bound")
    check(&mut failures, grid.rank_of(&130).unwrap_or(0) == 13 && grid.rank_of(&131).is_none(), "grille : rank_of")
    let r1: RankRange = grid.range(&15, &55)
    let r2: RankRange = grid.range_inclusive(&20, &50)
    check(&mut failures, r1.start == 2 && r1.end == 6 && r2.start == 2 && r2.end == 6, "grille : range / range_inclusive")
    let r3: RankRange = grid.range(&500, &100)
    check(&mut failures, r3.is_empty(), "grille : intervalle inversé vide")

    // ===== for_each / for_each_range =====
    let sum: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let count: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let last: Shared<AtomicI64> = Shared::new(AtomicI64::new(-1))
    let bad: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let mut items: BTreeSet<Item> = BTreeSet::new()
    let mut k: i64 = 0
    while k < 100 {
        // ordre d'insertion mélangé : 37·k mod 100
        items.insert(make_item((k * 37) % 100, &sum, &count, &last, &bad))
        k += 1
    }
    check(&mut failures, items.len() == 100, "items : 100 éléments")
    let visit_fn: fn(&Item) = visit
    items.for_each(visit_fn)
    check(&mut failures, count.get().load() == 100 && bad.get().load() == 0 && sum.get().load() == 4950, "for_each : 100 visites croissantes, somme 4950")
    count.get().store(0)
    sum.get().store(0)
    last.get().store(-1)
    let lo: Item = make_item(10, &sum, &count, &last, &bad)
    let hi: Item = make_item(20, &sum, &count, &last, &bad)
    items.for_each_range(&lo, &hi, visit_fn)
    check(&mut failures, count.get().load() == 10 && sum.get().load() == 145 && bad.get().load() == 0, "for_each_range [10, 20[ : 10 éléments, somme 145")
    count.get().store(0)
    items.for_each_range(&hi, &lo, visit_fn)
    check(&mut failures, count.get().load() == 0, "for_each_range inversé : rien")

    // ===== opérations d'ensemble =====
    let a: BTreeSet<i64> = multiples(0, 30, 2)
    let b: BTreeSet<i64> = multiples(0, 30, 3)
    let mut want_u: Vec<i64> = Vec::new()
    let mut want_i: Vec<i64> = Vec::new()
    let mut want_d: Vec<i64> = Vec::new()
    let mut want_s: Vec<i64> = Vec::new()
    let mut n: i64 = 0
    while n < 30 {
        let in_a: bool = n % 2 == 0
        let in_b: bool = n % 3 == 0
        if in_a || in_b {
            want_u.push(n)
        }
        if in_a && in_b {
            want_i.push(n)
        }
        if in_a && !in_b {
            want_d.push(n)
        }
        if in_a != in_b {
            want_s.push(n)
        }
        n += 1
    }
    let u: BTreeSet<i64> = a.union(&b)
    let x: BTreeSet<i64> = a.intersection(&b)
    let d: BTreeSet<i64> = a.difference(&b)
    let sy: BTreeSet<i64> = a.symmetric_difference(&b)
    check(&mut failures, is_exactly(&u, &want_u), "union exacte et triée")
    check(&mut failures, is_exactly(&x, &want_i), "intersection exacte et triée")
    check(&mut failures, is_exactly(&d, &want_d), "différence exacte et triée")
    check(&mut failures, is_exactly(&sy, &want_s), "différence symétrique exacte et triée")
    check(&mut failures, x.is_subset(&a) && x.is_subset(&b) && !a.is_subset(&b) && a.is_superset(&x), "is_subset / is_superset")
    check(&mut failures, d.is_disjoint(&b) && !a.is_disjoint(&b), "is_disjoint")
    check(&mut failures, a.len() == 15 && b.len() == 10, "opérandes inchangés")
    let c: BTreeSet<i64> = a.clone_set()
    let av: Vec<i64> = a.to_vec()
    check(&mut failures, is_exactly(&c, &av), "clone_set / to_vec")

    // ===== textes (LeakSanitizer) =====
    let mut words: BTreeSet<string> = BTreeSet::new()
    words.insert(String.from("poire"))
    words.insert(String.from("abricot"))
    words.insert(String.from("pomme"))
    words.insert(String.from("poire"))
    check(&mut failures, words.len() == 3 && *words.first().unwrap() == "abricot" && *words.last().unwrap() == "pomme", "textes : triés, doublon ignoré")
    let mut others: BTreeSet<string> = BTreeSet::new()
    others.insert(String.from("kiwi"))
    others.insert(String.from("pomme"))
    let both: BTreeSet<string> = words.union(&others)
    let common: BTreeSet<string> = words.intersection(&others)
    let only: BTreeSet<string> = words.difference(&others)
    check(&mut failures, both.len() == 4 && common.len() == 1 && only.len() == 2, "textes : union / intersection / différence")
    check(&mut failures, *both.key_at(1) == "kiwi", "textes : ordre de l'union")
    let probe: string = String.from("pomme")
    check(&mut failures, words.remove(&probe) && words.len() == 2, "textes : remove")
    check(&mut failures, words.pop_first().unwrap() == "abricot", "textes : pop_first rend le texte")
    let listed: Vec<string> = both.to_vec()
    check(&mut failures, listed.len() == 4 && *listed.get(0) == "abricot", "textes : to_vec")

    // ===== structs à Ord et Clone du programme =====
    let mut pts: BTreeSet<Point> = BTreeSet::new()
    pts.insert(Point { x: 2, y: 1 })
    pts.insert(Point { x: 1, y: 9 })
    pts.insert(Point { x: 1, y: 3 })
    check(&mut failures, !pts.insert(Point { x: 1, y: 3 }), "struct : doublon")
    check(&mut failures, pts.key_at(0).y == 3 && pts.key_at(1).y == 9 && pts.key_at(2).x == 2, "struct : ordre lexicographique")
    let pts2: BTreeSet<Point> = pts.clone_set()
    check(&mut failures, pts2.len() == 3 && pts2.is_subset(&pts), "struct : clone_set")

    return finish(failures)
}
"####;

const TAS_BINAIRE: &str = r####"
use std::cmp::Ord;
use std::collections::binary_heap::BinaryHeap;
use std::collections::binary_heap::Reverse;
use std::collections::vec::Vec;

// ----- générateur pseudo-aléatoire à graine fixe (xorshift64) -----

struct Rng {
    state: u64,
}

fn rng_next(r: &mut Rng) -> u64 {
    let mut x: u64 = r.state
    x = x ^ (x << 13)
    x = x ^ (x >> 7)
    x = x ^ (x << 17)
    r.state = x
    return x
}

fn rng_below(r: &mut Rng, bound: i64) -> i64 {
    let x: u64 = rng_next(r)
    let b: u64 = try_as<u64>(bound).unwrap()
    return try_as<i64>(x % b).unwrap()
}

fn is_sorted_asc(v: &Vec<i64>) -> bool {
    let mut i: usize = 1
    while i < v.len() {
        if *v.get(i - 1) > *v.get(i) {
            return false
        }
        i += 1
    }
    return true
}

// Propriété de tas max sur le tableau `items`.
fn is_max_heap(h: &BinaryHeap<i64>) -> bool {
    let mut i: usize = 1
    while i < h.items.len() {
        let parent: usize = (i - 1) / 2
        if *h.items.get(parent) < *h.items.get(i) {
            return false
        }
        i += 1
    }
    return true
}

struct Task {
    priority: i64,
    name: string,
}

impl Ord for Task {
    fn less(&self, other: &Task) -> bool {
        return self.priority < other.priority
    }
}

fn make_task(priority: i64, name: &str) -> Task {
    return Task { priority: priority, name: String.from(name) }
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== tas vide =====
    let mut e: BinaryHeap<i64> = BinaryHeap::new()
    check(&mut failures, e.len() == 0 && e.is_empty(), "vide : len / is_empty")
    check(&mut failures, e.pop().is_none() && e.peek().is_none(), "vide : pop / peek")
    check(&mut failures, e.into_sorted_vec().len() == 0, "vide : into_sorted_vec")
    let e2: BinaryHeap<i64> = BinaryHeap::new()
    check(&mut failures, e2.into_vec().len() == 0, "vide : into_vec")

    // ===== capacité initiale =====
    let mut roomy: BinaryHeap<i64> = BinaryHeap::with_capacity(100)
    roomy.push(3)
    roomy.push(8)
    check(&mut failures, roomy.len() == 2 && *roomy.peek().unwrap() == 8, "with_capacity : tas utilisable")

    // ===== un élément, doublons =====
    let mut h: BinaryHeap<i64> = BinaryHeap::new()
    h.push(4)
    check(&mut failures, *h.peek().unwrap() == 4 && h.len() == 1, "un élément : peek")
    check(&mut failures, h.pop().unwrap() == 4 && h.is_empty() && h.pop().is_none(), "un élément : pop puis vide")
    h.push(5)
    h.push(5)
    h.push(5)
    h.push(1)
    check(&mut failures, h.len() == 4 && h.pop().unwrap() == 5 && h.pop().unwrap() == 5 && h.pop().unwrap() == 5 && h.pop().unwrap() == 1, "doublons : triplet puis le plus petit")

    // ===== 100 000 éléments aléatoires =====
    let mut rng: Rng = Rng { state: 88172645463325252 }
    let mut big: BinaryHeap<i64> = BinaryHeap::new()
    let mut reference: Vec<i64> = Vec::new()
    let mut i: i64 = 0
    while i < 100000 {
        let x: i64 = rng_below(&mut rng, 1000000)
        big.push(x)
        reference.push(x)
        i += 1
    }
    check(&mut failures, big.len() == 100000 && is_max_heap(&big), "100000 : propriété de tas après les push")
    reference.sort()
    check(&mut failures, *big.peek().unwrap() == *reference.get(99999), "100000 : peek = maximum")
    let mut popped_ok: bool = true
    let mut k: usize = 100000
    while k > 0 {
        k -= 1
        let top: i64 = big.pop().unwrap()
        if top != *reference.get(k) {
            popped_ok = false
        }
        if k % 20000 == 0 {
            if !is_max_heap(&big) {
                popped_ok = false
            }
        }
    }
    check(&mut failures, popped_ok && big.is_empty(), "100000 : pop rend l'ordre décroissant exact")

    // ===== into_sorted_vec, into_vec, from_vec =====
    let mut again: BinaryHeap<i64> = BinaryHeap::new()
    let mut r2: Rng = Rng { state: 2463534242 }
    let mut vals: Vec<i64> = Vec::new()
    i = 0
    while i < 50000 {
        let x: i64 = rng_below(&mut r2, 100000)
        again.push(x)
        vals.push(x)
        i += 1
    }
    vals.sort()
    let sorted: Vec<i64> = again.into_sorted_vec()
    let mut same: bool = sorted.len() == vals.len()
    k = 0
    while same && k < vals.len() {
        if *sorted.get(k) != *vals.get(k) {
            same = false
        }
        k += 1
    }
    check(&mut failures, same && is_sorted_asc(&sorted), "into_sorted_vec : croissant et identique au tri")
    let mut raw: Vec<i64> = Vec::new()
    i = 0
    while i < 30000 {
        raw.push(rng_below(&mut r2, 5000))
        i += 1
    }
    let built: BinaryHeap<i64> = BinaryHeap::from_vec(raw)
    check(&mut failures, built.len() == 30000 && is_max_heap(&built), "from_vec : tas valide en O(n)")
    let flat: Vec<i64> = built.into_vec()
    check(&mut failures, flat.len() == 30000, "into_vec : tous les éléments")
    let single: Vec<i64> = Vec::new()
    let from_empty: BinaryHeap<i64> = BinaryHeap::from_vec(single)
    check(&mut failures, from_empty.is_empty(), "from_vec : vide")

    // ===== file à priorité entrelacée, comparée à un modèle naïf =====
    let mut pq: BinaryHeap<i64> = BinaryHeap::new()
    let mut model: Vec<i64> = Vec::new()
    let mut mism: i64 = 0
    let mut op: i64 = 0
    while op < 20000 {
        if rng_below(&mut rng, 3) != 0 || model.len() == 0 {
            let x: i64 = rng_below(&mut rng, 500)
            pq.push(x)
            model.push(x)
        } else {
            // le maximum du modèle
            let mut best: usize = 0
            let mut m: usize = 1
            while m < model.len() {
                if *model.get(m) > *model.get(best) {
                    best = m
                }
                m += 1
            }
            let want: i64 = *model.get(best)
            let last: i64 = model.pop().unwrap()
            if best < model.len() {
                model.set(best, last)
            }
            if pq.pop().unwrap() != want {
                mism += 1
            }
        }
        if pq.len() != model.len() {
            mism += 1
        }
        op += 1
    }
    check(&mut failures, mism == 0, "modèle : 20000 push/pop entrelacés concordent")

    // ===== tas min par Reverse =====
    let mut mh: BinaryHeap<Reverse<i64>> = BinaryHeap::new()
    let mut mv: Vec<i64> = Vec::new()
    i = 0
    while i < 20000 {
        let x: i64 = rng_below(&mut rng, 100000)
        mh.push(Reverse { value: x })
        mv.push(x)
        i += 1
    }
    mv.sort()
    let mut min_ok: bool = true
    k = 0
    while k < mv.len() {
        let top: Reverse<i64> = mh.pop().unwrap()
        if top.value != *mv.get(k) {
            min_ok = false
        }
        k += 1
    }
    check(&mut failures, min_ok && mh.is_empty(), "Reverse : tas min rend l'ordre croissant")

    // ===== éléments à propriété (texte) : LeakSanitizer =====
    let mut tasks: BinaryHeap<Task> = BinaryHeap::new()
    tasks.push(make_task(2, "deux"))
    tasks.push(make_task(9, "neuf"))
    tasks.push(make_task(5, "cinq"))
    tasks.push(make_task(7, "sept"))
    check(&mut failures, tasks.peek().unwrap().name == "neuf", "tâches : peek rend la plus prioritaire")
    check(&mut failures, tasks.pop().unwrap().name == "neuf", "tâches : pop 1")
    check(&mut failures, tasks.pop().unwrap().name == "sept", "tâches : pop 2")
    let rest: Vec<Task> = tasks.into_sorted_vec()
    check(&mut failures, rest.len() == 2 && rest.get(0).name == "deux" && rest.get(1).name == "cinq", "tâches : into_sorted_vec croissant")
    // destruction d'un tas non vide
    let mut dropped: BinaryHeap<Task> = BinaryHeap::new()
    i = 0
    while i < 200 {
        dropped.push(make_task(i * 7 % 13, "x"))
        i += 1
    }
    check(&mut failures, dropped.len() == 200, "tâches : 200 éléments détruits avec le tas")
    let mut cleared: BinaryHeap<Task> = BinaryHeap::new()
    cleared.push(make_task(1, "a"))
    cleared.push(make_task(2, "b"))
    cleared.clear()
    check(&mut failures, cleared.is_empty() && cleared.pop().is_none(), "tâches : clear")

    // ===== tas min de tâches : Reverse d'un type à propriété =====
    let mut mt: BinaryHeap<Reverse<Task>> = BinaryHeap::new()
    mt.push(Reverse { value: make_task(8, "huit") })
    mt.push(Reverse { value: make_task(3, "trois") })
    mt.push(Reverse { value: make_task(6, "six") })
    let first: Reverse<Task> = mt.pop().unwrap()
    check(&mut failures, first.value.name == "trois" && mt.len() == 2, "Reverse<Task> : la moins prioritaire d'abord")

    // ===== chaînes, caractères et flottants =====
    let mut sh: BinaryHeap<string> = BinaryHeap::new()
    sh.push(String.from("poire"))
    sh.push(String.from("zebre"))
    sh.push(String.from("abricot"))
    check(&mut failures, sh.pop().unwrap() == "zebre" && sh.pop().unwrap() == "poire", "textes : ordre lexicographique décroissant")
    let mut fh: BinaryHeap<f64> = BinaryHeap::new()
    fh.push(2.5)
    fh.push(-1.0)
    fh.push(9.75)
    check(&mut failures, fh.pop().unwrap() == 9.75 && fh.pop().unwrap() == 2.5, "f64 : tas max")
    let mut ch: BinaryHeap<char> = BinaryHeap::new()
    ch.push('b')
    ch.push('z')
    ch.push('a')
    check(&mut failures, ch.pop().unwrap() == 'z', "char : tas max")

    return finish(failures)
}
"####;

#[test]
fn ensemble_de_hachage() {
    support::verifier(
        "collections_ordonnees_ensemble_de_hachage",
        ENSEMBLE_DE_HACHAGE,
    );
}

#[test]
fn table_ordonnee() {
    support::verifier("collections_ordonnees_table_ordonnee", TABLE_ORDONNEE);
}

#[test]
fn table_ordonnee_types_varies() {
    support::verifier(
        "collections_ordonnees_table_ordonnee_types_varies",
        TABLE_ORDONNEE_TYPES_VARIES,
    );
}

#[test]
fn ensemble_ordonne() {
    support::verifier("collections_ordonnees_ensemble_ordonne", ENSEMBLE_ORDONNE);
}

#[test]
fn tas_binaire() {
    support::verifier("collections_ordonnees_tas_binaire", TAS_BINAIRE);
}
