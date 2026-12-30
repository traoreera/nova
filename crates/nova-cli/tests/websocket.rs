//! `std::websocket` (nova.md §23.32, RFC 6455) : SHA-1 et clé d'acceptation,
//! trames des exemples de la RFC, UTF-8, poignée de main client/serveur sur
//! boucle locale, puis le serveur `http::Server::upgrade` face à des clients
//! hostiles (bits réservés, opcodes, contrôles, fragments, tailles).

mod support;

/// Codec et échange de bout en bout : un thread sert une connexion en écho.
const CODEC: &str = r####"
use std::collections::vec::Vec;
use std::crypto;
use std::http;
use std::http::Request;
use std::io::Done;
use std::networking::TcpListener;
use std::networking::TcpStream;
use std::text;
use std::threading;
use std::threading::Thread;
use std::websocket;
use std::websocket::Message;
use std::websocket::WebSocket;
use std::websocket::WsError;

fn expect(ok: bool, what: &str) {
    if !ok {
        print("ECHEC", what)
        panic("test en échec")
    }
}

fn hex_of(bytes: &Vec<u8>) -> string {
    return crypto::to_hex(bytes)
}

fn digest_hex(data: &str) -> string {
    let digest: Vec<u8> = crypto::sha1(data)
    return hex_of(&digest)
}

fn frame_hex(fin: bool, opcode: u8, payload: &Vec<u8>, mask: Option<u32>) -> string {
    let frame: Vec<u8> = websocket::encode_frame(fin, opcode, payload, mask)
    return hex_of(&frame)
}

fn utf8_ok(bytes: Vec<u8>) -> bool {
    return websocket::valid_utf8(&bytes)
}

// Serveur d'écho pour une connexion : renvoie texte et binaire, s'arrête au `Close`.
fn echo(listener: TcpListener) -> i64 {
    let mut served: i64 = 0
    match listener.accept() {
        Ok(stream) => {
            let mut conn: TcpStream = stream
            match http::read_request(&mut conn, 4096) {
                Ok(Some(request)) => {
                    match websocket::accept(conn, &request) {
                        Ok(socket) => {
                            let mut ws: WebSocket = socket
                            let mut open = true
                            while open {
                                match ws.receive() {
                                    Ok(Message::Text(t)) => {
                                        let sent = ws.send_text(&t)
                                        served += 1
                                    },
                                    Ok(Message::Binary(b)) => {
                                        let sent = ws.send_binary(&b)
                                        served += 1
                                    },
                                    Ok(Message::Close(code, reason)) => { open = false },
                                    Err(e) => { open = false },
                                }
                            }
                        },
                        Err(e) => { print("accept:", e.message()) },
                    }
                },
                Ok(None) => {},
                Err(e) => {},
            }
        },
        Err(e) => {},
    }
    return served
}

