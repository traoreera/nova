//! HTTPS et WSS (`std::http`, `std::websocket`, `std::tls`, nova.md §23.51) : client, flux, WebSocket sécurisé, interopérabilité Python/curl.

mod support;

use std::time::Duration;

const CLIENT: &str = r####"
// HTTPS et `std::http::Client` : serveur `listen_tls` et clients dans le même
// programme, sur 127.0.0.1 (port 0). Certificats de test intégrés (EC P-256,
// valables cent ans sauf le n° 3, expiré) écrits dans le répertoire courant.
use std::collections::vec::Vec;
use std::compress;
use std::compress::Format;
use std::env;
use std::filesystem;
use std::http;
use std::http::Client;
use std::http::CookieOptions;
use std::http::Header;
use std::http::HttpError;
use std::http::Request;
use std::http::Response;
use std::http::Running;
use std::http::Server;
use std::networking::TcpStream;
use std::process::Command;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::AtomicI64;
use std::tls;
use std::tls::TlsConfig;

// ----- certificats de test (générés avec `openssl req -x509`) -----

fn pem_cert1() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBejCCASCgAwIBAgIUeUeJDJKMyBYysQ3D55q8HZp0Eo8wCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIzMDA5MzM1NFoYDzIxMjYxMjA2\nMDkzMzU0WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\nPQMBBwNCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1MplHz8/Lsm97k0zG637MRD7YX\nfyy0kXQD40KGwHFA4zQWXITARYz2xGizo04wTDAdBgNVHQ4EFgQUxFowz1Sduy6w\n5jEw4jNrgl8oyKMwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREEEzARgglsb2NhbGhv\nc3SHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIgHcqEt6ox5+HoyR5WGV3OpMaBGUhq\ni6xyKHJzzVEB4DACIQDgNqHW1oXQIrAQdyQmctS/8dTVZkT16rt5SQPs9efmsA==\n-----END CERTIFICATE-----\n")
}

fn pem_key1() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgtNHLF4Vp41ZSH26/\nm/DDvPnACMiyfCXpetGxiIQ0ct+hRANCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1M\nplHz8/Lsm97k0zG637MRD7YXfyy0kXQD40KGwHFA4zQWXITARYz2xGiz\n-----END PRIVATE KEY-----\n")
}

fn pem_cert2() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBgTCCASagAwIBAgIUWelv5072hDEvZvDB8G39p3TjxTowCgYIKoZIzj0EAwIw\nGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTAgFw0yNjEyMzAwOTMzNTRaGA8yMTI2\nMTIwNjA5MzM1NFowGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTBZMBMGByqGSM49\nAgEGCCqGSM49AwEHA0IABGariiiekhnRlEZGyocw4gooZ5kBeXN3SPRJr1rn2ed3\nmyljBM6Uu+kXyKtjqy88rZznnaWXv964PeqFc+a3ScijTDBKMB0GA1UdDgQWBBQM\nYltlwCU0Pp0otB7UDvi9WadLiTAPBgNVHRMBAf8EBTADAQH/MBgGA1UdEQQRMA+C\nDWF1dHJlLmV4YW1wbGUwCgYIKoZIzj0EAwIDSQAwRgIhAL5LYYC1NMMNwDssabPd\nhuQJUC46c7F5lFyxduROlcA2AiEAlGmXDgd2wdA2Dj2mCd2zUmsJB2DaVhcXPT+5\nmIXsTy8=\n-----END CERTIFICATE-----\n")
}

fn pem_key2() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgHVFW/RLoIyUEVh6v\neRkd0NTqFh4NKUk8FXH6p6bC6KChRANCAARmq4oonpIZ0ZRGRsqHMOIKKGeZAXlz\nd0j0Sa9a59nnd5spYwTOlLvpF8irY6svPK2c552ll7/euD3qhXPmt0nI\n-----END PRIVATE KEY-----\n")
}

fn pem_cert3() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBdzCCAR6gAwIBAgIUSFnQ+EjtHMPlfkxn8kXL+j9WCgkwCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTIwMDEwMTAwMDAwMFoXDTIwMDEwMjAw\nMDAwMFowFDESMBAGA1UEAwwJbG9jYWxob3N0MFkwEwYHKoZIzj0CAQYIKoZIzj0D\nAQcDQgAE3lulHgiizFOuLbUFxYpJsjs5chHbX69f+ubVzjz353T/51MBhzUEzIuB\nkksB3TwhT5WjP8p9firbDznjvI/isKNOMEwwHQYDVR0OBBYEFKVZnmvCIW1AzjN7\nNH3gi8Je3UuuMA8GA1UdEwEB/wQFMAMBAf8wGgYDVR0RBBMwEYIJbG9jYWxob3N0\nhwR/AAABMAoGCCqGSM49BAMCA0cAMEQCIBjzE+9UMJHgE2KJQKJMB5FFnGfMz9ou\nPhAhaRpTFrxQAiBhWNF4Ol7+HTjWVfkkTkM8ONLZ2beOmeiODOAg75hM2w==\n-----END CERTIFICATE-----\n")
}

fn pem_key3() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg1jKam1lSEQ3hzkaJ\nyotM7ZcZ/bWvVLviOoWiyuabiA+hRANCAATeW6UeCKLMU64ttQXFikmyOzlyEdtf\nr1/65tXOPPfndP/nUwGHNQTMi4GSSwHdPCFPlaM/yn1+KtsPOeO8j+Kw\n-----END PRIVATE KEY-----\n")
}



fn write_file(path: &str, content: &str) {
    match filesystem::write(path, content) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
}

// Écrit les certificats de test dans le répertoire courant :
// 1 = localhost/127.0.0.1 valide, 2 = autre.example, 3 = localhost expiré.
fn setup_certs() {
    let c1: string = pem_cert1()
    let k1: string = pem_key1()
    let c2: string = pem_cert2()
    let k2: string = pem_key2()
    let c3: string = pem_cert3()
    let k3: string = pem_key3()
    write_file("nova_https_cert1.pem", &c1)
    write_file("nova_https_key1.pem", &k1)
    write_file("nova_https_cert2.pem", &c2)
    write_file("nova_https_key2.pem", &k2)
    write_file("nova_https_cert3.pem", &c3)
    write_file("nova_https_key3.pem", &k3)
}

fn cleanup_certs() {
    let a = filesystem::remove_file("nova_https_cert1.pem")
    let b = filesystem::remove_file("nova_https_key1.pem")
    let c = filesystem::remove_file("nova_https_cert2.pem")
    let d = filesystem::remove_file("nova_https_key2.pem")
    let e = filesystem::remove_file("nova_https_cert3.pem")
    let f = filesystem::remove_file("nova_https_key3.pem")
}

fn url_for(scheme: &str, host: &str, port: u16, path: &str) -> string {
    let mut b = StringBuilder::new()
    let number: string = text::from_i64(port as i64)
    b.push_str(scheme)
    b.push_str("://")
    b.push_str(host)
    b.push_str(":")
    b.push_str(&number)
    b.push_str(path)
    return b.to_string()
}


struct Etat {
    hits: AtomicI64,
    bombe: string,
}

// ----- gestionnaires -----

fn hello(etat: &Etat, request: &Request) -> Response {
    let mut b = StringBuilder::new()
    b.push_str("bonjour ")
    if request.is_secure() {
        b.push_str("tls")
    } else {
        b.push_str("clair")
    }
    let t: string = b.to_string()
    return Response::text(200, &t)
}

fn echo(etat: &Etat, request: &Request) -> Response {
    return Response::text(200, &request.body)
}

fn compte(etat: &Etat, request: &Request) -> Response {
    let n: i64 = etat.hits.fetch_add(1) + 1
    let t: string = text::from_i64(n)
    return Response::text(200, &t)
}

fn auth(etat: &Etat, request: &Request) -> Response {
    let vu: string = request.header("authorization").unwrap_or(String.from("(aucune)"))
    return Response::text(200, &vu)
}

fn accept_encoding_vu(etat: &Etat, request: &Request) -> Response {
    let vu: string = request.header("accept-encoding").unwrap_or(String.from("(aucun)"))
    return Response::text(200, &vu)
}

// Redirige vers `?to=`.
fn vers(etat: &Etat, request: &Request) -> Response {
    match request.query_get("to") {
        Some(cible) => { return Response::redirect(302, &cible) },
        None => { return Response::text(400, "to manquant") },
    }
    return Response::text(500, "?")
}

fn poser_cookies(etat: &Etat, request: &Request) -> Response {
    let mut reponse = Response::text(200, "pose")
    let mut sure = CookieOptions::new()
    sure.secure = true
    let a = reponse.set_cookie("s", "1", &sure)
    let plain = CookieOptions::new()
    let b = reponse.set_cookie("n", "2", &plain)
    return reponse
}

// Le serveur en clair essaie de poser un `Secure` et d'écraser `s`.
fn poser_cookies_clair(etat: &Etat, request: &Request) -> Response {
    let mut reponse = Response::text(200, "pose")
    let mut sure = CookieOptions::new()
    sure.secure = true
    let a = reponse.set_cookie("evil", "x", &sure)
    let plain = CookieOptions::new()
    let b = reponse.set_cookie("s", "pirate", &plain)
    let c = reponse.set_cookie("plain", "ok", &plain)
    return reponse
}

fn montrer_cookies(etat: &Etat, request: &Request) -> Response {
    let vu: string = request.header("cookie").unwrap_or(String.from("(aucun)"))
    return Response::text(200, &vu)
}

fn gros(etat: &Etat, request: &Request) -> Response {
    let mut b = StringBuilder::with_capacity(3000000)
    let mut i: i64 = 0
    while i < 3000000 {
        let letter: i64 = 97 + i % 26
        b.push_byte(try_as<u8>(letter).unwrap())
        i += 1
    }
    let t: string = b.to_string()
    return Response::text(200, &t)
}

// Texte de 100 Ko répétitif.
fn texte_repetitif() -> string {
    let mut b = StringBuilder::with_capacity(100000)
    let mut i: i64 = 0
    while i < 10000 {
        b.push_str("abcdefghij")
        i += 1
    }
    return b.to_string()
}

fn compressee(content_encoding: &str, body: &Vec<u8>) -> Response {
    let wire: string = text::from_bytes(body)
    let mut response = Response::with_body(200, "text/plain", &wire)
    response.set_header("Content-Encoding", content_encoding)
    return response
}

fn gz(etat: &Etat, request: &Request) -> Response {
    let source: string = texte_repetitif()
    let packed: Vec<u8> = compress::gzip_text(&source, 6).unwrap()
    return compressee("gzip", &packed)
}

fn deflate_zlib(etat: &Etat, request: &Request) -> Response {
    let source: string = texte_repetitif()
    let packed: Vec<u8> = compress::deflate_text(&source, 6).unwrap()
    return compressee("deflate", &packed)
}

fn deflate_brut(etat: &Etat, request: &Request) -> Response {
    let source: string = texte_repetitif()
    let bytes: Vec<u8> = text::to_bytes(&source)
    let packed: Vec<u8> = compress::deflate_raw(&bytes, 6).unwrap()
    return compressee("deflate", &packed)
}

fn gz_corrompu(etat: &Etat, request: &Request) -> Response {
    let source: string = texte_repetitif()
    let mut packed: Vec<u8> = compress::gzip_text(&source, 6).unwrap()
    let middle: usize = packed.len() / 2
    packed.set(middle, 255)
    packed.set(middle + 1, 0)
    return compressee("gzip", &packed)
}

fn gz_tronque(etat: &Etat, request: &Request) -> Response {
    let source: string = texte_repetitif()
    let packed: Vec<u8> = compress::gzip_text(&source, 6).unwrap()
    let mut cut: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < packed.len() / 2 {
        cut.push(*packed.get(i))
        i += 1
    }
    return compressee("gzip", &cut)
}

// Bombe : 64 Mio de zéros en gzip (quelques dizaines de Kio).
// Fabriquée une seule fois au démarrage (la compression de 64 Mio coûte des secondes).
fn fabriquer_bombe() -> string {
    let mut z = compress::Deflater::new(Format::Gzip, 9).unwrap()
    let mut zeros: Vec<u8> = Vec::with_capacity(1048576)
    let mut i: usize = 0
    while i < 1048576 {
        zeros.push(0)
        i += 1
    }
    let mut packed: Vec<u8> = Vec::new()
    let mut block: i32 = 0
    while block < 64 {
        let part: Vec<u8> = z.feed(&zeros).unwrap()
        let mut k: usize = 0
        while k < part.len() {
            packed.push(*part.get(k))
            k += 1
        }
        block += 1
    }
    let tail: Vec<u8> = z.finish().unwrap()
    let mut k: usize = 0
    while k < tail.len() {
        packed.push(*tail.get(k))
        k += 1
    }
    return text::from_bytes(&packed)
}

fn bombe(etat: &Etat, request: &Request) -> Response {
    let mut response = Response::with_body(200, "text/plain", &etat.bombe)
    response.set_header("Content-Encoding", "gzip")
    return response
}

fn codage_inconnu(etat: &Etat, request: &Request) -> Response {
    let mut response = Response::text(200, "tel quel")
    response.set_header("Content-Encoding", "br")
    return response
}

fn ajouter_hsts(etat: &Etat, request: &Request, response: &mut Response) {
    if request.is_secure() {
        response.set_header("Strict-Transport-Security", "max-age=31536000")
    }
}

fn ajouter_routes(server: &mut Server<Etat>) {
    server.max_body = 4194304
    // inactivité tolérée sur une connexion ouverte : courte, pour que `stop` n'attende pas 5 s
    server.idle_ms = 1500
    server.get("/hello", hello)
    server.post("/echo", echo)
    server.get("/compte", compte)
    server.get("/auth", auth)
    server.get("/ae", accept_encoding_vu)
    server.get("/vers", vers)
    server.get("/poser", poser_cookies)
    server.get("/poser_clair", poser_cookies_clair)
    server.get("/cookies", montrer_cookies)
    server.get("/gros", gros)
    server.get("/gz", gz)
    server.get("/deflate", deflate_zlib)
    server.get("/deflate_brut", deflate_brut)
    server.get("/gz_corrompu", gz_corrompu)
    server.get("/gz_tronque", gz_tronque)
    server.get("/bombe", bombe)
    server.get("/br", codage_inconnu)
    server.after(ajouter_hsts)
}

fn start_tls(cert: &str, key: &str, workers: usize) -> Running {
    return start_tls_avec(cert, key, workers, String.from(""))
}

fn start_tls_avec(cert: &str, key: &str, workers: usize, bombe: string) -> Running {
    let mut server: Server<Etat> = Server::new(Etat { hits: AtomicI64::new(0), bombe: bombe })
    ajouter_routes(&mut server)
    match server.listen_tls("127.0.0.1", 0, workers, cert, key) {
        Ok(running) => { return running },
        Err(e) => {
            print("listen_tls :", e.message())
            panic("serveur TLS non démarré")
        },
    }
    panic("inatteignable")
}

fn start_plain() -> Running {
    let mut server: Server<Etat> = Server::new(Etat { hits: AtomicI64::new(0), bombe: String.from("") })
    ajouter_routes(&mut server)
    match server.listen("127.0.0.1", 0, 3) {
        Ok(running) => { return running },
        Err(e) => { panic("serveur non démarré") },
    }
    panic("inatteignable")
}

// ----- aides client -----

fn trusting(cert: &str) -> Client {
    let mut client = Client::new()
    client.set_tls_ca_file(cert)
    client.set_timeout(10000)
    return client
}

// Statut, ou -1 en cas d'échec.
fn status_of(client: &mut Client, url: &str) -> i64 {
    match client.get(url) {
        Ok(r) => { return r.status as i64 },
        Err(e) => { return -1 },
    }
    return -1
}

// Corps, ou `ERR:` suivi du message en cas d'échec.
fn body_of(client: &mut Client, url: &str) -> string {
    match client.get(url) {
        Ok(r) => { return String.from(&r.body) },
        Err(e) => {
            let mut b = StringBuilder::from("ERR:")
            let why: string = e.message()
            b.push_str(&why)
            return b.to_string()
        },
    }
    return String.from("")
}

// 0 : la requête a réussi ; sinon `tls_error_kind` de l'erreur, ou -1 si
// l'erreur ne vient pas de TLS.
fn error_kind(client: &mut Client, url: &str) -> i32 {
    match client.get(url) {
        Ok(r) => { return 0 },
        Err(e) => {
            let kind: i32 = http::tls_error_kind(&e)
            if kind == 0 {
                return -1
            }
            return kind
        },
    }
    return -1
}

// ----- tests -----

