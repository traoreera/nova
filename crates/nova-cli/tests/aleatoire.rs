//! `std::random` (nova.md §23.33) : octets du système, générateur xoshiro256** déterministe (vecteurs de référence), tirages sans biais, mélange.

mod support;

const GENERATEUR_ET_OCTETS_DU_SYSTEME: &str = r####"
// Tests de `std::random` : vecteurs de référence de xoshiro256** (code C de
// Blackman et Vigna), aléa du système, cas limites, distributions.
use std::collections::vec::Vec;
use std::io::IoError;
use std::random;
use std::random::Rng;
use std::signal;
use std::signal::Signal;
use std::text;
use std::threading;
use std::threading::Thread;

fn i64_min() -> i64 {
    return 0 - 9223372036854775807 - 1
}

fn i64_max() -> i64 {
    return 9223372036854775807
}

fn zeros(count: usize) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::with_capacity(count)
    let mut i: usize = 0
    while i < count {
        out.push(0)
        i += 1
    }
    return out
}

fn errno_of(result: &Result<Vec<u8>, IoError>) -> i32 {
    match result {
        Ok(v) => { return 0 },
        Err(e) => { return e.code() },
    }
}

fn reference_vectors(failures: &mut i64) {
    // état {1, 2, 3, 4} : sorties publiées avec l'algorithme
    let mut r = Rng::from_state(1, 2, 3, 4).unwrap()
    check(failures, r.next_u64() == 11520, "état 1 2 3 4 : sortie 1")
    check(failures, r.next_u64() == 0, "état 1 2 3 4 : sortie 2")
    check(failures, r.next_u64() == 1509978240, "état 1 2 3 4 : sortie 3")
    check(failures, r.next_u64() == 1215971899390074240, "état 1 2 3 4 : sortie 4")
    check(failures, r.next_u64() == 1216172134540287360, "état 1 2 3 4 : sortie 5")
    check(failures, r.next_u64() == 607988272756665600, "état 1 2 3 4 : sortie 6")
    // graines étirées par SplitMix64
    let mut z = Rng::from_seed(0)
    check(failures, z.s0 == 0xe220a8397b1dcdaf, "graine 0 : s0 (SplitMix64)")
    check(failures, z.s1 == 0x6e789e6aa1b965f4, "graine 0 : s1")
    check(failures, z.s2 == 0x06c45d188009454f, "graine 0 : s2")
    check(failures, z.s3 == 0xf88bb8a8724c81ec, "graine 0 : s3")
    check(failures, z.next_u64() == 11091344671253066420, "graine 0 : sortie 1")
    check(failures, z.next_u64() == 13793997310169335082, "graine 0 : sortie 2")
    check(failures, z.next_u64() == 1900383378846508768, "graine 0 : sortie 3")
    check(failures, z.next_u64() == 7684712102626143532, "graine 0 : sortie 4")
    check(failures, z.next_u64() == 13521403990117723737, "graine 0 : sortie 5")
    let mut a = Rng::from_seed(1)
    check(failures, a.next_u64() == 12966619160104079557, "graine 1 : sortie 1")
    check(failures, a.next_u64() == 9600361134598540522, "graine 1 : sortie 2")
    check(failures, a.next_u64() == 10590380919521690900, "graine 1 : sortie 3")
    check(failures, a.next_u64() == 7218738570589545383, "graine 1 : sortie 4")
    check(failures, a.next_u64() == 12860671823995680371, "graine 1 : sortie 5")
    let mut b = Rng::from_seed(42)
    check(failures, b.next_u64() == 1546998764402558742, "graine 42 : sortie 1")
    check(failures, b.next_u64() == 6990951692964543102, "graine 42 : sortie 2")
    check(failures, b.next_u64() == 12544586762248559009, "graine 42 : sortie 3")
    check(failures, b.next_u64() == 17057574109182124193, "graine 42 : sortie 4")
    check(failures, b.next_u64() == 18295552978065317476, "graine 42 : sortie 5")
    let mut c = Rng::from_seed(0xdeadbeefcafef00d)
    check(failures, c.next_u64() == 11399401986271211195, "grande graine : sortie 1")
    check(failures, c.next_u64() == 1585385652154531860, "grande graine : sortie 2")
    check(failures, c.next_u64() == 10005412245774160782, "grande graine : sortie 3")
    // next_u32 = les 32 bits de poids fort
    let mut d = Rng::from_seed(1)
    check(failures, d.next_u32() == 3019026285, "next_u32 graine 1 : 1")
    check(failures, d.next_u32() == 2235258262, "next_u32 graine 1 : 2")
    check(failures, d.next_u32() == 2465765206, "next_u32 graine 1 : 3")
    // next_f64 : mêmes valeurs que le calcul C (53 bits / 2^53), à l'identique
    let mut f = Rng::from_seed(42)
    check(failures, f.next_f64() == text::parse_f64("0.083862971059882163").unwrap(), "next_f64 graine 42 : 1")
    check(failures, f.next_f64() == text::parse_f64("0.37898025066266861").unwrap(), "next_f64 graine 42 : 2")
    check(failures, f.next_f64() == text::parse_f64("0.68004341102813937").unwrap(), "next_f64 graine 42 : 3")
    // range(0, 6) tiré de la graine 7 : mêmes valeurs que le rejet en C
    let mut g = Rng::from_seed(7)
    let expected: [i64; 10] = [0, 2, 0, 4, 2, 5, 4, 4, 4, 1]
    let mut i: usize = 0
    let mut same: bool = true
    while i < 10 {
        if g.range(0, 6) != expected[i] {
            same = false
        }
        i += 1
    }
    check(failures, same, "range(0, 6) graine 7 : suite de référence")
}

