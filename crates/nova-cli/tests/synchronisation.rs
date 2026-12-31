//! Synchronisation étendue (nova.md §23.39) : `RwLock`, `Barrier`, `Once`, `Semaphore` et `ThreadPool`.

mod support;

const VERROUS_BARRIERE_ET_SEMAPHORE: &str = r####"
use std::threading::Shared;
use std::threading::AtomicI64;
use std::threading::Thread;
use std::threading::spawn;
use std::threading::sleep_ms;
use std::threading::sync::RwLock;
use std::threading::sync::ReadGuard;
use std::threading::sync::WriteGuard;
use std::threading::sync::Barrier;
use std::threading::sync::Once;
use std::threading::sync::Semaphore;
use std::collections::vec::Vec;

// Une garde passée par valeur est détruite à l'entrée : « relâche » sans bloc.
fn release_read(guard: ReadGuard<i64>) {
}

fn release_write(guard: WriteGuard<i64>) {
}

fn hold_forever_ish(guard: ReadGuard<i64>) -> i64 {
    return *guard.get()
}

// Attend (au plus ~10 s) qu'une condition portant sur un compteur soit vraie.
fn wait_until_at_least(cell: &Shared<AtomicI64>, target: i64) -> bool {
    let mut tries: i64 = 0
    while tries < 10000 {
        if cell.get().load() >= target {
            return true
        }
        sleep_ms(1)
        tries += 1
    }
    return false
}

// ===================== RwLock =====================

struct Pair {
    a: i64,
    b: i64,
}

// ----- lecteurs simultanés, prouvés par une barrière tenue sous la garde -----

struct OverlapArg {
    lock: Shared<RwLock<i64>>,
    gate: Shared<Barrier>,
    inside: Shared<AtomicI64>,
}

fn overlap_reader(a: OverlapArg) -> i64 {
    let guard = a.lock.get().read()
    a.inside.get().fetch_add(1)
    // tous les lecteurs doivent tenir la garde EN MÊME TEMPS pour passer
    a.gate.get().wait()
    return a.inside.get().load() + *guard.get() * 0
}

// ----- écrivains exclusifs et lecteurs cohérents -----

struct RwArg {
    lock: Shared<RwLock<Pair>>,
    bad: Shared<AtomicI64>,
    rounds: i64,
}

fn pair_writer(a: RwArg) -> i64 {
    let mut k: i64 = 0
    while k < a.rounds {
        let mut guard = a.lock.get().write()
        let p: &mut Pair = guard.get_mut()
        p.a += 1
        // fenêtre où `a` et `b` diffèrent : un lecteur ne doit jamais la voir
        if k % 25 == 0 {
            sleep_ms(1)
        }
        p.b += 1
        k += 1
    }
    return a.rounds
}

fn pair_reader(a: RwArg) -> i64 {
    let mut seen: i64 = 0
    let mut k: i64 = 0
    while k < a.rounds {
        let guard = a.lock.get().read()
        if guard.get().a != guard.get().b {
            a.bad.get().fetch_add(1)
        }
        seen += guard.get().a
        k += 1
    }
    return seen
}

// ----- compteur simple sous écriture (lecture-modification-écriture) -----

struct CounterArg {
    lock: Shared<RwLock<i64>>,
    rounds: i64,
}

fn counter_writer(a: CounterArg) -> i64 {
    let mut k: i64 = 0
    while k < a.rounds {
        let mut guard = a.lock.get().write()
        let next: i64 = *guard.get() + 1
        if k % 100 == 0 {
            sleep_ms(1)
        }
        guard.set(next)
        k += 1
    }
    return 0
}

// ----- écrivain en attente -----

struct WaitingWriter {
    lock: Shared<RwLock<i64>>,
    done: Shared<AtomicI64>,
}

fn blocked_writer(a: WaitingWriter) -> i64 {
    let mut guard = a.lock.get().write()
    guard.set(99)
    a.done.get().store(1)
    return 0
}

// ----- vecteur partagé sous écriture -----

struct VecArg {
    lock: Shared<RwLock<Vec<i64>>>,
    base: i64,
}

fn vec_writer(a: VecArg) -> i64 {
    let mut k: i64 = 0
    while k < 250 {
        let mut guard = a.lock.get().write()
        let v: &mut Vec<i64> = guard.get_mut()
        v.push(a.base + k)
        k += 1
    }
    return 0
}

// ===================== Barrière =====================

struct RoundArg {
    gate: Shared<Barrier>,
    counter: Shared<AtomicI64>,
    leaders: Shared<AtomicI64>,
    bad: Shared<AtomicI64>,
    parties: i64,
    rounds: i64,
}

