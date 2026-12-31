//! Réacteur `std::aio` et serveur HTTP asynchrone (`std::aio::http_server`, nova.md §23.52).

mod support;

use std::time::Duration;

const REACTEUR: &str = r####"
// Réacteur et minuteries de `std::aio` : réveil par descripteur, ordre des
// minuteries, milliers de dormeurs sur peu de fils, annulation, tâche garée sur
// un descripteur puis abandonnée, jointure sans boucle active.
use std::aio;
use std::aio::AsyncListener;
use std::aio::AsyncStream;
use std::aio::CancelToken;
use std::collections::vec::Vec;
use std::io::IoError;
use std::networking::TcpStream;
use std::text::StringBuilder;
use std::time;

fn maintenant() -> i64 {
    return time::monotonic_nanos() / 1000000
}

async fn dort(ms: i64) -> i64 {
    await aio::sleep(ms)
    return maintenant()
}

// 1 si le délai a couru jusqu'au bout, 0 si le jeton l'a interrompu
async fn dort_avec(ms: i64, jeton: i64) -> i64 {
    if aio::pause_with(ms, jeton) {
        return 1
    }
    return 0
}

// tâche qui n'attend que la fin d'une autre : elle doit être garée, pas tourner
async fn attend_l_autre(ms: i64) -> i64 {
    let autre = spawn(dort(ms))
    let fin = await autre
    return fin
}

// Un petit serveur d'écho d'une ligne, dans une tâche racine : l'écouteur lui
// est confié par son descripteur (une `async fn` ne reçoit que des entiers).
async fn echo_une_ligne(lfd: i64) -> i64 {
    let ecouteur = AsyncListener::from_fd(lfd)
    match ecouteur.accept() {
        Ok(s) => {
            let mut flux: AsyncStream = s
            match flux.read_line_max(100) {
                Ok(Some(ligne)) => {
                    let mut sortie = StringBuilder::new()
                    sortie.push_str("echo:")
                    sortie.push_str(&ligne)
                    sortie.push_str("\n")
                    let texte: string = sortie.to_string()
                    match flux.write_all(&texte) {
                        Ok(fait) => { return 1 },
                        Err(e) => { return -3 },
                    }
                },
                Ok(None) => { return -2 },
                Err(e) => { return -1 },
            }
        },
        Err(e) => { return -4 },
    }
    return -5
}

// Lit sans délai ni jeton : garée jusqu'à l'arrivée (ou la fermeture) du pair.
async fn lit_jusqu_a_la_fin(fd: i64) -> i64 {
    let mut flux: AsyncStream = AsyncStream::adopt(fd)
    let mut total: i64 = 0
    let mut fini = false
    while !fini {
        match flux.read(4096) {
            Ok(morceau) => {
                let n: usize = mem.str_len(&morceau)
                if n == 0 {
                    fini = true
                } else {
                    total += aio::to_i64(n)
                }
            },
            Err(e) => { fini = true },
        }
    }
    return total
}

// Écouteur en attente, annulable : 1 si l'attente est annulée par le jeton.
async fn accepte_jusqu_a_l_annulation(lfd: i64, jeton: i64) -> i64 {
    let mut ecouteur = AsyncListener::from_fd(lfd)
    ecouteur.set_token(jeton)
    match ecouteur.accept() {
        Ok(s) => { return 0 },
        Err(e) => {
            if aio::is_cancelled(&e) {
                return 1
            }
            return -1
        },
    }
    return -2
}

fn connecter_bloquant(port: u16) -> TcpStream {
    match TcpStream::connect("127.0.0.1", port) {
        Ok(s) => { return s },
        Err(e) => { panic("connexion impossible") },
    }
    panic("inatteignable")
}

fn ecouteur() -> AsyncListener {
    match AsyncListener::bind("127.0.0.1", 0) {
        Ok(l) => { return l },
        Err(e) => { panic("bind impossible") },
    }
    panic("inatteignable")
}

fn dupliquer(l: &AsyncListener) -> i64 {
    match l.detach_fd() {
        Ok(fd) => { return fd },
        Err(e) => { return -1 },
    }
    return -1
}

fn accepter(l: &AsyncListener) -> i64 {
    match l.accept_fd() {
        Ok(fd) => { return fd },
        Err(e) => { return -1 },
    }
    return -1
}