fn test_basique(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 4)
    let port: u16 = running.port()
    check(failures, running.is_secure(), "Running::is_secure")
    let mut client = trusting("nova_https_cert1.pem")
    let hello_url: string = url_for("https", "127.0.0.1", port, "/hello")
    check(failures, body_of(&mut client, &hello_url) == "bonjour tls", "GET https : corps et Request::is_secure()")
    match client.get(&hello_url) {
        Ok(r) => {
            check(failures, r.header("Strict-Transport-Security").is_some(), "hook `after` : en-tête HSTS sur une réponse TLS")
            check(failures, r.header("Server").is_some(), "en-têtes de réponse présents")
        },
        Err(e) => { check(failures, false, "GET https (en-têtes)") },
    }
    let local: string = url_for("https", "localhost", port, "/hello")
    check(failures, body_of(&mut client, &local) == "bonjour tls", "GET https://localhost : nom couvert par le certificat")

    // POST : corps aller-retour
    let echo_url: string = url_for("https", "127.0.0.1", port, "/echo")
    match client.post(&echo_url, "text/plain", "donnees secretes é€") {
        Ok(r) => { check(failures, r.status == 200 && r.body == "donnees secretes é€", "POST https : corps rendu") },
        Err(e) => { check(failures, false, "POST https") },
    }
    // gros corps dans les deux sens
    let source: string = texte_repetitif()
    let mut big = StringBuilder::with_capacity(2000000)
    let mut i: i64 = 0
    while i < 20 {
        big.push_str(&source)
        i += 1
    }
    let two_mb: string = big.to_string()
    match client.post(&echo_url, "text/plain", &two_mb) {
        Ok(r) => { check(failures, r.status == 200 && r.body == two_mb, "POST https de 2 Mo : écho identique") },
        Err(e) => { check(failures, false, "POST https de 2 Mo") },
    }
    let big_url: string = url_for("https", "127.0.0.1", port, "/gros")
    match client.get(&big_url) {
        Ok(r) => { check(failures, r.status == 200 && mem.str_len(&r.body) == 3000000, "GET https de 3 Mo") },
        Err(e) => { check(failures, false, "GET https de 3 Mo") },
    }
    let served: i64 = running.stop()
    check(failures, served >= 2, "arrêt propre du serveur TLS")
}

fn test_fonctions_libres(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 3)
    let port: u16 = running.port()
    let hello_url: string = url_for("https", "127.0.0.1", port, "/hello")
    // vérification par défaut : le certificat de test n'est pas dans les autorités du système
    match http::get(&hello_url) {
        Ok(r) => { check(failures, false, "get https sans autorité de confiance : doit échouer") },
        Err(e) => {
            check(failures, http::is_certificate_error(&e), "get https : certificat non fiable refusé")
            check(failures, http::tls_error_kind(&e) == 3, "tls_error_kind = 3 (certificat)")
            let why: string = e.message()
            check(failures, mem.str_len(&why) > 10, "message d'erreur lisible")
        },
    }
    let none: Vec<Header> = Vec::new()
    match http::post(&hello_url, "text/plain", "x") {
        Ok(r) => { check(failures, false, "post https non fiable : doit échouer") },
        Err(e) => { check(failures, http::is_certificate_error(&e), "post https : certificat non fiable refusé") },
    }
    // configuration TLS explicite
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from("nova_https_cert1.pem"))
    match http::request_tls("GET", &hello_url, &none, "", &config) {
        Ok(r) => { check(failures, r.status == 200 && r.body == "bonjour tls", "request_tls avec l'autorité de test") },
        Err(e) => { check(failures, false, "request_tls avec l'autorité de test") },
    }
    // vérification coupée explicitement
    let mut lax = TlsConfig::new()
    lax.verify = false
    match http::request_tls("GET", &hello_url, &none, "", &lax) {
        Ok(r) => { check(failures, r.status == 200, "request_tls sans vérification") },
        Err(e) => { check(failures, false, "request_tls sans vérification") },
    }
    // requête mal formée : refusée avant toute connexion
    let bad: string = url_for("https", "127.0.0.1", port, "/a b")
    check(failures, http::get(&bad).is_err(), "cible avec espace refusée en https aussi")
    // schéma inconnu
    match http::get("ftp://127.0.0.1/") {
        Ok(r) => { check(failures, false, "ftp refusé") },
        Err(e) => {
            match e {
                Unsupported => { check(failures, true, "ftp : Unsupported") },
                _ => { check(failures, false, "ftp : Unsupported") },
            }
        },
    }
    let served: i64 = running.stop()
}

fn test_certificats(failures: &mut i64) {
    // nom incorrect (cert2 = autre.example) ; l'autorité est bien celle du serveur
    let wrong = start_tls("nova_https_cert2.pem", "nova_https_key2.pem", 2)
    let url2: string = url_for("https", "127.0.0.1", wrong.port(), "/hello")
    let mut client = trusting("nova_https_cert2.pem")
    check(failures, error_kind(&mut client, &url2) == 3, "certificat pour un autre nom : refusé")
    let detail: string = client.last_tls_error()
    check(failures, mem.str_len(&detail) > 0, "last_tls_error : détail d'OpenSSL disponible")
    client.set_tls_server_name("autre.example")
    check(failures, body_of(&mut client, &url2) == "bonjour tls", "set_tls_server_name : nom visé accepté")
    let mut skip = Client::new()
    skip.insecure_skip_verify(true)
    check(failures, body_of(&mut skip, &url2) == "bonjour tls", "insecure_skip_verify : tout accepté")
    skip.insecure_skip_verify(false)
    check(failures, error_kind(&mut skip, &url2) == 3, "insecure_skip_verify(false) : vérification rétablie")
    let w = wrong.stop()

    // certificat expiré (cert3 : valable le 1er janvier 2020 seulement)
    let old = start_tls("nova_https_cert3.pem", "nova_https_key3.pem", 2)
    let url3: string = url_for("https", "127.0.0.1", old.port(), "/hello")
    let mut trust3 = trusting("nova_https_cert3.pem")
    check(failures, error_kind(&mut trust3, &url3) == 3, "certificat expiré : refusé")
    let mut skip3 = Client::new()
    skip3.insecure_skip_verify(true)
    check(failures, body_of(&mut skip3, &url3) == "bonjour tls", "certificat expiré accepté avec insecure_skip_verify")
    let o = old.stop()

    // autorité différente de celle du serveur : chaîne non fiable
    let good = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 2)
    let url1: string = url_for("https", "127.0.0.1", good.port(), "/hello")
    let mut mismatch = trusting("nova_https_cert2.pem")
    check(failures, error_kind(&mut mismatch, &url1) == 3, "autorité de confiance différente : refusé")
    let mut system = Client::new()
    check(failures, error_kind(&mut system, &url1) == 3, "autorités du système seules : certificat de test refusé")
    let mut missing = Client::new()
    missing.set_tls_ca_file("nova_https_absent.pem")
    check(failures, error_kind(&mut missing, &url1) == 4, "fichier d'autorités absent : erreur de configuration (4)")
    let g = good.stop()
}

fn test_persistance(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 3)
    let port: u16 = running.port()
    let url: string = url_for("https", "127.0.0.1", port, "/compte")
    let mut client = trusting("nova_https_cert1.pem")
    let mut last: string = String.from("")
    let mut i: i32 = 0
    while i < 6 {
        last = body_of(&mut client, &url)
        i += 1
    }
    check(failures, last == "6", "6 requêtes https servies")
    check(failures, client.connections_opened() == 1, "une seule connexion TLS ouverte")
    check(failures, client.connections_reused() == 5, "connexion TLS réutilisée 5 fois")
    // un POST sur la même connexion
    let echo_url: string = url_for("https", "127.0.0.1", port, "/echo")
    let post = client.post(&echo_url, "text/plain", "x")
    check(failures, client.connections_opened() == 1, "un POST réutilise aussi la connexion")
    // `close_idle` ferme la connexion : la suivante est neuve
    client.close_idle()
    let again: string = body_of(&mut client, &url)
    check(failures, client.connections_opened() == 2, "après close_idle : nouvelle connexion TLS")
    // un changement de réglage TLS oublie les connexions inactives
    client.insecure_skip_verify(true)
    let skipped: string = body_of(&mut client, &url)
    check(failures, client.connections_opened() == 3, "changement de réglage TLS : connexion neuve")
    // http et https vers la même machine ne partagent pas de connexion
    let plain = start_plain()
    let plain_url: string = url_for("http", "127.0.0.1", plain.port(), "/compte")
    let before: i64 = client.connections_opened()
    let p1: string = body_of(&mut client, &plain_url)
    let p2: string = body_of(&mut client, &plain_url)
    check(failures, client.connections_opened() == before + 1 && client.connections_reused() >= 6, "http en clair : sa propre connexion, réutilisée")
    client.close_idle()
    let pp = plain.stop()
    let served: i64 = running.stop()
    // le serveur a vu moins de connexions que de requêtes
    check(failures, served <= 4, "côté serveur : connexions TLS ≤ 4")
}

fn test_redirections(failures: &mut i64) {
    let secure = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 3)
    let plain = start_plain()
    let secure_hello: string = url_for("https", "127.0.0.1", secure.port(), "/hello")
    let plain_hello: string = url_for("http", "127.0.0.1", plain.port(), "/hello")

    // http -> https : suivie
    let mut to_secure_url = StringBuilder::new()
    let base1: string = url_for("http", "127.0.0.1", plain.port(), "/vers?to=")
    to_secure_url.push_str(&base1)
    to_secure_url.push_str(&secure_hello)
    let up: string = to_secure_url.to_string()
    let mut client = trusting("nova_https_cert1.pem")
    check(failures, body_of(&mut client, &up) == "bonjour tls", "redirection http -> https suivie")

    // https -> http : refusée par défaut
    let mut to_plain_url = StringBuilder::new()
    let base2: string = url_for("https", "127.0.0.1", secure.port(), "/vers?to=")
    to_plain_url.push_str(&base2)
    to_plain_url.push_str(&plain_hello)
    let down: string = to_plain_url.to_string()
    check(failures, error_kind(&mut client, &down) == 10, "redirection https -> http refusée (kind 10)")
    match client.get(&down) {
        Ok(r) => { check(failures, false, "https -> http : doit échouer") },
        Err(e) => { check(failures, e.message() == "redirection de https vers http refusée", "message de la rétrogradation") },
    }
    // sans suivre les redirections, on voit la 302
    client.set_follow_redirects(false)
    match client.get(&down) {
        Ok(r) => { check(failures, r.status == 302 && r.header("Location").is_some(), "follow désactivé : la 302 est rendue") },
        Err(e) => { check(failures, false, "follow désactivé") },
    }
    client.set_follow_redirects(true)
    // avec l'option : suivie
    client.allow_https_downgrade(true)
    check(failures, body_of(&mut client, &down) == "bonjour clair", "allow_https_downgrade(true) : redirection suivie")
    // les fonctions libres refusent toujours la rétrogradation
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from("nova_https_cert1.pem"))
    match http::get(&down) {
        Ok(r) => { check(failures, false, "http::get https -> http : doit échouer") },
        Err(e) => { check(failures, true, "http::get : https (non fiable) ou rétrogradation refusée") },
    }

    // `Authorization` ne suit pas un changement de schéma/port
    let mut auth_url = StringBuilder::new()
    let base3: string = url_for("http", "127.0.0.1", plain.port(), "/vers?to=")
    auth_url.push_str(&base3)
    let secure_auth: string = url_for("https", "127.0.0.1", secure.port(), "/auth")
    auth_url.push_str(&secure_auth)
    let auth_redirect: string = auth_url.to_string()
    let mut with_auth = trusting("nova_https_cert1.pem")
    with_auth.basic_auth("awa", "secret")
    let direct_auth: string = url_for("https", "127.0.0.1", secure.port(), "/auth")
    let sent: string = body_of(&mut with_auth, &direct_auth)
    check(failures, text::starts_with(&sent, "Basic "), "Authorization envoyé à l'origine https")
    check(failures, body_of(&mut with_auth, &auth_redirect) == "(aucune)", "Authorization retiré après http -> https")

    let a = secure.stop()
    let b = plain.stop()
}

fn test_cookies(failures: &mut i64) {
    let secure = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 3)
    let plain = start_plain()
    let mut client = trusting("nova_https_cert1.pem")
    client.enable_cookies()
    let set_url: string = url_for("https", "127.0.0.1", secure.port(), "/poser")
    let s1: i64 = status_of(&mut client, &set_url)
    check(failures, client.cookie_count() == 2, "deux cookies mémorisés (dont un Secure)")
    let show_secure: string = url_for("https", "127.0.0.1", secure.port(), "/cookies")
    check(failures, body_of(&mut client, &show_secure) == "s=1; n=2", "https : le cookie Secure est renvoyé")
    let show_plain: string = url_for("http", "127.0.0.1", plain.port(), "/cookies")
    check(failures, body_of(&mut client, &show_plain) == "n=2", "http : le cookie Secure n'est jamais renvoyé")
    // le serveur en clair ne peut ni poser un Secure ni écraser le nôtre
    let evil: string = url_for("http", "127.0.0.1", plain.port(), "/poser_clair")
    let s2: i64 = status_of(&mut client, &evil)
    check(failures, client.cookie("evil").is_none(), "cookie Secure venu d'une réponse en clair ignoré")
    check(failures, client.cookie("s").unwrap_or(String.from("?")) == "1", "cookie Secure non écrasé par une réponse en clair")
    check(failures, client.cookie("plain").unwrap_or(String.from("?")) == "ok", "cookie ordinaire du serveur en clair accepté")
    check(failures, body_of(&mut client, &show_secure) == "s=1; n=2; plain=ok", "https : tous les cookies, Secure compris")
    let a = secure.stop()
    let b = plain.stop()
}

fn test_compression(failures: &mut i64) {
    let bomb: string = fabriquer_bombe()
    let running = start_tls_avec("nova_https_cert1.pem", "nova_https_key1.pem", 3, bomb)
    let port: u16 = running.port()
    let source: string = texte_repetitif()
    let mut client = trusting("nova_https_cert1.pem")
    let ae_url: string = url_for("https", "127.0.0.1", port, "/ae")
    check(failures, body_of(&mut client, &ae_url) == "(aucun)", "par défaut : pas d'Accept-Encoding")
    // sans l'option, le corps reste compressé
    let gz_url: string = url_for("https", "127.0.0.1", port, "/gz")
    match client.get(&gz_url) {
        Ok(r) => {
            check(failures, r.header("Content-Encoding").unwrap_or(String.from("")) == "gzip" && mem.str_len(&r.body) < 2000, "sans accept_encoding : corps gzip rendu tel quel")
        },
        Err(e) => { check(failures, false, "GET /gz sans option") },
    }
    client.accept_encoding(true)
    check(failures, body_of(&mut client, &ae_url) == "gzip, deflate", "accept_encoding(true) : en-tête annoncé")
    match client.get(&gz_url) {
        Ok(r) => {
            check(failures, r.status == 200 && r.body == source, "gzip décompressé")
            check(failures, r.header("Content-Encoding").is_none(), "Content-Encoding retiré")
            check(failures, r.header("Content-Length").unwrap_or(String.from("")) == "100000", "Content-Length = taille décompressée")
        },
        Err(e) => { check(failures, false, "GET /gz") },
    }
    let zlib_url: string = url_for("https", "127.0.0.1", port, "/deflate")
    check(failures, body_of(&mut client, &zlib_url) == source, "deflate (zlib) décompressé")
    let raw_url: string = url_for("https", "127.0.0.1", port, "/deflate_brut")
    check(failures, body_of(&mut client, &raw_url) == source, "deflate brut (RFC 1951) décompressé")
    let br_url: string = url_for("https", "127.0.0.1", port, "/br")
    check(failures, body_of(&mut client, &br_url) == "tel quel", "codage inconnu : corps rendu tel quel")
    // un en-tête Accept-Encoding explicite l'emporte
    let mut custom: Vec<Header> = Vec::new()
    custom.push(Header { name: String.from("Accept-Encoding"), value: String.from("identity") })
    match client.request("GET", &ae_url, &custom, "") {
        Ok(r) => { check(failures, r.body == "identity", "Accept-Encoding explicite respecté") },
        Err(e) => { check(failures, false, "Accept-Encoding explicite") },
    }
    // flux corrompu / tronqué
    let bad_url: string = url_for("https", "127.0.0.1", port, "/gz_corrompu")
    match client.get(&bad_url) {
        Ok(r) => { check(failures, false, "gzip corrompu : doit échouer") },
        Err(e) => {
            match e {
                Malformed => { check(failures, true, "gzip corrompu : Malformed") },
                _ => { check(failures, false, "gzip corrompu : Malformed") },
            }
        },
    }
    let cut_url: string = url_for("https", "127.0.0.1", port, "/gz_tronque")
    match client.get(&cut_url) {
        Ok(r) => { check(failures, false, "gzip tronqué : doit échouer") },
        Err(e) => {
            match e {
                Malformed => { check(failures, true, "gzip tronqué : Malformed") },
                _ => { check(failures, false, "gzip tronqué : Malformed") },
            }
        },
    }
    // bombe de décompression : 64 Mio décompressés > max_body (1 Mio ici)
    let bomb_url: string = url_for("https", "127.0.0.1", port, "/bombe")
    client.set_max_body(1048576)
    match client.get(&bomb_url) {
        Ok(r) => { check(failures, false, "bombe gzip : doit être refusée") },
        Err(e) => {
            match e {
                TooLarge => { check(failures, true, "bombe gzip (64 Mio -> borne 1 Mio) : TooLarge") },
                _ => { check(failures, false, "bombe gzip : TooLarge") },
            }
        },
    }
    // la connexion reste saine après la bombe
    check(failures, body_of(&mut client, &ae_url) == "gzip, deflate", "le client reste utilisable après la bombe")
    // avec une borne assez grande, la même réponse passe
    client.set_max_body(134217728)
    match client.get(&bomb_url) {
        Ok(r) => { check(failures, mem.str_len(&r.body) == 67108864, "bombe de 64 Mio acceptée si la borne le permet") },
        Err(e) => { check(failures, false, "borne de 128 Mio") },
    }
    // decode_content seul, sur une réponse fabriquée
    let packed: Vec<u8> = compress::gzip_text("bonjour bonjour bonjour", 6).unwrap()
    let wire: string = text::from_bytes(&packed)
    let mut made = Response::with_body(200, "text/plain", &wire)
    made.set_header("Content-Encoding", "GZIP")
    match http::decode_content(made, 1000) {
        Ok(r) => { check(failures, r.body == "bonjour bonjour bonjour" && r.header("content-encoding").is_none(), "decode_content : casse du codage ignorée") },
        Err(e) => { check(failures, false, "decode_content") },
    }
    let mut again = Response::with_body(200, "text/plain", &wire)
    again.set_header("Content-Encoding", "gzip")
    match http::decode_content(again, 5) {
        Ok(r) => { check(failures, false, "decode_content borne 5 : doit échouer") },
        Err(e) => {
            match e {
                TooLarge => { check(failures, true, "decode_content : borne de 5 octets dépassée") },
                _ => { check(failures, false, "decode_content : TooLarge") },
            }
        },
    }
    let s = running.stop()
}