fn round_worker(a: RoundArg) -> i64 {
    let mut round: i64 = 0
    while round < a.rounds {
        a.counter.get().fetch_add(1)
        if a.gate.get().wait() {
            a.leaders.get().fetch_add(1)
        }
        // tous les incréments du tour sont visibles après la barrière
        if a.counter.get().load() != a.parties * (round + 1) {
            a.bad.get().fetch_add(1)
        }
        // deuxième barrière : personne n'entame le tour suivant trop tôt
        a.gate.get().wait()
        round += 1
    }
    return 0
}

// ===================== Once =====================

struct OnceArg {
    once: Shared<Once>,
    runs: Shared<AtomicI64>,
    winners: Shared<AtomicI64>,
    start: Shared<Barrier>,
    bad: Shared<AtomicI64>,
}

fn slow_init(runs: Shared<AtomicI64>) {
    sleep_ms(30)
    runs.get().fetch_add(1)
}

fn once_worker(a: OnceArg) -> i64 {
    a.start.get().wait()
    let ran: bool = a.once.get().call_once_with(slow_init, a.runs.clone())
    if ran {
        a.winners.get().fetch_add(1)
    }
    // au retour de `call_once_with`, l'action est terminée pour tout le monde
    if a.runs.get().load() != 1 || !a.once.get().is_completed() {
        a.bad.get().fetch_add(1)
    }
    return 0
}

fn marker_action() {
    let wrote = std::filesystem::append("/tmp/nova_sync_once_marker.txt", "x")
}

// ===================== Sémaphore =====================

struct HoldArg {
    sem: Shared<Semaphore>,
    entered: Shared<Barrier>,
    leave: Shared<Barrier>,
}

fn permit_holder(a: HoldArg) -> i64 {
    let permit = a.sem.get().permit()
    a.entered.get().wait()
    a.leave.get().wait()
    return 0
}

struct LimitArg {
    sem: Shared<Semaphore>,
    inside: Shared<AtomicI64>,
    peak: Shared<AtomicI64>,
    ran: Shared<AtomicI64>,
}

fn limited_worker(a: LimitArg) -> i64 {
    let permit = a.sem.get().permit()
    let now: i64 = a.inside.get().fetch_add(1) + 1
    // pic = max(pic, now)
    let mut seen: i64 = a.peak.get().load()
    while now > seen {
        let found: i64 = a.peak.get().compare_swap(seen, now)
        if found == seen {
            seen = now
        } else {
            seen = found
        }
    }
    sleep_ms(4)
    a.inside.get().fetch_add(-1)
    a.ran.get().fetch_add(1)
    return 0
}

struct PingArg {
    mine: Shared<Semaphore>,
    theirs: Shared<Semaphore>,
    log: Shared<AtomicI64>,
    rounds: i64,
    ping: bool,
}

// Deux threads se renvoient la main 1000 fois : le journal vaut
// 1·p + 2·q : ping ajoute 1 puis pong ajoute 2, jamais deux fois de suite.
fn ping_pong(a: PingArg) -> i64 {
    let mut k: i64 = 0
    while k < a.rounds {
        a.mine.get().acquire()
        if a.ping {
            // le dernier ajout doit être celui de pong (ou rien au début)
            let last: i64 = a.log.get().load() % 3
            if last != 0 {
                a.log.get().fetch_add(1000000)
            }
            a.log.get().fetch_add(1)
            a.log.get().fetch_add(0)
        } else {
            a.log.get().fetch_add(2)
        }
        a.theirs.get().release()
        k += 1
    }
    return 0
}

struct DrainArg {
    sem: Shared<Semaphore>,
    got: Shared<AtomicI64>,
    want: i64,
}