fn port_de(l: &AsyncListener) -> u16 {
    match l.local_addr() {
        Ok(a) => { return a.port },
        Err(e) => { return 0 },
    }
    return 0
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== les minuteries se réveillent dans l'ordre de leur échéance =====
    let t0 = maintenant()
    let a = spawn(dort(90))
    let b = spawn(dort(30))
    let c = spawn(dort(60))
    let fin_a = block_on(a)
    let fin_b = block_on(b)
    let fin_c = block_on(c)
    check(&mut failures, fin_b < fin_c && fin_c < fin_a, "ordre des échéances : 30 < 60 < 90 ms")
    check(&mut failures, fin_a - t0 >= 85 && fin_a - t0 < 400, "la plus longue dure environ 90 ms")
    check(&mut failures, fin_b - t0 >= 25 && fin_b - t0 < 150, "la plus courte dure environ 30 ms")

    // ===== 3000 dormeurs en parallèle sur quelques fils =====
    let cpu0 = aio::cpu_time_ms()
    let debut = maintenant()
    let mut dormeurs: Vec<Future<i64>> = Vec::new()
    let mut i: i64 = 0
    while i < 3000 {
        dormeurs.push(spawn(dort(1500)))
        i += 1
    }
    let mut essais: i64 = 0
    while aio::pending_waits() < 2500 && essais < 50 {
        aio::pause(20)
        essais += 1
    }
    check(&mut failures, aio::pending_waits() >= 2500, "milliers d'attentes garées en même temps")
    check(&mut failures, aio::thread_count() <= 8, "peu de fils malgré 3000 tâches")
    let mut finies: i64 = 0
    while dormeurs.len() > 0 {
        match dormeurs.pop() {
            Some(h) => {
                let quand = block_on(h)
                finies += 1
            },
            None => {},
        }
    }
    let duree = maintenant() - debut
    check(&mut failures, finies == 3000, "les 3000 dormeurs ont fini")
    check(&mut failures, duree < 8000, "3000 x 1,5 s en parallèle tiennent en moins de 8 s")
    check(&mut failures, aio::cpu_time_ms() - cpu0 < 3000, "sans boucle active (CPU < 3 s pour 3000 tâches)")
    check(&mut failures, aio::pending_waits() == 0, "plus aucune attente en suspens")

    // ===== annulation par jeton =====
    let jeton = CancelToken::new()
    let d1 = maintenant()
    let h = spawn(dort_avec(10000, jeton.id))
    aio::pause(50)
    check(&mut failures, !jeton.is_fired(), "jeton non levé au départ")
    jeton.fire()
    check(&mut failures, jeton.is_fired(), "jeton levé")
    let resultat = block_on(h)
    check(&mut failures, resultat == 0 && maintenant() - d1 < 1000, "l'attente de 10 s est annulée aussitôt")
    let h2 = spawn(dort_avec(10000, jeton.id))
    check(&mut failures, block_on(h2) == 0, "un jeton déjà levé annule les attentes suivantes")
    jeton.reset()
    check(&mut failures, !jeton.is_fired(), "reset abaisse le jeton")
    let h3 = spawn(dort_avec(40, jeton.id))
    check(&mut failures, block_on(h3) == 1, "après reset, l'attente va à son terme")

    // ===== réveil par descripteur dans une tâche =====
    let l = ecouteur()
    let port = port_de(&l)
    let lfd: i64 = dupliquer(&l)
    check(&mut failures, lfd >= 0, "descripteur d'écoute dupliqué")
    let serveur = spawn(echo_une_ligne(lfd))
    aio::pause(60)
    check(&mut failures, aio::pending_waits() == 1, "la tâche d'écho est garée sur l'écouteur")
    let mut client = connecter_bloquant(port)
    let envoi = client.write("bonjour\n")
    match client.read_line() {
        Ok(Some(ligne)) => { check(&mut failures, ligne == "echo:bonjour", "l'écho revient") },
        Ok(None) => { check(&mut failures, false, "écho : fin de flux") },
        Err(e) => { check(&mut failures, false, "écho : erreur") },
    }
    check(&mut failures, block_on(serveur) == 1, "la tâche d'écho a fini normalement")

    // ===== tâche garée sur un descripteur, poignée abandonnée =====
    let l2 = ecouteur()
    let port2 = port_de(&l2)
    let mut pair = connecter_bloquant(port2)
    let serveur_fd: i64 = accepter(&l2)
    check(&mut failures, serveur_fd >= 0, "connexion acceptée depuis le fil principal")
    abandonner(serveur_fd)
    aio::pause(100)
    check(&mut failures, aio::pending_waits() == 1, "la tâche abandonnée reste garée sur son descripteur")
    let envoi2 = pair.write("0123456789")
    pair.shutdown_write()
    aio::pause(150)
    check(&mut failures, aio::pending_waits() == 0, "elle se réveille et finit seule quand le pair ferme")

    // ===== un accept annulable =====
    let l3 = ecouteur()
    let lfd3: i64 = dupliquer(&l3)
    let jeton3 = CancelToken::new()
    let t3 = maintenant()
    let acc = spawn(accepte_jusqu_a_l_annulation(lfd3, jeton3.id))
    aio::pause(60)
    jeton3.fire()
    check(&mut failures, block_on(acc) == 1 && maintenant() - t3 < 1000, "accept annulé par le jeton")

    // ===== jointure d'une tâche par une autre : garée, sans CPU =====
    let cpu1 = aio::cpu_time_ms()
    let u0 = maintenant()
    let mut attenteurs: Vec<Future<i64>> = Vec::new()
    let mut k: i64 = 0
    while k < 4 {
        attenteurs.push(spawn(attend_l_autre(400)))
        k += 1
    }
    let mut fini_k: i64 = 0
    while attenteurs.len() > 0 {
        match attenteurs.pop() {
            Some(g) => { fini_k += block_on(g) - u0 },
            None => {},
        }
    }
    check(&mut failures, fini_k >= 4 * 390, "les quatre tâches ont attendu leur sous-tâche")
    check(&mut failures, maintenant() - u0 < 800, "elles ont attendu en parallèle")
    check(&mut failures, aio::cpu_time_ms() - cpu1 < 150, "jointure sans boucle active (CPU < 150 ms pour 400 ms d'attente)")

    // ===== un délai de lecture depuis le fil principal (attente non-tâche) =====
    let l4 = ecouteur()
    let port4 = port_de(&l4)
    let muet = connecter_bloquant(port4)
    match l4.accept() {
        Ok(s) => {
            let mut flux: AsyncStream = s
            flux.set_timeout(120)
            let r0 = maintenant()
            match flux.read(10) {
                Ok(v) => { check(&mut failures, false, "lecture : aucune donnée attendue") },
                Err(e) => {
                    check(&mut failures, aio::is_timeout(&e), "lecture sans donnée : délai dépassé")
                    check(&mut failures, maintenant() - r0 >= 100 && maintenant() - r0 < 600, "le délai dure environ 120 ms")
                },
            }
            flux.set_timeout(0)
            flux.set_deadline(100)
            let r1 = maintenant()
            match flux.read(10) {
                Ok(v) => { check(&mut failures, false, "lecture : aucune donnée attendue") },
                Err(e) => { check(&mut failures, aio::is_timeout(&e) && maintenant() - r1 < 600, "échéance absolue : délai dépassé") },
            }
        },
        Err(e) => { check(&mut failures, false, "accept") },
    }

    // ===== annulation et ligne trop longue : codes hors de la plage des `errno` =====
    let annule = aio::cancelled()
    let ecanceled = IoError::Other(125)
    let longue = aio::too_long()
    let emsgsize = IoError::Other(90)
    check(&mut failures, aio::is_cancelled(&annule) && !aio::is_cancelled(&ecanceled), "un vrai ECANCELED du système n'est pas une annulation")
    check(&mut failures, aio::is_too_long(&longue) && !aio::is_too_long(&emsgsize), "un vrai EMSGSIZE du système n'est pas une ligne trop longue")
    check(&mut failures, !aio::is_cancelled(&longue) && !aio::is_too_long(&annule), "annulation et ligne trop longue se distinguent")

    return finish(failures)
}

// Lance la tâche de lecture et lâche sa poignée : la tâche continue seule.
fn abandonner(fd: i64) {
    let poignee = spawn(lit_jusqu_a_la_fin(fd))
}
"####;

const FLUX: &str = r####"
// Flux asynchrones de `std::aio` : lecture (`read`, `read_exact`,
// `read_line_max`), écriture avec contre-pression, délais et échéances,
// connexion sortante, fermeture, plusieurs centaines de connexions d'écho.
use std::aio;
use std::aio::AsyncListener;
use std::aio::AsyncStream;
use std::collections::vec::Vec;
use std::io::IoError;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::time;

fn maintenant() -> i64 {
    return time::monotonic_nanos() / 1000000
}

fn ecouteur() -> AsyncListener {
    match AsyncListener::bind("127.0.0.1", 0) {
        Ok(l) => { return l },
        Err(e) => { panic("bind impossible") },
    }
    panic("inatteignable")
}

fn port_de(l: &AsyncListener) -> u16 {
    match l.local_addr() {
        Ok(a) => { return a.port },
        Err(e) => { return 0 },
    }
    return 0
}

fn client(port: u16) -> AsyncStream {
    match AsyncStream::connect("127.0.0.1", port, 2000) {
        Ok(s) => { return s },
        Err(e) => { panic("connexion impossible") },
    }
    panic("inatteignable")
}

fn serveur_de(l: &AsyncListener) -> AsyncStream {
    match l.accept() {
        Ok(s) => { return s },
        Err(e) => { panic("accept impossible") },
    }
    panic("inatteignable")
}

fn dupliquer(l: &AsyncListener) -> i64 {
    match l.detach_fd() {
        Ok(fd) => { return fd },
        Err(e) => { return -1 },
    }
    return -1
}

// ----- tâches racines -----

