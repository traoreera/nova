//! `std::tls` (nova.md §23.43) : client et serveur TLS 1.2/1.3 sur boucle locale, vérification des certificats, échecs, gros transferts, interopérabilité avec Python et initialisation concurrente d'OpenSSL.

mod support;

const CLIENT_ET_SERVEUR_TLS: &str = r####"
// Tests de `std::tls` : client et serveur TLS 1.2/1.3 sur des sockets de
// boucle locale. Un certificat de test (EC P-256, CN=localhost, SAN
// DNS:localhost et IP:127.0.0.1, valable cent ans) est intégré ci-dessous ;
// les tests l'écrivent dans le répertoire courant. Les parties
// interopérabilité utilisent Python (`python3 -I`, module `ssl`) comme pair.
use std::collections::vec::Vec;
use std::compress;
use std::filesystem;
use std::networking::TcpListener;
use std::networking::TcpStream;
use std::process::Command;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::Shared;
use std::threading::Thread;
use std::tls;
use std::tls::TlsAcceptor;
use std::tls::TlsConfig;
use std::tls::TlsConnector;
use std::tls::TlsError;
use std::tls::TlsStream;
use std::tls::TlsVersion;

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


// ----- scripts Python (pairs d'interopérabilité) -----

fn py_server() -> string {
    return String.from("import ssl, socket, sys, os, zlib, signal\nsignal.alarm(50)\ncert, key, pf, mode, count = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5])\nctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)\nctx.load_cert_chain(cert, key)\nif mode == 'alpn':\n    ctx.set_alpn_protocols(['h2', 'http/1.1'])\ns = socket.socket()\ns.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)\ns.bind(('127.0.0.1', 0))\ns.listen(8)\nopen(pf + '.t', 'w').write(str(s.getsockname()[1]))\nos.rename(pf + '.t', pf)\npat = lambda n: bytes((i * 7 + i // 13) % 251 for i in range(n))\nfor _ in range(count):\n    c, _a = s.accept()\n    try:\n        t = ctx.wrap_socket(c, server_side=True)\n        f = t.makefile('rwb')\n        if mode == 'lines':\n            while True:\n                l = f.readline()\n                if not l:\n                    break\n                f.write(b'echo:' + l)\n                f.flush()\n        elif mode == 'alpn':\n            f.write(('alpn=%s version=%s\\n' % (t.selected_alpn_protocol(), t.version())).encode())\n            f.flush()\n            f.readline()\n        elif mode == 'big':\n            n = int(f.readline())\n            d = f.read(n)\n            f.write(('got %d %d\\n' % (len(d), zlib.crc32(d))).encode())\n            f.write(pat(n))\n            f.flush()\n            f.readline()\n        t.close()\n    except Exception as e:\n        print('erreur serveur python:', repr(e), file=sys.stderr)\n        c.close()\n")
}

fn py_client() -> string {
    return String.from("import ssl, socket, sys, zlib\nport, ca, mode = int(sys.argv[1]), sys.argv[2], sys.argv[3]\npat = lambda n: bytes((i * 7 + i // 13) % 251 for i in range(n))\ndef conn(ctx, host='127.0.0.1'):\n    s = socket.create_connection(('127.0.0.1', port), timeout=20)\n    return ctx.wrap_socket(s, server_hostname=host)\nif mode == 'untrusted':\n    ctx = ssl.create_default_context()\n    try:\n        conn(ctx)\n        print('connected')\n    except ssl.SSLCertVerificationError:\n        print('verify-failed')\nelif mode == 'old':\n    ctx = ssl.create_default_context(cafile=ca)\n    ctx.maximum_version = ssl.TLSVersion.TLSv1_2\n    try:\n        conn(ctx)\n        print('connected')\n    except ssl.SSLError:\n        print('handshake-failed')\nelif mode == 'plain':\n    s = socket.create_connection(('127.0.0.1', port), timeout=10)\n    s.sendall(b'GET / HTTP/1.1\\r\\nHost: x\\r\\n\\r\\n')\n    try:\n        d = s.recv(100)\n    except Exception:\n        d = b''\n    print('plain-done')\nelse:\n    ctx = ssl.create_default_context(cafile=ca)\n    if mode == 'tls12':\n        ctx.maximum_version = ssl.TLSVersion.TLSv1_2\n    if mode == 'alpn':\n        ctx.set_alpn_protocols(['h2', 'http/1.1'])\n    t = conn(ctx, 'localhost' if mode == 'name' else '127.0.0.1')\n    f = t.makefile('rwb')\n    if mode in ('get', 'tls12', 'name'):\n        f.write(b'ping\\n')\n        f.flush()\n        print(f.readline().decode().strip(), t.version(), t.selected_alpn_protocol())\n    elif mode == 'alpn':\n        print(f.readline().decode().strip(), t.selected_alpn_protocol())\n    elif mode == 'big':\n        n = 5 * 1024 * 1024\n        f.write(('%d\\n' % n).encode())\n        f.write(pat(n))\n        f.flush()\n        head = f.readline().decode().strip()\n        back = f.read(n)\n        print('big', head, zlib.crc32(back) == zlib.crc32(pat(n)))\n    t.close()\n")
}


// ----- aides -----

fn write_file(path: &str, content: &str) {
    match filesystem::write(path, content) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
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

// Motif de `count` octets, identique à celui des scripts Python.
fn pattern(count: usize) -> string {
    let mut out: Vec<u8> = Vec::with_capacity(count)
    let mut i: u64 = 0
    let total: u64 = try_as<u64>(count).unwrap()
    while i < total {
        out.push(try_as<u8>((i * 7 + i / 13) % 251).unwrap())
        i += 1
    }
    return text::from_bytes(&out)
}

fn crc_of(data: &str) -> i64 {
    let bytes = text::to_bytes(data)
    return try_as<i64>(compress::crc32(&bytes)).unwrap()
}

// Numéro de la variante d'une erreur TLS.
fn kind(e: &TlsError) -> i64 {
    match e {
        Io(_) => { return 1 },
        Handshake(_) => { return 2 },
        Certificate(_) => { return 3 },
        Config(_) => { return 4 },
        Protocol(_) => { return 5 },
        Closed => { return 6 },
        PendingData => { return 7 },
        LineTooLong => { return 8 },
        TooLarge => { return 9 },
    }
}

// Numéro de variante d'un résultat de connexion (0 : succès).
fn dial_kind(r: &Result<TlsStream, TlsError>) -> i64 {
    match r {
        Ok(_) => { return 0 },
        Err(e) => { return kind(e) },
    }
}

// Vrai si `r` est une ligne égale à `want`.
fn line_is(r: Result<Option<string>, TlsError>, want: &str) -> bool {
    match r {
        Ok(line) => {
            match line {
                Some(content) => { return content == want },
                None => { return false },
            }
        },
        Err(e) => { return false },
    }
    return false
}

// Vrai si `r` est une fin de flux propre.
fn line_end(r: Result<Option<string>, TlsError>) -> bool {
    match r {
        Ok(line) => { return line.is_none() },
        Err(e) => { return false },
    }
    return false
}

// Numéro d'erreur d'un résultat de lecture de ligne (0 : succès).
fn line_kind(r: Result<Option<string>, TlsError>) -> i64 {
    match r {
        Ok(line) => { return 0 },
        Err(e) => { return kind(&e) },
    }
    return 0
}

// Numéro d'erreur d'une connexion à `port` avec `config` (0 : succès).
fn dial_code(port: u16, config: &TlsConfig) -> i64 {
    let r = tls::connect("127.0.0.1", port, config)
    return dial_kind(&r)
}

fn config_for(ca: &str) -> TlsConfig {
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from(ca))
    return config
}

