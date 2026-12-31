//! `std::signal` (nova.md §23.33) : drapeaux de signaux, attente passive, interaction avec un serveur.

mod support;

const DRAPEAUX_ET_ATTENTE_DES_SIGNAUX: &str = r####"
// Tests de `std::signal` : surveillance, lecture, attente passive, ignorer,
// rétablir, comportement par défaut (dans des processus fils), EINTR, arrêt
// d'un `http::Server` par un signal. Tout se passe sur Linux.
use std::collections::vec::Vec;
use std::env;
use std::filesystem;
use std::http;
use std::http::Request;
use std::http::Response;
use std::http::Server;
use std::io;
use std::process::Command;
use std::signal;
use std::signal::Signal;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::Thread;
use std::time::Instant;

// Temps CPU (utime + stime, en ticks) du processus d'après /proc/self/stat ;
// -1 si indisponible.
fn cpu_ticks() -> i64 {
    match filesystem::read_to_string("/proc/self/stat") {
        Ok(stat) => {
            match text::find(&stat, ") ") {
                Some(at) => {
                    // le nom du processus (entre parenthèses) peut contenir des espaces
                    let mut last: usize = at
                    let mut from: usize = at + 1
                    let mut searching: bool = true
                    while searching {
                        match text::find_from(&stat, ") ", from) {
                            Some(next) => {
                                last = next
                                from = next + 1
                            },
                            None => { searching = false },
                        }
                    }
                    let rest: string = text::substring(&stat, last + 2, mem.str_len(&stat))
                    let fields: Vec<string> = text::split(&rest, " ")
                    if fields.len() < 13 {
                        return 0 - 1
                    }
                    let user: i64 = text::parse_i64(fields.get(11)).unwrap_or(0)
                    let system: i64 = text::parse_i64(fields.get(12)).unwrap_or(0)
                    return user + system
                },
                None => { return 0 - 1 },
            }
        },
        Err(e) => { return 0 - 1 },
    }
}

fn all_signals() -> Vec<Signal> {
    let mut all: Vec<Signal> = Vec::new()
    all.push(Signal::Interrupt)
    all.push(Signal::Terminate)
    all.push(Signal::Hangup)
    all.push(Signal::User1)
    all.push(Signal::User2)
    all.push(Signal::Pipe)
    all.push(Signal::Child)
    all.push(Signal::Alarm)
    return all
}

// Envoie `sig` au processus après `delay_ms` (thread auxiliaire).
struct Later {
    index: i32,
    delay_ms: i64,
    count: i64,
}

fn send_later(job: Later) -> i64 {
    let mut sent: i64 = 0
    let mut i: i64 = 0
    while i < job.count {
        threading::sleep_ms(job.delay_ms)
        if signal::send_process(Signal::from_index(job.index).unwrap()).is_ok() {
            sent += 1
        }
        i += 1
    }
    return sent
}

fn spawn_later(sig: Signal, delay_ms: i64, count: i64) -> Thread<i64> {
    let entry: fn(Later) -> i64 = send_later
    return threading::spawn(entry, Later { index: sig.index(), delay_ms: delay_ms, count: count })
}

fn names_and_numbers(failures: &mut i64) {
    let all: Vec<Signal> = all_signals()
    let mut numbers_ok: bool = true
    let mut i: usize = 0
    while i < all.len() {
        // numéros POSIX de Linux : INT 2, TERM 15, HUP 1, USR1 10, USR2 12, PIPE 13, CHLD 17, ALRM 14
        let expected: [i32; 8] = [2, 15, 1, 10, 12, 13, 17, 14]
        if all.get(i).number() != expected[i] {
            numbers_ok = false
        }
        if all.get(i).index() != try_as<i32>(i).unwrap() {
            numbers_ok = false
        }
        i += 1
    }
    check(failures, numbers_ok, "numéros POSIX et rangs des 8 signaux")
    let hup = Signal::Hangup
    let usr2 = Signal::User2
    check(failures, hup.name() == "HUP" && usr2.name() == "USR2", "noms des signaux")
    check(failures, Signal::from_index(3).is_some() && Signal::from_index(8).is_none() && Signal::from_index(0 - 1).is_none(), "from_index : bornes")
}