// Se connecte (dans la tâche) et envoie `total` octets en gros paquets ; 0 si tout est parti.
async fn gros_ecrivain(port: i64, total: i64) -> i64 {
    let numero: u16 = try_as<u16>(port).unwrap_or(0)
    match AsyncStream::connect("127.0.0.1", numero, 2000) {
        Ok(s) => {
            let mut flux: AsyncStream = s
            flux.set_timeout(5000)
            let mut bloc = StringBuilder::new()
            let mut i: i64 = 0
            while i < 65536 {
                bloc.push_str("x")
                i += 1
            }
            let paquet: string = bloc.to_string()
            let mut restant: i64 = total
            while restant > 0 {
                match flux.write_all(&paquet) {
                    Ok(fait) => { restant -= 65536 },
                    Err(e) => { return 1 },
                }
            }
            match flux.shutdown_write() {
                Ok(fait) => { return 0 },
                Err(e) => { return 2 },
            }
        },
        Err(e) => { return 3 },
    }
    return 4
}

// Serveur d'écho de lignes : accepte `max` connexions et les sert chacune dans sa tâche.
async fn echo_serveur(lfd: i64, max: i64) -> i64 {
    let ecouteur = AsyncListener::from_fd(lfd)
    let mut gerees: Vec<Future<i64>> = Vec::new()
    let mut i: i64 = 0
    while i < max {
        match ecouteur.accept_fd() {
            Ok(fd) => { gerees.push(spawn(echo_connexion(fd))) },
            Err(e) => { return -1 },
        }
        i += 1
    }
    let mut lignes: i64 = 0
    while gerees.len() > 0 {
        match gerees.pop() {
            Some(g) => { lignes += await g },
            None => {},
        }
    }
    return lignes
}

async fn echo_connexion(fd: i64) -> i64 {
    let mut flux: AsyncStream = AsyncStream::adopt(fd)
    flux.set_timeout(10000)
    let mut lignes: i64 = 0
    let mut fini = false
    while !fini {
        match flux.read_line_max(200) {
            Ok(Some(ligne)) => {
                let mut sortie = StringBuilder::new()
                sortie.push_str(&ligne)
                sortie.push_str("\n")
                let texte: string = sortie.to_string()
                match flux.write_all(&texte) {
                    Ok(fait) => { lignes += 1 },
                    Err(e) => { fini = true },
                }
            },
            Ok(None) => { fini = true },
            Err(e) => { fini = true },
        }
    }
    return lignes
}

// Client d'écho : envoie 3 lignes, vérifie qu'elles reviennent ; rend 1 si tout va bien.
async fn echo_client(port: i64, numero: i64) -> i64 {
    let p: u16 = try_as<u16>(port).unwrap_or(0)
    match AsyncStream::connect("127.0.0.1", p, 5000) {
        Ok(s) => {
            let mut flux: AsyncStream = s
            flux.set_timeout(10000)
            let mut tour: i64 = 0
            while tour < 3 {
                let mut ligne = StringBuilder::new()
                ligne.push_str("client ")
                let chiffres_n: string = text::from_i64(numero)
                let chiffres_t: string = text::from_i64(tour)
                ligne.push_str(&chiffres_n)
                ligne.push_str(" tour ")
                ligne.push_str(&chiffres_t)
                let attendu: string = ligne.to_string()
                let mut envoi = StringBuilder::new()
                envoi.push_str(&attendu)
                envoi.push_str("\n")
                let message: string = envoi.to_string()
                match flux.write_all(&message) {
                    Ok(fait) => {},
                    Err(e) => { return 0 },
                }
                match flux.read_line_max(200) {
                    Ok(Some(recu)) => {
                        if recu != attendu {
                            return 0
                        }
                    },
                    Ok(None) => { return 0 },
                    Err(e) => { return 0 },
                }
                tour += 1
            }
            match flux.shutdown_write() {
                Ok(fait) => {},
                Err(e) => { return 0 },
            }
            return 1
        },
        Err(e) => { return 0 },
    }
    return 0
}

