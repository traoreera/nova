//! `std::http` (nova.md §23.29) : messages HTTP/1.1, client et serveur à pool
//! de threads. Un premier test lance serveur et client dans le même programme ;
//! le second envoie des octets bruts à un serveur NOVA (pipeline, `chunked`,
//! limites, messages mal formés, clients concurrents).

mod support;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAMME: &str = r####"
use std::http;
use std::http::Request;
use std::http::Response;
use std::http::Server;
use std::http::Header;
use std::text;
use std::collections::vec::Vec;
use std::threading::AtomicI64;

struct Etat {
    compteur: AtomicI64,
    nom: string,
}

fn accueil(etat: &Etat, requete: &Request) -> Response {
    return Response::text(200, &etat.nom)
}

fn bonjour(etat: &Etat, requete: &Request) -> Response {
    let n: i64 = etat.compteur.fetch_add(1)
    match requete.param("nom") {
        Some(nom) => {
            let mut sortie = text::StringBuilder::new()
            sortie.push_str("bonjour ")
            sortie.push_str(&nom)
            sortie.push_str(" #")
            let numero: string = text::from_i64(n)
            sortie.push_str(&numero)
            let texte: string = sortie.to_string()
            return Response::text(200, &texte)
        },
        None => { return Response::text(400, "nom manquant") },
    }
    return Response::text(500, "inatteignable")
}

fn echo(etat: &Etat, requete: &Request) -> Response {
    let mut reponse = Response::text(201, &requete.body)
    match requete.header("content-type") {
        Some(type_contenu) => { reponse.set_header("X-Type-Recu", &type_contenu) },
        None => {},
    }
    return reponse
}

fn recherche(etat: &Etat, requete: &Request) -> Response {
    let mut sortie = text::StringBuilder::new()
    match requete.query_get("q") {
        Some(q) => { sortie.push_str(&q) },
        None => { sortie.push_str("(rien)") },
    }
    let texte: string = sortie.to_string()
    return Response::text(200, &texte)
}

fn fichiers(etat: &Etat, requete: &Request) -> Response {
    let reste: string = requete.param("*").unwrap()
    return Response::text(200, &reste)
}

fn ancien(etat: &Etat, requete: &Request) -> Response {
    return Response::redirect(302, "/bonjour/redirige")
}

fn essai(failures: &mut i64) -> Result<i64, http::HttpError> {
    let mut serveur: Server<Etat> = Server::new(Etat { compteur: AtomicI64::new(0), nom: String.from("Nova") })
    serveur.get("/", accueil)
    serveur.get("/bonjour/:nom", bonjour)
    serveur.post("/echo", echo)
    serveur.get("/recherche", recherche)
    serveur.get("/fichiers/*", fichiers)
    serveur.get("/ancien", ancien)
    let en_marche = match_listen(serveur)
    let port: u16 = en_marche.port()
    let base: string = String.from("http://127.0.0.1:") 
    let mut b = text::StringBuilder::from(&base)
    let numero: string = text::from_i64(port as i64)
    b.push_str(&numero)
    let racine: string = b.to_string()

    let r1 = http::get(&racine)?
    check(failures, r1.status == 200 && r1.body == "Nova", "GET /")
    check(failures, r1.header("content-type").unwrap() == "text/plain; charset=utf-8", "content-type")
    check(failures, r1.header("Content-Length").unwrap() == "4", "content-length")
    check(failures, r1.header("date").is_some() && r1.header("server").unwrap() == "nova", "date et server")

    let u2: string = join(&racine, "/bonjour/Awa%20Diop")
    let r2 = http::get(&u2)?
    check(failures, r2.status == 200 && r2.body == "bonjour Awa Diop #0", "route avec parametre decode")
    let u2b: string = join(&racine, "/bonjour/Moussa")
    let r2b = http::get(&u2b)?
    check(failures, r2b.body == "bonjour Moussa #1", "etat partage")

    let u3: string = join(&racine, "/echo")
    let r3 = http::post(&u3, "application/json", "{\"a\":1}")?
    check(failures, r3.status == 201 && r3.body == "{\"a\":1}", "POST echo")
    check(failures, r3.header("x-type-recu").unwrap() == "application/json", "en-tete recu")

    let u4: string = join(&racine, "/recherche?q=a%20b+c&z=1")
    let r4 = http::get(&u4)?
    check(failures, r4.body == "a b c", "query decodee")
    let u4b: string = join(&racine, "/recherche")
    let r4b = http::get(&u4b)?
    check(failures, r4b.body == "(rien)", "query absente")

    let u5: string = join(&racine, "/fichiers/a/b%20c/d.txt")
    let r5 = http::get(&u5)?
    check(failures, r5.body == "a/b c/d.txt", "joker")

    let u6: string = join(&racine, "/inconnu")
    let r6 = http::get(&u6)?
    check(failures, r6.status == 404, "404")
    let u7: string = join(&racine, "/echo")
    let r7 = http::get(&u7)?
    check(failures, r7.status == 405 && r7.header("allow").unwrap() == "POST", "405 avec Allow")

    let none: Vec<Header> = Vec::new()
    let u8: string = join(&racine, "/")
    let r8 = http::request("HEAD", &u8, &none, "")?
    check(failures, r8.status == 200 && r8.body == "" && r8.header("content-length").unwrap() == "4", "HEAD sans corps")

    let u9: string = join(&racine, "/ancien")
    let r9 = http::get(&u9)?
    check(failures, r9.status == 200 && r9.body == "bonjour redirige #2", "redirection suivie")

    let r10 = http::get("https://127.0.0.1/")
    check(failures, r10.is_err(), "https refuse")
    let servies: i64 = en_marche.stop()
    check(failures, servies >= 10, "arret propre")
    return Ok(servies)
}