// Envoie `bytes` tels quels en TLS, rend la réponse jusqu'à la fin du flux.
fn raw_tls(port: u16, bytes: &str) -> string {
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from("nova_https_cert1.pem"))
    config.handshake_timeout_ms = 5000
    match tls::connect("127.0.0.1", port, &config) {
        Ok(stream) => {
            let mut flux = stream
            let sent = flux.write(bytes)
            let timeout = flux.set_read_timeout(5000)
            match flux.read_to_string(1048576) {
                Ok(text) => { return text },
                Err(e) => { return String.from("ERREUR") },
            }
        },
        Err(e) => { return String.from("CONNEXION") },
    }
    return String.from("")
}

fn first_line(response: &str) -> string {
    match text::find(response, "\r\n") {
        Some(at) => { return text::substring(response, 0, at) },
        None => { return String.from(response) },
    }
    return String.from(response)
}

// Statut de la réponse à `bytes` envoyés en TLS.
fn status_line(port: u16, bytes: &str) -> string {
    let reply: string = raw_tls(port, bytes)
    return first_line(&reply)
}

// Nombre de réponses 200 à `bytes` envoyés en TLS.
fn count_replies(port: u16, bytes: &str) -> i64 {
    let reply: string = raw_tls(port, bytes)
    return count_of(&reply, "HTTP/1.1 200 OK")
}

fn count_of(haystack: &str, needle: &str) -> i64 {
    let mut total: i64 = 0
    let mut from: usize = 0
    let mut more = true
    while more {
        match text::find_from(haystack, needle, from) {
            Some(at) => {
                total += 1
                from = at + mem.str_len(needle)
            },
            None => { more = false },
        }
    }
    return total
}

fn test_serveur_robuste(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 4)
    let port: u16 = running.port()
    let close: &str = "GET /hello HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    check(failures, status_line(port, close) == "HTTP/1.1 200 OK", "requête brute en TLS : 200")
    // pipeline : deux requêtes dans un seul envoi
    let pipe: &str = "GET /hello HTTP/1.1\r\nHost: x\r\n\r\nGET /hello HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    check(failures, count_replies(port, pipe) == 2, "pipeline en TLS : deux réponses")
    check(failures, status_line(port, "BLABLA\r\n\r\n") == "HTTP/1.1 400 Bad Request", "ligne de requête invalide : 400 en TLS")
    check(failures, status_line(port, "GET / HTTP/2.0\r\nHost: x\r\n\r\n") == "HTTP/1.1 505 HTTP Version Not Supported", "version : 505 en TLS")
    // corps trop grand (la limite est de 4 Mio : Content-Length annoncé de 10 Mio)
    let huge: &str = "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 10485760\r\nConnection: close\r\n\r\n"
    check(failures, status_line(port, huge) == "HTTP/1.1 413 Payload Too Large", "corps trop grand : 413 en TLS")
    // ligne d'en-tête trop longue
    let mut long = StringBuilder::new()
    long.push_str("GET / HTTP/1.1\r\nX-Big: ")
    let mut i: i64 = 0
    while i < 20000 {
        long.push_str("a")
        i += 1
    }
    long.push_str("\r\n\r\n")
    let long_text: string = long.to_string()
    check(failures, status_line(port, &long_text) == "HTTP/1.1 431 Request Header Fields Too Large", "en-tête trop long : 431 en TLS")
    // un client qui parle en clair à un serveur TLS : poignée de main refusée, le serveur survit
    let plain_answer: string = String.from("")
    match TcpStream::connect("127.0.0.1", port) {
        Ok(stream) => {
            let mut raw = stream
            let t = raw.set_read_timeout(5000)
            let w = raw.write("GET /hello HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            match raw.read(4096) {
                Ok(data) => { check(failures, !text::starts_with(&data, "HTTP/"), "requête en clair sur le port TLS : aucune réponse HTTP") },
                Err(e) => { check(failures, true, "requête en clair sur le port TLS : connexion coupée") },
            }
        },
        Err(e) => { check(failures, false, "connexion TCP au port TLS") },
    }
    let mut client = trusting("nova_https_cert1.pem")
    let hello_url: string = url_for("https", "127.0.0.1", port, "/hello")
    check(failures, body_of(&mut client, &hello_url) == "bonjour tls", "le serveur TLS survit à la poignée de main ratée")
    // un client muet n'empêche pas les autres d'être servis
    match TcpStream::connect("127.0.0.1", port) {
        Ok(mute) => {
            let mut other = trusting("nova_https_cert1.pem")
            check(failures, body_of(&mut other, &hello_url) == "bonjour tls", "avec un client muet (poignée de main en attente)")
        },
        Err(e) => { check(failures, false, "client muet") },
    }
    // un client qui disparaît en pleine poignée de main
    match TcpStream::connect("127.0.0.1", port) {
        Ok(gone) => { let w = gone.set_read_timeout(1) },
        Err(e) => {},
    }
    check(failures, body_of(&mut client, &hello_url) == "bonjour tls", "après une connexion abandonnée")
    let served: i64 = running.stop()
}

// Plusieurs clients simultanés sur un serveur TLS à 4 threads.
struct Job {
    port: u16,
    id: i64,
}

fn travailleur(job: Job) -> i64 {
    let mut client = trusting("nova_https_cert1.pem")
    let echo_url: string = url_for("https", "127.0.0.1", job.port, "/echo")
    let mut good: i64 = 0
    let mut i: i64 = 0
    while i < 6 {
        let mut b = StringBuilder::new()
        b.push_str("client ")
        let id: string = text::from_i64(job.id)
        b.push_str(&id)
        b.push_str(" requete ")
        let n: string = text::from_i64(i)
        b.push_str(&n)
        let message: string = b.to_string()
        match client.post(&echo_url, "text/plain", &message) {
            Ok(r) => {
                if r.status == 200 && r.body == message {
                    good += 1
                }
            },
            Err(e) => {},
        }
        i += 1
    }
    return good
}

fn test_concurrence(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 4)
    let port: u16 = running.port()
    let mut threads: Vec<threading::Thread<i64>> = Vec::new()
    let mut i: i64 = 0
    while i < 10 {
        let entry: fn(Job) -> i64 = travailleur
        threads.push(threading::spawn(entry, Job { port: port, id: i }))
        i += 1
    }
    let mut total: i64 = 0
    let mut joining = true
    while joining {
        match threads.pop() {
            Some(thread) => { total += thread.join() },
            None => { joining = false },
        }
    }
    check(failures, total == 60, "10 clients simultanés x 6 requêtes sur 4 threads : 60 réponses justes")
    let served: i64 = running.stop()
}

fn test_protocoles_croises(failures: &mut i64) {
    let plain = start_plain()
    let secure = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 2)
    // client https face à un serveur http : échec propre, pas de blocage
    let mut client = trusting("nova_https_cert1.pem")
    client.set_timeout(5000)
    let wrong: string = url_for("https", "127.0.0.1", plain.port(), "/hello")
    let started: i64 = time_ms()
    match client.get(&wrong) {
        Ok(r) => { check(failures, false, "https vers un serveur http : doit échouer") },
        Err(e) => {
            check(failures, http::tls_error_kind(&e) != 0, "https vers un serveur http : erreur TLS (poignée de main)")
            let why: string = e.message()
            check(failures, mem.str_len(&why) > 0, "message non vide")
        },
    }
    check(failures, time_ms() - started < 4000, "l'échec est rapide (pas d'attente du délai)")
    // client http face à un serveur https
    let mut plain_client = Client::new()
    plain_client.set_timeout(5000)
    let wrong2: string = url_for("http", "127.0.0.1", secure.port(), "/hello")
    match plain_client.get(&wrong2) {
        Ok(r) => { check(failures, false, "http vers un serveur https : doit échouer") },
        Err(e) => { check(failures, true, "http vers un serveur https : erreur propre") },
    }
    // les deux serveurs vivent toujours
    let ok_secure: string = url_for("https", "127.0.0.1", secure.port(), "/hello")
    let ok_plain: string = url_for("http", "127.0.0.1", plain.port(), "/hello")
    check(failures, body_of(&mut client, &ok_secure) == "bonjour tls", "serveur https intact")
    check(failures, body_of(&mut client, &ok_plain) == "bonjour clair", "serveur http intact")
    // la même route sert « clair » et « tls » selon le transport
    let a = plain.stop()
    let b = secure.stop()
}

fn time_ms() -> i64 {
    return std::time::monotonic_nanos() / 1000000
}

// Les fonctions libres (`http::get`) vérifient contre les autorités du système :
// OpenSSL lit `SSL_CERT_FILE`. Le programme se relance lui-même (`--libre`) avec
// cette variable pointant vers le certificat de test.
fn enfant_libre(port: u16, plain_url: &str) -> i32 {
    let mut failures: i64 = 0
    let hello: string = url_for("https", "localhost", port, "/hello")
    match http::get(&hello) {
        Ok(r) => { check(&mut failures, r.status == 200 && r.body == "bonjour tls", "autorités du système : https://localhost accepté") },
        Err(e) => { check(&mut failures, false, "autorités du système : https://localhost accepté") },
    }
    let by_ip: string = url_for("https", "127.0.0.1", port, "/hello")
    match http::get(&by_ip) {
        Ok(r) => { check(&mut failures, r.status == 200, "autorités du système : https://127.0.0.1 (SAN IP) accepté") },
        Err(e) => { check(&mut failures, false, "autorités du système : SAN IP") },
    }
    let mut jump = StringBuilder::new()
    let base: string = url_for("https", "localhost", port, "/vers?to=")
    jump.push_str(&base)
    jump.push_str(plain_url)
    let down: string = jump.to_string()
    match http::get(&down) {
        Ok(r) => { check(&mut failures, false, "get : https -> http doit être refusé") },
        Err(e) => { check(&mut failures, http::tls_error_kind(&e) == 10, "get : redirection https -> http refusée (kind 10)") },
    }
    let none: Vec<Header> = Vec::new()
    match http::request("GET", &down, &none, "") {
        Ok(r) => { check(&mut failures, r.status == 302, "request ne suit pas les redirections") },
        Err(e) => { check(&mut failures, false, "request : 302 rendue") },
    }
    return finish(failures)
}

fn test_racines_systeme(failures: &mut i64) {
    let secure = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 3)
    let plain = start_plain()
    let plain_hello: string = url_for("http", "127.0.0.1", plain.port(), "/hello")
    let args: Vec<string> = env::args()
    let me: string = String.from(args.get(0))
    let mut command = Command::new(&me)
    command.arg("--libre")
    let port_text: string = text::from_i64(secure.port() as i64)
    command.arg(&port_text)
    command.arg(&plain_hello)
    command.env("SSL_CERT_FILE", "nova_https_cert1.pem")
    match command.output() {
        Ok(output) => {
            if output.code != 0 {
                print(output.stdout)
            }
            check(failures, output.code == 0 && text::contains(&output.stdout, "tout passe"), "http::get avec SSL_CERT_FILE (autorités du système) : tout passe")
        },
        Err(e) => { check(failures, false, "relance du programme") },
    }
    let a = secure.stop()
    let b = plain.stop()
}

fn main() -> i32 {
    let args: Vec<string> = env::args()
    if args.len() >= 4 && *args.get(1) == "--libre" {
        let port: u16 = try_as<u16>(text::parse_i64(args.get(2)).unwrap()).unwrap()
        return enfant_libre(port, args.get(3))
    }
    let mut failures: i64 = 0
    setup_certs()
    test_basique(&mut failures)
    test_fonctions_libres(&mut failures)
    test_certificats(&mut failures)
    test_persistance(&mut failures)
    test_redirections(&mut failures)
    test_cookies(&mut failures)
    test_compression(&mut failures)
    test_serveur_robuste(&mut failures)
    test_concurrence(&mut failures)
    test_protocoles_croises(&mut failures)
    test_racines_systeme(&mut failures)
    cleanup_certs()
    return finish(failures)
}
"####;

const FLUX: &str = r####"
// HTTPS : fichiers statiques (`serve_dir`, `send_file` sur un flux TLS), flux
// d'événements (`Server::stream_conn`, `sse::send` sur une `Conn`), intergiciels
// et garde-fous (CORS, en-têtes de sécurité, limiteur de débit, crochets
// `before`/`after`) sur un serveur `listen_tls` ; les gestionnaires qui
// reçoivent un `TcpStream` (`Server::stream`/`upgrade`) ne servent que le clair.
use std::collections::vec::Vec;
use std::filesystem;
use std::http;
use std::http::Client;
use std::http::Header;
use std::http::Request;
use std::http::Response;
use std::http::Running;
use std::http::Server;
use std::http::conn::Conn;
use std::http::sse;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::tls;
use std::tls::TlsConfig;

// ----- certificats de test (générés avec `openssl req -x509`) -----

fn pem_cert1() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBejCCASCgAwIBAgIUeUeJDJKMyBYysQ3D55q8HZp0Eo8wCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIzMDA5MzM1NFoYDzIxMjYxMjA2\nMDkzMzU0WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\nPQMBBwNCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1MplHz8/Lsm97k0zG637MRD7YX\nfyy0kXQD40KGwHFA4zQWXITARYz2xGizo04wTDAdBgNVHQ4EFgQUxFowz1Sduy6w\n5jEw4jNrgl8oyKMwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREEEzARgglsb2NhbGhv\nc3SHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIgHcqEt6ox5+HoyR5WGV3OpMaBGUhq\ni6xyKHJzzVEB4DACIQDgNqHW1oXQIrAQdyQmctS/8dTVZkT16rt5SQPs9efmsA==\n-----END CERTIFICATE-----\n")
}

fn pem_key1() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgtNHLF4Vp41ZSH26/\nm/DDvPnACMiyfCXpetGxiIQ0ct+hRANCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1M\nplHz8/Lsm97k0zG637MRD7YXfyy0kXQD40KGwHFA4zQWXITARYz2xGiz\n-----END PRIVATE KEY-----\n")
}

fn pem_cert2() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBgTCCASagAwIBAgIUWelv5072hDEvZvDB8G39p3TjxTowCgYIKoZIzj0EAwIw\nGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTAgFw0yNjEyMzAwOTMzNTRaGA8yMTI2\nMTIwNjA5MzM1NFowGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTBZMBMGByqGSM49\nAgEGCCqGSM49AwEHA0IABGariiiekhnRlEZGyocw4gooZ5kBeXN3SPRJr1rn2ed3\nmyljBM6Uu+kXyKtjqy88rZznnaWXv964PeqFc+a3ScijTDBKMB0GA1UdDgQWBBQM\nYltlwCU0Pp0otB7UDvi9WadLiTAPBgNVHRMBAf8EBTADAQH/MBgGA1UdEQQRMA+C\nDWF1dHJlLmV4YW1wbGUwCgYIKoZIzj0EAwIDSQAwRgIhAL5LYYC1NMMNwDssabPd\nhuQJUC46c7F5lFyxduROlcA2AiEAlGmXDgd2wdA2Dj2mCd2zUmsJB2DaVhcXPT+5\nmIXsTy8=\n-----END CERTIFICATE-----\n")
}

fn pem_key2() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgHVFW/RLoIyUEVh6v\neRkd0NTqFh4NKUk8FXH6p6bC6KChRANCAARmq4oonpIZ0ZRGRsqHMOIKKGeZAXlz\nd0j0Sa9a59nnd5spYwTOlLvpF8irY6svPK2c552ll7/euD3qhXPmt0nI\n-----END PRIVATE KEY-----\n")
}

fn pem_cert3() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBdzCCAR6gAwIBAgIUSFnQ+EjtHMPlfkxn8kXL+j9WCgkwCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTIwMDEwMTAwMDAwMFoXDTIwMDEwMjAw\nMDAwMFowFDESMBAGA1UEAwwJbG9jYWxob3N0MFkwEwYHKoZIzj0CAQYIKoZIzj0D\nAQcDQgAE3lulHgiizFOuLbUFxYpJsjs5chHbX69f+ubVzjz353T/51MBhzUEzIuB\nkksB3TwhT5WjP8p9firbDznjvI/isKNOMEwwHQYDVR0OBBYEFKVZnmvCIW1AzjN7\nNH3gi8Je3UuuMA8GA1UdEwEB/wQFMAMBAf8wGgYDVR0RBBMwEYIJbG9jYWxob3N0\nhwR/AAABMAoGCCqGSM49BAMCA0cAMEQCIBjzE+9UMJHgE2KJQKJMB5FFnGfMz9ou\nPhAhaRpTFrxQAiBhWNF4Ol7+HTjWVfkkTkM8ONLZ2beOmeiODOAg75hM2w==\n-----END CERTIFICATE-----\n")
}