fn main() -> i32 {
    let mut failures: i64 = 0

    // ===== lecture : read rend ce qui est disponible, EOF = chaîne vide =====
    let l = ecouteur()
    let port = port_de(&l)
    let mut c = client(port)
    let mut s = serveur_de(&l)
    check(&mut failures, c.peer_addr().is_ok() && s.peer_addr().is_ok(), "peer_addr des deux côtés")
    check(&mut failures, match_port(&c, port), "l'adresse distante du client est le port de l'écouteur")
    let envoi = c.write_all("abcdef")
    match s.read(4) {
        Ok(v) => { check(&mut failures, v == "abcd", "read(4) rend 4 octets") },
        Err(e) => { check(&mut failures, false, "read(4)") },
    }
    check(&mut failures, s.buffered() == 0, "rien en tampon après read")
    match s.read(100) {
        Ok(v) => { check(&mut failures, v == "ef", "read rend ce qui reste, sans attendre 100 octets") },
        Err(e) => { check(&mut failures, false, "read") },
    }
    let fermeture = c.shutdown_write()
    match s.read(10) {
        Ok(v) => { check(&mut failures, mem.str_len(&v) == 0, "fin de flux : chaîne vide") },
        Err(e) => { check(&mut failures, false, "read EOF") },
    }

    // ===== read_exact =====
    let l1 = ecouteur()
    let port1 = port_de(&l1)
    let mut c1 = client(port1)
    let mut s1 = serveur_de(&l1)
    let e1 = c1.write_all("0123")
    aio::pause(30)
    let e2 = c1.write_all("456789")
    match s1.read_exact(10) {
        Ok(v) => { check(&mut failures, v == "0123456789", "read_exact(10) recolle deux envois") },
        Err(e) => { check(&mut failures, false, "read_exact") },
    }
    let e3 = c1.write_all("ab")
    let f1 = c1.shutdown_write()
    match s1.read_exact(5) {
        Ok(v) => { check(&mut failures, false, "read_exact au-delà de la fin de flux") },
        Err(e) => { check(&mut failures, !aio::is_timeout(&e), "read_exact interrompu par la fermeture : erreur") },
    }

    // ===== read_line_max =====
    let l2 = ecouteur()
    let port2 = port_de(&l2)
    let mut c2 = client(port2)
    let mut s2 = serveur_de(&l2)
    let m1 = c2.write_all("un\r\ndeux\n\ntrois")
    match s2.read_line_max(50) {
        Ok(Some(ligne)) => { check(&mut failures, ligne == "un", "ligne CRLF sans le CR") },
        Ok(None) => { check(&mut failures, false, "ligne 1 : fin de flux") },
        Err(e) => { check(&mut failures, false, "ligne 1") },
    }
    match s2.read_line_max(50) {
        Ok(Some(ligne)) => { check(&mut failures, ligne == "deux", "ligne LF") },
        Ok(None) => { check(&mut failures, false, "ligne 2 : fin de flux") },
        Err(e) => { check(&mut failures, false, "ligne 2") },
    }
    match s2.read_line_max(50) {
        Ok(Some(ligne)) => { check(&mut failures, mem.str_len(&ligne) == 0, "ligne vide") },
        Ok(None) => { check(&mut failures, false, "ligne vide : fin de flux") },
        Err(e) => { check(&mut failures, false, "ligne vide") },
    }
    let m2 = c2.write_all("\n")
    match s2.read_line_max(50) {
        Ok(Some(ligne)) => { check(&mut failures, ligne == "trois", "ligne complétée par un envoi ultérieur") },
        Ok(None) => { check(&mut failures, false, "ligne 4 : fin de flux") },
        Err(e) => { check(&mut failures, false, "ligne 4") },
    }
    let m3 = c2.shutdown_write()
    match s2.read_line_max(50) {
        Ok(Some(ligne)) => { check(&mut failures, false, "fin de flux attendue") },
        Ok(None) => { check(&mut failures, true, "fin de flux propre : None") },
        Err(e) => { check(&mut failures, false, "fin de flux propre") },
    }

    // trop longue : erreur dédiée, sans lire indéfiniment
    let l3 = ecouteur()
    let port3 = port_de(&l3)
    let mut c3 = client(port3)
    let mut s3 = serveur_de(&l3)
    let mut longue = StringBuilder::new()
    let mut i: i64 = 0
    while i < 300 {
        longue.push_str("a")
        i += 1
    }
    let texte_long: string = longue.to_string()
    let n1 = c3.write_all(&texte_long)
    match s3.read_line_max(50) {
        Ok(x) => { check(&mut failures, false, "ligne trop longue acceptée") },
        Err(e) => { check(&mut failures, aio::is_too_long(&e), "ligne trop longue : is_too_long") },
    }
    // fermeture au milieu d'une ligne : erreur, pas None
    let l4 = ecouteur()
    let port4 = port_de(&l4)
    let mut c4 = client(port4)
    let mut s4 = serveur_de(&l4)
    let o1 = c4.write_all("incomplet")
    let o2 = c4.shutdown_write()
    match s4.read_line_max(50) {
        Ok(x) => { check(&mut failures, false, "ligne incomplète acceptée") },
        Err(e) => { check(&mut failures, !aio::is_too_long(&e) && !aio::is_timeout(&e), "fin de flux au milieu d'une ligne : erreur de réseau") },
    }

    // ===== écriture avec contre-pression : 8 Mio vers un lecteur lent =====
    let l5 = ecouteur()
    let port5 = port_de(&l5)
    let cpu0 = aio::cpu_time_ms()
    let ecrivain = spawn(gros_ecrivain(port5 as i64, 8388608))
    let mut s5 = serveur_de(&l5)
    aio::pause(300)
    let mut recu: i64 = 0
    let mut fini = false
    while !fini {
        match s5.read(65536) {
            Ok(v) => {
                let n: usize = mem.str_len(&v)
                if n == 0 {
                    fini = true
                } else {
                    recu += aio::to_i64(n)
                }
            },
            Err(e) => { fini = true },
        }
    }
    check(&mut failures, recu == 8388608, "8 Mio reçus en entier malgré un lecteur lent")
    check(&mut failures, block_on(ecrivain) == 0, "l'écrivain a tout envoyé")
    check(&mut failures, aio::cpu_time_ms() - cpu0 < 1500, "l'écrivain bloqué n'a pas tourné en boucle")

    // écriture vers un pair qui ne lit pas : le délai coupe
    let l6 = ecouteur()
    let port6 = port_de(&l6)
    let mut c6 = client(port6)
    let s6 = serveur_de(&l6)
    c6.set_timeout(150)
    let mut gros = StringBuilder::new()
    let mut j: i64 = 0
    while j < 1048576 {
        gros.push_str("y")
        j += 1
    }
    let megaoctet: string = gros.to_string()
    let w0 = maintenant()
    let mut coupe = false
    let mut essais: i64 = 0
    while !coupe && essais < 200 {
        match c6.write_all(&megaoctet) {
            Ok(fait) => {},
            Err(e) => { coupe = aio::is_timeout(&e) },
        }
        essais += 1
    }
    check(&mut failures, coupe, "écrire à un pair qui ne lit pas finit par un délai")
    check(&mut failures, maintenant() - w0 < 5000, "…sans attendre indéfiniment")

    // ===== connexion refusée, annulée, accept avec délai, try_accept =====
    let port7 = port_ferme()
    match AsyncStream::connect("127.0.0.1", port7, 1000) {
        Ok(x) => { check(&mut failures, false, "connexion à un port fermé") },
        Err(e) => { check(&mut failures, !aio::is_timeout(&e) && !aio::is_cancelled(&e), "connexion à un port fermé : refusée") },
    }
    let l8 = ecouteur()
    let port8 = port_de(&l8)
    let jeton = aio::CancelToken::new()
    jeton.fire()
    match AsyncStream::connect_with("127.0.0.1", port8, 1000, jeton.id) {
        Ok(x) => { check(&mut failures, false, "connexion avec un jeton levé") },
        Err(e) => { check(&mut failures, aio::is_cancelled(&e), "connexion avec un jeton levé : annulée") },
    }
    // (la connexion annulée a pu aboutir côté noyau : on essaie sur un autre écouteur)
    let l8b = ecouteur()
    let port8b = port_de(&l8b)
    let a0 = maintenant()
    match l8b.accept_within(80) {
        Ok(x) => { check(&mut failures, false, "aucune connexion attendue") },
        Err(e) => { check(&mut failures, aio::is_timeout(&e) && maintenant() - a0 < 600, "accept_within : délai dépassé") },
    }
    match l8b.try_accept() {
        Ok(Some(x)) => { check(&mut failures, false, "try_accept sans connexion") },
        Ok(None) => { check(&mut failures, true, "try_accept sans connexion : None") },
        Err(e) => { check(&mut failures, false, "try_accept : erreur") },
    }
    let mut c8 = client(port8b)
    aio::pause(30)
    match l8b.try_accept() {
        Ok(Some(x)) => { check(&mut failures, true, "try_accept avec une connexion en attente") },
        Ok(None) => { check(&mut failures, false, "try_accept : connexion manquée") },
        Err(e) => { check(&mut failures, false, "try_accept : erreur") },
    }

    // ===== demi-fermeture : le serveur répond après avoir vu la fin de la requête =====
    let l9 = ecouteur()
    let port9 = port_de(&l9)
    let mut c9 = client(port9)
    let mut s9 = serveur_de(&l9)
    let h1 = c9.write_all("ping")
    let h2 = c9.shutdown_write()
    match s9.read(100) {
        Ok(v) => { check(&mut failures, v == "ping", "le serveur lit la requête") },
        Err(e) => { check(&mut failures, false, "demi-fermeture : lecture") },
    }
    match s9.read(100) {
        Ok(v) => { check(&mut failures, mem.str_len(&v) == 0, "puis voit la fin de flux") },
        Err(e) => { check(&mut failures, false, "demi-fermeture : fin") },
    }
    let h3 = s9.write_all("pong")
    match c9.read(100) {
        Ok(v) => { check(&mut failures, v == "pong", "le client reçoit la réponse après sa propre demi-fermeture") },
        Err(e) => { check(&mut failures, false, "demi-fermeture : réponse") },
    }
    let annule: IoError = aio::cancelled()
    check(&mut failures, aio::is_cancelled(&annule) && !aio::is_timeout(&annule), "prédicats d'erreur distincts")

    // ===== passage en flux bloquant =====
    let l10 = ecouteur()
    let port10 = port_de(&l10)
    let c10 = client(port10)
    let s10 = serveur_de(&l10)
    let mut bloquant: TcpStream = c10.into_blocking()
    let b1 = bloquant.write("salut\n")
    let mut s10b = s10
    match s10b.read_line_max(50) {
        Ok(Some(ligne)) => { check(&mut failures, ligne == "salut", "écriture bloquante lue en asynchrone") },
        Ok(None) => { check(&mut failures, false, "into_blocking : fin de flux") },
        Err(e) => { check(&mut failures, false, "into_blocking : erreur") },
    }

    // ===== 300 clients d'écho simultanés, chacun dans sa tâche =====
    let l11 = ecouteur()
    let port11 = port_de(&l11)
    let lfd11 = dupliquer(&l11)
    let serveur = spawn(echo_serveur(lfd11, 300))
    let mut clients: Vec<Future<i64>> = Vec::new()
    let mut n: i64 = 0
    while n < 300 {
        clients.push(spawn(echo_client(port11 as i64, n)))
        n += 1
    }
    let mut bons: i64 = 0
    while clients.len() > 0 {
        match clients.pop() {
            Some(g) => { bons += block_on(g) },
            None => {},
        }
    }
    check(&mut failures, bons == 300, "300 clients d'écho ont chacun reçu leurs 3 lignes")
    check(&mut failures, block_on(serveur) == 900, "le serveur d'écho a servi 900 lignes")
    check(&mut failures, aio::thread_count() <= 8, "toujours peu de fils")
    return finish(failures)
}