fn main() -> i32 {
    // SHA-1 (FIPS 180-4)
    expect(digest_hex("") == "da39a3ee5e6b4b0d3255bfef95601890afd80709", "sha1 vide")
    expect(digest_hex("abc") == "a9993e364706816aba3e25717850c26c9cd0d89d", "sha1 abc")
    expect(digest_hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") == "84983e441c3bd26ebaae4aa1f95129e5e54670f1", "sha1 deux blocs")
    // RFC 6455 §1.3
    expect(websocket::accept_key("dGhlIHNhbXBsZSBub25jZQ==") == "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", "clé d'acceptation")

    // trames de la RFC 6455 §5.7
    let hello: Vec<u8> = text::to_bytes("Hello")
    expect(frame_hex(true, 1, &hello, None) == "810548656c6c6f", "texte non masqué")
    expect(frame_hex(true, 1, &hello, Some(0x37fa213d)) == "818537fa213d7f9f4d5158", "texte masqué")
    expect(frame_hex(true, 9, &hello, None) == "890548656c6c6f", "ping")
    let mut big: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < 256 {
        big.push(0)
        i += 1
    }
    let frame256 = websocket::encode_frame(true, 2, &big, None)
    expect(frame256.len() == 4 + 256, "longueur 16 bits")
    expect(*frame256.get(1) == 126 && *frame256.get(2) == 1 && *frame256.get(3) == 0, "en-tête 16 bits")
    let mut huge: Vec<u8> = Vec::new()
    i = 0
    while i < 65536 {
        huge.push(7)
        i += 1
    }
    let frame64k = websocket::encode_frame(true, 2, &huge, None)
    expect(frame64k.len() == 10 + 65536, "longueur 64 bits")
    expect(*frame64k.get(1) == 127 && *frame64k.get(7) == 1 && *frame64k.get(8) == 0 && *frame64k.get(9) == 0, "en-tête 64 bits")

    // UTF-8
    expect(utf8_ok(text::to_bytes("héllo ✓ 😀")), "utf8 valide")
    let mut bad: Vec<u8> = Vec::new()
    bad.push(0xc0)
    bad.push(0x80)
    expect(!utf8_ok(bad), "utf8 forme trop longue")
    let mut sur: Vec<u8> = Vec::new()
    sur.push(0xed)
    sur.push(0xa0)
    sur.push(0x80)
    expect(!utf8_ok(sur), "utf8 substitut")
    let mut cut: Vec<u8> = Vec::new()
    cut.push(0xe2)
    cut.push(0x9c)
    expect(!utf8_ok(cut), "utf8 tronqué")

    // bout en bout
    let listener: TcpListener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let addr_port = listener.local_addr().unwrap()
    let port: u16 = addr_port.port
    let entry: fn(TcpListener) -> i64 = echo
    let server: Thread<i64> = threading::spawn(entry, listener)
    let address: string = ws_url(port)
    let mut ws: WebSocket = websocket::connect(&address).unwrap()

    ws.send_text("bonjour").unwrap()
    expect(text_of(ws.receive(), "bonjour"), "écho texte")

    let mut payload: Vec<u8> = Vec::new()
    i = 0
    while i < 70000 {
        payload.push(try_as<u8>(i % 251).unwrap())
        i += 1
    }
    ws.send_binary(&payload).unwrap()
    match ws.receive() {
        Ok(Message::Binary(echoed)) => {
            expect(echoed.len() == 70000, "longueur binaire")
            expect(*echoed.get(69999) == try_as<u8>(69999 % 251).unwrap(), "contenu binaire")
        },
        Ok(other) => { expect(false, "binaire attendu") },
        Err(e) => {
            print(e.message())
            expect(false, "binaire reçu")
        },
    }

    ws.send_text("héllo ✓").unwrap()
    expect(text_of(ws.receive(), "héllo ✓"), "écho UTF-8")

    // ping : le pong est absorbé
    ws.ping("x").unwrap()
    ws.send_text("après ping").unwrap()
    expect(text_of(ws.receive(), "après ping"), "message après ping")

    // message fragmenté avec un ping au milieu
    let first: Vec<u8> = text::to_bytes("Hel")
    let second: Vec<u8> = text::to_bytes("lo")
    let pinged: Vec<u8> = text::to_bytes("p")
    let mut raw = websocket::encode_frame(false, 1, &first, Some(0x01020304))
    let middle = websocket::encode_frame(true, 9, &pinged, Some(0x0a0b0c0d))
    let last = websocket::encode_frame(true, 0, &second, Some(0x11121314))
    append_all(&mut raw, &middle)
    append_all(&mut raw, &last)
    let raw_text: string = text::from_bytes(&raw)
    ws.stream.write(&raw_text).unwrap()
    expect(text_of(ws.receive(), "Hello"), "fragments recollés")

    ws.close(1000, "fin").unwrap()
    match ws.receive() {
        Ok(Message::Close(code, reason)) => { expect(code == 1000, "code de fermeture") },
        Ok(other) => { expect(false, "close attendu") },
        Err(e) => { expect(false, "close reçu") },
    }
    expect(ws.receive().is_err(), "lecture après fermeture")
    expect(ws.send_text("x").is_err(), "écriture après fermeture")
    expect(server.join() == 5, "messages servis")

    // poignée de main refusée : pas de clé
    let l2: TcpListener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let addr_p2 = l2.local_addr().unwrap()
    let p2: u16 = addr_p2.port
    let e2: fn(TcpListener) -> i64 = echo
    let s2: Thread<i64> = threading::spawn(e2, l2)
    let mut raw_client: TcpStream = TcpStream::connect("127.0.0.1", p2).unwrap()
    raw_client.write("GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").unwrap()
    let status: string = raw_client.read_line().unwrap().unwrap()
    expect(text::contains(&status, "400"), "400 sans clé")
    expect(s2.join() == 0, "aucun message")

    // trame non masquée du client : fermeture 1002
    let l3: TcpListener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let addr_p3 = l3.local_addr().unwrap()
    let p3: u16 = addr_p3.port
    let e3: fn(TcpListener) -> i64 = echo
    let s3: Thread<i64> = threading::spawn(e3, l3)
    let url3: string = ws_url(p3)
    let mut ws3: WebSocket = websocket::connect(&url3).unwrap()
    let plain = websocket::encode_frame(true, 1, &hello, None)
    let plain_text: string = text::from_bytes(&plain)
    ws3.stream.write(&plain_text).unwrap()
    match ws3.receive() {
        Ok(Message::Close(code, reason)) => { expect(code == 1002, "1002 attendu") },
        Ok(other) => { expect(false, "close 1002 attendu") },
        Err(e) => { expect(false, "close 1002 reçu") },
    }
    expect(s3.join() == 0, "rien servi")

    print("tout passe")
    return 0
}

fn ws_url(port: u16) -> string {
    let mut out = text::StringBuilder::new()
    out.push_str("ws://127.0.0.1:")
    let digits: string = text::from_i64(try_as<i64>(port).unwrap())
    out.push_str(&digits)
    out.push_str("/chat")
    return out.to_string()
}

fn text_of(received: Result<Message, WsError>, wanted: &str) -> bool {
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

fn append_all(into: &mut Vec<u8>, more: &Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        into.push(*more.get(i))
        i += 1
    }
}
"####;

/// Le serveur HTTP et ses routes `upgrade` : page ordinaire, deux salons en
/// parallèle, chemin sans route, puis une dizaine de violations du protocole.
const SERVEUR: &str = r####"
use std::collections::vec::Vec;
use std::crypto;
use std::http;
use std::http::Request;
use std::http::Response;
use std::http::Server;
use std::networking::TcpStream;
use std::text;
use std::websocket;
use std::websocket::Message;
use std::websocket::WebSocket;

struct Chat {
    greeting: string,
    rooms: i64,
}

fn joined(a: &str, b: &str) -> string {
    let mut out = text::StringBuilder::new()
    out.push_str(a)
    out.push_str(b)
    return out.to_string()
}

fn expect(ok: bool, what: &str) {
    if !ok {
        print("ECHEC", what)
        panic("test en échec")
    }
}

fn index(state: &Chat, request: &Request) -> Response {
    return Response::text(200, "page")
}

// /chat/:room : accueille puis renvoie chaque message en écho, préfixé du salon.
fn chat(state: &Chat, request: &Request, stream: TcpStream) {
    let room: string = request.param("room").unwrap_or(String.from("?"))
    match websocket::accept(stream, request) {
        Ok(socket) => {
            let mut ws: WebSocket = socket
            let hello: string = joined(&state.greeting, &room)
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

fn text_is(received: Result<Message, websocket::WsError>, wanted: &str) -> bool {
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

fn url_for(port: u16, path: &str) -> string {
    let mut out = text::StringBuilder::new()
    out.push_str("ws://127.0.0.1:")
    let digits: string = text::from_i64(try_as<i64>(port).unwrap())
    out.push_str(&digits)
    out.push_str(path)
    return out.to_string()
}


// Envoie `raw` tel quel au serveur après une poignée de main correcte et rend
// le code de fermeture que le serveur annonce (0 : autre chose qu'un `Close`).
fn attack(port: u16, raw: Vec<u8>) -> u16 {
    let url: string = url_for(port, "/chat/x")
    let mut ws: WebSocket = websocket::connect(&url).unwrap()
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
    return 0
}

// Se connecte, envoie le début d'une trame, puis disparaît (la connexion se
// ferme au retour).
fn vanish(port: u16) {
    let url: string = url_for(port, "/chat/x")
    let mut gone: WebSocket = websocket::connect(&url).unwrap()
    let fifty: Vec<u8> = zeros(50)
    let whole: Vec<u8> = websocket::encode_frame(true, 1, &fifty, Some(0x01020304))
    let half: Vec<u8> = first_bytes(&whole, 9)
    let half_text: string = text::from_bytes(&half)
    let sent_half = gone.stream.write(&half_text)
}

fn hostile(port: u16, fin: bool, opcode: u8, payload: Vec<u8>) -> u16 {
    let raw: Vec<u8> = websocket::encode_frame(fin, opcode, &payload, Some(0x01020304))
    return attack(port, raw)
}

fn bytes_of(values: &Vec<u8>) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < values.len() {
        out.push(*values.get(i))
        i += 1
    }
    return out
}

fn zeros(count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < count {
        out.push(0)
        i += 1
    }
    return out
}

fn one_byte(value: u8) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    out.push(value)
    return out
}

fn two_bytes(a: u8, b: u8) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    out.push(a)
    out.push(b)
    return out
}

fn first_bytes(frame: &Vec<u8>, count: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new()
    let mut i: usize = 0
    while i < count && i < frame.len() {
        out.push(*frame.get(i))
        i += 1
    }
    return out
}

fn append_bytes(into: &mut Vec<u8>, more: &Vec<u8>) {
    let mut i: usize = 0
    while i < more.len() {
        into.push(*more.get(i))
        i += 1
    }
}

fn main() -> i32 {
    let mut server: Server<Chat> = Server::new(Chat { greeting: String.from("salon "), rooms: 0 })
    server.get("/", index)
    server.upgrade("/chat/:room", chat)
    let running = server.listen("127.0.0.1", 0, 4).unwrap()
    let port: u16 = running.port()

    // une page ordinaire passe toujours par les routes
    let page_url: string = text::from_i64(try_as<i64>(port).unwrap())
    let mut base = text::StringBuilder::new()
    base.push_str("http://127.0.0.1:")
    base.push_str(&page_url)
    base.push_str("/")
    let base_text: string = base.to_string()
    let page = http::get(&base_text).unwrap()
    expect(page.status == 200 && page.body == "page", "route HTTP ordinaire")

    // deux clients WebSocket en parallèle sur deux salons
    let first_url: string = url_for(port, "/chat/a")
    let second_url: string = url_for(port, "/chat/b")
    let mut one: WebSocket = websocket::connect(&first_url).unwrap()
    let mut two: WebSocket = websocket::connect(&second_url).unwrap()
    expect(text_is(one.receive(), "salon a"), "accueil a")
    expect(text_is(two.receive(), "salon b"), "accueil b")
    one.send_text("-salut").unwrap()
    two.send_text("-coucou").unwrap()
    expect(text_is(one.receive(), "a-salut"), "écho a")
    expect(text_is(two.receive(), "b-coucou"), "écho b")

    // chemin inconnu : une requête d'`Upgrade` suit les routes ordinaires (404)
    let lost_url: string = url_for(port, "/autre")
    expect(websocket::connect(&lost_url).is_err(), "chemin sans route d'upgrade")


    // clients hostiles : chaque violation est refusée avec le bon code
    expect(hostile(port, true, 1, one_byte(0xff)) == 1007, "texte UTF-8 invalide")
    let letter_a: Vec<u8> = one_byte(0x61)
    let letter_b: Vec<u8> = one_byte(0x62)
    let mut reserved: Vec<u8> = websocket::encode_frame(true, 1, &letter_a, Some(0x01020304))
    let lead: u8 = *reserved.get(0)
    reserved.set(0, lead | 0x40)
    expect(attack(port, reserved) == 1002, "bit réservé")
    expect(hostile(port, true, 3, one_byte(0x61)) == 1002, "opcode inconnu")
    expect(hostile(port, true, 9, zeros(126)) == 1002, "ping trop long")
    expect(hostile(port, false, 9, one_byte(0x61)) == 1002, "ping fragmenté")
    expect(hostile(port, true, 0, one_byte(0x61)) == 1002, "continuation orpheline")
    let mut twice: Vec<u8> = websocket::encode_frame(false, 1, &letter_a, Some(0x01020304))
    let second_text: Vec<u8> = websocket::encode_frame(true, 1, &letter_b, Some(0x01020304))
    append_bytes(&mut twice, &second_text)
    expect(attack(port, twice) == 1002, "texte dans un message fragmenté")
    expect(hostile(port, true, 8, one_byte(0x03)) == 1002, "close d'un octet")
    expect(hostile(port, true, 8, two_bytes(0x03, 0xed)) == 1002, "close 1005 sur le fil")
    let two_mib: Vec<u8> = zeros(2097152)
    let giant: Vec<u8> = websocket::encode_frame(true, 2, &two_mib, Some(0x01020304))
    let header: Vec<u8> = first_bytes(&giant, 14)
    expect(attack(port, header) == 1009, "message trop grand")

    // un client qui disparaît au milieu d'une trame ne bloque pas le serveur
    vanish(port)
    let url_alive: string = url_for(port, "/chat/y")
    let mut alive: WebSocket = websocket::connect(&url_alive).unwrap()
    expect(text_is(alive.receive(), "salon y"), "serveur toujours vivant")
    alive.close(1000, "").unwrap()
    let acked = alive.receive()

    one.close(1000, "").unwrap()
    two.close(1000, "").unwrap()
    let a = one.receive()
    let b = two.receive()
    expect(a.is_ok() && b.is_ok(), "fermetures acquittées")
    running.stop()
    print("tout passe")
    return 0
}
"####;

#[test]
fn codec_et_poignee_de_main_websocket() {
    support::verifier("websocket_codec", CODEC);
}

#[test]
fn serveur_websocket_face_a_des_clients_hostiles() {
    support::verifier("websocket_serveur", SERVEUR);
}