fn contains(text: &string, needle: &str) -> bool {
    return text::contains(text, needle)
}

// ----- serveur NOVA de test -----

// Travail d'un fil serveur : accepte `count` connexions sur `listener` et
// traite chacune selon `mode`.
struct Job {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    mode: i32,
    count: i32,
}

struct Running {
    port: u16,
    thread: Thread<i64>,
}

// Fil de travail : répète une ligne reçue.
fn echo_worker(s: TlsStream) -> i64 {
    let mut tls = s
    match tls.read_line() {
        Ok(line) => {
            match line {
                Some(content) => {
                    let mut reply = StringBuilder::from("echo:")
                    reply.push_str(&content)
                    reply.push_str("\n")
                    let out: string = reply.to_string()
                    let w = tls.write(&out)
                    return 1
                },
                None => { return 0 },
            }
        },
        Err(e) => { return 0 },
    }
    return 0
}

// Une session TLS établie. Rend un nombre propre à chaque mode.
fn session(s: TlsStream, mode: i32) -> i64 {
    let mut tls = s
    if mode == 1 {
        // écho des lignes : « echo:<ligne> »
        let mut lines: i64 = 0
        let mut running = true
        while running {
            match tls.read_line() {
                Ok(line) => {
                    match line {
                        Some(content) => {
                            let mut reply = StringBuilder::from("echo:")
                            reply.push_str(&content)
                            reply.push_str("\n")
                            let out: string = reply.to_string()
                            let w = tls.write(&out)
                            lines += 1
                        },
                        None => { running = false },
                    }
                },
                Err(e) => { running = false },
            }
        }
        return lines
    }
    if mode == 2 {
        // gros transfert : « <n>\n » puis n octets ; répond « got <n> <crc>\n » et les n octets
        let mut count: usize = 0
        match tls.read_line() {
            Ok(line) => {
                match line {
                    Some(header) => { count = try_as<usize>(text::parse_i64(&header).unwrap_or(0)).unwrap_or(0) },
                    None => { return -1 },
                }
            },
            Err(e) => { return -2 },
        }
        let mut data: string = String.from("")
        match tls.read_exact(count) {
            Ok(body) => { data = body },
            Err(e) => { return -3 },
        }
        let crc = crc_of(&data)
        let mut head = StringBuilder::from("got ")
        let count_text: string = text::from_i64(try_as<i64>(count).unwrap())
        let crc_text: string = text::from_i64(crc)
        head.push_str(&count_text)
        head.push_str(" ")
        head.push_str(&crc_text)
        head.push_str("\n")
        let line: string = head.to_string()
        let w1 = tls.write(&line)
        let w2 = tls.write(&data)
        let rest = tls.read(1)
        return crc
    }
    if mode == 3 {
        // annonce version et ALPN négociés
        let mut greeting = StringBuilder::from("v=")
        let version: string = tls.version()
        greeting.push_str(&version)
        greeting.push_str(" alpn=")
        match tls.negotiated_alpn() {
            Some(name) => { greeting.push_str(&name) },
            None => { greeting.push_str("aucun") },
        }
        greeting.push_str("\n")
        let out: string = greeting.to_string()
        let w = tls.write(&out)
        let rest = tls.read(1)
        return 1
    }
    if mode == 7 {
        // se tait 800 ms avant de répondre
        threading::sleep_ms(800)
        let w = tls.write("tard\n")
        let rest = tls.read(1)
        return 1
    }
    if mode == 9 {
        // 1000 octets puis fermeture propre
        let body: string = pattern(1000)
        let w = tls.write(&body)
        let s = tls.shutdown()
        return 1
    }
    if mode == 10 {
        // une ligne de 5000 octets
        let mut line = StringBuilder::new()
        let mut i: usize = 0
        while i < 5000 {
            line.push_byte(97)
            i += 1
        }
        line.push_str("\n")
        let out: string = line.to_string()
        let w = tls.write(&out)
        let rest = tls.read(1)
        return 1
    }
    if mode == 13 {
        // lit jusqu'à la fin : 1 si le client a fermé proprement (close_notify), 2 sinon
        let mut ended = false
        let mut verdict: i64 = 2
        while !ended {
            match tls.read(100) {
                Ok(data) => {
                    if mem.str_len(&data) == 0 {
                        verdict = 1
                        ended = true
                    }
                },
                Err(e) => { ended = true },
            }
        }
        return verdict
    }
    if mode == 14 {
        // ferme aussitôt après la poignée de main
        return 1
    }
    if mode == 15 {
        // confie la connexion à un autre fil (un TlsStream est Send)
        let worker: Thread<i64> = threading::spawn(echo_worker, tls)
        return worker.join()
    }
    if mode == 11 {
        // données puis TCP coupé SANS close_notify
        let w = tls.write("partiel")
        let cut = tls.stream.shutdown_write()
        let rest = tls.read(1)
        return 1
    }
    return 0
}