fn unwatched_wait(failures: &mut i64) {
    // un signal jamais surveillé : l'attente dure son délai et rend faux
    let clock = Instant::now()
    let before: i64 = cpu_ticks()
    let got: bool = signal::wait(Signal::Alarm, 300)
    let elapsed: i64 = clock.elapsed_ms()
    check(failures, !got, "wait sans watch : faux")
    check(failures, elapsed >= 280 && elapsed < 1500, "wait sans watch : dure le délai (~300 ms)")
    let spent: i64 = cpu_ticks() - before
    check(failures, before < 0 || spent <= 5, "wait sans watch : sommeil passif (moins de 50 ms de CPU)")
    check(failures, !signal::wait(Signal::Alarm, 0), "wait de délai 0 sans signal : faux aussitôt")
}

fn sig_at(all: &Vec<Signal>, index: usize) -> Signal {
    return all.get(index).copy()
}

fn basics_for_every_signal(failures: &mut i64) {
    let all: Vec<Signal> = all_signals()
    let mut watched: bool = true
    let mut quiet: bool = true
    let mut raised: bool = true
    let mut taken: bool = true
    let mut again: bool = true
    let mut coalesced: bool = true
    let mut i: usize = 0
    while i < all.len() {
        if signal::watch(sig_at(&all, i)).is_err() {
            watched = false
        }
        if signal::caught(sig_at(&all, i)) {
            quiet = false
        }
        if signal::send_self(sig_at(&all, i)).is_err() || !signal::caught(sig_at(&all, i)) {
            raised = false
        }
        // `caught` ne remet rien à zéro, `take` oui
        if !signal::caught(sig_at(&all, i)) || !signal::take(sig_at(&all, i)) {
            taken = false
        }
        if signal::caught(sig_at(&all, i)) || signal::take(sig_at(&all, i)) {
            again = false
        }
        // trois signaux avant lecture : un seul événement
        signal::send_self(sig_at(&all, i))
        signal::send_self(sig_at(&all, i))
        signal::send_self(sig_at(&all, i))
        if !signal::take(sig_at(&all, i)) || signal::take(sig_at(&all, i)) {
            coalesced = false
        }
        i += 1
    }
    check(failures, watched, "watch réussit pour les 8 signaux")
    check(failures, quiet, "aucun drapeau levé avant l'envoi")
    check(failures, raised, "send_self lève le drapeau, de façon synchrone")
    check(failures, taken, "caught ne consomme pas ; take lit")
    check(failures, again, "take remet le drapeau à zéro")
    check(failures, coalesced, "trois signaux avant lecture = un événement")
    // watch rappelé : sans effet sur l'état
    check(failures, signal::watch(Signal::User1).is_ok() && !signal::caught(Signal::User1), "watch deux fois : sans effet")
}