fn state_and_determinism(failures: &mut i64) {
    check(failures, Rng::from_state(0, 0, 0, 0).is_none(), "état nul refusé")
    check(failures, Rng::from_state(0, 0, 0, 1).is_some(), "état non nul accepté")
    let mut a = Rng::from_seed(99)
    let mut b = Rng::from_seed(99)
    let mut other = Rng::from_seed(100)
    let mut equal: bool = true
    let mut different: bool = false
    let mut i: usize = 0
    while i < 1000 {
        let x: u64 = a.next_u64()
        if x != b.next_u64() {
            equal = false
        }
        if x != other.next_u64() {
            different = true
        }
        i += 1
    }
    check(failures, equal, "même graine, même suite (1000 tirages)")
    check(failures, different, "graines différentes, suites différentes")
    // from_seed(0) ne donne pas l'état nul : la suite n'est pas constante
    let mut z = Rng::from_seed(0)
    let first: u64 = z.next_u64()
    check(failures, first != z.next_u64(), "graine 0 : pas de suite constante")
}

fn ranges(failures: &mut i64) {
    let mut r = Rng::from_seed(2024)
    // intervalles vides ou inversés : valeur définie `lo`, jamais de panique
    check(failures, r.range(5, 5) == 5, "range(5, 5) = 5")
    check(failures, r.range(9, 2) == 9, "range(9, 2) = lo")
    check(failures, r.range(0, 0) == 0, "range(0, 0) = 0")
    check(failures, r.range(i64_max(), i64_min()) == i64_max(), "range(max, min) = lo")
    check(failures, r.try_range(5, 5).is_none(), "try_range(5, 5) = None")
    check(failures, r.try_range(9, 2).is_none(), "try_range(9, 2) = None")
    check(failures, r.try_range(2, 9).is_some(), "try_range(2, 9) = Some")
    // intervalle d'un seul élément
    check(failures, r.range(7, 8) == 7, "range(7, 8) = 7")
    check(failures, r.range(0 - 1, 0) == 0 - 1, "range(-1, 0) = -1")
    check(failures, r.range(i64_min(), i64_min() + 1) == i64_min(), "range(min, min+1) = min")
    check(failures, r.range(i64_max() - 1, i64_max()) == i64_max() - 1, "range(max-1, max) = max-1")
    // l'intervalle vide ne consomme aucun tirage
    let mut p = Rng::from_seed(5)
    let mut q = Rng::from_seed(5)
    let skipped: i64 = p.range(3, 3)
    check(failures, p.next_u64() == q.next_u64(), "intervalle vide : aucun tirage consommé")
    // bornes négatives et couverture complète de [-3, 3)
    let mut seen: [i64; 6] = [0, 0, 0, 0, 0, 0]
    let mut inside: bool = true
    let mut n: usize = 0
    while n < 6000 {
        let v: i64 = r.range(0 - 3, 3)
        if v < 0 - 3 || v >= 3 {
            inside = false
        } else {
            let slot: usize = try_as<usize>(v + 3).unwrap()
            seen[slot] += 1
        }
        n += 1
    }
    check(failures, inside, "range(-3, 3) reste dans [-3, 3)")
    let mut all: bool = true
    let mut k: usize = 0
    while k < 6 {
        if seen[k] < 800 || seen[k] > 1200 {
            all = false
        }
        k += 1
    }
    check(failures, all, "range(-3, 3) : les six valeurs sortent environ 1000 fois")
    // plage entière de i64 : aucune panique, résultat dans l'intervalle
    let mut wide: bool = true
    let mut j: usize = 0
    while j < 2000 {
        let v: i64 = r.range(i64_min(), i64_max())
        if v == i64_max() {
            wide = false
        }
        j += 1
    }
    check(failures, wide, "range(min, max) : jamais max (exclu)")
    // grande étendue, qui déborderait un i64 : [-4e18, 4e18)
    let lo: i64 = 0 - 4000000000000000000
    let hi: i64 = 4000000000000000000
    let mut below: i64 = 0
    let mut bounded: bool = true
    let mut m: usize = 0
    while m < 4000 {
        let v: i64 = r.range(lo, hi)
        if v < lo || v >= hi {
            bounded = false
        }
        if v < 0 {
            below += 1
        }
        m += 1
    }
    check(failures, bounded, "range(-4e18, 4e18) borné")
    check(failures, below > 1800 && below < 2200, "range(-4e18, 4e18) : environ la moitié de négatifs")
    // below
    check(failures, r.below(0) == 0, "below(0) = 0")
    check(failures, r.below(1) == 0, "below(1) = 0")
    let mut under: bool = true
    let mut t: usize = 0
    while t < 1000 {
        if r.below(13) >= 13 {
            under = false
        }
        t += 1
    }
    check(failures, under, "below(13) < 13")
}