fn handle(acceptor: &TlsAcceptor, tcp: TcpStream, mode: i32) -> i64 {
    if mode == 4 {
        // pair en clair
        let mut plain = tcp
        let w = plain.write("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
        let rest = plain.read(1)
        return 0
    }
    if mode == 5 {
        // ferme aussitôt
        return 0
    }
    if mode == 12 {
        // texte en clair dont le client lit une ligne seulement (tampon non vide)
        let mut plain = tcp
        let w = plain.write("bonjour\nla suite arrive avec\n")
        let rest = plain.read(1)
        return 0
    }
    if mode == 6 {
        // lit le début du ClientHello puis ferme
        let mut plain = tcp
        let r = plain.read(5)
        return 0
    }
    if mode == 8 {
        // ne dit rien pendant 1,5 s
        threading::sleep_ms(1500)
        return 0
    }
    match acceptor.accept(tcp) {
        Ok(s) => { return session(s, mode) },
        Err(e) => { return 0 - kind(&e) - 100 },
    }
    return 0
}

// Corps du fil serveur : somme des résultats des sessions.
fn serve(job: Job) -> i64 {
    let mut result: i64 = 0
    let mut i: i32 = 0
    while i < job.count {
        match job.listener.accept() {
            Ok(tcp) => { result = result + handle(&job.acceptor, tcp, job.mode) },
            Err(e) => { return -1000 },
        }
        i += 1
    }
    return result
}

fn start(mode: i32, count: i32, cert: &str, key: &str, config: &TlsConfig) -> Running {
    let listener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let addr = listener.local_addr().unwrap()
    let port = addr.port
    let acceptor = TlsAcceptor::with_config(cert, key, config).unwrap()
    let job = Job { listener: listener, acceptor: acceptor, mode: mode, count: count }
    let thread: Thread<i64> = threading::spawn(serve, job)
    return Running { port: port, thread: thread }
}

// Attend la fin du fil serveur et rend son résultat.
fn join_run(run: Running) -> i64 {
    match run {
        Running { port: p, thread: t } => { return t.join() },
    }
    return 0
}

fn start_default(mode: i32, count: i32) -> Running {
    let config = TlsConfig::new()
    return start(mode, count, "nova_tls_cert1.pem", "nova_tls_key1.pem", &config)
}

// ----- groupes de tests -----

fn test_configuration(failures: &mut i64) {
    check(failures, TlsAcceptor::new("nova_tls_cert1.pem", "nova_tls_key1.pem").is_ok(), "acceptor : certificat et clé valides")
    // la clé d'un autre certificat
    match TlsAcceptor::new("nova_tls_cert1.pem", "nova_tls_key2.pem") {
        Ok(a) => { check(failures, false, "clé qui ne correspond pas au certificat") },
        Err(e) => {
            check(failures, kind(&e) == 4, "clé qui ne correspond pas au certificat : Config")
            print("  message :", e.message())
        },
    }
    match TlsAcceptor::new("nova_tls_absent.pem", "nova_tls_key1.pem") {
        Ok(a) => { check(failures, false, "certificat absent") },
        Err(e) => { check(failures, kind(&e) == 4, "certificat absent : Config") },
    }
    match TlsAcceptor::new("nova_tls_cert1.pem", "nova_tls_absent.pem") {
        Ok(a) => { check(failures, false, "clé absente") },
        Err(e) => { check(failures, kind(&e) == 4, "clé absente : Config") },
    }
    write_file("nova_tls_garbage.pem", "ceci n'est pas du PEM\n")
    match TlsAcceptor::new("nova_tls_garbage.pem", "nova_tls_key1.pem") {
        Ok(a) => { check(failures, false, "certificat illisible") },
        Err(e) => { check(failures, kind(&e) == 4, "certificat illisible : Config") },
    }
    match TlsAcceptor::new("nova_tls_cert1.pem", "nova_tls_garbage.pem") {
        Ok(a) => { check(failures, false, "clé illisible") },
        Err(e) => { check(failures, kind(&e) == 4, "clé illisible : Config") },
    }
    // client : autorités absentes ou illisibles, ALPN invalide
    let missing = config_for("nova_tls_absent.pem")
    match TlsConnector::new(&missing) {
        Ok(c) => { check(failures, false, "ca_file absent") },
        Err(e) => { check(failures, kind(&e) == 4, "ca_file absent : Config") },
    }
    let garbage = config_for("nova_tls_garbage.pem")
    match TlsConnector::new(&garbage) {
        Ok(c) => { check(failures, false, "ca_file sans certificat") },
        Err(e) => { check(failures, kind(&e) == 4, "ca_file sans certificat : Config") },
    }
    let mut bad_alpn = TlsConfig::new()
    bad_alpn.alpn.push(String.from(""))
    match TlsConnector::new(&bad_alpn) {
        Ok(c) => { check(failures, false, "ALPN vide") },
        Err(e) => { check(failures, kind(&e) == 4, "nom ALPN vide : Config") },
    }
    // verify: false n'a pas besoin d'autorités
    let mut lax = TlsConfig::new()
    lax.verify = false
    lax.ca_file = Some(String.from("nova_tls_absent.pem"))
    check(failures, TlsConnector::new(&lax).is_ok(), "verify: false : pas de chargement d'autorités")
}

fn test_session_simple(failures: &mut i64) {
    let run = start_default(1, 1)
    let config = config_for("nova_tls_cert1.pem")
    match tls::connect("127.0.0.1", run.port, &config) {
        Ok(s) => {
            let mut flux = s
            check(failures, true, "connexion TLS NOVA <-> NOVA")
            check(failures, flux.version() == "TLSv1.3", "TLS 1.3 par défaut")
            let cipher: string = flux.cipher()
            check(failures, mem.str_len(&cipher) > 0, "suite de chiffrement connue")
            match flux.peer_certificate_subject() {
                Some(subject) => { check(failures, subject == "CN=localhost", "sujet du certificat du serveur") },
                None => { check(failures, false, "sujet du certificat du serveur") },
            }
            check(failures, flux.negotiated_alpn().is_none(), "pas d'ALPN demandé : aucun négocié")
            match flux.peer_addr() {
                Ok(addr) => { check(failures, addr.port == run.port, "peer_addr") },
                Err(e) => { check(failures, false, "peer_addr") },
            }
            let w = flux.write("bonjour\nle monde\r\ndernière ligne")
            check(failures, line_is(flux.read_line(), "echo:bonjour"), "première ligne répétée")
            check(failures, line_is(flux.read_line(), "echo:le monde"), "ligne en \\r\\n répétée")
            let s = flux.shutdown()
            check(failures, line_is(flux.read_line(), "echo:dernière ligne"), "dernière ligne sans \\n répétée")
            match flux.read(100) {
                Ok(rest) => { check(failures, rest == "", "fermeture propre : lecture vide") },
                Err(e) => { check(failures, false, "fermeture propre : lecture vide") },
            }
            check(failures, line_end(flux.read_line()), "fermeture propre : fin de flux")
        },
        Err(e) => { check(failures, false, "connexion TLS NOVA <-> NOVA") },
    }
    let port_used = run.port
    check(failures, join_run(run) == 3, "le serveur a répété 3 lignes")
}

// Vrai si `o` vaut `Some(want)`.
fn opt_is(o: Option<string>, want: &str) -> bool {
    match o {
        Some(content) => { return content == want },
        None => { return false },
    }
    return false
}

// Vrai si `r` est un succès de lecture égal à `want`.
fn read_is(r: Result<string, TlsError>, want: &str) -> bool {
    match r {
        Ok(content) => { return content == want },
        Err(e) => { return false },
    }
    return false
}

fn read_kind(r: Result<string, TlsError>) -> i64 {
    match r {
        Ok(content) => { return 0 },
        Err(e) => { return kind(&e) },
    }
    return 0
}

// Message d'une erreur de connexion (vide en cas de succès).
fn dial_message(port: u16, config: &TlsConfig) -> string {
    let r = tls::connect("127.0.0.1", port, config)
    match r {
        Ok(s) => { return String.from("") },
        Err(e) => { return e.message() },
    }
    return String.from("")
}

fn test_noms_et_versions(failures: &mut i64) {
    // connexion par nom : localhost, et nom visé explicite pour une adresse
    let run = start_default(3, 3)
    let config = config_for("nova_tls_cert1.pem")
    match tls::connect("localhost", run.port, &config) {
        Ok(s) => {
            let mut flux = s
            check(failures, line_is(flux.read_line(), "v=TLSv1.3 alpn=aucun"), "connexion par le nom localhost")
        },
        Err(e) => {
            print("  message :", e.message())
            check(failures, false, "connexion par le nom localhost")
        },
    }
    let mut named = config_for("nova_tls_cert1.pem")
    named.server_name = Some(String.from("localhost"))
    check(failures, dial_code(run.port, &named) == 0, "server_name localhost pour une adresse")
    // TLS 1.2 imposé par le client
    let mut v12 = config_for("nova_tls_cert1.pem")
    v12.max_version = TlsVersion::Tls12
    match tls::connect("127.0.0.1", run.port, &v12) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.version() == "TLSv1.2", "TLS 1.2 négocié si le client plafonne à 1.2")
            check(failures, line_is(flux.read_line(), "v=TLSv1.2 alpn=aucun"), "le serveur voit TLS 1.2")
        },
        Err(e) => { check(failures, false, "TLS 1.2 négocié") },
    }
    check(failures, join_run(run) == 3, "serveur : trois sessions")
    // le serveur exige 1.3, le client plafonne à 1.2 : poignée de main refusée
    let mut only13 = TlsConfig::new()
    only13.min_version = TlsVersion::Tls13
    let strict = start(3, 1, "nova_tls_cert1.pem", "nova_tls_key1.pem", &only13)
    let strict_port = strict.port
    let r = tls::connect("127.0.0.1", strict_port, &v12)
    let refused = dial_kind(&r)
    check(failures, refused == 2 || refused == 5, "serveur 1.3 seul, client 1.2 max : Handshake")
    match r {
        Ok(s) => {},
        Err(e) => { print("  message :", e.message()) },
    }
    let server_result = join_run(strict)
    check(failures, server_result < 0, "le serveur voit l'échec de la poignée de main")
    // un serveur plafonné à 1.2 négocie 1.2 avec un client 1.2-1.3
    let mut only12 = TlsConfig::new()
    only12.max_version = TlsVersion::Tls12
    let legacy = start(3, 1, "nova_tls_cert1.pem", "nova_tls_key1.pem", &only12)
    match tls::connect("127.0.0.1", legacy.port, &config) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.version() == "TLSv1.2", "serveur 1.2 max : TLS 1.2 négocié")
        },
        Err(e) => { check(failures, false, "serveur 1.2 max : TLS 1.2 négocié") },
    }
    let legacy_result = join_run(legacy)
    check(failures, legacy_result == 1, "serveur 1.2 : session")
}

