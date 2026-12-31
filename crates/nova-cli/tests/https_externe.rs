//! HTTPS/WSS face au monde extérieur (`std::http`, `std::websocket`, `std::tls`,
//! nova.md §23.51) : ce que `https.rs` (client et serveur dans le même programme,
//! quelques clients Python/curl) ne couvre pas.
//!
//! - `serveur_tls_face_a_des_clients_externes` : un serveur NOVA `listen_tls` +
//!   `upgrade_conn` (certificats EC P-256 puis RSA 2048 générés par `openssl`)
//!   attaqué par `curl`, `openssl s_client`, `ab` et un client WebSocket Python
//!   écrit à la main : versions de TLS, chiffrements, ALPN, écho de 273 Ko, trames
//!   WebSocket de 0 à 70 000 octets, fragmentation, ping, fermeture. Chaque outil
//!   absent est sauté avec un message ; sans `openssl` ni NOVA, rien ne tourne.
//! - `client_serveurs_publics` : le client NOVA contre `example.com`, `wikipedia.org`,
//!   `badssl.com` et deux serveurs d'écho `wss://`. Désactivé sans
//!   `NOVA_TEST_RESEAU=1` (il dépend d'Internet).

mod support;

use std::net::TcpListener;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

const SERVEUR: &str = r####"

// Serveur HTTPS + WSS autonome pour les clients externes (curl, openssl, Python).
// Variables : PORT, CERT, KEY. Affiche « prêt » une fois à l'écoute.
use std::env;
use std::http::conn::Conn;
use std::http::Request;
use std::http::Response;
use std::http::Server;
use std::text;
use std::websocket;
use std::websocket::Message;
use std::websocket::WebSocket;

struct Etat {
    nom: string,
}

fn hello(etat: &Etat, request: &Request) -> Response {
    return Response::text(200, "bonjour tls")
}

fn echo(etat: &Etat, request: &Request) -> Response {
    return Response::text(200, &request.body)
}

fn salon(etat: &Etat, request: &Request, conn: Conn) {
    match websocket::accept(conn, request) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            let sent = ws.send_text("bienvenue")
            let mut open = true
            while open {
                match ws.receive() {
                    Ok(Message::Text(t)) => {
                        let sent2 = ws.send_text(&t)
                    },
                    Ok(Message::Binary(b)) => {
                        let sent2 = ws.send_binary(&b)
                    },
                    Ok(Message::Close(code, reason)) => { open = false },
                    Err(e) => { open = false },
                }
            }
        },
        Err(e) => {},
    }
}

fn main() -> i32 {
    let cert: string = env::var("CERT").unwrap_or(String.from("ec.pem"))
    let key: string = env::var("KEY").unwrap_or(String.from("ec.key"))
    let port_text: string = env::var("PORT").unwrap_or(String.from("0"))
    let port: u16 = try_as<u16>(text::parse_i64(&port_text).unwrap()).unwrap()
    let mut server: Server<Etat> = Server::new(Etat { nom: String.from("x") })
    server.get("/hello", hello)
    server.post("/echo", echo)
    server.upgrade_conn("/chat/:room", salon)
    match server.listen_tls("127.0.0.1", port, 8, &cert, &key) {
        Ok(running) => {
            print("prêt", running.port())
            let code = running.wait()
        },
        Err(e) => {
            print("serveur TLS non démarré :", e.message())
            return 1
        },
    }
    return 0
}
"####;

const PUBLIC: &str = r####"

// Le client `std::http::Client` / `websocket::connect` contre de VRAIS serveurs
// publics (magasin de certificats du système). Désactivé sans NOVA_TEST_RESEAU :
// il dépend d'Internet et de `badssl.com`, qui coupe parfois les rafales (une
// réinitialisation de connexion est donc réessayée trois fois).
use std::env;
use std::http::Client;
use std::text;
use std::threading;
use std::websocket;
use std::websocket::Message;

struct Issue {
    status: u16,
    tls: string,
    message: string,
}

fn obtenir(url: &str) -> Issue {
    let mut issue = Issue { status: 0, tls: String.from(""), message: String.from("") }
    let mut tentative: i64 = 0
    while tentative < 3 {
        tentative += 1
        let mut client = Client::new()
        client.set_timeout(20000)
        match client.get(url) {
            Ok(r) => {
                return Issue { status: r.status, tls: String.from(""), message: String.from("") }
            },
            Err(e) => {
                issue = Issue { status: 0, tls: client.last_tls_error(), message: e.message() }
            },
        }
        if !text::contains(&issue.message, "réinitialisée") {
            return issue
        }
        threading::sleep_ms(2000)
    }
    return issue
}

fn accepte(failures: &mut i64, nom: &str, url: &str) {
    let r = obtenir(url)
    if r.status != 200 {
        print(nom, "statut", r.status, r.tls, r.message)
    }
    check(failures, r.status == 200, nom)
}