fn distribution(failures: &mut i64) {
    // 100 000 tirages sur 10 cases : attendu 10 000 par case (écart type ~95)
    let mut r = Rng::from_seed(12345)
    let mut counts: [i64; 10] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    let mut n: usize = 0
    while n < 100000 {
        let slot: usize = try_as<usize>(r.range(0, 10)).unwrap()
        counts[slot] += 1
        n += 1
    }
    let mut ok: bool = true
    let mut worst: i64 = 0
    let mut i: usize = 0
    while i < 10 {
        let gap: i64 = counts[i] - 10000
        let mut size: i64 = gap
        if size < 0 {
            size = 0 - size
        }
        if size > worst {
            worst = size
        }
        if size > 500 {
            ok = false
        }
        i += 1
    }
    print("écart maximal sur 10 cases :", worst)
    check(failures, ok, "100 000 tirages sur 10 cases : chaque case à 10 000 ± 500")
    // un diviseur qui ne divise pas 2^64 : sans rejet, les petites valeurs seraient
    // deux fois plus fréquentes (modulo 3·2^62) ; ici un tiers sous 2^62
    let mut s = Rng::from_seed(777)
    let modulus: u64 = 0xc000000000000000
    let half: u64 = 0x4000000000000000
    let mut low: i64 = 0
    let mut j: usize = 0
    while j < 100000 {
        if s.below(modulus) < half {
            low += 1
        }
        j += 1
    }
    print("part basse (attendu ~33333) :", low)
    check(failures, low > 32000 && low < 34700, "below(3·2^62) : pas de biais de modulo")
    // booléens
    let mut b = Rng::from_seed(31)
    let mut heads: i64 = 0
    let mut k: usize = 0
    while k < 100000 {
        if b.next_bool() {
            heads += 1
        }
        k += 1
    }
    check(failures, heads > 49000 && heads < 51000, "next_bool : 50 000 ± 1000 sur 100 000")
    // flottants : dans [0, 1), moyenne près de 0,5
    let mut f = Rng::from_seed(9)
    let mut sum: f64 = 0.0
    let mut inside: bool = true
    let mut x: usize = 0
    while x < 100000 {
        let v: f64 = f.next_f64()
        if v < 0.0 || v >= 1.0 {
            inside = false
        }
        sum = sum + v
        x += 1
    }
    check(failures, inside, "next_f64 dans [0, 1)")
    check(failures, sum > 49500.0 && sum < 50500.0, "next_f64 : moyenne proche de 0,5")
    // chance
    let mut c = Rng::from_seed(3)
    let mut hits: i64 = 0
    let mut y: usize = 0
    while y < 100000 {
        if c.chance(0.25) {
            hits += 1
        }
        y += 1
    }
    check(failures, hits > 24000 && hits < 26000, "chance(0.25) : environ 25 000 sur 100 000")
    check(failures, !c.chance(0.0), "chance(0.0) est faux")
    check(failures, c.chance(1.0), "chance(1.0) est vrai")
}