fn test_alpn(failures: &mut i64) {
    let mut server_config = TlsConfig::new()
    server_config.alpn.push(String.from("http/1.1"))
    let run = start(3, 3, "nova_tls_cert1.pem", "nova_tls_key1.pem", &server_config)
    // protocole commun
    let mut both = config_for("nova_tls_cert1.pem")
    both.alpn.push(String.from("h2"))
    both.alpn.push(String.from("http/1.1"))
    match tls::connect("127.0.0.1", run.port, &both) {
        Ok(s) => {
            let mut flux = s
            check(failures, opt_is(flux.negotiated_alpn(), "http/1.1"), "ALPN commun négocié côté client")
            check(failures, line_is(flux.read_line(), "v=TLSv1.3 alpn=http/1.1"), "ALPN commun négocié côté serveur")
        },
        Err(e) => { check(failures, false, "ALPN commun") },
    }
    // aucun protocole commun : connexion sans ALPN
    let mut only_h2 = config_for("nova_tls_cert1.pem")
    only_h2.alpn.push(String.from("h2"))
    match tls::connect("127.0.0.1", run.port, &only_h2) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.negotiated_alpn().is_none(), "sans protocole commun : pas d'ALPN")
            check(failures, line_is(flux.read_line(), "v=TLSv1.3 alpn=aucun"), "sans protocole commun : le serveur voit aucun")
        },
        Err(e) => { check(failures, false, "sans protocole commun : connexion") },
    }
    // le client n'en propose pas
    let plain = config_for("nova_tls_cert1.pem")
    match tls::connect("127.0.0.1", run.port, &plain) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.negotiated_alpn().is_none(), "client sans ALPN : aucun négocié")
        },
        Err(e) => { check(failures, false, "client sans ALPN") },
    }
    check(failures, join_run(run) == 3, "serveur ALPN : trois sessions")
}

fn test_certificats(failures: &mut i64) {
    // serveur au certificat 1 : auto-signé, valable pour localhost et 127.0.0.1
    let run = start_default(3, 5)
    let system = TlsConfig::new()
    let r = tls::connect("127.0.0.1", run.port, &system)
    check(failures, dial_kind(&r) == 3, "certificat auto-signé inconnu du système : Certificate")
    match r {
        Ok(s) => {},
        Err(e) => {
            let message: string = e.message()
            print("  message :", message)
            check(failures, contains(&message, "self-signed") || contains(&message, "local issuer"), "le message nomme la cause")
        },
    }
    let mut wrong_name = config_for("nova_tls_cert1.pem")
    wrong_name.server_name = Some(String.from("autre.example"))
    let r2 = tls::connect("127.0.0.1", run.port, &wrong_name)
    check(failures, dial_kind(&r2) == 3, "mauvais nom d'hôte : Certificate")
    match r2 {
        Ok(s) => {},
        Err(e) => {
            print("  message :", e.message())
            let message: string = e.message()
            check(failures, contains(&message, "ismatch"), "le message parle de discordance de nom")
        },
    }
    let mut lax = TlsConfig::new()
    lax.verify = false
    match tls::connect("127.0.0.1", run.port, &lax) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.version() == "TLSv1.3", "verify: false accepte un certificat inconnu")
            check(failures, line_is(flux.read_line(), "v=TLSv1.3 alpn=aucun"), "verify: false : la session marche")
        },
        Err(e) => { check(failures, false, "verify: false accepte un certificat inconnu") },
    }
    let mut lax_wrong = TlsConfig::new()
    lax_wrong.verify = false
    lax_wrong.server_name = Some(String.from("autre.example"))
    check(failures, dial_code(run.port, &lax_wrong) == 0, "verify: false accepte aussi un mauvais nom")
    // le bon nom, avec le bon certificat de confiance, passe (contre-épreuve)
    let good = config_for("nova_tls_cert1.pem")
    check(failures, dial_code(run.port, &good) == 0, "certificat de confiance et nom couvert : accepté")
    let sum = join_run(run)
    // certificat 2 : seulement DNS:autre.example, pas d'IP
    let name2 = TlsConfig::new()
    let run2 = start(3, 2, "nova_tls_cert2.pem", "nova_tls_key2.pem", &name2)
    let for_ip = config_for("nova_tls_cert2.pem")
    let r3 = tls::connect("127.0.0.1", run2.port, &for_ip)
    check(failures, dial_kind(&r3) == 3, "adresse IP non couverte par le certificat : Certificate")
    match r3 {
        Ok(s) => {},
        Err(e) => { print("  message :", e.message()) },
    }
    let mut named2 = config_for("nova_tls_cert2.pem")
    named2.server_name = Some(String.from("autre.example"))
    check(failures, dial_code(run2.port, &named2) == 0, "server_name autre.example : accepté")
    let sum2 = join_run(run2)
}