fn drain_worker(a: DrainArg) -> i64 {
    let mut k: i64 = 0
    while k < a.want {
        a.sem.get().acquire()
        a.got.get().fetch_add(1)
        k += 1
    }
    return 0
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===================== RwLock =====================
    let lock: RwLock<i64> = RwLock::new(5)
    check(&mut failures, lock.readers() == 0 && lock.writers_waiting() == 0, "RwLock : état initial")
    let r1 = lock.read()
    let r2 = lock.read()
    let r3 = lock.read()
    check(&mut failures, *r1.get() == 5 && *r2.get() == 5 && *r3.get() == 5, "RwLock : trois lecteurs lisent la même valeur")
    check(&mut failures, lock.readers() == 3, "RwLock : trois lecteurs comptés")
    check(&mut failures, lock.try_write().is_none(), "RwLock : try_write refusé tant que des lecteurs tiennent")
    check(&mut failures, lock.try_read().is_some(), "RwLock : try_read accepté entre lecteurs")
    release_read(r1)
    release_read(r2)
    check(&mut failures, lock.readers() == 1 && lock.try_write().is_none(), "RwLock : un lecteur restant bloque encore l'écrivain")
    release_read(r3)
    check(&mut failures, lock.readers() == 0, "RwLock : plus de lecteur")
    let mut w = lock.try_write().unwrap()
    w.set(7)
    check(&mut failures, lock.try_read().is_none() && lock.try_write().is_none(), "RwLock : écrivain actif : ni lecteur ni autre écrivain")
    check(&mut failures, *w.get() == 7, "RwLock : écrivain lit sa valeur")
    release_write(w)
    let again = lock.read()
    check(&mut failures, *again.get() == 7, "RwLock : valeur écrite visible")
    release_read(again)

    // lecteurs simultanés (barrière sous garde) : 6 threads
    let lock_one: RwLock<i64> = RwLock::new(1)
    let shared_lock: Shared<RwLock<i64>> = Shared::new(lock_one)
    let overlap_gate: Shared<Barrier> = Shared::new(Barrier::new(6))
    let inside: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let mut readers: Vec<Thread<i64>> = Vec::new()
    let mut t: i64 = 0
    while t < 6 {
        let entry: fn(OverlapArg) -> i64 = overlap_reader
        readers.push(spawn(entry, OverlapArg { lock: shared_lock.clone(), gate: overlap_gate.clone(), inside: inside.clone() }))
        t += 1
    }
    let mut all_six: bool = true
    while readers.len() > 0 {
        let seen: i64 = readers.pop().unwrap().join()
        if seen != 6 {
            all_six = false
        }
    }
    check(&mut failures, all_six, "RwLock : 6 lecteurs tiennent la garde simultanément")

    // écrivains exclusifs, lecteurs cohérents
    let pair_lock: Shared<RwLock<Pair>> = Shared::new(RwLock::new(Pair { a: 0, b: 0 }))
    let bad: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let mut workers: Vec<Thread<i64>> = Vec::new()
    t = 0
    while t < 4 {
        let wentry: fn(RwArg) -> i64 = pair_writer
        workers.push(spawn(wentry, RwArg { lock: pair_lock.clone(), bad: bad.clone(), rounds: 500 }))
        let rentry: fn(RwArg) -> i64 = pair_reader
        workers.push(spawn(rentry, RwArg { lock: pair_lock.clone(), bad: bad.clone(), rounds: 3000 }))
        t += 1
    }
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    let final_pair = pair_lock.get().read()
    check(&mut failures, bad.get().load() == 0, "RwLock : aucun lecteur n'a vu un état intermédiaire")
    check(&mut failures, final_pair.get().a == 2000 && final_pair.get().b == 2000, "RwLock : 4 écrivains × 500 = 2000 des deux compteurs")
    release_pair(final_pair)

    // lecture-modification-écriture par 6 threads
    let lock_zero: RwLock<i64> = RwLock::new(0)
    let counter_lock: Shared<RwLock<i64>> = Shared::new(lock_zero)
    t = 0
    while t < 6 {
        let centry: fn(CounterArg) -> i64 = counter_writer
        workers.push(spawn(centry, CounterArg { lock: counter_lock.clone(), rounds: 400 }))
        t += 1
    }
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    let counted = counter_lock.get().read()
    check(&mut failures, *counted.get() == 2400, "RwLock : 6 écrivains × 400 incréments exacts (exclusion)")
    release_read(counted)

    // un écrivain en attente bloque les nouveaux lecteurs, passe dès que les lecteurs sortent
    let lock_w: RwLock<i64> = RwLock::new(1)
    let wlock: Shared<RwLock<i64>> = Shared::new(lock_w)
    let done: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let held = wlock.get().read()
    let wentry2: fn(WaitingWriter) -> i64 = blocked_writer
    let writer: Thread<i64> = spawn(wentry2, WaitingWriter { lock: wlock.clone(), done: done.clone() })
    let mut waited: i64 = 0
    while wlock.get().writers_waiting() == 0 && waited < 10000 {
        sleep_ms(1)
        waited += 1
    }
    check(&mut failures, wlock.get().writers_waiting() == 1, "RwLock : l'écrivain est bloqué en attente")
    check(&mut failures, wlock.get().try_read().is_none(), "RwLock : un écrivain en attente refuse les nouveaux lecteurs")
    sleep_ms(30)
    check(&mut failures, done.get().load() == 0, "RwLock : l'écrivain n'a pas avancé pendant que le lecteur tient")
    release_read(held)
    writer.join()
    check(&mut failures, done.get().load() == 1 && wlock.get().writers_waiting() == 0, "RwLock : l'écrivain passe après la sortie du lecteur")
    let after = wlock.get().read()
    check(&mut failures, *after.get() == 99, "RwLock : valeur de l'écrivain visible")
    release_read(after)

    // valeurs à propriété : vecteur partagé, texte
    let initial: Vec<i64> = Vec::new()
    let lock_v: RwLock<Vec<i64>> = RwLock::new(initial)
    let vec_lock: Shared<RwLock<Vec<i64>>> = Shared::new(lock_v)
    t = 0
    while t < 4 {
        let ventry: fn(VecArg) -> i64 = vec_writer
        workers.push(spawn(ventry, VecArg { lock: vec_lock.clone(), base: t * 1000 }))
        t += 1
    }
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    let vguard = vec_lock.get().read()
    let mut vsum: i64 = 0
    let mut vi: usize = 0
    while vi < vguard.get().len() {
        vsum += *vguard.get().get(vi)
        vi += 1
    }
    check(&mut failures, vguard.get().len() == 1000 && vsum == 4 * 31125 + 250 * (0 + 1000 + 2000 + 3000), "RwLock<Vec> : 1000 éléments poussés par 4 threads")
    let text_lock: RwLock<string> = RwLock::new(String.from("avant"))
    let mut tw = text_lock.write()
    tw.set(String.from("après"))
    check(&mut failures, *tw.get() == "après", "RwLock<string> : set remplace et détruit l'ancien")

    // ===================== Barrière =====================
    let solo: Barrier = Barrier::new(1)
    check(&mut failures, solo.wait() && solo.wait() && solo.parties() == 1, "Barrier : une partie passe tout de suite (chef de file)")
    check(&mut failures, Barrier::new(0).parties() == 1 && Barrier::new(-4).parties() == 1, "Barrier : parties < 1 vaut 1")
    let gate: Shared<Barrier> = Shared::new(Barrier::new(8))
    let counter: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let leaders: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let rbad: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    t = 0
    while t < 8 {
        let bentry: fn(RoundArg) -> i64 = round_worker
        workers.push(spawn(bentry, RoundArg { gate: gate.clone(), counter: counter.clone(), leaders: leaders.clone(), bad: rbad.clone(), parties: 8, rounds: 100 }))
        t += 1
    }
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    check(&mut failures, rbad.get().load() == 0, "Barrier : 8 threads × 100 tours, les incréments d'un tour sont tous visibles après")
    check(&mut failures, counter.get().load() == 800, "Barrier : 800 incréments")
    check(&mut failures, leaders.get().load() == 100, "Barrier : exactement un chef de file par tour (100 tours)")

    // ===================== Once =====================
    let once: Shared<Once> = Shared::new(Once::new())
    let runs: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let winners: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let start: Shared<Barrier> = Shared::new(Barrier::new(8))
    let obad: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    check(&mut failures, !once.get().is_completed(), "Once : pas encore exécuté")
    t = 0
    while t < 8 {
        let oentry: fn(OnceArg) -> i64 = once_worker
        workers.push(spawn(oentry, OnceArg { once: once.clone(), runs: runs.clone(), winners: winners.clone(), start: start.clone(), bad: obad.clone() }))
        t += 1
    }
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    check(&mut failures, runs.get().load() == 1, "Once : l'action s'est exécutée une seule fois sur 8 threads")
    check(&mut failures, winners.get().load() == 1, "Once : un seul appel a rendu true")
    check(&mut failures, obad.get().load() == 0, "Once : les autres appels attendent la fin de l'action")
    check(&mut failures, once.get().is_completed(), "Once : is_completed après exécution")
    let late: bool = once.get().call_once_with(slow_init, runs.clone())
    check(&mut failures, !late && runs.get().load() == 1, "Once : appel tardif sans effet (l'argument est détruit)")
    // sans argument (fn()) : la trace est un fichier
    let marker = std::filesystem::remove_file("/tmp/nova_sync_once_marker.txt")
    let plain: Once = Once::new()
    let first: bool = plain.call_once(marker_action)
    let second: bool = plain.call_once(marker_action)
    check(&mut failures, first && !second, "Once : call_once(fn()) une seule fois")
    let trace: string = std::filesystem::read_to_string("/tmp/nova_sync_once_marker.txt").unwrap_or(String.from("?"))
    check(&mut failures, trace == "x", "Once : l'action sans argument a laissé exactement une trace")
    let cleanup = std::filesystem::remove_file("/tmp/nova_sync_once_marker.txt")

    // ===================== Sémaphore =====================
    let sem0: Semaphore = Semaphore::new(2)
    check(&mut failures, sem0.available() == 2, "Semaphore : permis initiaux")
    sem0.acquire()
    check(&mut failures, sem0.try_acquire() && !sem0.try_acquire(), "Semaphore : try_acquire jusqu'à épuisement")
    check(&mut failures, sem0.available() == 0, "Semaphore : plus de permis")
    sem0.release()
    check(&mut failures, sem0.available() == 1 && sem0.try_acquire(), "Semaphore : release rend un permis")
    sem0.release()
    sem0.release()
    sem0.release()
    check(&mut failures, sem0.available() == 3, "Semaphore : release au-delà du nombre initial")
    check(&mut failures, Semaphore::new(-5).available() == 0, "Semaphore : permis négatifs ramenés à 0")
    if true {
        let p = sem0.permit()
        check(&mut failures, sem0.available() == 2, "Semaphore : permit() prend un permis")
    }
    check(&mut failures, sem0.available() == 3, "Semaphore : le permis est rendu à la destruction")

    // trois permis tenus en même temps (barrière sous permis), le quatrième refusé
    let sem3: Shared<Semaphore> = Shared::new(Semaphore::new(3))
    let entered: Shared<Barrier> = Shared::new(Barrier::new(4))
    let leave: Shared<Barrier> = Shared::new(Barrier::new(4))
    t = 0
    while t < 3 {
        let hentry: fn(HoldArg) -> i64 = permit_holder
        workers.push(spawn(hentry, HoldArg { sem: sem3.clone(), entered: entered.clone(), leave: leave.clone() }))
        t += 1
    }
    entered.get().wait()
    check(&mut failures, sem3.get().available() == 0 && !sem3.get().try_acquire(), "Semaphore : 3 permis tenus simultanément, le 4e refusé")
    leave.get().wait()
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    check(&mut failures, sem3.get().available() == 3, "Semaphore : les 3 permis sont revenus")

    // limitation de concurrence : 12 threads, 3 permis
    let sem_l: Shared<Semaphore> = Shared::new(Semaphore::new(3))
    let linside: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let peak: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let ran: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    t = 0
    while t < 12 {
        let lentry: fn(LimitArg) -> i64 = limited_worker
        workers.push(spawn(lentry, LimitArg { sem: sem_l.clone(), inside: linside.clone(), peak: peak.clone(), ran: ran.clone() }))
        t += 1
    }
    while workers.len() > 0 {
        workers.pop().unwrap().join()
    }
    check(&mut failures, ran.get().load() == 12 && linside.get().load() == 0, "Semaphore : 12 threads terminés, personne ne reste dedans")
    check(&mut failures, peak.get().load() <= 3 && peak.get().load() >= 1, "Semaphore : jamais plus de 3 en même temps")

    // main libère N fois, le consommateur acquiert N fois (permis créés par release)
    let sem_d: Shared<Semaphore> = Shared::new(Semaphore::new(0))
    let got: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let dentry: fn(DrainArg) -> i64 = drain_worker
    let drain: Thread<i64> = spawn(dentry, DrainArg { sem: sem_d.clone(), got: got.clone(), want: 5000 })
    let mut rel: i64 = 0
    while rel < 5000 {
        sem_d.get().release()
        rel += 1
    }
    drain.join()
    check(&mut failures, got.get().load() == 5000 && sem_d.get().available() == 0, "Semaphore : 5000 release / 5000 acquire sans perte")

    // ping-pong : alternance stricte sur 2000 tours
    let ping_sem: Shared<Semaphore> = Shared::new(Semaphore::new(1))
    let pong_sem: Shared<Semaphore> = Shared::new(Semaphore::new(0))
    let log: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let pentry: fn(PingArg) -> i64 = ping_pong
    let t1: Thread<i64> = spawn(pentry, PingArg { mine: ping_sem.clone(), theirs: pong_sem.clone(), log: log.clone(), rounds: 2000, ping: true })
    let t2: Thread<i64> = spawn(pentry, PingArg { mine: pong_sem.clone(), theirs: ping_sem.clone(), log: log.clone(), rounds: 2000, ping: false })
    t1.join()
    t2.join()
    check(&mut failures, log.get().load() == 2000 * 3, "Semaphore : ping-pong strictement alterné (2000 × (1 + 2))")

    return finish(failures)
}