fn sorted_copy(v: &Vec<i64>) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new()
    let mut i: usize = 0
    while i < v.len() {
        out.push(*v.get(i))
        i += 1
    }
    out.sort()
    return out
}

fn shuffling(failures: &mut i64) {
    let mut r = Rng::from_seed(11)
    // vides et singletons : rien ne se passe
    let mut empty: Vec<i64> = Vec::new()
    r.shuffle(&mut empty)
    check(failures, empty.len() == 0, "shuffle d'un vecteur vide")
    let mut one: Vec<i64> = Vec::new()
    one.push(42)
    r.shuffle(&mut one)
    check(failures, one.len() == 1 && *one.get(0) == 42, "shuffle d'un singleton")
    // une permutation : mêmes éléments
    let mut v: Vec<i64> = Vec::new()
    let mut i: i64 = 0
    while i < 50 {
        v.push(i)
        i += 1
    }
    r.shuffle(&mut v)
    let ordered: Vec<i64> = sorted_copy(&v)
    let mut intact: bool = ordered.len() == 50
    let mut k: usize = 0
    while k < ordered.len() {
        if *ordered.get(k) != try_as<i64>(k).unwrap() {
            intact = false
        }
        k += 1
    }
    check(failures, intact, "shuffle conserve les éléments")
    let mut moved: bool = false
    let mut j: usize = 0
    while j < 50 {
        if *v.get(j) != try_as<i64>(j).unwrap() {
            moved = true
        }
        j += 1
    }
    check(failures, moved, "shuffle de 50 éléments change l'ordre")
    // déterminisme
    let mut a: Vec<i64> = Vec::new()
    let mut b: Vec<i64> = Vec::new()
    let mut n: i64 = 0
    while n < 20 {
        a.push(n)
        b.push(n)
        n += 1
    }
    let mut ra = Rng::from_seed(5)
    let mut rb = Rng::from_seed(5)
    ra.shuffle(&mut a)
    rb.shuffle(&mut b)
    let mut same: bool = true
    let mut m: usize = 0
    while m < 20 {
        if *a.get(m) != *b.get(m) {
            same = false
        }
        m += 1
    }
    check(failures, same, "shuffle déterministe pour une graine donnée")
    // uniformité : les 6 permutations de [0, 1, 2], 60 000 fois (10 000 chacune)
    let mut counts: [i64; 6] = [0, 0, 0, 0, 0, 0]
    let mut t: usize = 0
    let mut u = Rng::from_seed(2)
    while t < 60000 {
        let mut p: Vec<i64> = Vec::new()
        p.push(0)
        p.push(1)
        p.push(2)
        u.shuffle(&mut p)
        let code: i64 = *p.get(0) * 3 + *p.get(1)
        // codes : 012→1, 021→2, 102→3, 120→5, 201→6, 210→7
        let mut slot: usize = 0
        if code == 1 {
            slot = 0
        } else if code == 2 {
            slot = 1
        } else if code == 3 {
            slot = 2
        } else if code == 5 {
            slot = 3
        } else if code == 6 {
            slot = 4
        } else {
            slot = 5
        }
        counts[slot] += 1
        t += 1
    }
    let mut uniform: bool = true
    let mut q: usize = 0
    while q < 6 {
        if counts[q] < 9500 || counts[q] > 10500 {
            uniform = false
        }
        q += 1
    }
    check(failures, uniform, "shuffle : les 6 permutations de 3 éléments à 10 000 ± 500")
    // éléments possédés (libération contrôlée par LeakSanitizer)
    let mut words: Vec<string> = Vec::new()
    words.push(String.from("a"))
    words.push(String.from("bb"))
    words.push(String.from("ccc"))
    words.push(String.from("dddd"))
    words.push(String.from("eeeee"))
    r.shuffle(&mut words)
    let mut total: usize = 0
    let mut w: usize = 0
    while w < words.len() {
        total += mem.str_len(words.get(w))
        w += 1
    }
    check(failures, words.len() == 5 && total == 15, "shuffle de string possédées")
}