fn test_expire_et_pairs_anormaux(failures: &mut i64) {
    // certificat expiré
    let expired_config = TlsConfig::new()
    let run3 = start(3, 2, "nova_tls_cert3.pem", "nova_tls_key3.pem", &expired_config)
    let trust3 = config_for("nova_tls_cert3.pem")
    let r = tls::connect("127.0.0.1", run3.port, &trust3)
    check(failures, dial_kind(&r) == 3, "certificat expiré : Certificate")
    match r {
        Ok(s) => {},
        Err(e) => {
            let message: string = e.message()
            print("  message :", message)
            check(failures, contains(&message, "expired"), "le message dit « expired »")
        },
    }
    let mut lax = config_for("nova_tls_cert3.pem")
    lax.verify = false
    check(failures, dial_code(run3.port, &lax) == 0, "certificat expiré avec verify: false : accepté")
    let sum3 = join_run(run3)
    // pair en clair : un serveur HTTP sans TLS
    let plain_run = start_default(4, 1)
    let trust = config_for("nova_tls_cert1.pem")
    let r2 = tls::connect("127.0.0.1", plain_run.port, &trust)
    check(failures, dial_kind(&r2) == 2, "pair en clair : Handshake")
    match r2 {
        Ok(s) => {},
        Err(e) => { print("  message :", e.message()) },
    }
    let sum4 = join_run(plain_run)
    // pair qui ferme aussitôt, ou après avoir lu le début du ClientHello
    let close_run = start_default(5, 1)
    let r3 = tls::connect("127.0.0.1", close_run.port, &trust)
    let k3 = dial_kind(&r3)
    check(failures, k3 == 6, "pair qui ferme aussitôt : Closed")
    match r3 {
        Ok(s) => {},
        Err(e) => { print("  message :", e.message()) },
    }
    let sum5 = join_run(close_run)
    let hello_run = start_default(6, 1)
    let r4 = tls::connect("127.0.0.1", hello_run.port, &trust)
    let k4 = dial_kind(&r4)
    check(failures, k4 == 6 || k4 == 1, "pair qui ferme en cours de poignée de main : Closed ou ConnectionReset")
    match r4 {
        Ok(s) => {},
        Err(e) => { print("  message :", e.message()) },
    }
    let sum6 = join_run(hello_run)
    // pair muet : délai de poignée de main
    let silent_run = start_default(8, 1)
    let mut with_timeout = config_for("nova_tls_cert1.pem")
    with_timeout.handshake_timeout_ms = 300
    let started = std::time::monotonic_nanos()
    let r5 = tls::connect("127.0.0.1", silent_run.port, &with_timeout)
    let elapsed = (std::time::monotonic_nanos() - started) / 1000000
    check(failures, dial_kind(&r5) == 1, "pair muet : Io(TimedOut)")
    match r5 {
        Ok(s) => {},
        Err(e) => {
            let message: string = e.message()
            check(failures, contains(&message, "délai"), "le message parle de délai")
        },
    }
    check(failures, elapsed >= 250 && elapsed < 1400, "le délai de poignée de main est respecté")
    let sum8 = join_run(silent_run)
    // connexion refusée
    let closed_listener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let closed_addr = closed_listener.local_addr().unwrap()
    let closed_port = closed_addr.port
    drop_listener(closed_listener)
    check(failures, dial_code(closed_port, &trust) == 1, "port fermé : Io(ConnectionRefused)")
    let none_run = start_default(1, 1)
    // un client sans TLS parle à un serveur TLS : l'accept échoue côté serveur
    match TcpStream::connect("127.0.0.1", none_run.port) {
        Ok(tcp) => {
            let mut raw = tcp
            let w = raw.write("GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            let r = raw.read(100)
        },
        Err(e) => { check(failures, false, "client en clair vers serveur TLS") },
    }
    let plain_to_tls = join_run(none_run)
    check(failures, plain_to_tls == -102, "client en clair vers un serveur TLS : l'accept rend Handshake")
    print("  résultat serveur :", plain_to_tls)
    // montée en TLS d'un TcpStream dont le tampon n'est pas vide
    let pending_run = start_default(12, 1)
    match TcpStream::connect("127.0.0.1", pending_run.port) {
        Ok(tcp) => {
            let mut raw = tcp
            let first = raw.read_line()
            check(failures, line_is_plain(first, "bonjour"), "ligne en clair lue avant la montée en TLS")
            match TlsConnector::new(&trust) {
                Ok(connector) => {
                    let r = connector.connect_stream(raw, "127.0.0.1")
                    check(failures, dial_kind(&r) == 7, "tampon du TcpStream non vide : PendingData")
                },
                Err(e) => { check(failures, false, "TlsConnector::new") },
            }
        },
        Err(e) => { check(failures, false, "connexion en clair") },
    }
    let sum12 = join_run(pending_run)
}

fn drop_listener(listener: TcpListener) {
}

fn line_is_plain(r: Result<Option<string>, std::io::IoError>, want: &str) -> bool {
    match r {
        Ok(line) => {
            match line {
                Some(content) => { return content == want },
                None => { return false },
            }
        },
        Err(e) => { return false },
    }
    return false
}

fn test_lectures(failures: &mut i64) {
    let trust = config_for("nova_tls_cert1.pem")
    // délai de lecture : le flux reste utilisable après l'échec
    let slow = start_default(7, 1)
    match tls::connect("127.0.0.1", slow.port, &trust) {
        Ok(s) => {
            let mut flux = s
            let t = flux.set_read_timeout(200)
            let started = std::time::monotonic_nanos()
            let waited = flux.read_line()
            let elapsed = (std::time::monotonic_nanos() - started) / 1000000
            check(failures, line_kind(waited) == 1, "délai de lecture : Io(TimedOut)")
            check(failures, elapsed >= 150 && elapsed < 700, "le délai de lecture est respecté")
            let t2 = flux.set_read_timeout(0)
            check(failures, line_is(flux.read_line(), "tard"), "après un délai de lecture, le flux sert encore")
        },
        Err(e) => { check(failures, false, "connexion au serveur lent") },
    }
    let sum7 = join_run(slow)
    // lecture exacte et fermeture propre
    let exact = start_default(9, 1)
    match tls::connect("127.0.0.1", exact.port, &trust) {
        Ok(s) => {
            let mut flux = s
            let body: string = pattern(1000)
            check(failures, read_is(flux.read_exact(1000), &body), "read_exact(1000)")
            check(failures, read_kind(flux.read_exact(10)) == 6, "read_exact après la fin du flux : Closed")
        },
        Err(e) => { check(failures, false, "connexion pour read_exact") },
    }
    let sum9 = join_run(exact)
    // lignes bornées
    let long = start_default(10, 3)
    match tls::connect("127.0.0.1", long.port, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, line_kind(flux.read_line_max(100)) == 8, "ligne de 5000 octets, borne 100 : LineTooLong")
        },
        Err(e) => { check(failures, false, "connexion pour read_line_max") },
    }
    match tls::connect("127.0.0.1", long.port, &trust) {
        Ok(s) => {
            let mut flux = s
            match flux.read_line_max(5000) {
                Ok(line) => {
                    match line {
                        Some(content) => { check(failures, mem.str_len(&content) == 5000, "ligne de 5000 octets, borne 5000 : acceptée") },
                        None => { check(failures, false, "ligne de 5000 octets, borne 5000") },
                    }
                },
                Err(e) => { check(failures, false, "ligne de 5000 octets, borne 5000") },
            }
        },
        Err(e) => { check(failures, false, "connexion pour read_line_max") },
    }
    match tls::connect("127.0.0.1", long.port, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, line_kind(flux.read_line_max(4999)) == 8, "ligne de 5000 octets, borne 4999 : LineTooLong")
        },
        Err(e) => { check(failures, false, "connexion pour read_line_max") },
    }
    let sum10 = join_run(long)
    // flux tronqué : TCP coupé sans close_notify
    let cut = start_default(11, 1)
    match tls::connect("127.0.0.1", cut.port, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, read_is(flux.read(100), "partiel"), "données reçues avant la coupure")
            check(failures, read_kind(flux.read(100)) == 6, "TCP coupé sans close_notify : Closed")
        },
        Err(e) => { check(failures, false, "connexion pour le flux tronqué") },
    }
    let sum11 = join_run(cut)
    // read_to_string borné
    let all = start_default(9, 2)
    match tls::connect("127.0.0.1", all.port, &trust) {
        Ok(s) => {
            let mut flux = s
            let body: string = pattern(1000)
            check(failures, read_is(flux.read_to_string(5000), &body), "read_to_string jusqu'à la fermeture propre")
        },
        Err(e) => { check(failures, false, "connexion pour read_to_string") },
    }
    match tls::connect("127.0.0.1", all.port, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, read_kind(flux.read_to_string(999)) == 9, "read_to_string : borne trop petite : TooLarge")
        },
        Err(e) => { check(failures, false, "connexion pour read_to_string") },
    }
    let sum_all = join_run(all)
    // bornes extrêmes : read(0), read(usize::MAX), read_to_string(usize::MAX)
    let extremes = start_default(9, 2)
    match tls::connect("127.0.0.1", extremes.port, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, read_is(flux.read(0), ""), "read(0) : chaîne vide sans toucher au flux")
            let body: string = pattern(1000)
            check(failures, read_is(flux.read_to_string(18446744073709551615), &body), "read_to_string(usize::MAX)")
        },
        Err(e) => { check(failures, false, "connexion pour les bornes extrêmes") },
    }
    match tls::connect("127.0.0.1", extremes.port, &trust) {
        Ok(s) => {
            let mut flux = s
            match flux.read(18446744073709551615) {
                Ok(content) => { check(failures, mem.str_len(&content) > 0 && mem.str_len(&content) <= 1000, "read(usize::MAX) rend ce qui est disponible") },
                Err(e) => { check(failures, false, "read(usize::MAX)") },
            }
        },
        Err(e) => { check(failures, false, "connexion pour read(usize::MAX)") },
    }
    let sum_extremes = join_run(extremes)
}