// Un port sur lequel plus personne n'écoute.
fn port_ferme() -> u16 {
    let l = ecouteur()
    return port_de(&l)
}

fn match_port(flux: &AsyncStream, port: u16) -> bool {
    match flux.peer_addr() {
        Ok(a) => { return a.port == port },
        Err(e) => { return false },
    }
    return false
}
"####;

const HTTP: &str = r####"
// Serveur HTTP asynchrone (`std::aio::http_server`) : routes, keep-alive,
// pipeline, corps (`Content-Length`, `chunked`), garde-fous (400/413/431/505),
// clients lents, limite de connexions, arrêt propre, état partagé.
use std::aio;
use std::collections::vec::Vec;
use std::http;
use std::aio::http_server::AsyncRunning;
use std::aio::http_server::AsyncServer;
use std::http::Request;
use std::http::Response;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::AtomicI64;
use std::threading::Thread;
use std::time;

// ----- gestionnaires -----

fn accueil(compteur: &AtomicI64, requete: &Request) -> Response {
    let n: i64 = compteur.fetch_add(1) + 1
    return Response::text(200, "bonjour")
}

fn nom(compteur: &AtomicI64, requete: &Request) -> Response {
    match requete.param("n") {
        Some(v) => { return Response::text(200, &v) },
        None => { return Response::text(404, "?") },
    }
    return Response::text(500, "x")
}

fn echo(compteur: &AtomicI64, requete: &Request) -> Response {
    return Response::text(200, &requete.body)
}

// valeur d'en-tête hostile : ne doit jamais scinder la réponse
fn hostile(compteur: &AtomicI64, requete: &Request) -> Response {
    let mut r = Response::text(200, "ok")
    r.set_header("X-Entrant", "a\r\nX-Evil: 1")
    return r
}

fn lent(compteur: &AtomicI64, requete: &Request) -> Response {
    aio::pause(300)
    return Response::text(200, "lent")
}

fn chrono_apres(compteur: &AtomicI64, requete: &Request, reponse: &mut Response) {
    reponse.set_header("X-Apres", "oui")
}

fn garde(compteur: &AtomicI64, requete: &mut Request) -> Option<Response> {
    if requete.path == "/interdit" {
        return Some(Response::text(401, "non"))
    }
    return None
}

fn construire(serveur: &mut AsyncServer<AtomicI64>) {
    serveur.get("/", accueil)
    serveur.get("/n/:n", nom)
    serveur.post("/echo", echo)
    serveur.get("/hostile", hostile)
    serveur.get("/lent", lent)
    serveur.before(garde)
    serveur.after(chrono_apres)
}

// ----- client brut -----

struct Reponse {
    status: i64,
    corps: string,
    en_tetes: string,
    fin: bool,
}

fn connecter(port: u16) -> TcpStream {
    match TcpStream::connect("127.0.0.1", port) {
        Ok(s) => { return s },
        Err(e) => { panic("connexion impossible") },
    }
    panic("inatteignable")
}

fn entier(texte: &str) -> i64 {
    return text::parse_i64(texte).unwrap_or(-1)
}

// Lit une réponse HTTP (ligne d'état, en-têtes, corps par Content-Length).
fn lire_reponse(s: &mut TcpStream) -> Reponse {
    let mut rep = Reponse { status: 0, corps: String.from(""), en_tetes: String.from(""), fin: false }
    match s.read_line() {
        Ok(Some(ligne)) => {
            let morceaux: Vec<string> = text::split(&ligne, " ")
            if morceaux.len() >= 2 {
                rep.status = entier(morceaux.get(1))
            }
        },
        Ok(None) => { rep.fin = true
            return rep },
        Err(e) => { rep.fin = true
            return rep },
    }
    let mut longueur: i64 = 0
    let mut entetes = StringBuilder::new()
    let mut fini = false
    while !fini {
        match s.read_line() {
            Ok(Some(ligne)) => {
                if mem.str_len(&ligne) == 0 {
                    fini = true
                } else {
                    entetes.push_str(&ligne)
                    entetes.push_str("\n")
                    let bas: string = text::to_lowercase(&ligne)
                    if text::starts_with(&bas, "content-length:") {
                        let reste: string = text::substring(&bas, 15, mem.str_len(&bas))
                        let valeur: string = text::trim(&reste)
                        longueur = entier(&valeur)
                    }
                }
            },
            Ok(None) => { fini = true },
            Err(e) => { fini = true },
        }
    }
    rep.en_tetes = entetes.to_string()
    if longueur > 0 {
        let mut restant: usize = try_as<usize>(longueur).unwrap_or(0)
        let mut corps = StringBuilder::new()
        while restant > 0 {
            match s.read(restant) {
                Ok(morceau) => {
                    let n: usize = mem.str_len(&morceau)
                    if n == 0 {
                        restant = 0
                    } else {
                        corps.push_str(&morceau)
                        restant -= n
                    }
                },
                Err(e) => { restant = 0 },
            }
        }
        rep.corps = corps.to_string()
    }
    return rep
}

fn envoyer(s: &mut TcpStream, texte: &str) {
    let ok = s.write(texte)
}

// Une requête simple sur une nouvelle connexion.
fn une_fois(port: u16, requete: &str) -> Reponse {
    let mut s = connecter(port)
    envoyer(&mut s, requete)
    return lire_reponse(&mut s)
}

fn contient(texte: &str, motif: &str) -> bool {
    return text::find(texte, motif).is_some()
}

fn demarrer(serveur: AsyncServer<AtomicI64>) -> AsyncRunning {
    match serveur.listen("127.0.0.1", 0) {
        Ok(r) => { return r },
        Err(e) => { panic("listen impossible") },
    }
    panic("inatteignable")
}

fn ms() -> i64 {
    return time::monotonic_nanos() / 1000000
}

// ----- clients concurrents (un fil chacun) -----

fn client_fil(job: i64) -> i64 {
    let port: u16 = try_as<u16>(job).unwrap_or(0)
    let mut bons: i64 = 0
    let mut i: i64 = 0
    while i < 25 {
        let rep = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        if rep.status == 200 && rep.corps == "bonjour" {
            bons += 1
        }
        i += 1
    }
    return bons
}