fn pem_key3() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg1jKam1lSEQ3hzkaJ\nyotM7ZcZ/bWvVLviOoWiyuabiA+hRANCAATeW6UeCKLMU64ttQXFikmyOzlyEdtf\nr1/65tXOPPfndP/nUwGHNQTMi4GSSwHdPCFPlaM/yn1+KtsPOeO8j+Kw\n-----END PRIVATE KEY-----\n")
}



fn write_file(path: &str, content: &str) {
    match filesystem::write(path, content) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
}

// Écrit les certificats de test dans le répertoire courant :
// 1 = localhost/127.0.0.1 valide, 2 = autre.example, 3 = localhost expiré.
fn setup_certs() {
    let c1: string = pem_cert1()
    let k1: string = pem_key1()
    let c2: string = pem_cert2()
    let k2: string = pem_key2()
    let c3: string = pem_cert3()
    let k3: string = pem_key3()
    write_file("nova_https_cert1.pem", &c1)
    write_file("nova_https_key1.pem", &k1)
    write_file("nova_https_cert2.pem", &c2)
    write_file("nova_https_key2.pem", &k2)
    write_file("nova_https_cert3.pem", &c3)
    write_file("nova_https_key3.pem", &k3)
}

fn cleanup_certs() {
    let a = filesystem::remove_file("nova_https_cert1.pem")
    let b = filesystem::remove_file("nova_https_key1.pem")
    let c = filesystem::remove_file("nova_https_cert2.pem")
    let d = filesystem::remove_file("nova_https_key2.pem")
    let e = filesystem::remove_file("nova_https_cert3.pem")
    let f = filesystem::remove_file("nova_https_key3.pem")
}

fn url_for(scheme: &str, host: &str, port: u16, path: &str) -> string {
    let mut b = StringBuilder::new()
    let number: string = text::from_i64(port as i64)
    b.push_str(scheme)
    b.push_str("://")
    b.push_str(host)
    b.push_str(":")
    b.push_str(&number)
    b.push_str(path)
    return b.to_string()
}


struct Etat {
    hits: threading::AtomicI64,
}

fn api(etat: &Etat, request: &Request) -> Response {
    let mut b = StringBuilder::new()
    if request.is_secure() {
        b.push_str("sécurisé")
    } else {
        b.push_str("clair")
    }
    let t: string = b.to_string()
    return Response::text(200, &t)
}

// Gestionnaire d'événements pour `stream_conn` : sert en clair comme en TLS.
fn flux(etat: &Etat, request: &Request, conn: Conn) {
    let mut c: Conn = conn
    let a = sse::send_with_id(&mut c, "1", "tick", "un")
    let b = sse::send(&mut c, "", "ligne 1\nligne 2")
    let k = sse::keepalive(&mut c)
    let r = sse::retry(&mut c, 1500)
    match request.header("last-event-id") {
        Some(dernier) => {
            let mut reprise = StringBuilder::new()
            reprise.push_str("reprise apres ")
            reprise.push_str(&dernier)
            let texte: string = reprise.to_string()
            let s = sse::send_with_id(&mut c, "2", "tick", &texte)
        },
        None => {},
    }
}

// Gestionnaire `Server::stream` : reçoit un `TcpStream`, donc clair seulement.
fn flux_tcp(etat: &Etat, request: &Request, stream: TcpStream) {
    let mut c: TcpStream = stream
    let a = sse::send(&mut c, "", "en clair")
}

fn avant(etat: &Etat, request: &mut Request) -> Option<Response> {
    if request.path == "/refuse" {
        if request.is_secure() {
            return Some(Response::text(403, "refusé en TLS"))
        }
        return Some(Response::text(403, "refusé en clair"))
    }
    return None
}

fn apres(etat: &Etat, request: &Request, response: &mut Response) {
    if request.is_secure() {
        response.set_header("X-Transport", "tls")
    } else {
        response.set_header("X-Transport", "clair")
    }
}

fn gros_contenu() -> string {
    let mut b = StringBuilder::with_capacity(700000)
    let mut i: i64 = 0
    while i < 700000 {
        let letter: i64 = 97 + (i * 7) % 26
        b.push_byte(try_as<u8>(letter).unwrap())
        i += 1
    }
    return b.to_string()
}

fn preparer_racine() {
    let made = filesystem::create_dir("nova_https_www")
    write_file("nova_https_www/index.html", "<h1>accueil</h1>")
    write_file("nova_https_www/a.txt", "contenu de a")
    let big: string = gros_contenu()
    write_file("nova_https_www/gros.bin", &big)
    write_file("nova_https_secret.txt", "hors de la racine")
}

fn nettoyer_racine() {
    let a = filesystem::remove_file("nova_https_www/index.html")
    let b = filesystem::remove_file("nova_https_www/a.txt")
    let c = filesystem::remove_file("nova_https_www/gros.bin")
    let d = filesystem::remove_dir("nova_https_www")
    let e = filesystem::remove_file("nova_https_secret.txt")
}

fn monter(server: &mut Server<Etat>) {
    server.get("/api", api)
    server.stream_conn("/events", flux)
    server.stream("/plain-events", flux_tcp)
    server.serve_dir("/static", "nova_https_www")
    server.before(avant)
    server.after(apres)
    server.cors("https://a.example", "GET, POST", "Content-Type")
    server.security_headers(true)
    server.idle_ms = 1500
}

fn start_tls() -> Running {
    let mut server: Server<Etat> = Server::new(Etat { hits: threading::AtomicI64::new(0) })
    monter(&mut server)
    match server.listen_tls("127.0.0.1", 0, 4, "nova_https_cert1.pem", "nova_https_key1.pem") {
        Ok(running) => { return running },
        Err(e) => { panic("serveur TLS non démarré") },
    }
    panic("inatteignable")
}

fn start_plain() -> Running {
    let mut server: Server<Etat> = Server::new(Etat { hits: threading::AtomicI64::new(0) })
    monter(&mut server)
    match server.listen("127.0.0.1", 0, 4) {
        Ok(running) => { return running },
        Err(e) => { panic("serveur non démarré") },
    }
    panic("inatteignable")
}

fn trusting() -> Client {
    let mut client = Client::new()
    client.set_tls_ca_file("nova_https_cert1.pem")
    client.set_timeout(10000)
    return client
}

// Réponse brute (tête et corps, jusqu'à la fermeture) à `bytes` envoyés en TLS.
fn raw_tls(port: u16, bytes: &str) -> string {
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from("nova_https_cert1.pem"))
    config.handshake_timeout_ms = 5000
    match tls::connect("127.0.0.1", port, &config) {
        Ok(stream) => {
            let mut flux = stream
            let sent = flux.write(bytes)
            let timeout = flux.set_read_timeout(5000)
            match flux.read_to_string(1048576) {
                Ok(text) => { return text },
                Err(e) => { return String.from("ERREUR") },
            }
        },
        Err(e) => { return String.from("CONNEXION") },
    }
    return String.from("")
}

// Réponse brute à `bytes` envoyés en clair.
fn raw_plain(port: u16, bytes: &str) -> string {
    match TcpStream::connect("127.0.0.1", port) {
        Ok(stream) => {
            let mut flux = stream
            let sent = flux.write(bytes)
            let timeout = flux.set_read_timeout(5000)
            let mut out = StringBuilder::new()
            let mut more = true
            while more {
                match flux.read(8192) {
                    Ok(piece) => {
                        if mem.str_len(&piece) == 0 {
                            more = false
                        } else {
                            out.push_str(&piece)
                        }
                    },
                    Err(e) => { more = false },
                }
            }
            return out.to_string()
        },
        Err(e) => { return String.from("CONNEXION") },
    }
    return String.from("")
}

fn first_line(response: &str) -> string {
    match text::find(response, "\r\n") {
        Some(at) => { return text::substring(response, 0, at) },
        None => { return String.from(response) },
    }
    return String.from(response)
}

fn has(haystack: &str, needle: &str) -> bool {
    return text::contains(haystack, needle)
}

fn get_request(path: &str, extra: &str) -> string {
    let mut b = StringBuilder::from("GET ")
    b.push_str(path)
    b.push_str(" HTTP/1.1\r\nHost: x\r\nConnection: close\r\n")
    b.push_str(extra)
    b.push_str("\r\n")
    return b.to_string()
}

fn fetch_tls(port: u16, path: &str, extra: &str) -> string {
    let wire: string = get_request(path, extra)
    return raw_tls(port, &wire)
}

fn fetch_plain(port: u16, path: &str, extra: &str) -> string {
    let wire: string = get_request(path, extra)
    return raw_plain(port, &wire)
}

fn test_statique(failures: &mut i64) {
    let running = start_tls()
    let port: u16 = running.port()
    let mut client = trusting()
    let a: string = url_for("https", "127.0.0.1", port, "/static/a.txt")
    match client.get(&a) {
        Ok(r) => {
            check(failures, r.status == 200 && r.body == "contenu de a", "serve_dir sur TLS : petit fichier")
            check(failures, r.header("X-Transport").unwrap_or(String.from("")) == "tls", "le crochet after voit is_secure()")
            check(failures, r.header("X-Content-Type-Options").is_some(), "en-têtes de sécurité sur TLS")
        },
        Err(e) => { check(failures, false, "serve_dir sur TLS : petit fichier") },
    }
    // index d'un répertoire
    let root: string = url_for("https", "127.0.0.1", port, "/static/")
    match client.get(&root) {
        Ok(r) => { check(failures, r.status == 200 && has(&r.body, "accueil"), "index.html d'un répertoire") },
        Err(e) => { check(failures, false, "index.html") },
    }
    // 700 Ko : plusieurs blocs de 64 Kio
    let big: string = url_for("https", "127.0.0.1", port, "/static/gros.bin")
    let wanted: string = gros_contenu()
    match client.get(&big) {
        Ok(r) => {
            check(failures, r.status == 200 && mem.str_len(&r.body) == 700000 && r.body == wanted, "fichier de 700 Ko identique sur TLS")
            let tag: string = r.header("ETag").unwrap_or(String.from(""))
            check(failures, mem.str_len(&tag) > 0, "ETag présent")
            // validateur : 304
            let mut conditional: Vec<Header> = Vec::new()
            conditional.push(Header { name: String.from("If-None-Match"), value: String.from(&tag) })
            match client.request("GET", &big, &conditional, "") {
                Ok(second) => { check(failures, second.status == 304 && mem.str_len(&second.body) == 0, "If-None-Match : 304 sur TLS") },
                Err(e) => { check(failures, false, "If-None-Match") },
            }
        },
        Err(e) => { check(failures, false, "fichier de 700 Ko") },
    }
    // Range
    let mut range: Vec<Header> = Vec::new()
    range.push(Header { name: String.from("Range"), value: String.from("bytes=100-199") })
    match client.request("GET", &big, &range, "") {
        Ok(r) => {
            let slice: string = text::substring(&wanted, 100, 200)
            check(failures, r.status == 206 && r.body == slice, "Range bytes=100-199 : 206 et les bons octets")
            check(failures, r.header("Content-Range").unwrap_or(String.from("")) == "bytes 100-199/700000", "Content-Range")
        },
        Err(e) => { check(failures, false, "Range") },
    }
    // HEAD
    match client.head(&big) {
        Ok(r) => { check(failures, r.status == 200 && mem.str_len(&r.body) == 0 && r.header("Content-Length").unwrap_or(String.from("")) == "700000", "HEAD d'un gros fichier") },
        Err(e) => { check(failures, false, "HEAD") },
    }
    // toutes les requêtes précédentes sur la même connexion TLS
    check(failures, client.connections_opened() == 1, "une seule connexion TLS pour tous les fichiers")
    // évasions
    let trav: string = fetch_tls(port, "/static/../nova_https_secret.txt", "")
    check(failures, !has(&trav, "hors de la racine"), "évasion ../ : le secret n'est pas servi")
    let enc: string = fetch_tls(port, "/static/%2e%2e/nova_https_secret.txt", "")
    check(failures, !has(&enc, "hors de la racine"), "évasion %2e%2e : le secret n'est pas servi")
    let absent: string = fetch_tls(port, "/static/nexiste/pas.txt", "")
    check(failures, first_line(&absent) == "HTTP/1.1 404 Not Found", "fichier absent : 404")
    let served: i64 = running.stop()
}

fn test_flux(failures: &mut i64) {
    let running = start_tls()
    let port: u16 = running.port()
    let reply: string = fetch_tls(port, "/events", "")
    check(failures, first_line(&reply) == "HTTP/1.1 200 OK", "SSE sur TLS : 200")
    check(failures, has(&reply, "Content-Type: text/event-stream"), "SSE sur TLS : Content-Type")
    check(failures, has(&reply, "id: 1\nevent: tick\ndata: un\n\n"), "SSE sur TLS : premier événement")
    check(failures, has(&reply, "data: ligne 1\ndata: ligne 2\n\n"), "SSE sur TLS : données multilignes")
    check(failures, has(&reply, ": keepalive\n\n") && has(&reply, "retry: 1500\n\n"), "SSE sur TLS : keepalive et retry")
    check(failures, has(&reply, "X-Transport: tls"), "SSE sur TLS : le crochet after a posé son en-tête")
    let resumed: string = fetch_tls(port, "/events", "Last-Event-ID: 41\r\n")
    check(failures, has(&resumed, "data: reprise apres 41\n\n"), "SSE sur TLS : Last-Event-ID lu")
    // un gestionnaire `stream` (TcpStream) ne sert pas une connexion TLS
    let tcp_only: string = fetch_tls(port, "/plain-events", "")
    check(failures, first_line(&tcp_only) == "HTTP/1.1 404 Not Found", "stream(TcpStream) ignoré sur TLS : 404")
    check(failures, !has(&tcp_only, "en clair"), "stream(TcpStream) : rien n'est envoyé sur TLS")
    // plusieurs flux simultanés
    let mut good: i64 = 0
    let mut i: i64 = 0
    while i < 6 {
        let r: string = fetch_tls(port, "/events", "")
        if has(&r, "data: un\n\n") {
            good += 1
        }
        i += 1
    }
    check(failures, good == 6, "six flux SSE successifs sur TLS")
    let served: i64 = running.stop()

    // les mêmes gestionnaires en clair
    let plain = start_plain()
    let pport: u16 = plain.port()
    let clear: string = fetch_plain(pport, "/events", "")
    check(failures, has(&clear, "data: un\n\n") && has(&clear, "X-Transport: clair"), "stream_conn sert aussi le clair")
    let tcp: string = fetch_plain(pport, "/plain-events", "")
    check(failures, has(&tcp, "data: en clair\n\n"), "stream(TcpStream) sert le clair")
    let api: string = fetch_plain(pport, "/api", "")
    check(failures, has(&api, "\r\n\r\nclair"), "is_secure() faux en clair")
    let n = plain.stop()
}

fn test_intergiciels(failures: &mut i64) {
    let running = start_tls()
    let port: u16 = running.port()
    let mut client = trusting()
    let api: string = url_for("https", "127.0.0.1", port, "/api")
    match client.get(&api) {
        Ok(r) => { check(failures, r.body == "sécurisé", "is_secure() vrai dans le gestionnaire") },
        Err(e) => { check(failures, false, "GET /api") },
    }
    // garde `before`
    let refused: string = url_for("https", "127.0.0.1", port, "/refuse")
    match client.get(&refused) {
        Ok(r) => { check(failures, r.status == 403 && r.body == "refusé en TLS", "crochet before : réponse anticipée sur TLS") },
        Err(e) => { check(failures, false, "crochet before") },
    }
    // CORS : origine permise, origine refusée, préflight
    let mut allowed: Vec<Header> = Vec::new()
    allowed.push(Header { name: String.from("Origin"), value: String.from("https://a.example") })
    match client.request("GET", &api, &allowed, "") {
        Ok(r) => { check(failures, r.header("Access-Control-Allow-Origin").unwrap_or(String.from("")) == "https://a.example", "CORS : origine permise sur TLS") },
        Err(e) => { check(failures, false, "CORS permis") },
    }
    let mut foreign: Vec<Header> = Vec::new()
    foreign.push(Header { name: String.from("Origin"), value: String.from("https://evil.example") })
    match client.request("GET", &api, &foreign, "") {
        Ok(r) => { check(failures, r.header("Access-Control-Allow-Origin").is_none(), "CORS : origine étrangère sans en-tête d'autorisation") },
        Err(e) => { check(failures, false, "CORS étranger") },
    }
    let mut pre: Vec<Header> = Vec::new()
    pre.push(Header { name: String.from("Origin"), value: String.from("https://a.example") })
    pre.push(Header { name: String.from("Access-Control-Request-Method"), value: String.from("POST") })
    match client.request("OPTIONS", &api, &pre, "") {
        Ok(r) => { check(failures, r.status == 204 && r.header("Access-Control-Allow-Methods").is_some(), "préflight CORS sur TLS") },
        Err(e) => { check(failures, false, "préflight") },
    }
    let served: i64 = running.stop()

    // limiteur de débit : 3 requêtes par fenêtre, la quatrième est refusée
    let mut limited: Server<Etat> = Server::new(Etat { hits: threading::AtomicI64::new(0) })
    limited.get("/api", api_simple)
    limited.rate_limit(3, 3000)
    limited.idle_ms = 1500
    match limited.listen_tls("127.0.0.1", 0, 2, "nova_https_cert1.pem", "nova_https_key1.pem") {
        Ok(lim) => {
            let lurl: string = url_for("https", "127.0.0.1", lim.port(), "/api")
            let mut other = trusting()
            let mut statuses = StringBuilder::new()
            let mut i: i32 = 0
            while i < 5 {
                match other.get(&lurl) {
                    Ok(r) => {
                        let code: string = text::from_i64(r.status as i64)
                        statuses.push_str(&code)
                        statuses.push_str(" ")
                        if r.status == 429 {
                            check(failures, r.header("Retry-After").is_some(), "429 : Retry-After présent")
                        }
                    },
                    Err(e) => { statuses.push_str("E ") },
                }
                i += 1
            }
            let line: string = statuses.to_string()
            check(failures, line == "200 200 200 429 429 ", "limiteur de débit sur TLS : 3 puis 429")
            let n = lim.stop()
        },
        Err(e) => { check(failures, false, "serveur limité") },
    }
}