fn join(base: &str, suite: &str) -> string {
    let mut b = text::StringBuilder::from(base)
    b.push_str(suite)
    return b.to_string()
}

fn match_listen(serveur: Server<Etat>) -> http::Running {
    match serveur.listen("127.0.0.1", 0, 4) {
        Ok(running) => { return running },
        Err(e) => {
            print("listen", e.message())
            panic("listen impossible")
        },
    }
    panic("inatteignable")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    match essai(&mut failures) {
        Ok(n) => {},
        Err(e) => {
            print("erreur", e.message())
            failures += 1
        },
    }
    return finish(failures)
}

"####;

#[test]
fn serveur_et_client_dans_un_meme_programme() {
    support::verifier("http", PROGRAMME);
}

const SERVEUR: &str = r####"
use std::http::Request;
use std::http::Response;
use std::http::Server;

fn echo(etat: &i64, requete: &Request) -> Response {
    return Response::text(200, &requete.body)
}

fn salut(etat: &i64, requete: &Request) -> Response {
    return Response::text(200, "salut")
}

fn main() -> i32 {
    let mut serveur: Server<i64> = Server::new(0)
    serveur.max_body = 1000
    serveur.post("/echo", echo)
    serveur.get("/", salut)
    match serveur.listen("127.0.0.1", PORT, 3) {
        Ok(en_marche) => {
            let servies = en_marche.wait()
        },
        Err(e) => { print(e.message()) },
    }
    return 0
}
"####;

/// Serveur NOVA lancé en arrière-plan, tué à la fin du test.
struct ServeurLance {
    enfant: std::process::Child,
    port: u16,
    _bac: support::Bac,
}