fn waiting(failures: &mut i64) {
    // un signal déjà levé : wait rend vrai aussitôt et consomme
    signal::send_self(Signal::User1)
    let clock = Instant::now()
    check(failures, signal::wait(Signal::User1, 5000), "wait : signal déjà levé")
    check(failures, clock.elapsed_ms() < 1000, "wait : retour immédiat")
    check(failures, !signal::caught(Signal::User1), "wait consomme le signal")
    // délai sans signal
    let slow = Instant::now()
    check(failures, !signal::wait(Signal::User2, 100), "wait : délai expiré = faux")
    let waited: i64 = slow.elapsed_ms()
    check(failures, waited >= 90 && waited < 1500, "wait : dure environ le délai")
    // délai 0 : équivaut à `take`
    signal::send_self(Signal::User2)
    check(failures, signal::wait(Signal::User2, 0), "wait de délai 0 : prend le signal levé")
    check(failures, !signal::wait(Signal::User2, 0), "wait de délai 0 : puis rien")
    // signal envoyé par un autre thread au processus
    let cpu_before: i64 = cpu_ticks()
    let t: Thread<i64> = spawn_later(Signal::User1, 150, 1)
    let wake = Instant::now()
    let got: bool = signal::wait(Signal::User1, 10000)
    let after: i64 = wake.elapsed_ms()
    let cpu: i64 = cpu_ticks() - cpu_before
    check(failures, got, "wait : signal envoyé par un autre thread")
    check(failures, after >= 120 && after < 3000, "wait : réveillé quand le signal arrive (~150 ms)")
    check(failures, cpu_before < 0 || cpu <= 5, "wait : aucun CPU consommé pendant l'attente")
    check(failures, t.join() == 1, "thread émetteur terminé")
    // délai négatif : sans limite
    let t2: Thread<i64> = spawn_later(Signal::User2, 100, 1)
    check(failures, signal::wait(Signal::User2, 0 - 1), "wait sans limite : rend vrai à l'arrivée")
    check(failures, t2.join() == 1, "thread émetteur 2 terminé")
    // signal d'un autre rang pendant l'attente : ne réveille pas définitivement
    let t3: Thread<i64> = spawn_later(Signal::User2, 50, 1)
    let both = Instant::now()
    check(failures, !signal::wait(Signal::User1, 300), "wait User1 : un User2 ne compte pas")
    check(failures, both.elapsed_ms() >= 270, "wait User1 : l'attente va au bout du délai")
    check(failures, signal::take(Signal::User2), "le User2 reçu pendant ce temps reste lisible")
    check(failures, t3.join() == 1, "thread émetteur 3 terminé")
}

fn waiting_for_any(failures: &mut i64) {
    let mut set: Vec<Signal> = Vec::new()
    set.push(Signal::User2)
    set.push(Signal::User1)
    check(failures, signal::wait_any(&set, 0).is_none(), "wait_any : rien levé")
    signal::send_self(Signal::User2)
    signal::send_self(Signal::User1)
    // le rang le plus petit d'abord : User1 (3) avant User2 (4)
    match signal::wait_any(&set, 1000) {
        Some(first) => { check(failures, first.index() == 3, "wait_any : User1 (rang 3) d'abord") },
        None => { check(failures, false, "wait_any : un signal était levé") },
    }
    check(failures, signal::caught(Signal::User2), "wait_any : l'autre drapeau reste levé")
    match signal::wait_any(&set, 1000) {
        Some(second) => { check(failures, second.index() == 4, "wait_any : puis User2") },
        None => { check(failures, false, "wait_any : le second signal") },
    }
    let clock = Instant::now()
    check(failures, signal::wait_any(&set, 100).is_none(), "wait_any : délai expiré = None")
    check(failures, clock.elapsed_ms() >= 90, "wait_any : dure le délai")
    // l'un ou l'autre, envoyé plus tard
    let t: Thread<i64> = spawn_later(Signal::User2, 100, 1)
    match signal::wait_any(&set, 10000) {
        Some(got) => { check(failures, got.index() == 4, "wait_any : réveillé par User2") },
        None => { check(failures, false, "wait_any : réveil attendu") },
    }
    check(failures, t.join() == 1, "thread émetteur terminé")
    let none: Vec<Signal> = Vec::new()
    check(failures, signal::wait_any(&none, 50).is_none(), "wait_any d'un ensemble vide : None après le délai")
}

fn ignoring(failures: &mut i64) {
    check(failures, signal::ignore(Signal::User2).is_ok(), "ignore réussit")
    check(failures, signal::send_self(Signal::User2).is_ok(), "send_self d'un signal ignoré : le programme survit")
    check(failures, !signal::caught(Signal::User2), "signal ignoré : drapeau non levé")
    // on peut surveiller de nouveau
    check(failures, signal::watch(Signal::User2).is_ok(), "watch après ignore")
    signal::send_self(Signal::User2)
    check(failures, signal::take(Signal::User2), "signal de nouveau surveillé")
}

fn resetting(failures: &mut i64) {
    // reset efface le drapeau
    signal::send_self(Signal::User1)
    check(failures, signal::caught(Signal::User1), "avant reset : drapeau levé")
    check(failures, signal::reset(Signal::User1).is_ok(), "reset réussit")
    check(failures, !signal::caught(Signal::User1), "reset : drapeau effacé")
    // puis on resurveille pour la suite
    check(failures, signal::watch(Signal::User1).is_ok(), "watch après reset")
}