// Envoie `size` octets au serveur de gros transferts (mode 2) et vérifie qu'ils reviennent.
fn big_exchange(port: u16, size: usize, config: &TlsConfig) -> bool {
    let data: string = pattern(size)
    let crc = crc_of(&data)
    match tls::connect("127.0.0.1", port, config) {
        Ok(s) => {
            let mut flux = s
            let mut header = StringBuilder::from("")
            let size_text: string = text::from_i64(try_as<i64>(size).unwrap())
            header.push_str(&size_text)
            header.push_str("\n")
            let head: string = header.to_string()
            let w1 = flux.write(&head)
            let w2 = flux.write(&data)
            let mut want = StringBuilder::from("got ")
            want.push_str(&size_text)
            want.push_str(" ")
            let crc_text: string = text::from_i64(crc)
            want.push_str(&crc_text)
            let expected: string = want.to_string()
            if !line_is(flux.read_line(), &expected) {
                return false
            }
            match flux.read_exact(size) {
                Ok(back) => { return crc_of(&back) == crc },
                Err(e) => { return false },
            }
        },
        Err(e) => { return false },
    }
    return false
}

fn test_gros_transferts(failures: &mut i64) {
    let trust = config_for("nova_tls_cert1.pem")
    let run = start_default(2, 3)
    let started = std::time::monotonic_nanos()
    check(failures, big_exchange(run.port, 5242880, &trust), "5 Mio dans chaque sens (TLS 1.3)")
    let mut v12 = config_for("nova_tls_cert1.pem")
    v12.max_version = TlsVersion::Tls12
    check(failures, big_exchange(run.port, 5242880, &v12), "5 Mio dans chaque sens (TLS 1.2)")
    check(failures, big_exchange(run.port, 1, &trust), "1 octet dans chaque sens")
    let elapsed = (std::time::monotonic_nanos() - started) / 1000000
    print("  gros transferts :", elapsed, "ms")
    let sum = join_run(run)
}

// Client d'un fil : se sert d'un connecteur partagé.
struct ClientJob {
    connector: Shared<TlsConnector>,
    port: u16,
    id: i64,
}

fn client_thread(job: ClientJob) -> i64 {
    let connector: &TlsConnector = job.connector.get()
    match connector.connect("127.0.0.1", job.port) {
        Ok(s) => {
            let mut flux = s
            let mut message = StringBuilder::from("client ")
            let id_text: string = text::from_i64(job.id)
            message.push_str(&id_text)
            let mut want = StringBuilder::from("echo:client ")
            want.push_str(&id_text)
            let wanted: string = want.to_string()
            message.push_str("\n")
            let out: string = message.to_string()
            let w = flux.write(&out)
            if line_is(flux.read_line(), &wanted) {
                return 1
            }
            return 0
        },
        Err(e) => { return 0 },
    }
    return 0
}

fn test_connecteur_partage(failures: &mut i64) {
    let trust = config_for("nova_tls_cert1.pem")
    let run = start_default(1, 8)
    let shared: Shared<TlsConnector> = Shared::new(TlsConnector::new(&trust).unwrap())
    let mut threads: Vec<Thread<i64>> = Vec::new()
    let mut id: i64 = 0
    while id < 8 {
        let job = ClientJob { connector: shared.clone(), port: run.port, id: id }
        let entry: Thread<i64> = threading::spawn(client_thread, job)
        threads.push(entry)
        id += 1
    }
    let mut succeeded: i64 = 0
    while threads.len() > 0 {
        match threads.pop() {
            Some(t) => { succeeded = succeeded + t.join() },
            None => {},
        }
    }
    check(failures, succeeded == 8, "8 clients concurrents avec un TlsConnector partagé")
    let lines = join_run(run)
    check(failures, lines == 8, "le serveur a répondu à chacun")
    // un connecteur sert plusieurs connexions successives
    let sequential = start_default(1, 5)
    let connector = TlsConnector::new(&trust).unwrap()
    let mut good = 0
    let mut n: i32 = 0
    while n < 5 {
        match connector.connect("127.0.0.1", sequential.port) {
            Ok(s) => {
                let mut flux = s
                let w = flux.write("un\n")
                if line_is(flux.read_line(), "echo:un") {
                    good += 1
                }
            },
            Err(e) => {},
        }
        n += 1
    }
    check(failures, good == 5, "un TlsConnector pour cinq connexions successives")
    let sum = join_run(sequential)
}

// Attend que le serveur Python ait écrit son port dans `path` ; 0 si rien après 10 s.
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

// Lance en arrière-plan un serveur TLS Python (`mode` : lines, alpn, big) qui
// traite `count` connexions ; rend son port.
fn start_python_server(mode: &str, count: i32, cert: &str, key: &str) -> u16 {
    let cleaned = shell("rm -f nova_tls_srv.port nova_tls_srv.port.t")
    let mut line = StringBuilder::from("python3 -I nova_tls_srv.py ")
    line.push_str(cert)
    line.push_str(" ")
    line.push_str(key)
    line.push_str(" nova_tls_srv.port ")
    line.push_str(mode)
    line.push_str(" ")
    let count_text: string = text::from_i64(count as i64)
    line.push_str(&count_text)
    line.push_str(" > nova_tls_srv.log 2>&1 &")
    let command: string = line.to_string()
    let started = shell(&command)
    return wait_port("nova_tls_srv.port")
}

// Sortie d'un client Python (`mode` : get, tls12, name, alpn, big, untrusted, old, plain).
fn python_client(port: u16, mode: &str) -> string {
    let mut command = Command::new("python3")
    command.arg("-I")
    command.arg("nova_tls_cli.py")
    let port_text: string = text::from_i64(port as i64)
    command.arg(&port_text)
    command.arg("nova_tls_cert1.pem")
    command.arg(mode)
    match command.output() {
        Ok(output) => {
            if output.code != 0 {
                print("  python a échoué :", output.stderr)
            }
            return String.from(&output.stdout)
        },
        Err(e) => { return String.from("python3 absent") },
    }
    return String.from("")
}