fn choosing(failures: &mut i64) {
    let mut r = Rng::from_seed(8)
    let empty: Vec<i64> = Vec::new()
    check(failures, r.choose(&empty).is_none(), "choose dans un vecteur vide = None")
    let mut one: Vec<i64> = Vec::new()
    one.push(7)
    check(failures, *r.choose(&one).unwrap() == 7, "choose dans un singleton")
    let mut four: Vec<i64> = Vec::new()
    four.push(10)
    four.push(20)
    four.push(30)
    four.push(40)
    let mut counts: [i64; 4] = [0, 0, 0, 0]
    let mut n: usize = 0
    while n < 40000 {
        let picked: i64 = *r.choose(&four).unwrap()
        let slot: usize = try_as<usize>(picked / 10 - 1).unwrap()
        counts[slot] += 1
        n += 1
    }
    let mut ok: bool = true
    let mut i: usize = 0
    while i < 4 {
        if counts[i] < 9400 || counts[i] > 10600 {
            ok = false
        }
        i += 1
    }
    check(failures, ok, "choose : 4 éléments à 10 000 ± 600")
}

fn filling(failures: &mut i64) {
    let mut r = Rng::from_seed(1)
    let mut empty: Vec<u8> = Vec::new()
    r.fill_bytes(&mut empty)
    check(failures, empty.len() == 0, "fill_bytes d'un vecteur vide")
    // les 8 premiers octets sont le premier mot, poids faible d'abord
    let mut buffer: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < 8 {
        buffer.push(0)
        i += 1
    }
    r.fill_bytes(&mut buffer)
    let mut word: u64 = 0
    let mut k: usize = 8
    while k > 0 {
        k -= 1
        let byte: u8 = *buffer.get(k)
        word = (word << 8) | (byte as u64)
    }
    check(failures, word == 12966619160104079557, "fill_bytes : octets du premier mot (petit-boutiste)")
    // longueurs qui ne sont pas des multiples de 8
    let mut lengths: [usize; 6] = [1, 7, 9, 15, 17, 1000]
    let mut ok: bool = true
    let mut l: usize = 0
    while l < 6 {
        let mut v: Vec<u8> = Vec::new()
        let mut z: usize = 0
        while z < lengths[l] {
            v.push(0)
            z += 1
        }
        r.fill_bytes(&mut v)
        let mut any: bool = false
        let mut s: usize = 0
        while s < v.len() {
            if *v.get(s) != 0 {
                any = true
            }
            s += 1
        }
        if v.len() != lengths[l] || (lengths[l] >= 7 && !any) {
            ok = false
        }
        l += 1
    }
    check(failures, ok, "fill_bytes : longueurs 1, 7, 9, 15, 17, 1000")
}