fn release_pair(guard: ReadGuard<Pair>) {
}
"####;

const POOL_DE_THREADS: &str = r####"
use std::threading::Shared;
use std::threading::AtomicI64;
use std::threading::Mutex;
use std::threading::Thread;
use std::threading::spawn;
use std::threading::sleep_ms;
use std::threading::sync::Semaphore;
use std::threading::pool::ThreadPool;
use std::collections::vec::Vec;

// ----- travaux simples : ajouter `n` au total -----

struct AddJob {
    total: Shared<AtomicI64>,
    n: i64,
}

fn add_handler(job: AddJob) {
    job.total.get().fetch_add(job.n)
}

fn add_job(total: &Shared<AtomicI64>, n: i64) -> AddJob {
    return AddJob { total: total.clone(), n: n }
}

// ----- travaux lents -----

fn slow_handler(job: AddJob) {
    sleep_ms(3)
    job.total.get().fetch_add(job.n)
}

// ----- ordre d'exécution (un seul thread) -----

struct OrderJob {
    log: Shared<Mutex<Vec<i64>>>,
    n: i64,
}

fn order_handler(job: OrderJob) {
    let mut guard = job.log.get().lock()
    let v: &mut Vec<i64> = guard.get_mut()
    v.push(job.n)
}

// ----- travaux à propriété (texte) -----