fn test_serveur_python(failures: &mut i64) {
    let srv = py_server()
    write_file("nova_tls_srv.py", &srv)
    let trust = config_for("nova_tls_cert1.pem")
    // écho de lignes : TLS 1.3, TLS 1.2, autorité inconnue
    let port = start_python_server("lines", 3, "nova_tls_cert1.pem", "nova_tls_key1.pem")
    check(failures, port != 0, "le serveur Python démarre")
    match tls::connect("127.0.0.1", port, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.version() == "TLSv1.3", "client NOVA -> serveur Python : TLS 1.3")
            check(failures, opt_is(flux.peer_certificate_subject(), "CN=localhost"), "sujet du certificat du serveur Python")
            let w = flux.write("salut\n")
            check(failures, line_is(flux.read_line(), "echo:salut"), "écho du serveur Python")
        },
        Err(e) => {
            print("  message :", e.message())
            check(failures, false, "client NOVA -> serveur Python : TLS 1.3")
        },
    }
    let mut v12 = config_for("nova_tls_cert1.pem")
    v12.max_version = TlsVersion::Tls12
    match tls::connect("127.0.0.1", port, &v12) {
        Ok(s) => {
            let mut flux = s
            check(failures, flux.version() == "TLSv1.2", "client NOVA -> serveur Python : TLS 1.2")
            let w = flux.write("deux\n")
            check(failures, line_is(flux.read_line(), "echo:deux"), "écho en TLS 1.2")
        },
        Err(e) => { check(failures, false, "client NOVA -> serveur Python : TLS 1.2") },
    }
    let system = TlsConfig::new()
    check(failures, dial_code(port, &system) == 3, "serveur Python au certificat inconnu : Certificate")
    // ALPN
    let port2 = start_python_server("alpn", 2, "nova_tls_cert1.pem", "nova_tls_key1.pem")
    let mut offer = config_for("nova_tls_cert1.pem")
    offer.alpn.push(String.from("http/1.1"))
    offer.alpn.push(String.from("h2"))
    match tls::connect("127.0.0.1", port2, &offer) {
        Ok(s) => {
            let mut flux = s
            check(failures, opt_is(flux.negotiated_alpn(), "h2"), "ALPN : l'ordre du serveur l'emporte (h2 avant http/1.1)")
            check(failures, line_is(flux.read_line(), "alpn=h2 version=TLSv1.3"), "ALPN vu par le serveur Python")
        },
        Err(e) => { check(failures, false, "ALPN avec le serveur Python") },
    }
    match tls::connect("127.0.0.1", port2, &trust) {
        Ok(s) => {
            let mut flux = s
            check(failures, line_is(flux.read_line(), "alpn=None version=TLSv1.3"), "sans ALPN : le serveur Python voit None")
        },
        Err(e) => { check(failures, false, "sans ALPN avec le serveur Python") },
    }
    // 5 Mio dans chaque sens
    let port3 = start_python_server("big", 1, "nova_tls_cert1.pem", "nova_tls_key1.pem")
    let started = std::time::monotonic_nanos()
    check(failures, big_exchange(port3, 5242880, &trust), "5 Mio dans chaque sens avec un serveur Python")
    let elapsed = (std::time::monotonic_nanos() - started) / 1000000
    print("  gros transfert avec Python :", elapsed, "ms")
    threading::sleep_ms(200)
    match filesystem::read_to_string("nova_tls_srv.log") {
        Ok(log) => {
            if mem.str_len(&log) > 0 {
                print("  journal du serveur Python :", log)
            }
        },
        Err(e) => {},
    }
}

fn test_client_python(failures: &mut i64) {
    let cli = py_client()
    write_file("nova_tls_cli.py", &cli)
    // serveur NOVA : écho (get, tls12, name) puis certificat refusé par Python
    let run = start_default(1, 4)
    let out_get = python_client(run.port, "get")
    check(failures, contains(&out_get, "echo:ping TLSv1.3 None"), "client Python -> serveur NOVA : TLS 1.3")
    let out_12 = python_client(run.port, "tls12")
    check(failures, contains(&out_12, "echo:ping TLSv1.2 None"), "client Python -> serveur NOVA : TLS 1.2")
    let out_name = python_client(run.port, "name")
    check(failures, contains(&out_name, "echo:ping TLSv1.3"), "client Python -> serveur NOVA par le nom localhost")
    let out_untrusted = python_client(run.port, "untrusted")
    check(failures, contains(&out_untrusted, "verify-failed"), "Python refuse le certificat auto-signé de NOVA")
    let echoed = join_run(run)
    print("  résultat du serveur NOVA :", echoed)
    // ALPN
    let mut alpn_config = TlsConfig::new()
    alpn_config.alpn.push(String.from("http/1.1"))
    let alpn_run = start(3, 1, "nova_tls_cert1.pem", "nova_tls_key1.pem", &alpn_config)
    let out_alpn = python_client(alpn_run.port, "alpn")
    check(failures, contains(&out_alpn, "v=TLSv1.3 alpn=http/1.1 http/1.1"), "ALPN négocié avec un client Python")
    let sum_alpn = join_run(alpn_run)
    // 5 Mio dans chaque sens
    let big_run = start_default(2, 1)
    let out_big = python_client(big_run.port, "big")
    let big_data: string = pattern(5242880)
    let expected_crc = crc_of(&big_data)
    check(failures, contains(&out_big, "big got 5242880") && contains(&out_big, "True"), "5 Mio dans chaque sens avec un client Python")
    let big_crc = join_run(big_run)
    check(failures, big_crc == expected_crc, "le serveur NOVA a reçu les 5 Mio du client Python intacts")
    // le serveur exige TLS 1.3, Python plafonne à 1.2
    let mut only13 = TlsConfig::new()
    only13.min_version = TlsVersion::Tls13
    let strict = start(1, 1, "nova_tls_cert1.pem", "nova_tls_key1.pem", &only13)
    let out_old = python_client(strict.port, "old")
    check(failures, contains(&out_old, "handshake-failed"), "serveur 1.3 seul : le client Python 1.2 échoue")
    let sum_strict = join_run(strict)
    // client Python sans TLS
    let plain_run = start_default(1, 1)
    let out_plain = python_client(plain_run.port, "plain")
    check(failures, contains(&out_plain, "plain-done"), "le client Python sans TLS termine")
    let plain_result = join_run(plain_run)
    check(failures, plain_result == -102, "serveur NOVA : un client sans TLS est un échec de poignée de main")
}