struct ChildRun {
    code: i32,
    out: string,
}

// Lance ce programme avec l'argument `mode` et rend son code et sa sortie.
fn run_child(mode: &str) -> Option<ChildRun> {
    let args: Vec<string> = env::args()
    let mut cmd = Command::new(args.get(0))
    cmd.arg(mode)
    match cmd.output() {
        Ok(out) => { return Some(ChildRun { code: out.code, out: String.from(&out.stdout) }) },
        Err(e) => { return None },
    }
}

fn child_behaviours(failures: &mut i64) {
    // comportement par défaut : SIGUSR1 tue le processus (128 + 10)
    match run_child("enfant-reset") {
        Some(run) => {
            check(failures, run.code == 138, "reset : le signal tue de nouveau le processus (138)")
            check(failures, text::find(&run.out, "survécu").is_none(), "reset : le fils n'a pas survécu")
        },
        None => { check(failures, false, "lancement du fils enfant-reset") },
    }
    match run_child("enfant-defaut") {
        Some(run) => { check(failures, run.code == 143, "sans watch : SIGTERM tue le processus (143)") },
        None => { check(failures, false, "lancement du fils enfant-defaut") },
    }
    match run_child("enfant-ignore") {
        Some(run) => {
            check(failures, run.code == 0, "ignore : le fils sort normalement")
            check(failures, text::find(&run.out, "vivant").is_some(), "ignore : le fils a survécu au signal")
        },
        None => { check(failures, false, "lancement du fils enfant-ignore") },
    }
    match run_child("enfant-surveille") {
        Some(run) => {
            check(failures, run.code == 0, "watch : le fils sort normalement")
            check(failures, text::find(&run.out, "capte true true false").is_some(), "watch : caught, take puis faux")
        },
        None => { check(failures, false, "lancement du fils enfant-surveille") },
    }
}

// La lecture de l'entrée standard interrompue par un signal surveillé rend
// `Err(Other(4))` (EINTR).
fn stdin_interruption(failures: &mut i64) {
    let args: Vec<string> = env::args()
    let mut script = StringBuilder::from("(sleep 1.2; echo bonjour) | '")
    script.push_str(args.get(0))
    script.push_str("' enfant-stdin")
    let full: string = script.to_string()
    let mut cmd = Command::new("sh")
    cmd.arg("-c")
    cmd.arg(&full)
    match cmd.output() {
        Ok(out) => {
            check(failures, text::find(&out.stdout, "premiere erreur 4 true").is_some(), "stdin : read_line interrompu rend Err(Other(4)) et take vrai")
            // `std::io` ne remet pas à zéro l'indicateur d'erreur de `stdin` : selon
            // la version de ce module, la lecture suivante rend la ligne ou une
            // fin d'entrée apparente ; dans les deux cas elle ne bloque pas
            let next_line: bool = text::find(&out.stdout, "seconde ligne bonjour").is_some()
            let next_end: bool = text::find(&out.stdout, "seconde fin").is_some()
            check(failures, next_line || next_end, "stdin : la lecture suivante rend la main (ligne ou fin apparente)")
        },
        Err(e) => { check(failures, false, "stdin : lancement du fils") },
    }
}

fn ping(state: &i64, request: &Request) -> Response {
    return Response::text(200, "pong")
}

fn url_of(port: u16) -> string {
    let mut b = StringBuilder::from("http://127.0.0.1:")
    let digits: string = text::from_i64(port as i64)
    b.push_str(&digits)
    b.push_str("/ping")
    return b.to_string()
}