fn api_simple(etat: &Etat, request: &Request) -> Response {
    return Response::text(200, "ok")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    setup_certs()
    preparer_racine()
    test_statique(&mut failures)
    test_flux(&mut failures)
    test_intergiciels(&mut failures)
    nettoyer_racine()
    cleanup_certs()
    return finish(failures)
}
"####;

const WSS: &str = r####"
// WSS : WebSocket sur TLS (`websocket::connect("wss://…")`, `accept` sur une
// `Conn`/`TlsStream`, `Server::upgrade_conn`). Serveur et clients dans le même
// programme, sur 127.0.0.1 (port 0), avec les certificats de test intégrés.
use std::collections::vec::Vec;
use std::filesystem;
use std::http;
use std::http::HttpError;
use std::http::Request;
use std::http::Response;
use std::http::Running;
use std::http::Server;
use std::http::conn::Conn;
use std::networking::TcpListener;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::tls;
use std::tls::TlsAcceptor;
use std::tls::TlsConfig;
use std::tls::TlsStream;
use std::websocket;
use std::websocket::Message;
use std::websocket::WebSocket;
use std::websocket::WsError;

// ----- certificats de test (générés avec `openssl req -x509`) -----

fn pem_cert1() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBejCCASCgAwIBAgIUeUeJDJKMyBYysQ3D55q8HZp0Eo8wCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIzMDA5MzM1NFoYDzIxMjYxMjA2\nMDkzMzU0WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\nPQMBBwNCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1MplHz8/Lsm97k0zG637MRD7YX\nfyy0kXQD40KGwHFA4zQWXITARYz2xGizo04wTDAdBgNVHQ4EFgQUxFowz1Sduy6w\n5jEw4jNrgl8oyKMwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREEEzARgglsb2NhbGhv\nc3SHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIgHcqEt6ox5+HoyR5WGV3OpMaBGUhq\ni6xyKHJzzVEB4DACIQDgNqHW1oXQIrAQdyQmctS/8dTVZkT16rt5SQPs9efmsA==\n-----END CERTIFICATE-----\n")
}

fn pem_key1() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgtNHLF4Vp41ZSH26/\nm/DDvPnACMiyfCXpetGxiIQ0ct+hRANCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1M\nplHz8/Lsm97k0zG637MRD7YXfyy0kXQD40KGwHFA4zQWXITARYz2xGiz\n-----END PRIVATE KEY-----\n")
}

fn pem_cert2() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBgTCCASagAwIBAgIUWelv5072hDEvZvDB8G39p3TjxTowCgYIKoZIzj0EAwIw\nGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTAgFw0yNjEyMzAwOTMzNTRaGA8yMTI2\nMTIwNjA5MzM1NFowGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTBZMBMGByqGSM49\nAgEGCCqGSM49AwEHA0IABGariiiekhnRlEZGyocw4gooZ5kBeXN3SPRJr1rn2ed3\nmyljBM6Uu+kXyKtjqy88rZznnaWXv964PeqFc+a3ScijTDBKMB0GA1UdDgQWBBQM\nYltlwCU0Pp0otB7UDvi9WadLiTAPBgNVHRMBAf8EBTADAQH/MBgGA1UdEQQRMA+C\nDWF1dHJlLmV4YW1wbGUwCgYIKoZIzj0EAwIDSQAwRgIhAL5LYYC1NMMNwDssabPd\nhuQJUC46c7F5lFyxduROlcA2AiEAlGmXDgd2wdA2Dj2mCd2zUmsJB2DaVhcXPT+5\nmIXsTy8=\n-----END CERTIFICATE-----\n")
}

fn pem_key2() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgHVFW/RLoIyUEVh6v\neRkd0NTqFh4NKUk8FXH6p6bC6KChRANCAARmq4oonpIZ0ZRGRsqHMOIKKGeZAXlz\nd0j0Sa9a59nnd5spYwTOlLvpF8irY6svPK2c552ll7/euD3qhXPmt0nI\n-----END PRIVATE KEY-----\n")
}

fn pem_cert3() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBdzCCAR6gAwIBAgIUSFnQ+EjtHMPlfkxn8kXL+j9WCgkwCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTIwMDEwMTAwMDAwMFoXDTIwMDEwMjAw\nMDAwMFowFDESMBAGA1UEAwwJbG9jYWxob3N0MFkwEwYHKoZIzj0CAQYIKoZIzj0D\nAQcDQgAE3lulHgiizFOuLbUFxYpJsjs5chHbX69f+ubVzjz353T/51MBhzUEzIuB\nkksB3TwhT5WjP8p9firbDznjvI/isKNOMEwwHQYDVR0OBBYEFKVZnmvCIW1AzjN7\nNH3gi8Je3UuuMA8GA1UdEwEB/wQFMAMBAf8wGgYDVR0RBBMwEYIJbG9jYWxob3N0\nhwR/AAABMAoGCCqGSM49BAMCA0cAMEQCIBjzE+9UMJHgE2KJQKJMB5FFnGfMz9ou\nPhAhaRpTFrxQAiBhWNF4Ol7+HTjWVfkkTkM8ONLZ2beOmeiODOAg75hM2w==\n-----END CERTIFICATE-----\n")
}

fn pem_key3() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg1jKam1lSEQ3hzkaJ\nyotM7ZcZ/bWvVLviOoWiyuabiA+hRANCAATeW6UeCKLMU64ttQXFikmyOzlyEdtf\nr1/65tXOPPfndP/nUwGHNQTMi4GSSwHdPCFPlaM/yn1+KtsPOeO8j+Kw\n-----END PRIVATE KEY-----\n")
}



fn write_file(path: &str, content: &str) {
    match filesystem::write(path, content) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
}

// Écrit les certificats de test dans le répertoire courant :
// 1 = localhost/127.0.0.1 valide, 2 = autre.example, 3 = localhost expiré.
fn setup_certs() {
    let c1: string = pem_cert1()
    let k1: string = pem_key1()
    let c2: string = pem_cert2()
    let k2: string = pem_key2()
    let c3: string = pem_cert3()
    let k3: string = pem_key3()
    write_file("nova_https_cert1.pem", &c1)
    write_file("nova_https_key1.pem", &k1)
    write_file("nova_https_cert2.pem", &c2)
    write_file("nova_https_key2.pem", &k2)
    write_file("nova_https_cert3.pem", &c3)
    write_file("nova_https_key3.pem", &k3)
}

fn cleanup_certs() {
    let a = filesystem::remove_file("nova_https_cert1.pem")
    let b = filesystem::remove_file("nova_https_key1.pem")
    let c = filesystem::remove_file("nova_https_cert2.pem")
    let d = filesystem::remove_file("nova_https_key2.pem")
    let e = filesystem::remove_file("nova_https_cert3.pem")
    let f = filesystem::remove_file("nova_https_key3.pem")
}

fn url_for(scheme: &str, host: &str, port: u16, path: &str) -> string {
    let mut b = StringBuilder::new()
    let number: string = text::from_i64(port as i64)
    b.push_str(scheme)
    b.push_str("://")
    b.push_str(host)
    b.push_str(":")
    b.push_str(&number)
    b.push_str(path)
    return b.to_string()
}


struct Chat {
    accueil: string,
}

fn joined(a: &str, b: &str) -> string {
    let mut out = StringBuilder::new()
    out.push_str(a)
    out.push_str(b)
    return out.to_string()
}

// Boucle d'écho commune aux serveurs : accueil, puis chaque message en écho
// préfixé du salon ; `secure` dit si la connexion est chiffrée.
fn servir(state: &Chat, request: &Request, conn: Conn) {
    let room: string = request.param("room").unwrap_or(String.from("?"))
    let mut label: string = String.from("clair:")
    match websocket::accept(conn, request) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            if ws.is_secure() {
                label = String.from("tls:")
            }
            let first: string = joined(&state.accueil, &label)
            let hello: string = joined(&first, &room)
            let sent = ws.send_text(&hello)
            let mut open = true
            while open {
                match ws.receive() {
                    Ok(Message::Text(t)) => {
                        let reply: string = joined(&room, &t)
                        let sent = ws.send_text(&reply)
                    },
                    Ok(Message::Binary(b)) => {
                        let sent = ws.send_binary(&b)
                    },
                    Ok(Message::Close(code, reason)) => { open = false },
                    Err(e) => { open = false },
                }
            }
        },
        Err(e) => {},
    }
}

// Un gestionnaire qui reçoit un `TcpStream` : jamais appelé sur un serveur TLS.
fn servir_tcp(state: &Chat, request: &Request, stream: TcpStream) {
    match websocket::accept(stream, request) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            let sent = ws.send_text("tcp")
        },
        Err(e) => {},
    }
}

fn accueil(state: &Chat, request: &Request) -> Response {
    return Response::text(200, "page")
}

fn monter(server: &mut Server<Chat>) {
    server.get("/", accueil)
    server.upgrade_conn("/chat/:room", servir)
    server.upgrade("/tcp/:room", servir_tcp)
}

fn start_tls(cert: &str, key: &str, workers: usize) -> Running {
    let mut server: Server<Chat> = Server::new(Chat { accueil: String.from("bienvenue ") })
    monter(&mut server)
    match server.listen_tls("127.0.0.1", 0, workers, cert, key) {
        Ok(running) => { return running },
        Err(e) => {
            print("listen_tls :", e.message())
            panic("serveur TLS non démarré")
        },
    }
    panic("inatteignable")
}

fn start_plain(workers: usize) -> Running {
    let mut server: Server<Chat> = Server::new(Chat { accueil: String.from("bienvenue ") })
    monter(&mut server)
    match server.listen("127.0.0.1", 0, workers) {
        Ok(running) => { return running },
        Err(e) => { panic("serveur non démarré") },
    }
    panic("inatteignable")
}

fn trusting(cert: &str) -> TlsConfig {
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from(cert))
    config.handshake_timeout_ms = 10000
    return config
}

fn wss(port: u16, path: &str) -> string {
    return url_for("wss", "127.0.0.1", port, path)
}

fn text_is(received: Result<Message, WsError>, wanted: &str) -> bool {
    match received {
        Ok(Message::Text(t)) => { return t == wanted },
        Ok(other) => { return false },
        Err(e) => {
            print(e.message())
            return false
        },
    }
    return false
}

// Ouvre `url` (confiance : `cert`) ou rend `None`.
fn open(url: &str, cert: &str) -> Option<WebSocket> {
    let config: TlsConfig = trusting(cert)
    match websocket::connect_with(url, &config) {
        Ok(ws) => { return Some(ws) },
        Err(e) => {
            print("connect_with :", e.message())
            return None
        },
    }
    return None
}

// Numéro de l'erreur de connexion : 0 si elle réussit, sinon 1 `Http(TLS)`,
// 2 `Handshake`, 3 `Network`, 4 autre.
fn connect_kind(result: Result<WebSocket, WsError>) -> i32 {
    match result {
        Ok(ws) => { return 0 },
        Err(e) => {
            match e {
                Http(inner) => {
                    if http::tls_error_kind(&inner) != 0 {
                        return 1
                    }
                    return 4
                },
                Handshake(why) => { return 2 },
                Network(io) => { return 3 },
                _ => { return 4 },
            }
        },
    }
    return 4
}

fn test_aller_retour(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 4)
    let port: u16 = running.port()
    let url: string = wss(port, "/chat/salon")
    match open(&url, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut ws: WebSocket = socket
            check(failures, ws.is_secure(), "WebSocket::is_secure() côté client")
            check(failures, text_is(ws.receive(), "bienvenue tls:salon"), "accueil reçu sur wss (le serveur voit une connexion TLS)")
            let sent = ws.send_text("salut")
            check(failures, text_is(ws.receive(), "salonsalut"), "texte aller-retour sur wss")
            let unicode: &str = "héllo wörld € 日本語"
            let sent2 = ws.send_text(unicode)
            check(failures, text_is(ws.receive(), "salonhéllo wörld € 日本語"), "texte Unicode aller-retour")
            // binaire de 300 Kio
            let mut data: Vec<u8> = Vec::with_capacity(300000)
            let mut i: usize = 0
            while i < 300000 {
                let v: usize = (i * 7 + i / 13) % 251
                data.push(try_as<u8>(v).unwrap())
                i += 1
            }
            let sent3 = ws.send_binary(&data)
            match ws.receive() {
                Ok(Message::Binary(back)) => {
                    let mut same = back.len() == data.len()
                    let mut k: usize = 0
                    while same && k < data.len() {
                        if *back.get(k) != *data.get(k) {
                            same = false
                        }
                        k += 1
                    }
                    check(failures, same, "binaire de 300 Kio aller-retour sur wss")
                },
                Ok(other) => { check(failures, false, "binaire : message inattendu") },
                Err(e) => { check(failures, false, "binaire : erreur") },
            }
            // texte de 900 Ko (sous la borne de 1 Mio)
            let mut big = StringBuilder::with_capacity(900000)
            let mut j: i64 = 0
            while j < 900000 {
                big.push_str("x")
                j += 1
            }
            let big_text: string = big.to_string()
            let sent4 = ws.send_text(&big_text)
            match ws.receive() {
                Ok(Message::Text(t)) => { check(failures, mem.str_len(&t) == 900005, "texte de 900 Ko aller-retour") },
                Ok(other) => { check(failures, false, "gros texte : message inattendu") },
                Err(e) => { check(failures, false, "gros texte : erreur") },
            }
            // 200 petits messages
            let mut good: i64 = 0
            let mut n: i64 = 0
            while n < 200 {
                let digits: string = text::from_i64(n)
                let sent5 = ws.send_text(&digits)
                let expected: string = joined("salon", &digits)
                if text_is(ws.receive(), &expected) {
                    good += 1
                }
                n += 1
            }
            check(failures, good == 200, "200 messages consécutifs sur wss")
            let ping = ws.ping("coucou")
            let sent6 = ws.send_text("apres-ping")
            check(failures, text_is(ws.receive(), "salonapres-ping"), "ping puis message : le pong est absorbé")
            // fermeture propre
            let closed = ws.close(1000, "fin")
            match ws.receive() {
                Ok(Message::Close(code, reason)) => { check(failures, code == 1000, "fermeture : le serveur acquitte (1000)") },
                Ok(other) => { check(failures, false, "fermeture : message inattendu") },
                Err(e) => { check(failures, false, "fermeture : erreur") },
            }
            check(failures, ws.receive().is_err(), "après la fermeture : Closed")
        },
        None => { check(failures, false, "connexion wss") },
    }
    // `wss://localhost` : le nom est couvert par le certificat
    let by_name: string = url_for("wss", "localhost", port, "/chat/n")
    match open(&by_name, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut ws: WebSocket = socket
            check(failures, text_is(ws.receive(), "bienvenue tls:n"), "wss://localhost : accueil")
        },
        None => { check(failures, false, "wss://localhost") },
    }
    let served: i64 = running.stop()
}

fn test_verification(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 4)
    let url: string = wss(running.port(), "/chat/x")
    // vérification par défaut : le certificat de test n'est pas fiable
    check(failures, connect_kind(websocket::connect(&url)) == 1, "wss sans autorité de confiance : certificat refusé")
    match websocket::connect(&url) {
        Ok(ws) => { check(failures, false, "wss non fiable : doit échouer") },
        Err(e) => {
            let why: string = e.message()
            check(failures, text::contains(&why, "certificat"), "le message dit « certificat »")
        },
    }
    // autre autorité
    let other = trusting("nova_https_cert2.pem")
    check(failures, connect_kind(websocket::connect_with(&url, &other)) == 1, "wss avec une autre autorité : refusé")
    // vérification coupée explicitement
    let mut lax = TlsConfig::new()
    lax.verify = false
    match websocket::connect_with(&url, &lax) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            check(failures, text_is(ws.receive(), "bienvenue tls:x"), "wss avec verify = false : accepté")
        },
        Err(e) => { check(failures, false, "wss avec verify = false") },
    }
    // mauvais nom : serveur au certificat « autre.example »
    let named = start_tls("nova_https_cert2.pem", "nova_https_key2.pem", 2)
    let named_url: string = wss(named.port(), "/chat/x")
    let trust2 = trusting("nova_https_cert2.pem")
    check(failures, connect_kind(websocket::connect_with(&named_url, &trust2)) == 1, "wss : certificat pour un autre nom refusé")
    let mut as_name = trusting("nova_https_cert2.pem")
    as_name.server_name = Some(String.from("autre.example"))
    check(failures, connect_kind(websocket::connect_with(&named_url, &as_name)) == 0, "wss : server_name = autre.example accepté")
    // expiré
    let old = start_tls("nova_https_cert3.pem", "nova_https_key3.pem", 2)
    let old_url: string = wss(old.port(), "/chat/x")
    let trust3 = trusting("nova_https_cert3.pem")
    check(failures, connect_kind(websocket::connect_with(&old_url, &trust3)) == 1, "wss : certificat expiré refusé")
    let a = named.stop()
    let b = old.stop()
    let c = running.stop()
}