fn test_fin_de_connexion(failures: &mut i64) {
    let trust = config_for("nova_tls_cert1.pem")
    // la destruction d'un TlsStream envoie close_notify : le serveur lit une fin propre
    let polite = start_default(13, 2)
    match tls::connect("127.0.0.1", polite.port, &trust) {
        Ok(s) => {
            let mut flux = s
            let w = flux.write("dernier mot")
        },
        Err(e) => { check(failures, false, "connexion pour la fermeture") },
    }
    // même chose après un shutdown explicite, suivi de la destruction
    match tls::connect("127.0.0.1", polite.port, &trust) {
        Ok(s) => {
            let mut flux = s
            let w = flux.write("dernier mot")
            let done = flux.shutdown()
        },
        Err(e) => { check(failures, false, "connexion pour la fermeture explicite") },
    }
    check(failures, join_run(polite) == 2, "close_notify reçu proprement après la destruction et après shutdown")
    // le serveur part juste après la poignée de main : écrire échoue sans tuer le programme
    let gone = start_default(14, 1)
    match tls::connect("127.0.0.1", gone.port, &trust) {
        Ok(s) => {
            let mut flux = s
            threading::sleep_ms(200)
            let block: string = pattern(4096)
            let mut failed: i64 = 0
            let mut attempts: i32 = 0
            while failed == 0 && attempts < 200 {
                match flux.write(&block) {
                    Ok(done) => {},
                    Err(e) => { failed = kind(&e) },
                }
                threading::sleep_ms(5)
                attempts += 1
            }
            check(failures, failed == 1, "écrire vers un pair parti : Io, sans SIGPIPE")
        },
        Err(e) => { check(failures, false, "connexion à un serveur qui part") },
    }
    let sum = join_run(gone)
    // un TlsStream passe à un autre fil
    let relay = start_default(15, 4)
    let mut ok_count: i32 = 0
    let mut n: i32 = 0
    while n < 4 {
        match tls::connect("127.0.0.1", relay.port, &trust) {
            Ok(s) => {
                let mut flux = s
                let w = flux.write("fil\n")
                if line_is(flux.read_line(), "echo:fil") {
                    ok_count += 1
                }
            },
            Err(e) => {},
        }
        n += 1
    }
    check(failures, ok_count == 4, "connexions confiées à des fils de travail")
    check(failures, join_run(relay) == 4, "les fils de travail ont servi quatre clients")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let c1 = pem_cert1()
    let k1 = pem_key1()
    let c2 = pem_cert2()
    let k2 = pem_key2()
    let c3 = pem_cert3()
    let k3 = pem_key3()
    write_file("nova_tls_cert1.pem", &c1)
    write_file("nova_tls_key1.pem", &k1)
    write_file("nova_tls_cert2.pem", &c2)
    write_file("nova_tls_key2.pem", &k2)
    write_file("nova_tls_cert3.pem", &c3)
    write_file("nova_tls_key3.pem", &k3)
    test_configuration(&mut failures)
    test_session_simple(&mut failures)
    test_noms_et_versions(&mut failures)
    test_alpn(&mut failures)
    test_certificats(&mut failures)
    test_expire_et_pairs_anormaux(&mut failures)
    test_lectures(&mut failures)
    test_gros_transferts(&mut failures)
    test_connecteur_partage(&mut failures)
    test_fin_de_connexion(&mut failures)
    test_serveur_python(&mut failures)
    test_client_python(&mut failures)
    let cleaned = shell("rm -f nova_tls_*")
    return finish(failures)
}
"####;

const INITIALISATION_CONCURRENTE_D_OPENSSL: &str = r####"
// Initialisation concurrente de `std::tls` : seize fils créent en même temps,
// dès la première utilisation d'OpenSSL du programme, une configuration client
// et un acceptor, puis font chacun une poignée de main complète avec un fil
// serveur. OpenSSL et le BIO maison ne doivent être initialisés qu'une fois,
// sans course.
use std::collections::vec::Vec;
use std::filesystem;
use std::networking::TcpListener;
use std::threading;
use std::threading::Thread;
use std::tls::TlsAcceptor;
use std::tls::TlsConfig;
use std::tls::TlsConnector;

fn pem_cert1() -> string {
    return String.from("-----BEGIN CERTIFICATE-----\nMIIBejCCASCgAwIBAgIUeUeJDJKMyBYysQ3D55q8HZp0Eo8wCgYIKoZIzj0EAwIw\nFDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIzMDA5MzM1NFoYDzIxMjYxMjA2\nMDkzMzU0WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\nPQMBBwNCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1MplHz8/Lsm97k0zG637MRD7YX\nfyy0kXQD40KGwHFA4zQWXITARYz2xGizo04wTDAdBgNVHQ4EFgQUxFowz1Sduy6w\n5jEw4jNrgl8oyKMwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREEEzARgglsb2NhbGhv\nc3SHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIgHcqEt6ox5+HoyR5WGV3OpMaBGUhq\ni6xyKHJzzVEB4DACIQDgNqHW1oXQIrAQdyQmctS/8dTVZkT16rt5SQPs9efmsA==\n-----END CERTIFICATE-----\n")
}

fn pem_key1() -> string {
    return String.from("-----BEGIN PRIVATE KEY-----\nMIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgtNHLF4Vp41ZSH26/\nm/DDvPnACMiyfCXpetGxiIQ0ct+hRANCAATfSJIxa56Hcx7IXbxXNAQtP69+uw1M\nplHz8/Lsm97k0zG637MRD7YXfyy0kXQD40KGwHFA4zQWXITARYz2xGiz\n-----END PRIVATE KEY-----\n")
}



struct Task {
    id: i64,
}

// Serveur d'un fil de travail : une connexion, une ligne, la réponse « ok ».
fn server_side(listener: TcpListener) -> i64 {
    match TlsAcceptor::new("nova_tls_init_cert.pem", "nova_tls_init_key.pem") {
        Ok(acceptor) => {
            match listener.accept() {
                Ok(tcp) => {
                    match acceptor.accept(tcp) {
                        Ok(s) => {
                            let mut flux = s
                            match flux.read_line() {
                                Ok(line) => {
                                    match line {
                                        Some(content) => {
                                            let reply = flux.write("ok\n")
                                            return 1
                                        },
                                        None => { return 0 },
                                    }
                                },
                                Err(e) => { return 0 },
                            }
                        },
                        Err(e) => { return 0 },
                    }
                },
                Err(e) => { return 0 },
            }
        },
        Err(e) => { return 0 },
    }
    return 0
}

fn worker(task: Task) -> i64 {
    let mut config = TlsConfig::new()
    config.ca_file = Some(String.from("nova_tls_init_cert.pem"))
    match TlsConnector::new(&config) {
        Ok(connector) => {
            let listener = TcpListener::bind("127.0.0.1", 0).unwrap()
            let addr = listener.local_addr().unwrap()
            let port = addr.port
            let server: Thread<i64> = threading::spawn(server_side, listener)
            let mut answered = false
            match connector.connect("127.0.0.1", port) {
                Ok(s) => {
                    let mut flux = s
                    let w = flux.write("salut\n")
                    match flux.read_line() {
                        Ok(line) => {
                            match line {
                                Some(content) => {
                                    if content == "ok" {
                                        answered = true
                                    }
                                },
                                None => {},
                            }
                        },
                        Err(e) => {},
                    }
                },
                Err(e) => {},
            }
            let served = server.join()
            if answered && served == 1 {
                return 1
            }
            return 0
        },
        Err(e) => { return 0 },
    }
    return 0
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let cert = pem_cert1()
    let key = pem_key1()
    match filesystem::write("nova_tls_init_cert.pem", &cert) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
    match filesystem::write("nova_tls_init_key.pem", &key) {
        Ok(n) => {},
        Err(e) => { panic("écriture impossible") },
    }
    let mut threads: Vec<Thread<i64>> = Vec::new()
    let mut i: i64 = 0
    while i < 16 {
        let entry: Thread<i64> = threading::spawn(worker, Task { id: i })
        threads.push(entry)
        i += 1
    }
    let mut good: i64 = 0
    while threads.len() > 0 {
        match threads.pop() {
            Some(t) => { good = good + t.join() },
            None => {},
        }
    }
    check(&mut failures, good == 16, "16 fils : première utilisation d'OpenSSL en concurrence")
    match filesystem::remove_file("nova_tls_init_cert.pem") {
        Ok(d) => {},
        Err(e) => {},
    }
    match filesystem::remove_file("nova_tls_init_key.pem") {
        Ok(d) => {},
        Err(e) => {},
    }
    return finish(failures)
}
"####;

#[test]
fn client_et_serveur_tls() {
    support::verifier("tls_client_et_serveur_tls", CLIENT_ET_SERVEUR_TLS);
}

#[test]
fn initialisation_concurrente_d_openssl() {
    support::verifier(
        "tls_initialisation_concurrente_d_openssl",
        INITIALISATION_CONCURRENTE_D_OPENSSL,
    );
}