struct TextJob {
    text: string,
    total: Shared<AtomicI64>,
}

fn text_handler(job: TextJob) {
    let n: usize = mem.str_len(&job.text)
    job.total.get().fetch_add(try_as<i64>(n).unwrap())
}

// ----- travaux bloqués par un sémaphore -----

struct GatedJob {
    started: Shared<AtomicI64>,
    finished: Shared<AtomicI64>,
    gate: Shared<Semaphore>,
    tag: i64,
}

fn gated_handler(job: GatedJob) {
    job.started.get().fetch_add(1)
    job.gate.get().acquire()
    job.finished.get().fetch_add(1)
}

fn gated(started: &Shared<AtomicI64>, finished: &Shared<AtomicI64>, gate: &Shared<Semaphore>, tag: i64) -> GatedJob {
    return GatedJob { started: started.clone(), finished: finished.clone(), gate: gate.clone(), tag: tag }
}

// ----- producteurs concurrents -----

struct Producer {
    pool: Shared<ThreadPool<AddJob>>,
    total: Shared<AtomicI64>,
    from: i64,
    count: i64,
}

fn producer(p: Producer) -> i64 {
    let mut k: i64 = 0
    while k < p.count {
        p.pool.get().submit(add_job(&p.total, p.from + k))
        k += 1
    }
    return p.count
}