fn test_protocoles_croises(failures: &mut i64) {
    let secure = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 2)
    let plain = start_plain(2)
    // ws:// sur un port TLS, wss:// sur un port en clair : erreurs propres
    let ws_on_tls: string = url_for("ws", "127.0.0.1", secure.port(), "/chat/x")
    check(failures, connect_kind(websocket::connect(&ws_on_tls)) != 0, "ws:// vers un serveur TLS : échec")
    let wss_on_plain: string = url_for("wss", "127.0.0.1", plain.port(), "/chat/x")
    let config = trusting("nova_https_cert1.pem")
    check(failures, connect_kind(websocket::connect_with(&wss_on_plain, &config)) != 0, "wss:// vers un serveur en clair : échec")
    // le même gestionnaire `upgrade_conn` sert aussi ws:// en clair
    let ws_url: string = url_for("ws", "127.0.0.1", plain.port(), "/chat/x")
    match websocket::connect(&ws_url) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            check(failures, !ws.is_secure(), "ws:// : is_secure() faux")
            check(failures, text_is(ws.receive(), "bienvenue clair:x"), "ws:// en clair avec le gestionnaire upgrade_conn")
        },
        Err(e) => { check(failures, false, "ws:// en clair") },
    }
    // un gestionnaire `upgrade` (TcpStream) ne sert pas une connexion TLS
    let tcp_url: string = wss(secure.port(), "/tcp/x")
    check(failures, connect_kind(websocket::connect_with(&tcp_url, &config)) == 2, "gestionnaire TcpStream ignoré sur TLS : poignée de main refusée (pas de 101)")
    // mais il sert le clair
    let tcp_plain: string = url_for("ws", "127.0.0.1", plain.port(), "/tcp/x")
    match websocket::connect(&tcp_plain) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            check(failures, text_is(ws.receive(), "tcp"), "gestionnaire TcpStream en clair")
        },
        Err(e) => { check(failures, false, "gestionnaire TcpStream en clair") },
    }
    // schémas
    check(failures, connect_kind(websocket::connect("http://127.0.0.1/")) == 2, "schéma http:// refusé")
    let a = secure.stop()
    let b = plain.stop()
}

// Envoie `raw` (déjà encodé) tel quel après une poignée de main correcte et
// rend le code de fermeture annoncé par le serveur (0 : autre chose).
fn attaquer(port: u16, raw: Vec<u8>) -> u16 {
    let url: string = wss(port, "/chat/x")
    match open(&url, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut ws: WebSocket = socket
            match ws.receive() {
                Ok(first) => {},
                Err(e) => { return 0 },
            }
            let wire: string = text::from_bytes(&raw)
            let sent = ws.stream.write(&wire)
            match ws.receive() {
                Ok(Message::Close(code, reason)) => { return code },
                Ok(other) => { return 0 },
                Err(e) => { return 0 },
            }
        },
        None => { return 0 },
    }
    return 0
}

fn zeros(count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: usize = 0
    while i < count {
        out.push(0)
        i += 1
    }
    return out
}

fn test_clients_hostiles(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 6)
    let port: u16 = running.port()
    // trame du client non masquée
    let five: Vec<u8> = zeros(5)
    let two: Vec<u8> = zeros(2)
    let fifty: Vec<u8> = zeros(50)
    let plain_frame: Vec<u8> = websocket::encode_frame(true, 1, &five, None)
    check(failures, attaquer(port, plain_frame) == 1002, "trame non masquée : fermeture 1002")
    // bits réservés
    let mut reserved: Vec<u8> = websocket::encode_frame(true, 1, &two, Some(0x01020304))
    reserved.set(0, 0xC1)
    check(failures, attaquer(port, reserved) == 1002, "bits réservés : 1002")
    // opcode inconnu
    let weird: Vec<u8> = websocket::encode_frame(true, 3, &two, Some(0x01020304))
    check(failures, attaquer(port, weird) == 1002, "opcode inconnu : 1002")
    // texte non UTF-8
    let mut bad: Vec<u8> = Vec::new()
    bad.push(255)
    bad.push(254)
    let invalid: Vec<u8> = websocket::encode_frame(true, 1, &bad, Some(0x01020304))
    check(failures, attaquer(port, invalid) == 1007, "UTF-8 invalide : 1007")
    // message de 2 Mio annoncé : au-delà de la borne (1 Mio), refusé avant lecture
    let mut huge: Vec<u8> = Vec::new()
    huge.push(0x81)
    huge.push(0xFF)
    let mut shift: i32 = 8
    while shift > 0 {
        shift -= 1
        if shift == 2 {
            huge.push(0x20)
        } else {
            huge.push(0)
        }
    }
    huge.push(1)
    huge.push(2)
    huge.push(3)
    huge.push(4)
    check(failures, attaquer(port, huge) == 1009, "trame de 2 Mio annoncée : 1009")
    // un client qui disparaît en plein milieu d'une trame
    let url: string = wss(port, "/chat/x")
    match open(&url, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut gone: WebSocket = socket
            let whole: Vec<u8> = websocket::encode_frame(true, 1, &fifty, Some(0x01020304))
            let mut half: Vec<u8> = Vec::new()
            let mut i: usize = 0
            while i < 9 {
                half.push(*whole.get(i))
                i += 1
            }
            let half_text: string = text::from_bytes(&half)
            let sent = gone.stream.write(&half_text)
        },
        None => {},
    }
    // le serveur continue de servir
    match open(&url, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut ws: WebSocket = socket
            check(failures, text_is(ws.receive(), "bienvenue tls:x"), "le serveur survit aux clients hostiles")
        },
        None => { check(failures, false, "serveur après attaques") },
    }
    let served: i64 = running.stop()
}

// Plusieurs connexions wss simultanées (chacune occupe un thread du serveur).
struct Job {
    port: u16,
    id: i64,
}

fn travailleur(job: Job) -> i64 {
    let url: string = wss(job.port, "/chat/c")
    let mut good: i64 = 0
    match open(&url, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut ws: WebSocket = socket
            if text_is(ws.receive(), "bienvenue tls:c") {
                good += 1
            }
            let mut i: i64 = 0
            while i < 20 {
                let mut b = StringBuilder::new()
                let id: string = text::from_i64(job.id)
                b.push_str(&id)
                b.push_str("-")
                let n: string = text::from_i64(i)
                b.push_str(&n)
                let message: string = b.to_string()
                let sent = ws.send_text(&message)
                let expected: string = joined("c", &message)
                if text_is(ws.receive(), &expected) {
                    good += 1
                }
                i += 1
            }
            let closed = ws.close(1000, "")
        },
        None => {},
    }
    return good
}

fn test_concurrence(failures: &mut i64) {
    let running = start_tls("nova_https_cert1.pem", "nova_https_key1.pem", 8)
    let port: u16 = running.port()
    let mut threads: Vec<threading::Thread<i64>> = Vec::new()
    let mut i: i64 = 0
    while i < 6 {
        let entry: fn(Job) -> i64 = travailleur
        threads.push(threading::spawn(entry, Job { port: port, id: i }))
        i += 1
    }
    let mut total: i64 = 0
    let mut joining = true
    while joining {
        match threads.pop() {
            Some(thread) => { total += thread.join() },
            None => { joining = false },
        }
    }
    check(failures, total == 6 * 21, "6 connexions wss simultanées x 21 échanges justes")
    let served: i64 = running.stop()
}

// Serveur écrit à la main : `TlsAcceptor` + `http::read_request` sur un
// `TlsStream` + `websocket::accept(TlsStream, …)`.
fn test_accept_sur_flux_tls(failures: &mut i64) {
    let acceptor: TlsAcceptor = TlsAcceptor::new("nova_https_cert1.pem", "nova_https_key1.pem").unwrap()
    let listener: TcpListener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let address = listener.local_addr().unwrap()
    let port: u16 = address.port
    let shared = threading::Shared::new(Manual { acceptor: acceptor, listener: listener })
    let entry: fn(ManualJob) -> i64 = manual_server
    let thread = threading::spawn(entry, ManualJob { shared: shared.clone() })
    let url: string = wss(port, "/direct")
    match open(&url, "nova_https_cert1.pem") {
        Some(socket) => {
            let mut ws: WebSocket = socket
            check(failures, text_is(ws.receive(), "direct:tls"), "accept sur un TlsStream : accueil")
            let sent = ws.send_text("a")
            check(failures, text_is(ws.receive(), "direct:a"), "accept sur un TlsStream : écho")
        },
        None => { check(failures, false, "connexion au serveur manuel") },
    }
    let handled: i64 = thread.join()
    check(failures, handled == 1, "le serveur manuel a servi une connexion")
}

struct Manual {
    acceptor: TlsAcceptor,
    listener: TcpListener,
}

struct ManualJob {
    shared: threading::Shared<Manual>,
}

fn manual_server(job: ManualJob) -> i64 {
    let manual: &Manual = job.shared.get()
    match manual.listener.accept() {
        Ok(stream) => {
            match manual.acceptor.accept(stream) {
                Ok(secured) => {
                    let mut flux: TlsStream = secured
                    match http::read_request(&mut flux, 65536) {
                        Ok(Some(request)) => {
                            match websocket::accept(flux, &request) {
                                Ok(socket) => {
                                    let mut ws: WebSocket = socket
                                    let label: string = if_secure(ws.is_secure())
                                    let sent = ws.send_text(&label)
                                    match ws.receive() {
                                        Ok(Message::Text(t)) => {
                                            let reply: string = joined("direct:", &t)
                                            let sent2 = ws.send_text(&reply)
                                        },
                                        Ok(other) => {},
                                        Err(e) => {},
                                    }
                                    let wait = ws.receive()
                                },
                                Err(e) => {},
                            }
                        },
                        Ok(None) => {},
                        Err(e) => {},
                    }
                },
                Err(e) => {},
            }
        },
        Err(e) => {},
    }
    return 1
}

fn if_secure(secure: bool) -> string {
    if secure {
        return String.from("direct:tls")
    }
    return String.from("direct:clair")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    setup_certs()
    test_aller_retour(&mut failures)
    test_verification(&mut failures)
    test_protocoles_croises(&mut failures)
    test_clients_hostiles(&mut failures)
    test_concurrence(&mut failures)
    test_accept_sur_flux_tls(&mut failures)
    cleanup_certs()
    return finish(failures)
}
"####;

const PYTHON: &str = r####"
// Interopérabilité HTTPS/WSS avec des pairs externes : un serveur HTTPS Python
// (`http.server` + `ssl`) pour le client NOVA ; des clients Python (`http.client`,
// `urllib`, `ssl`) et `curl` pour le serveur NOVA ; WSS Python dans les deux
// sens. Les scripts sont écrits dans le répertoire courant. Si `python3` ou
// `curl` manque, la partie correspondante est ignorée.
use std::collections::vec::Vec;
use std::filesystem;
use std::http;
use std::http::Client;
use std::http::Request;
use std::http::Response;
use std::http::Running;
use std::http::Server;
use std::http::conn::Conn;
use std::process::Command;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::tls::TlsConfig;
use std::websocket;
use std::websocket::Message;
use std::websocket::WebSocket;

// ----- certificats de test (générés avec `openssl req -x509`) -----

fn pem_cert1() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBejCCASCgAwIBAgIUeUeJDJKMyBYysQ3D55q8HZp0Eo8wCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIzMDA5MzM1NFoYDzIxMjYxMjA2\nMDkzMzU0WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\nPQMBBwNCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1MplHz8/Lsm97k0zG637MRD7YX\nfyy0kXQD40KGwHFA4zQWXITARYz2xGizo04wTDAdBgNVHQ4EFgQUxFowz1Sduy6w\n5jEw4jNrgl8oyKMwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREEEzARgglsb2NhbGhv\nc3SHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIgHcqEt6ox5+HoyR5WGV3OpMaBGUhq\ni6xyKHJzzVEB4DACIQDgNqHW1oXQIrAQdyQmctS/8dTVZkT16rt5SQPs9efmsA==\n-----END CERTIFICATE-----\n")
}

fn pem_key1() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgtNHLF4Vp41ZSH26/\nm/DDvPnACMiyfCXpetGxiIQ0ct+hRANCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1M\nplHz8/Lsm97k0zG637MRD7YXfyy0kXQD40KGwHFA4zQWXITARYz2xGiz\n-----END PRIVATE KEY-----\n")
}

fn pem_cert2() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBgTCCASagAwIBAgIUWelv5072hDEvZvDB8G39p3TjxTowCgYIKoZIzj0EAwIw\nGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTAgFw0yNjEyMzAwOTMzNTRaGA8yMTI2\nMTIwNjA5MzM1NFowGDEWMBQGA1UEAwwNYXV0cmUuZXhhbXBsZTBZMBMGByqGSM49\nAgEGCCqGSM49AwEHA0IABGariiiekhnRlEZGyocw4gooZ5kBeXN3SPRJr1rn2ed3\nmyljBM6Uu+kXyKtjqy88rZznnaWXv964PeqFc+a3ScijTDBKMB0GA1UdDgQWBBQM\nYltlwCU0Pp0otB7UDvi9WadLiTAPBgNVHRMBAf8EBTADAQH/MBgGA1UdEQQRMA+C\nDWF1dHJlLmV4YW1wbGUwCgYIKoZIzj0EAwIDSQAwRgIhAL5LYYC1NMMNwDssabPd\nhuQJUC46c7F5lFyxduROlcA2AiEAlGmXDgd2wdA2Dj2mCd2zUmsJB2DaVhcXPT+5\nmIXsTy8=\n-----END CERTIFICATE-----\n")
}

fn pem_key2() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgHVFW/RLoIyUEVh6v\neRkd0NTqFh4NKUk8FXH6p6bC6KChRANCAARmq4oonpIZ0ZRGRsqHMOIKKGeZAXlz\nd0j0Sa9a59nnd5spYwTOlLvpF8irY6svPK2c552ll7/euD3qhXPmt0nI\n-----END PRIVATE KEY-----\n")
}

fn pem_cert3() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBdzCCAR6gAwIBAgIUSFnQ+EjtHMPlfkxn8kXL+j9WCgkwCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTIwMDEwMTAwMDAwMFoXDTIwMDEwMjAw\nMDAwMFowFDESMBAGA1UEAwwJbG9jYWxob3N0MFkwEwYHKoZIzj0CAQYIKoZIzj0D\nAQcDQgAE3lulHgiizFOuLbUFxYpJsjs5chHbX69f+ubVzjz353T/51MBhzUEzIuB\nkksB3TwhT5WjP8p9firbDznjvI/isKNOMEwwHQYDVR0OBBYEFKVZnmvCIW1AzjN7\nNH3gi8Je3UuuMA8GA1UdEwEB/wQFMAMBAf8wGgYDVR0RBBMwEYIJbG9jYWxob3N0\nhwR/AAABMAoGCCqGSM49BAMCA0cAMEQCIBjzE+9UMJHgE2KJQKJMB5FFnGfMz9ou\nPhAhaRpTFrxQAiBhWNF4Ol7+HTjWVfkkTkM8ONLZ2beOmeiODOAg75hM2w==\n-----END CERTIFICATE-----\n")
}

fn pem_key3() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg1jKam1lSEQ3hzkaJ\nyotM7ZcZ/bWvVLviOoWiyuabiA+hRANCAATeW6UeCKLMU64ttQXFikmyOzlyEdtf\nr1/65tXOPPfndP/nUwGHNQTMi4GSSwHdPCFPlaM/yn1+KtsPOeO8j+Kw\n-----END PRIVATE KEY-----\n")
}



fn write_file(path: &str, content: &str) {
    match filesystem::write(path, content) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
}

// Écrit les certificats de test dans le répertoire courant :
// 1 = localhost/127.0.0.1 valide, 2 = autre.example, 3 = localhost expiré.
fn setup_certs() {
    let c1: string = pem_cert1()
    let k1: string = pem_key1()
    let c2: string = pem_cert2()
    let k2: string = pem_key2()
    let c3: string = pem_cert3()
    let k3: string = pem_key3()
    write_file("nova_https_cert1.pem", &c1)
    write_file("nova_https_key1.pem", &k1)
    write_file("nova_https_cert2.pem", &c2)
    write_file("nova_https_key2.pem", &k2)
    write_file("nova_https_cert3.pem", &c3)
    write_file("nova_https_key3.pem", &k3)
}