fn refuse(failures: &mut i64, nom: &str, url: &str, cause: &str) {
    let r = obtenir(url)
    let ok: bool = r.status == 0 && text::contains(&r.tls, cause)
    if !ok {
        print(nom, "statut", r.status, r.tls, r.message)
    }
    check(failures, ok, nom)
}

fn echo_ws(url: &str) -> bool {
    let mut recu = false
    match websocket::connect(url) {
        Ok(s) => {
            let mut sock = s
            let sent = sock.send_text("bonjour nova")
            let mut n: i64 = 0
            while !recu && n < 6 {
                n += 1
                match sock.receive() {
                    Ok(m) => {
                        match m {
                            Message::Text(t) => {
                                if t == "bonjour nova" {
                                    recu = true
                                }
                            },
                            Message::Binary(b) => {},
                            Message::Close(c, r) => { n = 99 },
                        }
                    },
                    Err(e) => { n = 99 },
                }
            }
            let closed = sock.close(1000, "fin")
        },
        Err(e) => { print(url, e.message()) },
    }
    return recu
}

fn main() -> i32 {
    match env::var("NOVA_TEST_RESEAU") {
        Some(_) => {},
        None => {
            print("ignoré : NOVA_TEST_RESEAU absent (accès Internet requis)")
            return 0
        },
    }
    let mut failures: i64 = 0
    accepte(&mut failures, "example.com", "https://example.com/")
    accepte(&mut failures, "redirection http vers https", "http://example.com/")
    accepte(&mut failures, "wikipedia.org (redirection, gros corps)", "https://www.wikipedia.org/")
    accepte(&mut failures, "TLS 1.2 seul", "https://tls-v1-2.badssl.com:1012/")
    accepte(&mut failures, "ECC 256", "https://ecc256.badssl.com/")
    accepte(&mut failures, "RSA 4096", "https://rsa4096.badssl.com/")
    refuse(&mut failures, "certificat expiré", "https://expired.badssl.com/", "certificate has expired")
    refuse(&mut failures, "certificat autosigné", "https://self-signed.badssl.com/", "self-signed certificate")
    refuse(&mut failures, "racine non fiable", "https://untrusted-root.badssl.com/", "self-signed certificate")
    refuse(&mut failures, "nom d'hôte erroné", "https://wrong.host.badssl.com/", "hostname mismatch")
    refuse(&mut failures, "TLS 1.0 refusé", "https://tls-v1-0.badssl.com:1010/", "unsupported protocol")
    // deux services d'écho : un seul suffit, ils tombent parfois en panne
    let a: bool = echo_ws("wss://ws.postman-echo.com/raw")
    let b: bool = echo_ws("wss://echo.websocket.org/")
    check(&mut failures, a || b, "wss : écho d'au moins un service public")
    return finish(failures)
}
"####;

const CLIENT_WS: &str = r####"

import base64, hashlib, os, socket, ssl, struct, sys