struct BlockedSubmit {
    pool: Shared<ThreadPool<GatedJob>>,
    job: GatedJob,
    returned: Shared<AtomicI64>,
}

fn blocked_submit(b: BlockedSubmit) -> i64 {
    match b {
        BlockedSubmit { pool: pool, job: job, returned: returned } => {
            pool.get().submit(job)
            returned.get().store(1)
        },
    }
    return 0
}

// Soumet 50 travaux puis détruit le pool SANS `join` : la destruction attend.
fn submit_then_drop(total: &Shared<AtomicI64>) {
    let pool: ThreadPool<AddJob> = ThreadPool::new(3, slow_handler)
    let mut i: i64 = 1
    while i <= 50 {
        pool.submit(add_job(total, i))
        i += 1
    }
}

fn wait_for(cell: &Shared<AtomicI64>, target: i64) -> bool {
    let mut tries: i64 = 0
    while tries < 10000 {
        if cell.get().load() >= target {
            return true
        }
        sleep_ms(1)
        tries += 1
    }
    return false
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== pool vide =====
    let idle_pool: ThreadPool<AddJob> = ThreadPool::new(4, add_handler)
    check(&mut failures, idle_pool.workers() == 4 && idle_pool.pending() == 0 && idle_pool.completed() == 0, "vide : 4 threads, rien en file")
    idle_pool.wait_idle()
    check(&mut failures, idle_pool.join() == 0, "vide : join rend 0")
    let zero: ThreadPool<AddJob> = ThreadPool::new(0, add_handler)
    check(&mut failures, zero.workers() == 1, "0 thread demandé : 1 thread")
    let only_drop: ThreadPool<AddJob> = ThreadPool::new(2, add_handler)

    // ===== 10 000 travaux, 4 threads =====
    let total: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let pool: ThreadPool<AddJob> = ThreadPool::new(4, add_handler)
    let mut i: i64 = 1
    while i <= 10000 {
        pool.submit(add_job(&total, i))
        i += 1
    }
    pool.wait_idle()
    check(&mut failures, total.get().load() == 10000 * 10001 / 2, "10000 travaux : somme exacte après wait_idle")
    check(&mut failures, pool.completed() == 10000 && pool.pending() == 0, "10000 travaux : completed et pending")
    // le pool reste utilisable après wait_idle
    pool.submit(add_job(&total, 1000000))
    pool.wait_idle()
    check(&mut failures, total.get().load() == 10000 * 10001 / 2 + 1000000, "wait_idle : le pool sert encore")
    let executed: i64 = pool.join()
    check(&mut failures, executed == 10001, "join rend le nombre de travaux exécutés")

    // ===== join attend les travaux en file ET en cours =====
    let slow_total: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let slow_pool: ThreadPool<AddJob> = ThreadPool::new(2, slow_handler)
    i = 1
    while i <= 40 {
        slow_pool.submit(add_job(&slow_total, i))
        i += 1
    }
    let slow_done: i64 = slow_pool.join()
    check(&mut failures, slow_done == 40 && slow_total.get().load() == 820, "join : 40 travaux lents (en file et en cours) tous exécutés")

    // ===== destruction sans join =====
    let drop_total: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    submit_then_drop(&drop_total)
    check(&mut failures, drop_total.get().load() == 1275, "destruction sans join : les 50 travaux soumis ont tous été exécutés")
    check(&mut failures, drop_total.holders() == 1, "destruction sans join : aucun travail ne retient plus le compteur")

    // ===== ordre FIFO avec un seul thread =====
    let initial: Vec<i64> = Vec::new()
    let log: Shared<Mutex<Vec<i64>>> = Shared::new(Mutex::new(initial))
    let order_pool: ThreadPool<OrderJob> = ThreadPool::new(1, order_handler)
    i = 0
    while i < 2000 {
        order_pool.submit(OrderJob { log: log.clone(), n: i })
        i += 1
    }
    order_pool.join()
    let seen = log.get().lock()
    let mut in_order: bool = seen.get().len() == 2000
    let mut k: usize = 0
    while in_order && k < seen.get().len() {
        if *seen.get().get(k) != try_as<i64>(k).unwrap() {
            in_order = false
        }
        k += 1
    }
    check(&mut failures, in_order, "un seul thread : 2000 travaux exécutés dans l'ordre de soumission")

    // ===== travaux à propriété =====
    let text_total: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let text_pool: ThreadPool<TextJob> = ThreadPool::new(3, text_handler)
    i = 0
    while i < 500 {
        let text: string = std::text::from_i64(i)
        text_pool.submit(TextJob { text: text, total: text_total.clone() })
        i += 1
    }
    text_pool.join()
    // 10 nombres à 1 chiffre, 90 à 2, 400 à 3
    check(&mut failures, text_total.get().load() == 10 + 180 + 1200, "travaux à texte : 1390 octets au total")

    // ===== producteurs concurrents sur un pool partagé =====
    let ptotal: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let shared_pool: Shared<ThreadPool<AddJob>> = Shared::new(ThreadPool::new(4, add_handler))
    let mut producers: Vec<Thread<i64>> = Vec::new()
    let mut t: i64 = 0
    while t < 4 {
        let pentry: fn(Producer) -> i64 = producer
        producers.push(spawn(pentry, Producer { pool: shared_pool.clone(), total: ptotal.clone(), from: t * 2500 + 1, count: 2500 }))
        t += 1
    }
    let mut submitted: i64 = 0
    while producers.len() > 0 {
        submitted += producers.pop().unwrap().join()
    }
    shared_pool.get().wait_idle()
    check(&mut failures, submitted == 10000 && ptotal.get().load() == 10000 * 10001 / 2, "4 producteurs × 2500 : somme exacte")
    check(&mut failures, shared_pool.get().completed() == 10000, "4 producteurs : 10000 travaux terminés")

    // ===== file bornée =====
    let started: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let finished: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let gate_sem: Semaphore = Semaphore::new(0)
    let gate: Shared<Semaphore> = Shared::new(gate_sem)
    let bpool_raw: ThreadPool<GatedJob> = ThreadPool::bounded(2, 3, gated_handler)
    let bpool: Shared<ThreadPool<GatedJob>> = Shared::new(bpool_raw)
    // deux travaux occupent les deux threads, bloqués sur le sémaphore
    bpool.get().submit(gated(&started, &finished, &gate, 1))
    bpool.get().submit(gated(&started, &finished, &gate, 2))
    check(&mut failures, wait_for(&started, 2), "bornée : les 2 threads ont pris un travail")
    // trois travaux remplissent la file (capacité 3)
    bpool.get().submit(gated(&started, &finished, &gate, 3))
    bpool.get().submit(gated(&started, &finished, &gate, 4))
    bpool.get().submit(gated(&started, &finished, &gate, 5))
    check(&mut failures, bpool.get().pending() == 3, "bornée : 3 travaux en attente")
    let refused: Option<GatedJob> = bpool.get().try_submit(gated(&started, &finished, &gate, 77))
    check(&mut failures, refused.is_some(), "bornée : try_submit refuse quand la file est pleine")
    let back: GatedJob = refused.unwrap()
    check(&mut failures, back.tag == 77, "bornée : try_submit rend le travail refusé intact")
    check(&mut failures, bpool.get().pending() == 3, "bornée : le travail refusé n'est pas entré")
    // un submit bloquant attend qu'une place se libère
    let returned: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let bentry: fn(BlockedSubmit) -> i64 = blocked_submit
    let blocker: Thread<i64> = spawn(bentry, BlockedSubmit { pool: bpool.clone(), job: gated(&started, &finished, &gate, 6), returned: returned.clone() })
    sleep_ms(60)
    check(&mut failures, returned.get().load() == 0, "bornée : submit sur file pleine reste bloqué")
    // on ouvre la porte : tout se vide
    let mut opened: i64 = 0
    while opened < 6 {
        gate.get().release()
        opened += 1
    }
    blocker.join()
    check(&mut failures, returned.get().load() == 1, "bornée : le submit bloqué finit par passer")
    bpool.get().wait_idle()
    check(&mut failures, finished.get().load() == 6 && started.get().load() == 6, "bornée : les 6 travaux acceptés sont tous exécutés")
    check(&mut failures, bpool.get().completed() == 6, "bornée : completed = 6")

    // try_submit accepté quand il y a de la place
    let free_pool: ThreadPool<AddJob> = ThreadPool::bounded(1, 5, add_handler)
    let ftotal: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let accepted: Option<AddJob> = free_pool.try_submit(add_job(&ftotal, 41))
    check(&mut failures, accepted.is_none(), "try_submit accepté : None")
    free_pool.join()
    check(&mut failures, ftotal.get().load() == 41, "try_submit accepté : le travail a été exécuté")

    // ===== shutdown explicite : plus de travail accepté =====
    let sd_total: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let mut sd: ThreadPool<AddJob> = ThreadPool::new(2, add_handler)
    check(&mut failures, sd.submit(add_job(&sd_total, 5)), "shutdown : submit accepté avant")
    sd.shutdown()
    check(&mut failures, sd_total.get().load() == 5 && sd.completed() == 1, "shutdown : le travail en file a été exécuté")
    check(&mut failures, !sd.submit(add_job(&sd_total, 100)), "shutdown : submit refusé après")
    let back_after: Option<AddJob> = sd.try_submit(add_job(&sd_total, 100))
    check(&mut failures, back_after.is_some() && sd_total.get().load() == 5, "shutdown : try_submit rend le travail")
    sd.shutdown()
    check(&mut failures, sd.workers() == 0, "shutdown : seconde fermeture sans effet")
    sd.wait_idle()
    check(&mut failures, sd_total.holders() == 2, "shutdown : le travail refusé est encore possédé par l'appelant, rien d'autre ne retient le compteur")
    let text_closed: ThreadPool<TextJob> = ThreadPool::new(1, text_handler)
    let mut tc: ThreadPool<TextJob> = text_closed
    tc.shutdown()
    let refused_text: bool = tc.submit(TextJob { text: String.from("détruit"), total: sd_total.clone() })
    check(&mut failures, !refused_text, "shutdown : un travail à texte refusé est détruit (LeakSanitizer)")

    // ===== beaucoup de pools créés et détruits =====
    let churn: Shared<AtomicI64> = Shared::new(AtomicI64::new(0))
    let mut c: i64 = 0
    while c < 150 {
        let p: ThreadPool<AddJob> = ThreadPool::new(3, add_handler)
        let mut j: i64 = 0
        while j < 5 {
            p.submit(add_job(&churn, 1))
            j += 1
        }
        if c % 2 == 0 {
            p.join()
        }
        c += 1
    }
    check(&mut failures, churn.get().load() == 750, "150 pools créés/détruits (join ou non) : 750 travaux exécutés")

    return finish(failures)
}
"####;

#[test]
fn verrous_barriere_et_semaphore() {
    support::verifier(
        "synchronisation_verrous_barriere_et_semaphore",
        VERROUS_BARRIERE_ET_SEMAPHORE,
    );
}

#[test]
fn pool_de_threads() {
    support::verifier("synchronisation_pool_de_threads", POOL_DE_THREADS);
}