fn cleanup_certs() {
    let a = filesystem::remove_file("nova_https_cert1.pem")
    let b = filesystem::remove_file("nova_https_key1.pem")
    let c = filesystem::remove_file("nova_https_cert2.pem")
    let d = filesystem::remove_file("nova_https_key2.pem")
    let e = filesystem::remove_file("nova_https_cert3.pem")
    let f = filesystem::remove_file("nova_https_key3.pem")
}

fn url_for(scheme: &str, host: &str, port: u16, path: &str) -> string {
    let mut b = StringBuilder::new()
    let number: string = text::from_i64(port as i64)
    b.push_str(scheme)
    b.push_str("://")
    b.push_str(host)
    b.push_str(":")
    b.push_str(&number)
    b.push_str(path)
    return b.to_string()
}


fn py_https_server() -> string {
    return String.from("import ssl, sys, os, gzip, zlib, signal, threading\nfrom http.server import ThreadingHTTPServer, BaseHTTPRequestHandler\nsignal.alarm(100)\ncert, key, portfile, pidfile = sys.argv[1:5]\n\nclass H(BaseHTTPRequestHandler):\n    protocol_version = 'HTTP/1.1'\n    def setup(self):\n        super().setup()\n        self.nreq = 0\n    def log_message(self, *a):\n        pass\n    def reply(self, status, body, headers=()):\n        self.send_response(status)\n        for k, v in headers:\n            self.send_header(k, v)\n        self.send_header('Content-Length', str(len(body)))\n        self.end_headers()\n        if self.command != 'HEAD':\n            self.wfile.write(body)\n    def do_GET(self):\n        self.nreq += 1\n        p = self.path\n        if p == '/hello':\n            self.reply(200, b'bonjour python', [('Content-Type', 'text/plain')])\n        elif p == '/count':\n            self.reply(200, str(self.nreq).encode())\n        elif p == '/alpn':\n            self.reply(200, str(self.connection.selected_alpn_protocol()).encode())\n        elif p == '/version':\n            self.reply(200, self.connection.version().encode())\n        elif p == '/gz':\n            raw = b'abcdefghij' * 10000\n            if 'gzip' in (self.headers.get('Accept-Encoding') or ''):\n                self.reply(200, gzip.compress(raw), [('Content-Encoding', 'gzip')])\n            else:\n                self.reply(200, raw)\n        elif p == '/deflate':\n            raw = b'0123456789' * 5000\n            self.reply(200, zlib.compress(raw), [('Content-Encoding', 'deflate')])\n        elif p == '/bomb':\n            raw = b'\\0' * (64 * 1024 * 1024)\n            self.reply(200, gzip.compress(raw, 9), [('Content-Encoding', 'gzip')])\n        elif p == '/chunked':\n            self.send_response(200)\n            self.send_header('Transfer-Encoding', 'chunked')\n            self.end_headers()\n            for part in (b'un', b'deux', b'trois' * 5000):\n                self.wfile.write(('%x\\r\\n' % len(part)).encode() + part + b'\\r\\n')\n            self.wfile.write(b'0\\r\\n\\r\\n')\n        elif p == '/redirect':\n            self.reply(302, b'', [('Location', '/hello')])\n        elif p == '/redirect-http':\n            self.reply(302, b'', [('Location', 'http://127.0.0.1:1/x')])\n        elif p == '/cookie':\n            self.reply(200, b'ok', [('Set-Cookie', 'sid=abc; Secure; HttpOnly; Path=/'), ('Set-Cookie', 'k=v; Path=/')])\n        elif p == '/whoami':\n            self.reply(200, (self.headers.get('Cookie') or '(aucun)').encode())\n        elif p == '/host':\n            self.reply(200, (self.headers.get('Host') or '').encode())\n        else:\n            self.reply(404, b'introuvable')\n    do_HEAD = do_GET\n    def do_POST(self):\n        self.nreq += 1\n        n = int(self.headers.get('Content-Length') or 0)\n        data = self.rfile.read(n)\n        self.reply(200, data, [('X-Len', str(n)), ('Content-Type', self.headers.get('Content-Type') or '')])\n\nhttpd = ThreadingHTTPServer(('127.0.0.1', 0), H)\nhttpd.daemon_threads = True\nctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)\nctx.load_cert_chain(cert, key)\nctx.set_alpn_protocols(['h2', 'http/1.1'])\nhttpd.socket = ctx.wrap_socket(httpd.socket, server_side=True)\nopen(pidfile, 'w').write(str(os.getpid()))\nopen(portfile + '.t', 'w').write(str(httpd.server_address[1]))\nos.rename(portfile + '.t', portfile)\nhttpd.serve_forever()\n")
}

fn py_https_client() -> string {
    return String.from("import ssl, sys, http.client, urllib.request, json, socket\nport, cafile, mode = int(sys.argv[1]), sys.argv[2], sys.argv[3]\nctx = ssl.create_default_context(cafile=cafile)\nctx.set_alpn_protocols(['h2', 'http/1.1'])\n\ndef conn(host='localhost'):\n    return http.client.HTTPSConnection(host, port, context=ctx, timeout=20)\n\nout = []\nif mode == 'get':\n    c = conn()\n    c.request('GET', '/hello')\n    r = c.getresponse()\n    out.append('%d %s %s' % (r.status, r.read().decode(), r.getheader('Server') is not None))\n    # même connexion : keep-alive\n    c.request('GET', '/hello')\n    r = c.getresponse()\n    out.append('%d %s' % (r.status, r.read().decode()))\n    out.append('%s %s' % (c.sock.selected_alpn_protocol(), c.sock.version()))\n    c.close()\nelif mode == 'post':\n    c = conn('127.0.0.1')\n    body = ('donnees é€ ' * 2000).encode()\n    c.request('POST', '/echo', body=body, headers={'Content-Type': 'text/plain'})\n    r = c.getresponse()\n    data = r.read()\n    out.append('%d %s %s' % (r.status, data == body, len(data)))\n    c.request('POST', '/echo', body=b'', headers={'Content-Type': 'text/plain'})\n    r = c.getresponse()\n    out.append('%d %d' % (r.status, len(r.read())))\n    c.close()\nelif mode == 'form':\n    c = conn()\n    c.request('POST', '/form', body=b'a=1&b=2%203', headers={'Content-Type': 'application/x-www-form-urlencoded'})\n    r = c.getresponse()\n    out.append('%d %s' % (r.status, r.read().decode()))\n    c.close()\nelif mode == 'urllib':\n    r = urllib.request.urlopen('https://localhost:%d/hello' % port, context=ctx, timeout=20)\n    out.append('%d %s' % (r.status, r.read().decode()))\n    r = urllib.request.urlopen('https://127.0.0.1:%d/hello' % port, context=ctx, timeout=20)\n    out.append('%d' % r.status)\nelif mode == 'untrusted':\n    c2 = ssl.create_default_context()\n    try:\n        http.client.HTTPSConnection('localhost', port, context=c2, timeout=20).request('GET', '/hello')\n        out.append('connected')\n    except ssl.SSLCertVerificationError:\n        out.append('verify-failed')\nelif mode == 'wrongname':\n    try:\n        sk = socket.create_connection(('127.0.0.1', port), timeout=20)\n        ctx.wrap_socket(sk, server_hostname='autre.example')\n        out.append('connected')\n    except ssl.SSLCertVerificationError:\n        out.append('verify-failed')\nelif mode == 'tls12':\n    c2 = ssl.create_default_context(cafile=cafile)\n    c2.maximum_version = ssl.TLSVersion.TLSv1_2\n    c = http.client.HTTPSConnection('localhost', port, context=c2, timeout=20)\n    c.request('GET', '/hello')\n    r = c.getresponse()\n    out.append('%d %s %s' % (r.status, r.read().decode(), c.sock.version()))\n    c.close()\nelif mode == 'pipeline':\n    s = socket.create_connection(('127.0.0.1', port), timeout=20)\n    t = ctx.wrap_socket(s, server_hostname='localhost')\n    t.sendall(b'GET /hello HTTP/1.1\\r\\nHost: x\\r\\n\\r\\nGET /hello HTTP/1.1\\r\\nHost: x\\r\\nConnection: close\\r\\n\\r\\n')\n    data = b''\n    while True:\n        d = t.recv(4096)\n        if not d:\n            break\n        data += d\n    out.append('%d' % data.count(b'HTTP/1.1 200 OK'))\nelif mode == 'chunked_upload':\n    s = socket.create_connection(('127.0.0.1', port), timeout=20)\n    t = ctx.wrap_socket(s, server_hostname='localhost')\n    t.sendall(b'POST /echo HTTP/1.1\\r\\nHost: x\\r\\nTransfer-Encoding: chunked\\r\\nConnection: close\\r\\n\\r\\n5\\r\\nhello\\r\\n6\\r\\n monde\\r\\n0\\r\\n\\r\\n')\n    data = b''\n    while True:\n        d = t.recv(4096)\n        if not d:\n            break\n        data += d\n    out.append(data.split(b'\\r\\n')[0].decode() + ' ' + str(data.endswith(b'hello monde')))\nprint('\\n'.join(out))\n")
}

fn py_wss_server() -> string {
    return String.from("import ssl, socket, sys, os, hashlib, base64, struct, signal, threading\nsignal.alarm(100)\ncert, key, portfile, pidfile = sys.argv[1:5]\nGUID = b'258EAFA5-E914-47DA-95CA-C5AB0DC85B11'\nctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)\nctx.load_cert_chain(cert, key)\ns = socket.socket()\ns.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)\ns.bind(('127.0.0.1', 0))\ns.listen(8)\nopen(pidfile, 'w').write(str(os.getpid()))\nopen(portfile + '.t', 'w').write(str(s.getsockname()[1]))\nos.rename(portfile + '.t', portfile)\n\ndef recvn(t, n):\n    d = b''\n    while len(d) < n:\n        c = t.recv(n - len(d))\n        if not c:\n            raise EOFError()\n        d += c\n    return d\n\ndef serve(c):\n    try:\n        t = ctx.wrap_socket(c, server_side=True)\n        head = b''\n        while b'\\r\\n\\r\\n' not in head:\n            d = t.recv(4096)\n            if not d:\n                return\n            head += d\n        lines = head.decode().split('\\r\\n')\n        hd = {l.split(':', 1)[0].lower(): l.split(':', 1)[1].strip() for l in lines[1:] if ':' in l}\n        acc = base64.b64encode(hashlib.sha1(hd['sec-websocket-key'].encode() + GUID).digest())\n        t.sendall(b'HTTP/1.1 101 Switching Protocols\\r\\nUpgrade: websocket\\r\\nConnection: Upgrade\\r\\nSec-WebSocket-Accept: ' + acc + b'\\r\\n\\r\\n')\n        while True:\n            b0, b1 = recvn(t, 2)\n            ln = b1 & 0x7f\n            if ln == 126:\n                ln = struct.unpack('>H', recvn(t, 2))[0]\n            elif ln == 127:\n                ln = struct.unpack('>Q', recvn(t, 8))[0]\n            mask = recvn(t, 4) if b1 & 0x80 else b'\\0\\0\\0\\0'\n            data = bytearray(recvn(t, ln))\n            for i in range(len(data)):\n                data[i] ^= mask[i % 4]\n            op = b0 & 0x0f\n            if op == 8:\n                t.sendall(bytes([0x88, len(data)]) + bytes(data))\n                break\n            if op in (1, 2):\n                resp = bytes(data)\n                hdr = bytes([0x80 | op])\n                if len(resp) < 126:\n                    hdr += bytes([len(resp)])\n                elif len(resp) < 65536:\n                    hdr += bytes([126]) + struct.pack('>H', len(resp))\n                else:\n                    hdr += bytes([127]) + struct.pack('>Q', len(resp))\n                t.sendall(hdr + resp)\n            elif op == 9:\n                t.sendall(bytes([0x8a, len(data)]) + bytes(data))\n        t.close()\n    except Exception as e:\n        print('erreur serveur python:', repr(e), file=sys.stderr)\n\nwhile True:\n    c, _ = s.accept()\n    threading.Thread(target=serve, args=(c,), daemon=True).start()\n")
}

fn py_wss_client() -> string {
    return String.from("import ssl, socket, sys, os, hashlib, base64, struct\nport, cafile, mode = int(sys.argv[1]), sys.argv[2], sys.argv[3]\nGUID = b'258EAFA5-E914-47DA-95CA-C5AB0DC85B11'\nctx = ssl.create_default_context(cafile=cafile)\n\ndef recvn(t, n):\n    d = b''\n    while len(d) < n:\n        c = t.recv(n - len(d))\n        if not c:\n            raise EOFError()\n        d += c\n    return d\n\ndef frame(op, payload):\n    key = os.urandom(4)\n    hdr = bytes([0x80 | op])\n    n = len(payload)\n    if n < 126:\n        hdr += bytes([0x80 | n])\n    elif n < 65536:\n        hdr += bytes([0x80 | 126]) + struct.pack('>H', n)\n    else:\n        hdr += bytes([0x80 | 127]) + struct.pack('>Q', n)\n    return hdr + key + bytes(b ^ key[i % 4] for i, b in enumerate(payload))\n\ndef read_frame(t):\n    b0, b1 = recvn(t, 2)\n    ln = b1 & 0x7f\n    if ln == 126:\n        ln = struct.unpack('>H', recvn(t, 2))[0]\n    elif ln == 127:\n        ln = struct.unpack('>Q', recvn(t, 8))[0]\n    return b0 & 0x0f, recvn(t, ln)\n\ns = socket.create_connection(('127.0.0.1', port), timeout=20)\nt = ctx.wrap_socket(s, server_hostname='localhost')\nkey = base64.b64encode(os.urandom(16))\nt.sendall(b'GET /chat/py HTTP/1.1\\r\\nHost: localhost\\r\\nUpgrade: websocket\\r\\nConnection: Upgrade\\r\\nSec-WebSocket-Version: 13\\r\\nSec-WebSocket-Key: ' + key + b'\\r\\n\\r\\n')\nhead = b''\nwhile b'\\r\\n\\r\\n' not in head:\n    head += t.recv(4096)\nstatus = head.split(b'\\r\\n')[0].decode()\nacc = base64.b64encode(hashlib.sha1(key + GUID).digest()).decode()\nprint(status, acc in head.decode())\nop, data = read_frame(t)\nprint('accueil', op, data.decode())\nt.sendall(frame(1, 'héllo €'.encode()))\nop, data = read_frame(t)\nprint('echo', op, data.decode())\nbig = bytes(range(256)) * 400\nt.sendall(frame(2, big))\nop, data = read_frame(t)\nprint('binaire', op, data == big)\nt.sendall(frame(9, b'ping'))\nop, data = read_frame(t)\nprint('pong', op, data)\nt.sendall(frame(8, struct.pack('>H', 1000)))\nop, data = read_frame(t)\nprint('close', op, struct.unpack('>H', data[:2])[0])\n")
}


fn shell(script: &str) -> i32 {
    let mut command = Command::new("sh")
    command.arg("-c")
    command.arg(script)
    match command.status() {
        Ok(code) => { return code },
        Err(e) => { return -1 },
    }
    return -1
}

// Sortie standard (rognée) d'un script `sh`.
fn shell_out(script: &str) -> string {
    let mut command = Command::new("sh")
    command.arg("-c")
    command.arg(script)
    match command.output() {
        Ok(output) => { return text::trim(&output.stdout) },
        Err(e) => { return String.from("sh absent") },
    }
    return String.from("")
}

fn wait_port(path: &str) -> u16 {
    let mut tries: i32 = 0
    while tries < 200 {
        match filesystem::read_to_string(path) {
            Ok(content) => {
                match text::parse_i64(&content) {
                    Some(n) => { return try_as<u16>(n).unwrap_or(0) },
                    None => {},
                }
            },
            Err(e) => {},
        }
        threading::sleep_ms(50)
        tries += 1
    }
    return 0
}

fn has_tool(name: &str) -> bool {
    let mut line = StringBuilder::from("command -v ")
    line.push_str(name)
    line.push_str(" > /dev/null 2>&1")
    let script: string = line.to_string()
    return shell(&script) == 0
}

// Lance un serveur Python (`script` : fichier .py déjà écrit) ; rend son port.
fn start_python(script: &str) -> u16 {
    let cleaned = shell("rm -f nova_py.port nova_py.port.t nova_py.pid")
    let mut line = StringBuilder::from("python3 -I ")
    line.push_str(script)
    line.push_str(" nova_https_cert1.pem nova_https_key1.pem nova_py.port nova_py.pid > nova_py.log 2>&1 &")
    let command: string = line.to_string()
    let started = shell(&command)
    return wait_port("nova_py.port")
}

fn stop_python() {
    let killed = shell("kill $(cat nova_py.pid) 2>/dev/null; rm -f nova_py.port nova_py.pid nova_py.log")
}

// ----- le serveur NOVA interrogé par les clients externes -----

struct Etat {
    accueil: string,
}

fn hello(etat: &Etat, request: &Request) -> Response {
    return Response::text(200, "bonjour tls")
}

fn echo(etat: &Etat, request: &Request) -> Response {
    let mut response = Response::text(200, &request.body)
    let size: string = text::from_i64(try_as<i64>(mem.str_len(&request.body)).unwrap())
    response.set_header("X-Len", &size)
    return response
}