port, cafile = int(sys.argv[1]), sys.argv[2]
ctx = ssl.create_default_context(cafile=cafile)
s = ctx.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=10), server_hostname="localhost")
print("TLS", s.version(), s.cipher()[0])
key = base64.b64encode(os.urandom(16)).decode()
s.sendall(("GET /chat/salon1 HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
           f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
buf = b""
while b"\r\n\r\n" not in buf:
    buf += s.recv(4096)
head, rest = buf.split(b"\r\n\r\n", 1)
lines = head.decode().split("\r\n")
accept = [l.split(": ", 1)[1] for l in lines if l.lower().startswith("sec-websocket-accept")][0]
attendu = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
ok = True

def verif(nom, cond):
    global ok
    print(("ok  " if cond else "ECHEC ") + nom)
    ok = ok and cond

verif("101 Switching Protocols", lines[0].endswith("101 Switching Protocols"))
verif("Sec-WebSocket-Accept correct", accept == attendu)

def lire(n):
    global rest
    while len(rest) < n:
        d = s.recv(65536)
        if not d:
            raise EOFError
        rest += d
    out, rest = rest[:n], rest[n:]
    return out

def trame():
    b0, b1 = lire(2)
    n = b1 & 127
    if n == 126: n = struct.unpack(">H", lire(2))[0]
    elif n == 127: n = struct.unpack(">Q", lire(8))[0]
    assert not (b1 & 128), "le serveur ne doit pas masquer"
    return b0 >> 7, b0 & 15, lire(n)

def envoyer(op, data, fin=1):
    mask = os.urandom(4)
    n = len(data)
    h = bytes([(fin << 7) | op])
    if n < 126: h += bytes([128 | n])
    elif n < 65536: h += bytes([128 | 126]) + struct.pack(">H", n)
    else: h += bytes([128 | 127]) + struct.pack(">Q", n)
    s.sendall(h + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

fin, op, d = trame(); verif("bienvenue", op == 1 and d == b"bienvenue")
envoyer(1, "écho 日本 😀".encode()); fin, op, d = trame(); verif("texte UTF-8", op == 1 and d.decode() == "écho 日本 😀")
for taille in (0, 125, 126, 65535, 65536, 70000):
    payload = os.urandom(taille)
    envoyer(2, payload); fin, op, d = trame(); verif(f"binaire de {taille} octets", op == 2 and d == payload)
envoyer(1, b"mor", fin=0); envoyer(0, b"ce", fin=0); envoyer(0, b"aux", fin=1)
fin, op, d = trame(); verif("message fragmenté recollé", op == 1 and d == b"morceaux")
envoyer(9, b"ping!"); fin, op, d = trame(); verif("ping -> pong, même charge", op == 10 and d == b"ping!")
envoyer(8, struct.pack(">H", 1000) + b"fin")
fin, op, d = trame(); verif("close renvoyé, code 1000", op == 8 and struct.unpack(">H", d[:2])[0] == 1000)
s.close()
print("TOUT PASSE" if ok else "ECHECS")
sys.exit(0 if ok else 1)
"####;

fn port_libre() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("port libre")
        .local_addr()
        .expect("adresse locale")
        .port()
}

fn outil_present(nom: &str, option: &str) -> bool {
    Command::new(nom)
        .arg(option)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Lance `commande`, attend au plus 30 s (sa sortie est lue pendant l'attente).
fn lancer(commande: &mut Command) -> Output {
    let enfant = commande
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lancement de la commande");
    support::attendre(enfant, Duration::from_secs(30))
}

fn texte(sortie: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&sortie.stdout),
        String::from_utf8_lossy(&sortie.stderr)
    )
}

/// Le serveur NOVA, tué à la destruction (lui seul).
struct Serveur {
    enfant: Child,
    port: u16,
}

impl Drop for Serveur {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

fn demarrer(
    binaire: &std::path::Path,
    dossier: &std::path::Path,
    cert: &str,
    cle: &str,
) -> Serveur {
    let port = port_libre();
    let enfant = Command::new(binaire)
        .current_dir(dossier)
        .env("PORT", port.to_string())
        .env("CERT", cert)
        .env("KEY", cle)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("lancement du serveur NOVA");
    let serveur = Serveur { enfant, port };
    for _ in 0..200 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return serveur;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("le serveur NOVA n'écoute pas sur le port {port}");
}

fn generer_certificat(dossier: &std::path::Path, genre: &str) -> (String, String) {
    let (cert, cle) = (format!("{genre}.pem"), format!("{genre}.key"));
    let cle_arg: &[&str] = if genre == "ec" {
        &["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"]
    } else {
        &["-newkey", "rsa:2048"]
    };
    let sortie = lancer(
        Command::new("openssl")
            .current_dir(dossier)
            .args([
                "req",
                "-x509",
                "-nodes",
                "-days",
                "30",
                "-subj",
                "/CN=localhost",
            ])
            .args(["-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1"])
            .args(cle_arg)
            .args(["-keyout", &cle, "-out", &cert]),
    );
    assert!(sortie.status.success(), "openssl req : {}", texte(&sortie));
    (cert, cle)
}

fn verifier_genre(binaire: &std::path::Path, dossier: &std::path::Path, genre: &str) {
    let (cert, cle) = generer_certificat(dossier, genre);
    let serveur = demarrer(binaire, dossier, &cert, &cle);
    let url = format!("https://localhost:{}", serveur.port);
    let hote = format!("localhost:{}:127.0.0.1", serveur.port);
    let ac = dossier.join(&cert);
    let ac = ac.to_str().expect("chemin UTF-8");

    if outil_present("curl", "--version") {
        for version in ["1.2", "1.3"] {
            let sortie = lancer(Command::new("curl").args([
                "-sS",
                "--max-time",
                "20",
                "--resolve",
                &hote,
                "--cacert",
                ac,
                &format!("--tlsv{version}"),
                "--tls-max",
                version,
                &format!("{url}/hello"),
            ]));
            assert_eq!(
                texte(&sortie),
                "bonjour tls",
                "{genre} curl TLS {version} : {}",
                texte(&sortie)
            );
        }
        // écho de 273 Ko : le corps revient identique
        let corps: String = (0..273_068u32)
            .map(|i| char::from(b'a' + (i.wrapping_mul(7919) % 26) as u8))
            .collect();
        std::fs::write(dossier.join("corps.txt"), &corps).expect("corps");
        let sortie = lancer(Command::new("curl").current_dir(dossier).args([
            "-sS",
            "--max-time",
            "20",
            "--resolve",
            &hote,
            "--cacert",
            ac,
            "-X",
            "POST",
            "--data-binary",
            "@corps.txt",
            &format!("{url}/echo"),
        ]));
        assert!(
            sortie.stdout == corps.as_bytes(),
            "{genre} écho de 273 Ko différent ({} octets reçus) : {}",
            sortie.stdout.len(),
            String::from_utf8_lossy(&sortie.stderr)
        );
        // sans l'autorité : le certificat autosigné est refusé (code 60)
        let sortie = lancer(Command::new("curl").args([
            "-sS",
            "--max-time",
            "20",
            "--resolve",
            &hote,
            "-o",
            "/dev/null",
            &format!("{url}/hello"),
        ]));
        assert_eq!(
            sortie.status.code(),
            Some(60),
            "{genre} : {}",
            texte(&sortie)
        );
    } else {
        eprintln!("curl absent : étape sautée");
    }

    if outil_present("openssl", "version") {
        let sonde = |options: &[&str]| {
            texte(&lancer(
                Command::new("openssl")
                    .args(["s_client", "-connect"])
                    .arg(format!("127.0.0.1:{}", serveur.port))
                    .args(["-servername", "localhost", "-CAfile", ac])
                    .args(options),
            ))
        };
        let t13 = sonde(&["-tls1_3"]);
        assert!(
            t13.contains("Protocol: TLSv1.3") && t13.contains("Verification: OK"),
            "{genre} : {t13}"
        );
        assert!(
            t13.contains("Cipher is TLS_AES_"),
            "{genre} TLS 1.3 : {t13}"
        );
        let t12 = sonde(&["-tls1_2"]);
        assert!(
            t12.contains("Protocol: TLSv1.2") && t12.contains("Verification: OK"),
            "{genre} : {t12}"
        );
        let attendu = if genre == "ec" {
            "ECDHE-ECDSA-"
        } else {
            "ECDHE-RSA-"
        };
        assert!(t12.contains(attendu), "{genre} TLS 1.2 : {t12}");
        // le serveur n'offre pas h2 : ALPN retombe sur http/1.1
        let alpn = sonde(&["-alpn", "h2,http/1.1"]);
        assert!(alpn.contains("ALPN protocol: http/1.1"), "{genre} : {alpn}");
        // TLS 1.1 et 1.0 : refusés par le serveur (le client moderne d'OpenSSL
        // peut refuser de les tenter, auquel cas on ne conclut rien)
        for ancien in ["-tls1_1", "-tls1"] {
            let sortie = sonde(&[ancien, "-cipher", "ALL:@SECLEVEL=0"]);
            if sortie.contains("no protocols available") || sortie.contains("Unknown option") {
                eprintln!("{genre} {ancien} : non essayé par le client OpenSSL");
                continue;
            }
            assert!(
                sortie.contains("alert protocol version"),
                "{genre} {ancien} devrait être refusé par une alerte de version : {sortie}"
            );
        }
    } else {
        eprintln!("openssl absent : sondes TLS sautées");
    }

    if outil_present("python3", "--version") {
        std::fs::write(dossier.join("client_ws.py"), CLIENT_WS).expect("client");
        let sortie = lancer(Command::new("python3").current_dir(dossier).args([
            "client_ws.py",
            &serveur.port.to_string(),
            &cert,
        ]));
        let sortie = texte(&sortie);
        assert!(
            sortie.contains("TOUT PASSE") && !sortie.contains("ECHEC"),
            "{genre} wss : {sortie}"
        );
    } else {
        eprintln!("python3 absent : client WebSocket sauté");
    }

    if outil_present("ab", "-V") {
        let sortie = texte(&lancer(Command::new("ab").args([
            "-n",
            "1000",
            "-c",
            "16",
            "-k",
            &format!("{url}/hello").replace("localhost", "127.0.0.1"),
        ])));
        assert!(
            sortie.contains("Failed requests:        0"),
            "{genre} ab : {sortie}"
        );
        assert!(!sortie.contains("Non-2xx"), "{genre} ab : {sortie}");
    } else {
        eprintln!("ab absent : charge sautée");
    }
}

#[test]
fn serveur_tls_face_a_des_clients_externes() {
    if !outil_present("openssl", "version") {
        eprintln!("ignoré : openssl absent");
        return;
    }
    let bac = support::Bac::nouveau("https_externe");
    let binaire = support::compiler(&bac, SERVEUR);
    for genre in ["ec", "rsa"] {
        verifier_genre(&binaire, &bac.0, genre);
    }
}

#[test]
fn client_serveurs_publics() {
    if std::env::var_os("NOVA_TEST_RESEAU").is_none() {
        eprintln!("ignoré : NOVA_TEST_RESEAU absent (accès Internet requis)");
        return;
    }
    support::verifier_avec("https_public", PUBLIC, &[], Duration::from_secs(300));
}