impl Drop for ServeurLance {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

fn port_libre() -> u16 {
    let ecoute = std::net::TcpListener::bind("127.0.0.1:0").expect("port libre");
    ecoute.local_addr().expect("adresse").port()
}

fn lancer_serveur() -> ServeurLance {
    let bac = support::Bac::nouveau("http_serveur");
    let port = port_libre();
    let binaire = support::compiler(&bac, &SERVEUR.replace("PORT", &port.to_string()));
    let enfant = Command::new(&binaire)
        .current_dir(&bac.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("lancement du serveur");
    let serveur = ServeurLance {
        enfant,
        port,
        _bac: bac,
    };
    let debut = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            debut.elapsed() < Duration::from_secs(10),
            "le serveur ne démarre pas"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    serveur
}

/// Envoie `octets`, lit jusqu'à la fermeture (ou 3 s de silence).
fn parler(port: u16, octets: &[u8]) -> Vec<u8> {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).expect("connexion");
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("délai");
    let _ = socket.write_all(octets);
    let mut recu = Vec::new();
    let mut tampon = [0u8; 4096];
    loop {
        match socket.read(&mut tampon) {
            Ok(0) => break,
            Ok(n) => recu.extend_from_slice(&tampon[..n]),
            Err(_) => break,
        }
    }
    let _ = socket.shutdown(Shutdown::Both);
    recu
}

fn statut(reponse: &[u8]) -> String {
    let texte = String::from_utf8_lossy(reponse);
    texte.lines().next().unwrap_or("").to_string()
}

fn contient(reponse: &[u8], morceau: &str) -> bool {
    String::from_utf8_lossy(reponse).contains(morceau)
}

#[test]
fn serveur_robuste_face_aux_messages_invalides() {
    let serveur = lancer_serveur();
    let port = serveur.port;

    let d = parler(
        port,
        b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert!(
        statut(&d) == "HTTP/1.1 200 OK" && d.ends_with(b"salut"),
        "GET / : {d:?}"
    );

    let d = parler(
        port,
        b"GET / HTTP/1.1\r\nHost: x\r\n\r\nGET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(
        String::from_utf8_lossy(&d)
            .matches("HTTP/1.1 200 OK")
            .count(),
        2,
        "pipeline : {d:?}"
    );

    let d = parler(
        port,
        b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
    );
    assert!(
        statut(&d) == "HTTP/1.1 200 OK" && d.ends_with(b"hello"),
        "Content-Length : {d:?}"
    );

    let d = parler(
        port,
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n6;ext=1\r\n monde\r\n0\r\nX-T: 1\r\n\r\n",
    );
    assert!(
        statut(&d) == "HTTP/1.1 200 OK" && d.ends_with(b"hello monde"),
        "chunked : {d:?}"
    );

    let mut gros =
        b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n"
            .to_vec();
    gros.extend(std::iter::repeat_n(b'a', 5000));
    let d = parler(port, &gros);
    assert!(
        statut(&d).starts_with("HTTP/1.1 413"),
        "corps trop grand : {}",
        statut(&d)
    );

    let d = parler(port, b"BLABLA\r\n\r\n");
    assert!(
        statut(&d).starts_with("HTTP/1.1 400"),
        "ligne invalide : {}",
        statut(&d)
    );

    let d = parler(port, b"GET / HTTP/2.0\r\nHost: x\r\n\r\n");
    assert!(
        statut(&d).starts_with("HTTP/1.1 505"),
        "version : {}",
        statut(&d)
    );

    let mut long = b"GET / HTTP/1.1\r\nX-Big: ".to_vec();
    long.extend(std::iter::repeat_n(b'a', 20000));
    long.extend_from_slice(b"\r\n\r\n");
    let d = parler(port, &long);
    assert!(
        statut(&d).starts_with("HTTP/1.1 431"),
        "ligne trop longue : {}",
        statut(&d)
    );

    let mut nombreux = b"GET / HTTP/1.1\r\n".to_vec();
    for i in 0..150 {
        nombreux.extend_from_slice(format!("H{i}: v\r\n").as_bytes());
    }
    nombreux.extend_from_slice(b"\r\n");
    let d = parler(port, &nombreux);
    assert!(
        statut(&d).starts_with("HTTP/1.1 431"),
        "trop d'en-têtes : {}",
        statut(&d)
    );

    let d = parler(
        port,
        b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: abc\r\n\r\n",
    );
    assert!(
        statut(&d).starts_with("HTTP/1.1 400"),
        "Content-Length invalide : {}",
        statut(&d)
    );

    let d = parler(port, b"GET / HTTP/1.0\r\n\r\n");
    assert!(
        statut(&d) == "HTTP/1.1 200 OK" && contient(&d, "Connection: close"),
        "HTTP/1.0 : {d:?}"
    );

    // un client qui disparaît au milieu d'un corps ne gêne pas le suivant
    {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).expect("connexion");
        let _ =
            socket.write_all(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\nabc");
    }
    std::thread::sleep(Duration::from_millis(200));
    let d = parler(
        port,
        b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(statut(&d), "HTTP/1.1 200 OK", "après une déconnexion");

    // vingt clients simultanés sur trois threads
    let clients: Vec<_> = (0..20)
        .map(|_| {
            std::thread::spawn(move || {
                let d = parler(
                    port,
                    b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
                );
                statut(&d) == "HTTP/1.1 200 OK"
            })
        })
        .collect();
    for client in clients {
        assert!(
            client.join().expect("client"),
            "un client simultané a échoué"
        );
    }

    // un client muet n'empêche pas les autres d'être servis
    let _muet = TcpStream::connect(("127.0.0.1", port)).expect("connexion");
    let d = parler(
        port,
        b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(statut(&d), "HTTP/1.1 200 OK", "avec un client muet");
}