fn formulaire(etat: &Etat, request: &Request) -> Response {
    let a: string = request.form_get("a").unwrap_or(String.from("?"))
    let b: string = request.form_get("b").unwrap_or(String.from("?"))
    let mut out = StringBuilder::new()
    out.push_str(&a)
    out.push_str("|")
    out.push_str(&b)
    let t: string = out.to_string()
    return Response::text(200, &t)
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

fn start_nova() -> Running {
    let mut server: Server<Etat> = Server::new(Etat { accueil: String.from("") })
    server.get("/hello", hello)
    server.post("/echo", echo)
    server.post("/form", formulaire)
    server.upgrade_conn("/chat/:room", salon)
    match server.listen_tls("127.0.0.1", 0, 6, "nova_https_cert1.pem", "nova_https_key1.pem") {
        Ok(running) => { return running },
        Err(e) => { panic("serveur TLS non démarré") },
    }
    panic("inatteignable")
}

// ----- le client NOVA face au serveur Python -----

fn trusting() -> Client {
    let mut client = Client::new()
    client.set_tls_ca_file("nova_https_cert1.pem")
    client.set_timeout(20000)
    return client
}

fn body_of(client: &mut Client, url: &str) -> string {
    match client.get(url) {
        Ok(r) => { return String.from(&r.body) },
        Err(e) => {
            let mut b = StringBuilder::from("ERR:")
            let why: string = e.message()
            b.push_str(&why)
            return b.to_string()
        },
    }
    return String.from("")
}

fn test_client_nova(failures: &mut i64) {
    let srv: string = py_https_server()
    write_file("nova_py_https_srv.py", &srv)
    let port: u16 = start_python("nova_py_https_srv.py")
    check(failures, port != 0, "serveur HTTPS Python démarré")
    if port == 0 {
        return
    }
    let mut client = trusting()
    let hello: string = url_for("https", "localhost", port, "/hello")
    check(failures, body_of(&mut client, &hello) == "bonjour python", "GET https://localhost vers Python")
    let count: string = url_for("https", "localhost", port, "/count")
    let c1: string = body_of(&mut client, &count)
    let c2: string = body_of(&mut client, &count)
    check(failures, c2 == "3" || c2 == "4", "persistance : le serveur Python compte les requêtes d'une même connexion")
    check(failures, client.connections_opened() == 1 && client.connections_reused() >= 2, "une seule connexion TLS vers Python")
    let alpn: string = url_for("https", "127.0.0.1", port, "/alpn")
    check(failures, body_of(&mut client, &alpn) == "http/1.1", "ALPN négocié : http/1.1 (Python préfère h2, le client n'offre que http/1.1)")
    let version: string = url_for("https", "127.0.0.1", port, "/version")
    check(failures, body_of(&mut client, &version) == "TLSv1.3", "TLS 1.3 négocié")
    // Host
    let host: string = url_for("https", "127.0.0.1", port, "/host")
    let expected_host: string = url_for("", "127.0.0.1", port, "")
    check(failures, body_of(&mut client, &host) == text::substring(&expected_host, 3, mem.str_len(&expected_host)), "en-tête Host avec le port")
    // chunked
    let chunked: string = url_for("https", "127.0.0.1", port, "/chunked")
    match client.get(&chunked) {
        Ok(r) => {
            let mut expected = StringBuilder::from("undeux")
            let mut i: i64 = 0
            while i < 5000 {
                expected.push_str("trois")
                i += 1
            }
            let wanted: string = expected.to_string()
            check(failures, r.status == 200 && r.body == wanted, "réponse chunked sur TLS")
        },
        Err(e) => { check(failures, false, "réponse chunked sur TLS") },
    }
    // POST de 1 Mo et POST vide
    let echo_url: string = url_for("https", "127.0.0.1", port, "/echo")
    let mut big = StringBuilder::with_capacity(1000000)
    let mut j: i64 = 0
    while j < 100000 {
        big.push_str("0123456789")
        j += 1
    }
    let body: string = big.to_string()
    match client.post(&echo_url, "application/octet-stream", &body) {
        Ok(r) => { check(failures, r.status == 200 && r.body == body && r.header("X-Len").unwrap_or(String.from("")) == "1000000", "POST de 1 Mo vers Python") },
        Err(e) => { check(failures, false, "POST de 1 Mo vers Python") },
    }
    match client.post(&echo_url, "text/plain", "") {
        Ok(r) => { check(failures, r.status == 200 && mem.str_len(&r.body) == 0, "POST vide vers Python") },
        Err(e) => { check(failures, false, "POST vide vers Python") },
    }
    // redirections
    let redirect: string = url_for("https", "127.0.0.1", port, "/redirect")
    check(failures, body_of(&mut client, &redirect) == "bonjour python", "redirection relative suivie sur TLS")
    let downgrade: string = url_for("https", "127.0.0.1", port, "/redirect-http")
    match client.get(&downgrade) {
        Ok(r) => { check(failures, false, "https -> http doit être refusé") },
        Err(e) => { check(failures, http::tls_error_kind(&e) == 10, "redirection https -> http (serveur Python) refusée") },
    }
    // HEAD
    let head_url: string = url_for("https", "127.0.0.1", port, "/hello")
    match client.head(&head_url) {
        Ok(r) => { check(failures, r.status == 200 && mem.str_len(&r.body) == 0 && r.header("Content-Length").unwrap_or(String.from("")) == "14", "HEAD sur TLS") },
        Err(e) => { check(failures, false, "HEAD sur TLS") },
    }
    // cookies Secure
    let mut jar_client = trusting()
    jar_client.enable_cookies()
    let cookie_url: string = url_for("https", "127.0.0.1", port, "/cookie")
    let set = body_of(&mut jar_client, &cookie_url)
    let whoami: string = url_for("https", "127.0.0.1", port, "/whoami")
    check(failures, body_of(&mut jar_client, &whoami) == "sid=abc; k=v", "cookies (dont Secure) renvoyés à Python en https")
    // compression
    let mut gz_client = trusting()
    let gz_url: string = url_for("https", "127.0.0.1", port, "/gz")
    match gz_client.get(&gz_url) {
        Ok(r) => { check(failures, mem.str_len(&r.body) == 100000 && r.header("Content-Encoding").is_none(), "sans accept_encoding : Python n'envoie pas de gzip") },
        Err(e) => { check(failures, false, "GET /gz sans option") },
    }
    gz_client.accept_encoding(true)
    match gz_client.get(&gz_url) {
        Ok(r) => { check(failures, mem.str_len(&r.body) == 100000 && text::starts_with(&r.body, "abcdefghij") && r.header("Content-Encoding").is_none(), "gzip de Python décompressé") },
        Err(e) => { check(failures, false, "gzip de Python") },
    }
    let deflate_url: string = url_for("https", "127.0.0.1", port, "/deflate")
    match gz_client.get(&deflate_url) {
        Ok(r) => { check(failures, mem.str_len(&r.body) == 50000 && text::starts_with(&r.body, "0123456789"), "deflate (zlib) de Python décompressé") },
        Err(e) => { check(failures, false, "deflate de Python") },
    }
    gz_client.set_max_body(1048576)
    let bomb_url: string = url_for("https", "127.0.0.1", port, "/bomb")
    match gz_client.get(&bomb_url) {
        Ok(r) => { check(failures, false, "bombe gzip de Python : doit être refusée") },
        Err(e) => {
            match e {
                TooLarge => { check(failures, true, "bombe gzip de 64 Mio (Python) refusée : TooLarge") },
                _ => { check(failures, false, "bombe gzip : TooLarge") },
            }
        },
    }
    check(failures, body_of(&mut gz_client, &hello) == "bonjour python", "le client reste sain après la bombe")
    // vérification : sans l'autorité de test, refus
    let mut strict = Client::new()
    match strict.get(&hello) {
        Ok(r) => { check(failures, false, "autorités du système seules : doit échouer") },
        Err(e) => { check(failures, http::is_certificate_error(&e), "certificat de Python non fiable sans autorité de test") },
    }
    stop_python()
}

// ----- clients externes face au serveur NOVA -----

fn python_client(port: u16, mode: &str) -> string {
    let mut command = Command::new("python3")
    command.arg("-I")
    command.arg("nova_py_https_cli.py")
    let port_text: string = text::from_i64(port as i64)
    command.arg(&port_text)
    command.arg("nova_https_cert1.pem")
    command.arg(mode)
    match command.output() {
        Ok(output) => {
            if output.code != 0 {
                print("  python a échoué :", output.stderr)
            }
            return text::trim(&output.stdout)
        },
        Err(e) => { return String.from("python3 absent") },
    }
    return String.from("")
}

fn curl(args: &str, url: &str) -> string {
    let mut line = StringBuilder::from("curl -s --max-time 20 ")
    line.push_str(args)
    line.push_str(" ")
    line.push_str(url)
    let script: string = line.to_string()
    return shell_out(&script)
}

fn test_clients_externes(failures: &mut i64) {
    let running = start_nova()
    let port: u16 = running.port()
    if has_tool("python3") {
        let cli: string = py_https_client()
        write_file("nova_py_https_cli.py", &cli)
        check(failures, python_client(port, "get") == "200 bonjour tls True\n200 bonjour tls\nhttp/1.1 TLSv1.3", "Python (http.client) : GET, keep-alive, ALPN http/1.1, TLS 1.3")
        let post: string = python_client(port, "post")
        check(failures, text::starts_with(&post, "200 True 28000\n200 0"), "Python : POST de 28 Ko puis POST vide")
        check(failures, python_client(port, "form") == "200 1|2 3", "Python : formulaire urlencoded")
        check(failures, python_client(port, "urllib") == "200 bonjour tls\n200", "Python (urllib) : localhost et 127.0.0.1")
        check(failures, python_client(port, "untrusted") == "verify-failed", "Python : certificat vérifié par défaut (échec sans autorité)")
        check(failures, python_client(port, "wrongname") == "verify-failed", "Python : nom différent du certificat refusé")
        check(failures, python_client(port, "tls12") == "200 bonjour tls TLSv1.2", "Python limité à TLS 1.2 : le serveur NOVA négocie 1.2")
        check(failures, python_client(port, "pipeline") == "2", "Python : deux requêtes pipelinées")
        check(failures, python_client(port, "chunked_upload") == "HTTP/1.1 200 OK True", "Python : corps envoyé en chunked")
    } else {
        check(failures, true, "python3 absent : clients Python ignorés")
    }
    if has_tool("curl") {
        let base: string = url_for("https", "localhost", port, "/hello")
        check(failures, curl("--cacert nova_https_cert1.pem", &base) == "bonjour tls", "curl --cacert : GET https://localhost")
        check(failures, curl("--cacert nova_https_cert1.pem --http1.1 -w '|%{http_version}|%{ssl_verify_result}'", &base) == "bonjour tls|1.1|0", "curl : HTTP/1.1, vérification réussie")
        check(failures, curl("--cacert nova_https_cert1.pem --http2", &base) == "bonjour tls", "curl --http2 : repli sur http/1.1 (ALPN)")
        // deux URL : la seconde réutilise la connexion
        let mut command_line = StringBuilder::from("curl -s --max-time 20 --cacert nova_https_cert1.pem -o /dev/null -o /dev/null -w '%{num_connects}' ")
        command_line.push_str(&base)
        command_line.push_str(" ")
        command_line.push_str(&base)
        let script: string = command_line.to_string()
        check(failures, shell_out(&script) == "10", "curl : la seconde requête réutilise la connexion TLS (num_connects 1 puis 0)")
        // POST
        let echo_url: string = url_for("https", "localhost", port, "/echo")
        check(failures, curl("--cacert nova_https_cert1.pem -d 'salut=toi'", &echo_url) == "salut=toi", "curl -d : POST https")
        // sans autorité de test : curl refuse (code 60)
        let mut refused = StringBuilder::from("curl -s --max-time 20 -o /dev/null ")
        refused.push_str(&base)
        refused.push_str("; echo $?")
        let refused_script: string = refused.to_string()
        check(failures, shell_out(&refused_script) == "60", "curl sans autorité de confiance : échec 60 (certificat)")
        // -k accepte
        check(failures, curl("-k", &base) == "bonjour tls", "curl -k : accepté sans vérification")
        // TLS 1.2 seulement
        check(failures, curl("--cacert nova_https_cert1.pem --tlsv1.2 --tls-max 1.2", &base) == "bonjour tls", "curl TLS 1.2")
    } else {
        check(failures, true, "curl absent : ignoré")
    }
    let served: i64 = running.stop()
}

// ----- WSS avec Python -----

fn test_wss_python(failures: &mut i64) {
    if !has_tool("python3") {
        check(failures, true, "python3 absent : WSS Python ignoré")
        return
    }
    // client Python -> serveur NOVA
    let running = start_nova()
    let cli: string = py_wss_client()
    write_file("nova_py_wss_cli.py", &cli)
    let mut command = Command::new("python3")
    command.arg("-I")
    command.arg("nova_py_wss_cli.py")
    let port_text: string = text::from_i64(running.port() as i64)
    command.arg(&port_text)
    command.arg("nova_https_cert1.pem")
    command.arg("x")
    match command.output() {
        Ok(output) => {
            if output.code != 0 {
                print("  python a échoué :", output.stderr)
            }
            let lines: string = text::trim(&output.stdout)
            check(failures, lines == "HTTP/1.1 101 Switching Protocols True\naccueil 1 bienvenue\necho 1 héllo €\nbinaire 2 True\npong 10 b'ping'\nclose 8 1000", "client WSS Python (handshake, texte, binaire 100 Ko, ping, close) vers NOVA")
        },
        Err(e) => { check(failures, false, "client WSS Python") },
    }
    let served: i64 = running.stop()

    // client NOVA -> serveur WSS Python
    let srv: string = py_wss_server()
    write_file("nova_py_wss_srv.py", &srv)
    let port: u16 = start_python("nova_py_wss_srv.py")
    check(failures, port != 0, "serveur WSS Python démarré")
    if port != 0 {
        let url: string = url_for("wss", "localhost", port, "/echo")
        let mut config = TlsConfig::new()
        config.ca_file = Some(String.from("nova_https_cert1.pem"))
        match websocket::connect_with(&url, &config) {
            Ok(socket) => {
                let mut ws: WebSocket = socket
                let sent = ws.send_text("héllo wss")
                match ws.receive() {
                    Ok(Message::Text(t)) => { check(failures, t == "héllo wss", "NOVA -> Python wss : écho texte") },
                    Ok(other) => { check(failures, false, "écho texte : message inattendu") },
                    Err(e) => { check(failures, false, "écho texte : erreur") },
                }
                let mut data: Vec<u8> = Vec::new()
                let mut i: usize = 0
                while i < 70000 {
                    data.push(try_as<u8>(i % 256).unwrap())
                    i += 1
                }
                let sent2 = ws.send_binary(&data)
                match ws.receive() {
                    Ok(Message::Binary(back)) => { check(failures, back.len() == 70000 && *back.get(69999) == try_as<u8>(69999 % 256).unwrap(), "NOVA -> Python wss : binaire de 70 Ko (trame sur 8 octets)") },
                    Ok(other) => { check(failures, false, "écho binaire : message inattendu") },
                    Err(e) => { check(failures, false, "écho binaire : erreur") },
                }
                let ping = ws.ping("p")
                let sent3 = ws.send_text("après le ping")
                match ws.receive() {
                    Ok(Message::Text(t)) => { check(failures, t == "après le ping", "NOVA -> Python wss : ping absorbé") },
                    Ok(other) => { check(failures, false, "après ping : message inattendu") },
                    Err(e) => { check(failures, false, "après ping : erreur") },
                }
                let closed = ws.close(1000, "")
                match ws.receive() {
                    Ok(Message::Close(code, reason)) => { check(failures, code == 1000, "NOVA -> Python wss : close acquitté") },
                    Ok(other) => { check(failures, false, "close : message inattendu") },
                    Err(e) => { check(failures, false, "close : erreur") },
                }
            },
            Err(e) => {
                print(e.message())
                check(failures, false, "connexion wss vers Python")
            },
        }
        // sans l'autorité de test : refusé
        match websocket::connect(&url) {
            Ok(ws) => { check(failures, false, "wss Python sans autorité : doit échouer") },
            Err(e) => { check(failures, true, "wss vers Python : certificat non fiable refusé") },
        }
    }
    stop_python()
}

fn cleanup_scripts() {
    let removed = shell("rm -f nova_py_https_srv.py nova_py_https_cli.py nova_py_wss_srv.py nova_py_wss_cli.py nova_py.log nova_py.port nova_py.pid")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    setup_certs()
    if has_tool("python3") {
        test_client_nova(&mut failures)
    } else {
        check(&mut failures, true, "python3 absent : serveur Python ignoré")
    }
    test_clients_externes(&mut failures)
    test_wss_python(&mut failures)
    cleanup_scripts()
    cleanup_certs()
    return finish(failures)
}
"####;

#[test]
fn client() {
    support::verifier_avec("https_client", CLIENT, &[], Duration::from_secs(600));
}

#[test]
fn flux() {
    support::verifier_avec("https_flux", FLUX, &[], Duration::from_secs(600));
}

#[test]
fn wss() {
    support::verifier_avec("https_wss", WSS, &[], Duration::from_secs(600));
}

#[test]
fn python() {
    support::verifier_avec("https_python", PYTHON, &[], Duration::from_secs(600));
}