// ===== 1. routes, paramètres, 404, 405, HEAD, en-têtes d'intergiciel =====
fn section_1(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    let marche = demarrer(serveur)
    let port = marche.port()
    let a = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, a.status == 200 && a.corps == "bonjour", "GET / -> 200 bonjour")
    check(failures, contient(&a.en_tetes, "X-Apres: oui"), "intergiciel `after` appliqué")
    check(failures, contient(&a.en_tetes, "Connection: close"), "Connection: close honoré")
    let b = une_fois(port, "GET /n/Awa%20Diop HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, b.status == 200 && b.corps == "Awa Diop", "paramètre de route décodé")
    let c = une_fois(port, "GET /absent HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, c.status == 404, "route absente -> 404")
    let d = une_fois(port, "DELETE / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, d.status == 405 && contient(&d.en_tetes, "Allow: GET"), "méthode refusée -> 405 + Allow")
    let e = une_fois(port, "HEAD / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, e.status == 200 && e.corps == "" && contient(&e.en_tetes, "Content-Length: 7"), "HEAD : longueur sans corps")
    let f = une_fois(port, "GET /interdit HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, f.status == 401, "intergiciel `before` répond à la place")
    let g = une_fois(port, "GET /hostile HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, g.status == 200 && !contient(&g.en_tetes, "\nX-Evil") && !text::starts_with(&g.en_tetes, "X-Evil") && contient(&g.en_tetes, "X-Entrant:"), "injection d'en-tête neutralisée")
    let n = marche.stop()
    check(failures, n == 7, "stop rend le nombre de requêtes servies")

}

// ===== 2. keep-alive, pipeline, HTTP/1.0 =====
fn section_2(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    let marche = demarrer(serveur)
    let port = marche.port()
    let mut s = connecter(port)
    let mut ok_ka = true
    let mut i: i64 = 0
    while i < 5 {
        envoyer(&mut s, "GET /n/ka HTTP/1.1\r\nHost: x\r\n\r\n")
        let r = lire_reponse(&mut s)
        if r.status != 200 || r.corps != "ka" || !contient(&r.en_tetes, "keep-alive") {
            ok_ka = false
        }
        i += 1
    }
    check(failures, ok_ka, "cinq requêtes sur une même connexion (keep-alive)")
    check(failures, marche.accepted() == 1, "une seule connexion acceptée")
    // pipeline : trois requêtes d'un coup, trois réponses dans l'ordre
    let mut p = connecter(port)
    envoyer(&mut p, "GET /n/un HTTP/1.1\r\nHost: x\r\n\r\nGET /n/deux HTTP/1.1\r\nHost: x\r\n\r\nGET /n/trois HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let r1 = lire_reponse(&mut p)
    let r2 = lire_reponse(&mut p)
    let r3 = lire_reponse(&mut p)
    check(failures, r1.corps == "un" && r2.corps == "deux" && r3.corps == "trois", "pipeline : réponses dans l'ordre")
    let r4 = lire_reponse(&mut p)
    check(failures, r4.fin, "fermeture après `Connection: close`")
    // HTTP/1.0 sans keep-alive : la connexion se ferme
    let mut q = connecter(port)
    envoyer(&mut q, "GET /n/dix HTTP/1.0\r\n\r\n")
    let r5 = lire_reponse(&mut q)
    let r6 = lire_reponse(&mut q)
    check(failures, r5.status == 200 && r5.corps == "dix" && r6.fin, "HTTP/1.0 ferme la connexion")
    let n = marche.stop()

}

// ===== 3. corps : Content-Length, chunked, limites =====
fn section_3(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.max_body(100)
    serveur.max_head(2000)
    let marche = demarrer(serveur)
    let port = marche.port()
    let a = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
    check(failures, a.status == 200 && a.corps == "hello", "corps Content-Length")
    let b = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n6;ext=1\r\n monde\r\n0\r\nX-Fin: 1\r\n\r\n")
    check(failures, b.status == 200 && b.corps == "hello monde", "corps chunked (extensions et trailers)")
    let c = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 101\r\nConnection: close\r\n\r\n")
    check(failures, c.status == 413, "Content-Length au-delà de la limite -> 413")
    let d = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n40\r\naaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n40\r\n")
    check(failures, d.status == 413, "chunked au-delà de la limite -> 413")
    let e = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\nzz\r\n")
    check(failures, e.status == 400, "taille de morceau invalide -> 400")
    let f = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n\r\n")
    check(failures, f.status == 400, "Content-Length + Transfer-Encoding -> 400 (smuggling)")
    let g = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 4\r\nContent-Length: 5\r\nConnection: close\r\n\r\nabcd")
    check(failures, g.status == 400, "Content-Length contradictoires -> 400")
    let h = une_fois(port, "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: -1\r\nConnection: close\r\n\r\n")
    check(failures, h.status == 400, "Content-Length négatif -> 400")
    let mut longue = StringBuilder::new()
    longue.push_str("GET /")
    let mut i: i64 = 0
    while i < 9000 {
        longue.push_str("a")
        i += 1
    }
    longue.push_str(" HTTP/1.1\r\nHost: x\r\n\r\n")
    let texte: string = longue.to_string()
    let k = une_fois(port, &texte)
    check(failures, k.status == 431, "ligne de requête trop longue -> 431")
    let mut gros = StringBuilder::new()
    gros.push_str("GET / HTTP/1.1\r\nHost: x\r\n")
    let mut j: i64 = 0
    while j < 60 {
        gros.push_str("X-Remplissage: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n")
        j += 1
    }
    gros.push_str("\r\n")
    let texte2: string = gros.to_string()
    let l = une_fois(port, &texte2)
    check(failures, l.status == 431, "en-têtes au-delà de la taille totale -> 431")
    let mut nombreux = StringBuilder::new()
    nombreux.push_str("GET / HTTP/1.1\r\nHost: x\r\n")
    let mut m: i64 = 0
    while m < 120 {
        nombreux.push_str("A: b\r\n")
        m += 1
    }
    nombreux.push_str("\r\n")
    let texte3: string = nombreux.to_string()
    let o = une_fois(port, &texte3)
    check(failures, o.status == 431, "plus de 100 en-têtes -> 431")
    let p = une_fois(port, "GET / HTTP/2.0\r\nHost: x\r\n\r\n")
    check(failures, p.status == 505, "version HTTP/2.0 -> 505")
    let q = une_fois(port, "BONJOUR\r\n\r\n")
    check(failures, q.status == 400, "ligne de requête mal formée -> 400")
    let r = une_fois(port, "get / HTTP/1.1\r\nHost: x\r\n\r\n")
    check(failures, r.status == 400, "méthode en minuscules -> 400")
    let t = une_fois(port, "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n")
    check(failures, t.status == 400, "deux Host -> 400")
    let u = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\n Pli: obsolète\r\n\r\n")
    check(failures, u.status == 400, "en-tête replié -> 400")
    let v = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nMauvais Nom: 1\r\n\r\n")
    check(failures, v.status == 400, "nom d'en-tête invalide -> 400")
    let w = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\n\r\n")
    check(failures, w.status == 200, "le serveur reste utilisable après les erreurs")
    let n = marche.stop()

}

// ===== 4. état partagé, plusieurs clients en parallèle =====
fn section_4(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    let marche = demarrer(serveur)
    let port = marche.port()
    let entree: fn(i64) -> i64 = client_fil
    let mut fils: Vec<Thread<i64>> = Vec::new()
    let mut i: i64 = 0
    while i < 8 {
        fils.push(threading::spawn(entree, port as i64))
        i += 1
    }
    let mut total: i64 = 0
    while fils.len() > 0 {
        match fils.pop() {
            Some(fil) => { total += fil.join() },
            None => {},
        }
    }
    check(failures, total == 200, "200 requêtes de 8 clients parallèles toutes servies")
    check(failures, marche.requests() == 200, "compteur de requêtes du serveur")
    let n = marche.stop()
    check(failures, n == 200, "stop : 200 requêtes servies")

}

// ===== 5. un client lent ne retarde pas les autres =====
fn section_5(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.idle_timeout(30000)
    let marche = demarrer(serveur)
    let port = marche.port()
    // une requête à moitié envoyée, qui reste en plan
    let mut lent_a = connecter(port)
    envoyer(&mut lent_a, "GET / HTTP/1.1\r\nHost: x\r\nX-Plan:")
    // un gestionnaire qui dort 300 ms (tâche garée, worker libre)
    let mut dormeur = connecter(port)
    envoyer(&mut dormeur, "GET /lent HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let t0 = ms()
    let mut i: i64 = 0
    let mut ok = true
    while i < 30 {
        let r = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        if r.status != 200 {
            ok = false
        }
        i += 1
    }
    let t1 = ms()
    check(failures, ok, "30 requêtes normales pendant qu'un client est bloqué à moitié")
    check(failures, t1 - t0 < 250, "elles ne sont pas retardées par le gestionnaire qui dort (30 req en < 250 ms)")
    let r = lire_reponse(&mut dormeur)
    check(failures, r.status == 200 && r.corps == "lent", "la réponse lente finit par arriver")
    let n = marche.stop()

}

// ===== 6. slowloris : échéances absolues, 408, inactivité =====
fn section_6(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.idle_timeout(300)
    serveur.header_timeout(500)
    serveur.body_timeout(500)
    let marche = demarrer(serveur)
    let port = marche.port()
    // connexion silencieuse : fermée sans réponse après `idle_timeout`
    let mut muet = connecter(port)
    let t0 = ms()
    let r1 = lire_reponse(&mut muet)
    let t1 = ms()
    check(failures, r1.fin && t1 - t0 >= 250 && t1 - t0 < 1500, "connexion muette fermée après idle_timeout (sans réponse)")
    // en-têtes envoyés au compte-gouttes : 408 à l'échéance, même si chaque octet arrive à temps
    let mut goutte = connecter(port)
    envoyer(&mut goutte, "GET / HTTP/1.1\r\nHost: x\r\n")
    let t2 = ms()
    let mut k: i64 = 0
    while k < 12 && ms() - t2 < 1500 {
        envoyer(&mut goutte, "X-A: b\r\n")
        aio::pause(100)
        k += 1
    }
    let r2 = lire_reponse(&mut goutte)
    let t3 = ms()
    check(failures, r2.status == 408, "goutte à goutte : 408")
    check(failures, t3 - t2 < 1400, "l'échéance est absolue (pas prolongée par chaque octet)")
    // corps trop lent
    let mut corps_lent = connecter(port)
    envoyer(&mut corps_lent, "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\nabc")
    let t4 = ms()
    let r3 = lire_reponse(&mut corps_lent)
    check(failures, r3.status == 408 && ms() - t4 < 1400, "corps qui n'arrive pas : 408")
    let ok = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, ok.status == 200, "serveur toujours disponible")
    let n = marche.stop()

}

// ===== 7. limite de connexions : 503, puis file d'attente =====
fn section_7(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.max_connections(3)
    serveur.idle_timeout(30000)
    let marche = demarrer(serveur)
    let port = marche.port()
    let mut a = connecter(port)
    let mut b = connecter(port)
    let mut c = connecter(port)
    envoyer(&mut a, "GET /n/a HTTP/1.1\r\nHost: x\r\n\r\n")
    envoyer(&mut b, "GET /n/b HTTP/1.1\r\nHost: x\r\n\r\n")
    envoyer(&mut c, "GET /n/c HTTP/1.1\r\nHost: x\r\n\r\n")
    let ra = lire_reponse(&mut a)
    let rb = lire_reponse(&mut b)
    let rc = lire_reponse(&mut c)
    check(failures, ra.corps == "a" && rb.corps == "b" && rc.corps == "c", "trois connexions servies")
    let d = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, d.status == 503 && contient(&d.en_tetes, "Retry-After: 1"), "au-delà de la limite : 503 + Retry-After")
    check(failures, marche.rejected() >= 1, "compteur de refus")
    check(failures, marche.active() == 3, "trois connexions actives")
    // une place se libère : la suivante passe
    a = connecter(port)
    aio::pause(50)
    envoyer(&mut a, "GET /n/z HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let rz = lire_reponse(&mut a)
    check(failures, rz.status == 503 || rz.status == 200, "la connexion remplaçante reçoit une réponse")
    let n = marche.stop()

}

// ===== 8. file d'attente (queue_when_full) =====
fn section_8(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.max_connections(2)
    serveur.queue_when_full(true)
    serveur.idle_timeout(30000)
    let marche = demarrer(serveur)
    let port = marche.port()
    let mut a = connecter(port)
    let mut b = connecter(port)
    envoyer(&mut a, "GET /n/a HTTP/1.1\r\nHost: x\r\n\r\n")
    envoyer(&mut b, "GET /n/b HTTP/1.1\r\nHost: x\r\n\r\n")
    let ra = lire_reponse(&mut a)
    let rb = lire_reponse(&mut b)
    check(failures, ra.corps == "a" && rb.corps == "b", "deux connexions servies")
    let mut c = connecter(port)
    envoyer(&mut c, "GET /n/c HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let t0 = ms()
    let ignore1 = c.set_read_timeout(300)
    let attente = lire_reponse(&mut c)
    check(failures, attente.status == 0, "la troisième connexion attend (pas de réponse en 300 ms)")
    check(failures, marche.rejected() == 0, "aucun refus en mode file")
    // on libère une place : la connexion en file est servie
    let mut ferme = a
    let ignore2 = c.set_read_timeout(5000)
    let hors = ferme.shutdown_write()
    ferme = connecter(port)
    let suite = lire_reponse(&mut c)
    check(failures, suite.corps == "c", "la connexion en file est servie quand une place se libère")
    let n = marche.stop()

}

// ===== 9. arrêt propre avec des connexions inactives =====
fn section_9(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.idle_timeout(60000)
    let marche = demarrer(serveur)
    let port = marche.port()
    let mut inactifs: Vec<TcpStream> = Vec::new()
    let mut i: i64 = 0
    while i < 50 {
        inactifs.push(connecter(port))
        i += 1
    }
    aio::pause(100)
    check(failures, marche.active() == 50, "50 connexions inactives")
    let t0 = ms()
    let n = marche.stop()
    let t1 = ms()
    check(failures, t1 - t0 < 1000, "stop ne dépend pas de l'inactivité des clients")
    let mut fermes: i64 = 0
    let mut k: usize = 0
    while k < inactifs.len() {
        let c: &mut TcpStream = inactifs.get_mut(k)
        let ignore3 = c.set_read_timeout(2000)
        match c.read(10) {
            Ok(v) => {
                if mem.str_len(&v) == 0 {
                    fermes += 1
                }
            },
            Err(e) => {},
        }
        k += 1
    }
    check(failures, fermes == 50, "les 50 clients voient la fin de flux")

}

// ===== 10. 429 (limitation de débit) =====
fn section_10(failures: &mut i64) {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    construire(&mut serveur)
    serveur.rate_limit(2, 60000)
    let marche = demarrer(serveur)
    let port = marche.port()
    let a = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let b = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let c = une_fois(port, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, a.status == 200 && b.status == 200 && c.status == 429, "limitation de débit : 429 à la troisième")
    let n = marche.stop()

}

fn main() -> i32 {
    let mut failures: i64 = 0
    let limite = aio::raise_fd_limit()
    section_1(&mut failures)
    section_2(&mut failures)
    section_3(&mut failures)
    section_4(&mut failures)
    section_5(&mut failures)
    section_6(&mut failures)
    section_7(&mut failures)
    section_8(&mut failures)
    section_9(&mut failures)
    section_10(&mut failures)
    return finish(failures)
}
"####;

const INACTIVES: &str = r####"
// 2 000 connexions inactives ouvertes en même temps sur un serveur asynchrone,
// puis une requête normale : il doit y répondre aussitôt, sans fil
// supplémentaire ni CPU, puis tout fermer proprement à l'arrêt.
use std::aio;
use std::collections::vec::Vec;
use std::http;
use std::aio::http_server::AsyncRunning;
use std::aio::http_server::AsyncServer;
use std::http::Request;
use std::http::Response;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::threading::AtomicI64;
use std::time;

fn maintenant() -> i64 {
    return time::monotonic_nanos() / 1000000
}

fn accueil(compteur: &AtomicI64, requete: &Request) -> Response {
    let n: i64 = compteur.fetch_add(1) + 1
    return Response::text(200, "bonjour")
}

fn ouvrir(port: u16) -> TcpStream {
    match TcpStream::connect("127.0.0.1", port) {
        Ok(s) => { return s },
        Err(e) => { panic("connexion impossible") },
    }
    panic("inatteignable")
}

fn lancer() -> AsyncRunning {
    let mut serveur: AsyncServer<AtomicI64> = AsyncServer::new(AtomicI64::new(0))
    serveur.get("/", accueil)
    serveur.idle_timeout(120000)
    serveur.max_connections(10000)
    match serveur.listen("127.0.0.1", 0) {
        Ok(r) => { return r },
        Err(e) => { panic("listen impossible") },
    }
    panic("inatteignable")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let limite = aio::raise_fd_limit()
    check(&mut failures, limite >= 4500, "limite de descripteurs assez haute pour 2000 clients + 2000 connexions serveur")

    let marche = lancer()
    let port = marche.port()
    let fils_avant: i64 = aio::thread_count()

    let mut inactifs: Vec<TcpStream> = Vec::new()
    let t0 = maintenant()
    let mut i: i64 = 0
    while i < 2000 {
        inactifs.push(ouvrir(port))
        i += 1
    }
    // laisser le serveur accepter toute la file
    let mut attente: i64 = 0
    while marche.active() < 2000 && attente < 100 {
        aio::pause(50)
        attente += 1
    }
    check(&mut failures, marche.active() == 2000, "2000 connexions actives côté serveur")
    check(&mut failures, marche.peak() >= 2000, "pic de connexions simultanées")
    check(&mut failures, aio::thread_count() <= fils_avant + 1, "le nombre de fils n'a pas augmenté avec les connexions")
    check(&mut failures, aio::thread_count() <= 8, "moins de 8 fils pour 2000 connexions")

    // inactives : le serveur ne consomme pas de CPU
    let cpu0 = aio::cpu_time_ms()
    aio::pause(500)
    check(&mut failures, aio::cpu_time_ms() - cpu0 < 100, "2000 connexions inactives pendant 500 ms : moins de 100 ms de CPU")

    // une requête normale parmi elles
    let adresse: string = adresse_de(port)
    let r0 = maintenant()
    let mut bonnes: i64 = 0
    let mut k: i64 = 0
    while k < 20 {
        match http::get(&adresse) {
            Ok(r) => {
                if r.status == 200 && r.body == "bonjour" {
                    bonnes += 1
                }
            },
            Err(e) => {},
        }
        k += 1
    }
    check(&mut failures, bonnes == 20, "20 requêtes normales servies malgré les 2000 connexions inactives")
    check(&mut failures, maintenant() - r0 < 2000, "elles ne sont pas retardées")
    check(&mut failures, aio::thread_count() <= 8, "toujours peu de fils")

    // un client inactif qui se réveille est servi lui aussi
    let ligne_etat: string = reveiller(&mut inactifs)
    check(&mut failures, ligne_etat == "HTTP/1.1 200 OK", "une connexion restée inactive répond quand elle parle enfin")

    // arrêt : les 2000 connexions sont fermées par le serveur, vite
    let s0 = maintenant()
    let servies = marche.stop()
    check(&mut failures, maintenant() - s0 < 3000, "arrêt rapide malgré 2000 connexions")
    check(&mut failures, servies == 21, "21 requêtes servies au total")
    let mut fermes: i64 = 0
    let mut j: usize = 0
    while j < inactifs.len() {
        let c: &mut TcpStream = inactifs.get_mut(j)
        let delai = c.set_read_timeout(3000)
        match c.read(10) {
            Ok(v) => {
                if mem.str_len(&v) == 0 {
                    fermes += 1
                }
            },
            Err(e) => {},
        }
        j += 1
    }
    check(&mut failures, fermes == 1999, "les 1999 clients restants voient la fin de flux")
    return finish(failures)
}

fn adresse_de(port: u16) -> string {
    let mut u = StringBuilder::new()
    u.push_str("http://127.0.0.1:")
    let chiffres: string = text::from_i64(port as i64)
    u.push_str(&chiffres)
    u.push_str("/")
    return u.to_string()
}

// Fait parler le dernier client inactif ; rend la ligne d'état de la réponse.
fn reveiller(inactifs: &mut Vec<TcpStream>) -> string {
    match inactifs.pop() {
        Some(c) => {
            let mut flux: TcpStream = c
            let envoi = flux.write("GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            match flux.read_line() {
                Ok(Some(l)) => { return l },
                Ok(None) => { return String.from("") },
                Err(e) => { return String.from("") },
            }
        },
        None => { return String.from("") },
    }
    return String.from("")
}
"####;

#[test]
fn reacteur() {
    support::verifier_avec(
        "asynchrone_reacteur",
        REACTEUR,
        &[],
        Duration::from_secs(600),
    );
}

#[test]
fn flux() {
    support::verifier_avec("asynchrone_flux", FLUX, &[], Duration::from_secs(600));
}

#[test]
fn http() {
    support::verifier_avec("asynchrone_http", HTTP, &[], Duration::from_secs(600));
}

#[test]
fn inactives() {
    support::verifier_avec(
        "asynchrone_inactives",
        INACTIVES,
        &[],
        Duration::from_secs(600),
    );
}