fn http_server_stopped_by_signal(failures: &mut i64) {
    check(failures, signal::watch(Signal::Interrupt).is_ok(), "watch Interrupt")
    check(failures, signal::watch(Signal::User1).is_ok(), "watch User1")
    let mut server: Server<i64> = Server::new(0)
    server.get("/ping", ping)
    match server.listen("127.0.0.1", 0, 3) {
        Ok(running) => {
            let url: string = url_of(running.port())
            // 150 requêtes pendant qu'un thread envoie 300 SIGUSR1 : aucune ne doit échouer
            let storm: Thread<i64> = spawn_later(Signal::User1, 1, 300)
            let mut good: i64 = 0
            let mut i: i64 = 0
            while i < 150 {
                match http::get(&url) {
                    Ok(response) => {
                        if response.status == 200 && response.body == "pong" {
                            good += 1
                        }
                    },
                    Err(e) => { print("requête en échec :", e.message()) },
                }
                i += 1
            }
            let sent: i64 = storm.join()
            check(failures, good == 150, "150 requêtes HTTP sous rafale de signaux : toutes réussies")
            check(failures, sent == 300, "rafale de 300 signaux envoyée")
            // la boucle principale attend Ctrl-C ; un thread le simule après 300 ms
            signal::take(Signal::Interrupt)
            let ctrl_c: Thread<i64> = spawn_later(Signal::Interrupt, 300, 1)
            let clock = Instant::now()
            let mut waited: i64 = 0
            let mut stop: bool = false
            while !stop {
                if signal::wait(Signal::Interrupt, 100) {
                    stop = true
                }
                waited += 1
            }
            let reaction: i64 = clock.elapsed_ms()
            let served: i64 = running.stop()
            let total: i64 = clock.elapsed_ms()
            check(failures, reaction >= 250 && reaction < 2000, "boucle principale réveillée par SIGINT (~300 ms)")
            check(failures, waited >= 2, "la boucle a tourné par tranches de 100 ms")
            check(failures, served >= 150, "stop rend le nombre de connexions servies")
            check(failures, total < 5000, "arrêt complet en moins de 5 s")
            check(failures, ctrl_c.join() == 1, "thread Ctrl-C simulé terminé")
        },
        Err(e) => { check(failures, false, "démarrage du serveur") },
    }
}

fn child(mode: &str) -> i32 {
    if mode == "enfant-reset" {
        signal::watch(Signal::User1).unwrap()
        signal::reset(Signal::User1).unwrap()
        signal::send_self(Signal::User1).unwrap()
        print("survécu")
        return 0
    }
    if mode == "enfant-defaut" {
        signal::send_self(Signal::Terminate).unwrap()
        print("survécu")
        return 0
    }
    if mode == "enfant-ignore" {
        signal::ignore(Signal::Terminate).unwrap()
        signal::send_self(Signal::Terminate).unwrap()
        print("vivant")
        return 0
    }
    if mode == "enfant-surveille" {
        signal::watch(Signal::Terminate).unwrap()
        signal::send_self(Signal::Terminate).unwrap()
        print("capte", signal::caught(Signal::Terminate), signal::take(Signal::Terminate), signal::caught(Signal::Terminate))
        return 0
    }
    if mode == "enfant-stdin" {
        signal::watch(Signal::User1).unwrap()
        let later: Thread<i64> = spawn_later(Signal::User1, 300, 1)
        match io::read_line() {
            Ok(line) => { print("premiere ligne ou fin") },
            Err(e) => { print("premiere erreur", e.code(), signal::take(Signal::User1)) },
        }
        match io::read_line() {
            Ok(Some(line)) => { print("seconde ligne", line) },
            Ok(None) => { print("seconde fin") },
            Err(e) => { print("seconde erreur", e.code()) },
        }
        return 0
    }
    return 2
}

fn main() -> i32 {
    let args: Vec<string> = env::args()
    if args.len() > 1 {
        return child(args.get(1))
    }
    let mut failures: i64 = 0
    names_and_numbers(&mut failures)
    unwatched_wait(&mut failures)
    basics_for_every_signal(&mut failures)
    waiting(&mut failures)
    waiting_for_any(&mut failures)
    ignoring(&mut failures)
    resetting(&mut failures)
    child_behaviours(&mut failures)
    stdin_interruption(&mut failures)
    http_server_stopped_by_signal(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn drapeaux_et_attente_des_signaux() {
    support::verifier(
        "signaux_drapeaux_et_attente_des_signaux",
        DRAPEAUX_ET_ATTENTE_DES_SIGNAUX,
    );
}