fn system_bytes(failures: &mut i64) {
    let none = random::bytes(0)
    check(failures, none.is_ok() && none.unwrap().len() == 0, "bytes(0) = vide")
    let one = random::bytes(1).unwrap()
    check(failures, one.len() == 1, "bytes(1)")
    let x = random::bytes(16).unwrap()
    let y = random::bytes(16).unwrap()
    let mut differ: bool = false
    let mut i: usize = 0
    while i < 16 {
        if *x.get(i) != *y.get(i) {
            differ = true
        }
        i += 1
    }
    check(failures, x.len() == 16 && y.len() == 16 && differ, "bytes(16) deux fois : valeurs différentes")
    // un million d'octets : moyenne près de 127,5 et chaque valeur d'octet présente
    let big = random::bytes(1000000).unwrap()
    check(failures, big.len() == 1000000, "bytes(1 000 000) : longueur")
    let mut sum: i64 = 0
    let mut counts: Vec<i64> = zeros(256)
    let mut j: usize = 0
    while j < big.len() {
        let b: u8 = *big.get(j)
        sum += b as i64
        let slot: usize = b as usize
        let before: i64 = *counts.get(slot)
        counts.set(slot, before + 1)
        j += 1
    }
    print("moyenne des octets :", sum / 1000000)
    check(failures, sum > 126900000 && sum < 128100000, "bytes(1 000 000) : moyenne proche de 127,5")
    let mut every: bool = true
    let mut c: usize = 0
    while c < 256 {
        if *counts.get(c) < 3300 || *counts.get(c) > 4500 {
            every = false
        }
        c += 1
    }
    check(failures, every, "bytes(1 000 000) : chaque valeur ~3906 fois")
    // bornes
    let limit: usize = random::max_bytes()
    let over = random::bytes(limit + 1)
    check(failures, over.is_err() && errno_of(&over) == 22, "bytes(max + 1) : Err(EINVAL), rien d'alloué")
    let huge = random::bytes(18446744073709551615)
    check(failures, huge.is_err(), "bytes(usize::MAX) : Err sans allouer")
    let edge = random::bytes(limit)
    check(failures, edge.is_ok() && edge.unwrap().len() == limit, "bytes(max_bytes) : accepté")
    // repli /dev/urandom
    let u0 = random::bytes_urandom(0).unwrap()
    check(failures, u0.len() == 0, "bytes_urandom(0)")
    let u = random::bytes_urandom(5000).unwrap()
    let mut nonzero: bool = false
    let mut p: usize = 0
    while p < u.len() {
        if *u.get(p) != 0 {
            nonzero = true
        }
        p += 1
    }
    check(failures, u.len() == 5000 && nonzero, "bytes_urandom(5000)")
    let uover = random::bytes_urandom(limit + 1)
    check(failures, uover.is_err(), "bytes_urandom(max + 1) : Err")
}

fn from_os(failures: &mut i64) {
    let mut a = Rng::from_os().unwrap()
    let mut b = Rng::from_os().unwrap()
    check(failures, a.next_u64() != b.next_u64(), "from_os : deux générateurs différents")
    let mut inside: bool = true
    let mut i: usize = 0
    while i < 1000 {
        let v: i64 = a.range(0 - 5, 5)
        if v < 0 - 5 || v >= 5 {
            inside = false
        }
        i += 1
    }
    check(failures, inside, "from_os : range borné")
}

// Un thread qui envoie en rafale SIGUSR1 au processus.
fn hammer(count: i64) -> i64 {
    let mut i: i64 = 0
    let mut sent: i64 = 0
    while i < count {
        if signal::send_process(Signal::User1).is_ok() {
            sent += 1
        }
        threading::sleep_ms(1)
        i += 1
    }
    return sent
}

fn interrupted_reads(failures: &mut i64) {
    // le gestionnaire (sans SA_RESTART) interrompt les appels système de ce
    // thread : `bytes` doit reprendre sur EINTR et les lectures partielles
    signal::watch(Signal::User1).unwrap()
    let worker: fn(i64) -> i64 = hammer
    let t: Thread<i64> = threading::spawn(worker, 300)
    let mut good: bool = true
    let mut rounds: usize = 0
    while rounds < 20 {
        match random::bytes(8000000) {
            Ok(v) => {
                if v.len() != 8000000 {
                    good = false
                }
            },
            Err(e) => { good = false },
        }
        rounds += 1
    }
    let sent: i64 = t.join()
    print("signaux envoyés pendant les lectures :", sent)
    check(failures, good, "bytes(8 Mo) × 20 sous rafale de signaux : toujours complet")
    check(failures, sent == 300, "la rafale a bien envoyé 300 signaux")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    reference_vectors(&mut failures)
    state_and_determinism(&mut failures)
    ranges(&mut failures)
    distribution(&mut failures)
    shuffling(&mut failures)
    choosing(&mut failures)
    filling(&mut failures)
    system_bytes(&mut failures)
    from_os(&mut failures)
    interrupted_reads(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn generateur_et_octets_du_systeme() {
    support::verifier(
        "aleatoire_generateur_et_octets_du_systeme",
        GENERATEUR_ET_OCTETS_DU_SYSTEME,
    );
}
