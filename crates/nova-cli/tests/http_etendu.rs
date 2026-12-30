//! `std::http` étendu (nova.md §23.37) : fonctions pures (cookies, formulaires, multipart, plages, types MIME), serveur (fichiers statiques, SSE, intergiciels) face à des clients bruts, client persistant.

mod support;

const FONCTIONS_PURES: &str = r####"
// `std::http` étendu, partie pure (sans socket) : cookies, formulaires,
// multipart, SSE, fichiers statiques (chemins, types, intervalles, validateurs),
// intergiciels (CORS, limiteur, en-têtes), lecture d'une réponse en mémoire,
// sérialisation (injection d'en-têtes, longueurs).
use std::collections::vec::Vec;
use std::http;
use std::http::Header;
use std::http::Request;
use std::http::Response;
use std::http::CookieOptions;
use std::http::CookieError;
use std::http::SameSite;
use std::http::HttpError;
use std::http::files;
use std::http::guard;
use std::http::multipart;
use std::http::sse;
use std::http::multipart::Part;
use std::text;
use std::text::StringBuilder;
use std::time::DateTime;
use std::url::Param;

fn add(request: &mut Request, name: &str, value: &str) {
    request.headers.push(Header { name: String.from(name), value: String.from(value) })
}

fn cookie_error(result: Result<std::io::Done, CookieError>) -> i32 {
    match result {
        Ok(done) => { return 0 },
        Err(e) => {
            match e {
                InvalidName => { return 1 },
                InvalidAttribute => { return 2 },
                Inconsistent => { return 3 },
            }
        },
    }
    return -1
}

fn first_cookie_line(response: &Response) -> string {
    let all: Vec<string> = response.header_all("set-cookie")
    if all.len() == 0 {
        return String.from("<aucun>")
    }
    return String.from(all.get(0))
}

fn test_cookies(failures: &mut i64) {
    let mut response = Response::new(200)
    let mut options = CookieOptions::new()
    check(failures, cookie_error(response.set_cookie("sid", "abc", &options)) == 0, "set_cookie simple")
    check(failures, first_cookie_line(&response) == "sid=abc; Path=/; HttpOnly; SameSite=Lax", "ligne Set-Cookie par défaut")
    options.max_age = Some(3600)
    options.secure = true
    options.domain = String.from("example.com")
    options.same_site = SameSite::Strict
    options.http_only = false
    check(failures, cookie_error(response.set_cookie("theme", "dark", &options)) == 0, "set_cookie complet")
    let all: Vec<string> = response.header_all("Set-Cookie")
    check(failures, all.len() == 2, "deux Set-Cookie indépendants")
    check(failures, *all.get(1) == "theme=dark; Path=/; Domain=example.com; Max-Age=3600; Secure; SameSite=Strict", "attributs dans l'ordre")

    // injection d'en-têtes par la valeur : pourcent-encodée, une seule ligne
    let mut evil = Response::new(200)
    let plain = CookieOptions::new()
    let attack: &str = "x\r\nSet-Cookie: evil=1; Path=/\r\nX-Injected: 1"
    check(failures, cookie_error(evil.set_cookie("a", attack, &plain)) == 0, "valeur avec CRLF acceptée (encodée)")
    let line: string = first_cookie_line(&evil)
    check(failures, !text::contains(&line, "\r") && !text::contains(&line, "\n") && !text::contains(&line, ";x") && text::contains(&line, "%0D%0A"), "CRLF encodé dans la valeur")
    check(failures, evil.header_all("set-cookie").len() == 1 && evil.header("x-injected").is_none(), "aucun en-tête injecté")
    let wire: string = http::response_text(&evil, true, false)
    check(failures, !text::contains(&wire, "\r\nX-Injected") && !text::contains(&wire, "\r\nSet-Cookie: evil"), "rien d'injecté sur le fil")

    // noms refusés
    let mut sink = Response::new(200)
    check(failures, cookie_error(sink.set_cookie("a;b", "v", &plain)) == 1, "nom avec ;")
    check(failures, cookie_error(sink.set_cookie("a\r\nX: y", "v", &plain)) == 1, "nom avec CRLF")
    check(failures, cookie_error(sink.set_cookie("a b", "v", &plain)) == 1, "nom avec espace")
    check(failures, cookie_error(sink.set_cookie("a=b", "v", &plain)) == 1, "nom avec =")
    check(failures, cookie_error(sink.set_cookie("", "v", &plain)) == 1, "nom vide")
    check(failures, sink.header_all("set-cookie").len() == 0, "un refus n'ajoute rien")
    // attributs refusés
    let mut bad_path = CookieOptions::new()
    bad_path.path = String.from("/ok; Domain=evil.com")
    check(failures, cookie_error(sink.set_cookie("a", "v", &bad_path)) == 2, "path avec ;")
    bad_path.path = String.from("relatif")
    check(failures, cookie_error(sink.set_cookie("a", "v", &bad_path)) == 2, "path sans / initial")
    let mut bad_domain = CookieOptions::new()
    bad_domain.domain = String.from("a.com\r\nX: 1")
    check(failures, cookie_error(sink.set_cookie("a", "v", &bad_domain)) == 2, "domain avec CRLF")
    // incohérences
    let mut cross = CookieOptions::new()
    cross.same_site = SameSite::CrossSite
    check(failures, cookie_error(sink.set_cookie("a", "v", &cross)) == 3, "SameSite=None sans Secure")
    cross.secure = true
    check(failures, cookie_error(sink.set_cookie("a", "v", &cross)) == 0, "SameSite=None avec Secure")
    let none_line: string = first_cookie_line(&sink)
    check(failures, text::contains(&none_line, "SameSite=None"), "SameSite=None écrit")
    check(failures, cookie_error(sink.set_cookie("__Host-id", "v", &plain)) == 3, "__Host- sans Secure")
    let mut host = CookieOptions::new()
    host.secure = true
    check(failures, cookie_error(sink.set_cookie("__Host-id", "v", &host)) == 0, "__Host- correct")
    host.domain = String.from("example.com")
    check(failures, cookie_error(sink.set_cookie("__Host-id2", "v", &host)) == 3, "__Host- avec Domain")

    // suppression
    let mut gone = Response::new(200)
    check(failures, cookie_error(gone.delete_cookie("sid")) == 0, "delete_cookie")
    check(failures, first_cookie_line(&gone) == "sid=; Path=/; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite=Lax", "ligne de suppression")
    check(failures, cookie_error(gone.delete_cookie("a;b")) == 1, "delete_cookie nom invalide")
    check(failures, cookie_error(gone.delete_cookie("__Host-s")) == 0, "suppression d'un cookie préfixé")
    let gone_lines: Vec<string> = gone.header_all("set-cookie")
    check(failures, text::contains(gone_lines.get(1), "Secure"), "suppression d'un cookie préfixé : Secure")

    // lecture
    let mut request = Request::new("GET", "/")
    add(&mut request, "Cookie", "a=1; b=hello%20world; c=\"quoted\"; bad; =x; d=%zz")
    add(&mut request, "cookie", "e=5;a=second")
    let jar: Vec<Param> = request.cookies()
    check(failures, jar.len() == 6, "cookies lus (pairs invalides ignorées)")
    check(failures, request.cookie("a").unwrap() == "1", "premier cookie gagnant")
    check(failures, request.cookie("b").unwrap() == "hello world", "valeur décodée")
    check(failures, request.cookie("c").unwrap() == "quoted", "guillemets retirés")
    check(failures, request.cookie("d").unwrap() == "%zz", "pourcent mal formé laissé tel quel")
    check(failures, request.cookie("e").unwrap() == "5", "second en-tête Cookie lu")
    check(failures, request.cookie("absent").is_none(), "cookie absent")
    // aller-retour d'une valeur difficile
    let mut round = Response::new(200)
    let hard: &str = "a b;c,d\"e%f é\\"
    let ok = round.set_cookie("k", hard, &plain)
    let written: string = first_cookie_line(&round)
    let mut back = Request::new("GET", "/")
    let semi: usize = text::find(&written, ";").unwrap()
    let pair: string = text::substring(&written, 0, semi)
    add(&mut back, "Cookie", &pair)
    check(failures, back.cookie("k").unwrap() == hard, "valeur encodée puis relue à l'identique")
    // beaucoup de cookies : borné
    let mut many = StringBuilder::new()
    let mut i: i64 = 0
    while i < 500 {
        many.push_str("c")
        let number: string = text::from_i64(i)
        many.push_str(&number)
        many.push_str("=v; ")
        i += 1
    }
    let mut big = Request::new("GET", "/")
    let many_text: string = many.to_string()
    add(&mut big, "Cookie", &many_text)
    check(failures, big.cookies().len() == 200, "au plus 200 cookies lus")
}

fn test_forms(failures: &mut i64) {
    let mut request = Request::new("POST", "/")
    add(&mut request, "Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
    request.body = String.from("a=1&b=x+y%21&a=2&c&=v&d=%zz")
    let form: Vec<Param> = request.form()
    check(failures, form.len() == 6, "champs du formulaire")
    check(failures, request.form_get("a").unwrap() == "1", "premier champ a")
    check(failures, request.form_get("b").unwrap() == "x y!", "valeur décodée (+ et %)")
    check(failures, request.form_get("c").unwrap() == "", "champ sans valeur")
    check(failures, request.form_get("d").unwrap() == "%zz", "% mal formé laissé")
    check(failures, request.form_get("zzz").is_none(), "champ absent")
    check(failures, request.content_type() == "application/x-www-form-urlencoded", "content_type sans paramètres")
    let mut other = Request::new("POST", "/")
    add(&mut other, "Content-Type", "application/json")
    other.body = String.from("a=1")
    check(failures, other.form().len() == 0, "autre type : pas de formulaire")
    let bare = Request::new("POST", "/")
    check(failures, bare.form().len() == 0 && bare.content_type() == "", "sans Content-Type")
    let mut upper = Request::new("POST", "/")
    add(&mut upper, "content-type", "Application/X-WWW-Form-Urlencoded")
    upper.body = String.from("k=v")
    check(failures, upper.form_get("k").unwrap() == "v", "type de média insensible à la casse")
}

fn field(out: &mut StringBuilder, boundary: &str, disposition: &str, kind: &str, data: &str) {
    out.push_str("--")
    out.push_str(boundary)
    out.push_str("\r\nContent-Disposition: ")
    out.push_str(disposition)
    out.push_str("\r\n")
    if text::trim(kind) != "" {
        out.push_str("Content-Type: ")
        out.push_str(kind)
        out.push_str("\r\n")
    }
    out.push_str("\r\n")
    out.push_str(data)
    out.push_str("\r\n")
}

fn binary_blob() -> string {
    let mut out = StringBuilder::new()
    out.push_str("ab")
    out.push_byte(0)
    out.push_str("cd\r\n--XYZ not a delimiter\r\n-- \r\n")
    out.push_byte(255)
    out.push_byte(128)
    out.push_byte(10)
    out.push_byte(13)
    out.push_byte(0)
    return out.to_string()
}

fn mp_error(result: Result<Vec<Part>, HttpError>) -> i32 {
    match result {
        Ok(parts) => { return 0 },
        Err(e) => {
            match e {
                Malformed => { return 1 },
                TooLarge => { return 2 },
                HeaderTooLarge => { return 3 },
                Network(io) => { return 4 },
                Closed => { return 5 },
                Unsupported => { return 6 },
                BadUrl(u) => { return 7 },
            }
        },
    }
    return -1
}

fn mp_code(kind: &str, body: &str) -> i32 {
    return mp_error(multipart::parse(kind, body))
}

fn mp_code_sb(kind: &str, body: &StringBuilder) -> i32 {
    let wire: string = body.to_string()
    return mp_code(kind, &wire)
}

fn mp_count(kind: &str, body: &str) -> i64 {
    match multipart::parse(kind, body) {
        Ok(parts) => { return try_as<i64>(parts.len()).unwrap() },
        Err(e) => { return -1 },
    }
    return -2
}

fn test_multipart(failures: &mut i64) {
    let blob: string = binary_blob()
    let mut body = StringBuilder::new()
    body.push_str("préambule ignoré\r\n")
    field(&mut body, "XYZ", "form-data; name=\"title\"", "", "bonjour")
    field(&mut body, "XYZ", "form-data; name=\"file\"; filename=\"a.bin\"", "application/octet-stream", &blob)
    field(&mut body, "XYZ", "form-data; name=\"vide\"; filename=\"\"", "application/octet-stream", "")
    field(&mut body, "XYZ", "form-data; name=\"chemin\"; filename=\"C:\\fakepath\\evil.txt\"", "text/plain", "x")
    field(&mut body, "XYZ", "form-data; name=\"relatif\"; filename=\"../../etc/passwd\"", "text/plain", "y")
    field(&mut body, "XYZ", "form-data; name=\"guillemet\"; filename=\"a \\\"b\\\"; c.txt\"", "text/plain", "z")
    body.push_str("--XYZ--\r\népilogue ignoré")
    let text_body: string = body.to_string()
    let kind: &str = "multipart/form-data; boundary=XYZ"
    check(failures, mp_code(kind, &text_body) == 0, "multipart analysé")
    let parts: Vec<Part> = multipart::parse(kind, &text_body).unwrap()
    check(failures, parts.len() == 6, "six parties")
    check(failures, parts.get(0).name == "title" && parts.get(0).data == "bonjour" && parts.get(0).filename.is_none() && parts.get(0).content_type.is_none(), "champ texte")
    check(failures, parts.get(1).name == "file" && parts.get(1).filename.is_some() && parts.get(1).content_type.is_some(), "partie fichier")
    let file_part: &Part = parts.get(1)
    check(failures, file_part.data == blob && mem.str_len(&file_part.data) == mem.str_len(&blob), "contenu binaire octet pour octet")
    check(failures, parts.get(1).filename.as_ref().unwrap() == "a.bin", "nom de fichier")
    check(failures, parts.get(1).content_type.as_ref().unwrap() == "application/octet-stream", "type de la partie")
    check(failures, parts.get(2).filename.as_ref().unwrap() == "" && parts.get(2).data == "", "fichier vide (aucun fichier choisi)")
    check(failures, parts.get(3).filename.as_ref().unwrap() == "evil.txt", "chemin Windows ramené au nom")
    check(failures, parts.get(4).filename.as_ref().unwrap() == "passwd", "../ ramené au nom")
    check(failures, parts.get(5).filename.as_ref().unwrap() == "a \"b\"; c.txt", "guillemets échappés et ; dans le nom")
    // via la requête
    let mut request = Request::new("POST", "/")
    add(&mut request, "Content-Type", "multipart/form-data; boundary=\"XYZ\"")
    request.body = String.from(&text_body)
    let via_request: Vec<Part> = request.multipart().unwrap()
    check(failures, via_request.len() == 6, "Request::multipart (délimiteur entre guillemets)")

    // erreurs
    check(failures, mp_code("text/plain", &text_body) == 1, "mauvais type")
    check(failures, mp_code("multipart/form-data", &text_body) == 1, "délimiteur absent")
    check(failures, mp_code("multipart/form-data; boundary=", &text_body) == 1, "délimiteur vide")
    let long: &str = "multipart/form-data; boundary=0123456789012345678901234567890123456789012345678901234567890123456789012345"
    check(failures, mp_code(long, &text_body) == 1, "délimiteur de plus de 70 octets")
    check(failures, mp_code("multipart/form-data; boundary=a\"b", &text_body) == 1, "délimiteur à octet interdit")
    check(failures, mp_code(kind, "") == 1, "corps vide")
    check(failures, mp_code(kind, "pas du multipart") == 1, "corps sans délimiteur")
    let mut cut = StringBuilder::new()
    field(&mut cut, "XYZ", "form-data; name=\"a\"", "", "1")
    check(failures, mp_code_sb(kind, &cut) == 1, "délimiteur de fin absent")
    let mut nameless = StringBuilder::new()
    nameless.push_str("--XYZ\r\nContent-Disposition: form-data\r\n\r\nx\r\n--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &nameless) == 1, "partie sans name")
    let mut noheader = StringBuilder::new()
    noheader.push_str("--XYZ\r\n\r\nx\r\n--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &noheader) == 1, "partie sans en-têtes")
    let mut badline = StringBuilder::new()
    badline.push_str("--XYZ\r\nContent-Disposition form-data; name=\"a\"\r\n\r\nx\r\n--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &badline) == 1, "ligne d'en-tête sans deux-points")
    let mut notblank = StringBuilder::new()
    notblank.push_str("--XYZ\r\nContent-Disposition: form-data; name=\"a\"\r\nx\r\n--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &notblank) == 1, "pas de ligne vide après les en-têtes")
    let mut notform = StringBuilder::new()
    notform.push_str("--XYZ\r\nContent-Disposition: attachment; name=\"a\"\r\n\r\nx\r\n--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &notform) == 1, "disposition autre que form-data")
    let mut nulname = StringBuilder::new()
    nulname.push_str("--XYZ\r\nContent-Disposition: form-data; name=\"a")
    nulname.push_byte(0)
    nulname.push_str("b\"\r\n\r\nx\r\n--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &nulname) == 1, "NUL dans le nom")
    // bornes
    let mut limits = multipart::Limits::new()
    limits.max_parts = 2
    check(failures, mp_error(multipart::parse_with(kind, &text_body, &limits)) == 2, "trop de parties")
    let mut limits2 = multipart::Limits::new()
    limits2.max_part_bytes = 5
    check(failures, mp_error(multipart::parse_with(kind, &text_body, &limits2)) == 2, "partie trop grande")
    let mut limits3 = multipart::Limits::new()
    limits3.max_headers = 1
    let mut headers = StringBuilder::new()
    headers.push_str("--XYZ\r\nContent-Disposition: form-data; name=\"a\"\r\nX-A: 1\r\nX-B: 2\r\n\r\nx\r\n--XYZ--\r\n")
    let headers_text: string = headers.to_string()
    check(failures, mp_error(multipart::parse_with(kind, &headers_text, &limits3)) == 3, "trop d'en-têtes de partie")
    let mut zero = StringBuilder::new()
    zero.push_str("--XYZ--\r\n")
    let zero_text: string = zero.to_string()
    check(failures, mp_count(kind, &zero_text) == 0, "aucune partie")
    // 100 parties acceptées, 101 refusées
    let mut hundred = StringBuilder::new()
    let mut n: i64 = 0
    while n < 101 {
        field(&mut hundred, "XYZ", "form-data; name=\"f\"", "", "v")
        n += 1
    }
    hundred.push_str("--XYZ--\r\n")
    check(failures, mp_code_sb(kind, &hundred) == 2, "101 parties : refusé par défaut")
    // un délimiteur de partie qui contient d'autres octets : « XYZ » n'est pas « XYZW »
    let mut prefix = StringBuilder::new()
    field(&mut prefix, "XYZ", "form-data; name=\"a\"", "", "avant\r\n--XYZW\r\napres")
    prefix.push_str("--XYZ--\r\n")
    let prefix_text: string = prefix.to_string()
    let kept: Vec<Part> = multipart::parse(kind, &prefix_text).unwrap()
    check(failures, kept.len() == 1 && kept.get(0).data == "avant\r\n--XYZW\r\napres", "un autre délimiteur plus long n'est pas la fin")
}

fn test_sse(failures: &mut i64) {
    check(failures, sse::format_event("", "tick", "1") == "event: tick\ndata: 1\n\n", "événement simple")
    check(failures, sse::format_event("", "", "a\nb\r\nc\rd") == "data: a\ndata: b\ndata: c\ndata: d\n\n", "données multilignes : un data: par ligne")
    check(failures, sse::format_event("7", "m", "x") == "id: 7\nevent: m\ndata: x\n\n", "id et event")
    check(failures, sse::format_event("", "", "") == "data: \n\n", "donnée vide")
    check(failures, sse::format_event("", "", "fin\n") == "data: fin\ndata: \n\n", "saut de ligne final")
    check(failures, sse::format_event("", "a\nb: c\ndata: x", "d") == "event: a b: c data: x\ndata: d\n\n", "event avec saut de ligne : neutralisé")
    check(failures, sse::format_event("1\r\nretry: 5", "", "d") == "id: 1  retry: 5\ndata: d\n\n", "id avec CRLF : neutralisé")
    check(failures, sse::format_comment("keepalive") == ": keepalive\n\n", "commentaire")
    check(failures, sse::format_comment("a\nb") == ": a\n: b\n\n", "commentaire multiligne")
    let mut head = Response::new(200)
    sse::fill_head(&mut head)
    head.set_header("Content-Length", "12")
    head.set_header("Access-Control-Allow-Origin", "*")
    let wire: string = sse::head_wire(&head)
    check(failures, text::starts_with(&wire, "HTTP/1.1 200 OK\r\n") && text::ends_with(&wire, "\r\n\r\n"), "ligne d'état et fin d'en-têtes")
    check(failures, text::contains(&wire, "Content-Type: text/event-stream\r\n") && text::contains(&wire, "Cache-Control: no-cache\r\n") && text::contains(&wire, "Connection: keep-alive\r\n"), "en-têtes du flux")
    check(failures, !text::contains(&wire, "Content-Length") && !text::contains(&wire, "chunked"), "sans longueur ni chunked")
    check(failures, text::contains(&wire, "Access-Control-Allow-Origin: *\r\n"), "en-têtes ajoutés conservés")
}

fn plan_status(failures: &mut i64, headers: Vec<Header>, what: &str, status: u16, start: i64, length: i64) {
    let plan = files::evaluate(&headers, "\"1f-2a\"", "Sun, 06 Nov 1994 08:49:37 GMT", 784111777, 100)
    check(failures, plan.status == status && plan.start == start && plan.length == length, what)
}

fn hv(name: &str, value: &str) -> Vec<Header> {
    let mut out: Vec<Header> = Vec::new()
    out.push(Header { name: String.from(name), value: String.from(value) })
    return out
}

fn clean_status(raw: &str, dotfiles: bool) -> i64 {
    match files::clean_relative(raw, dotfiles) {
        Ok(path) => { return 0 },
        Err(status) => { return status as i64 },
    }
    return -1
}

fn clean_path(raw: &str) -> string {
    match files::clean_relative(raw, false) {
        Ok(path) => { return path },
        Err(status) => { return text::from_i64(status as i64) },
    }
    return String.from("?")
}

fn clean_path_dots(raw: &str) -> string {
    match files::clean_relative(raw, true) {
        Ok(path) => { return path },
        Err(status) => { return text::from_i64(status as i64) },
    }
    return String.from("?")
}

fn range_text(spec: &str, size: i64) -> string {
    let r = files::parse_range(spec, size)
    let mut out = StringBuilder::new()
    let kind: string = text::from_i64(r.kind as i64)
    let start: string = text::from_i64(r.start)
    let end: string = text::from_i64(r.end)
    out.push_str(&kind)
    out.push_str(":")
    out.push_str(&start)
    out.push_str("-")
    out.push_str(&end)
    return out.to_string()
}

fn test_files(failures: &mut i64) {
    // chemins
    check(failures, clean_path("/a/b.txt") == "a/b.txt", "chemin simple")
    check(failures, clean_path("") == "" && clean_path("/") == "", "racine")
    check(failures, clean_path("//etc//passwd") == "etc/passwd", "// ne donne jamais un chemin absolu")
    check(failures, clean_path("/./a/./b") == "a/b", "segments . ignorés")
    check(failures, clean_path("/a%20b/c") == "a b/c", "pourcent-décodage")
    check(failures, clean_path("/%2fetc%2fpasswd") == "etc/passwd", "%2f décodé : toujours sous la racine")
    check(failures, clean_status("/../../etc/passwd", false) == 403, "../ refusé")
    check(failures, clean_status("/a/../../b", false) == 403, "a/../.. refusé")
    check(failures, clean_status("/%2e%2e/%2e%2e/etc/passwd", false) == 403, "%2e%2e refusé")
    check(failures, clean_status("/%2E%2e/x", false) == 403, "%2E%2e refusé")
    check(failures, clean_status("/..%2f..%2fetc%2fpasswd", false) == 403, "..%2f refusé")
    check(failures, clean_status("/%2e%2e%5c%2e%2e%5cwindows", false) == 403, "..\\ (%5c) refusé")
    check(failures, clean_status("/a\\b", false) == 403, "antislash refusé")
    check(failures, clean_status("/%00", false) == 400, "NUL refusé")
    check(failures, clean_status("/a%00.txt", false) == 400, "NUL au milieu refusé")
    check(failures, clean_status("/a%0d%0ab", false) == 400, "CRLF refusé")
    check(failures, clean_status("/%zz", false) == 400, "% mal formé refusé")
    check(failures, clean_status("/%", false) == 400, "% seul refusé")
    check(failures, clean_status("/.env", false) == 404 && clean_status("/a/.git/config", false) == 404, "fichiers cachés refusés par défaut")
    check(failures, clean_status("/.env", true) == 0, "fichiers cachés permis sur demande")
    check(failures, clean_status("/%252e%252e/x", false) == 0 && clean_path("/%252e%252e/x") == "%2e%2e/x", "double encodage : décodé une seule fois (nom littéral)")
    check(failures, clean_path("/...") == "404" && clean_path_dots("/...") == "..." && clean_path("/a./b..") == "a./b..", "points sans signification (\"...\" est un nom caché)")

    // préfixe
    let options = files::StaticOptions::new()
    let m = files::new_mount("static/", "/tmp", &options)
    check(failures, m.prefix == "/static", "préfixe normalisé")
    check(failures, files::under_prefix(&m, "/static") && files::under_prefix(&m, "/static/a") && !files::under_prefix(&m, "/staticx") && !files::under_prefix(&m, "/other"), "préfixe : frontières de segment")
    let root = files::new_mount("/", "/tmp", &options)
    check(failures, root.prefix == "" && files::under_prefix(&root, "/anything"), "montage à la racine")

    // types MIME
    check(failures, files::mime_for("a/index.html") == "text/html; charset=utf-8", "mime html")
    check(failures, files::mime_for("x.CSS") == "text/css; charset=utf-8", "mime css (majuscules)")
    check(failures, files::mime_for("app.js") == "text/javascript; charset=utf-8", "mime js")
    check(failures, files::mime_for("d.json") == "application/json", "mime json")
    check(failures, files::mime_for("a.png") == "image/png" && files::mime_for("a.jpg") == "image/jpeg" && files::mime_for("a.jpeg") == "image/jpeg" && files::mime_for("a.gif") == "image/gif", "mime images")
    check(failures, files::mime_for("a.svg") == "image/svg+xml" && files::mime_for("favicon.ico") == "image/x-icon", "mime svg, ico")
    check(failures, files::mime_for("a.txt") == "text/plain; charset=utf-8" && files::mime_for("m.wasm") == "application/wasm" && files::mime_for("d.pdf") == "application/pdf" && files::mime_for("f.woff2") == "font/woff2", "mime txt, wasm, pdf, woff2")
    check(failures, files::mime_for("archive.tar.gz") == "application/gzip" && files::mime_for("noext") == "application/octet-stream" && files::mime_for("a.inconnu") == "application/octet-stream", "mime inconnu")
    check(failures, files::mime_for("dir.html/readme") == "application/octet-stream" && files::mime_for(".htaccess") == "application/octet-stream", "extension du dernier segment seulement")

    // dates et validateurs
    let moment = DateTime::from_unix(784111777)
    check(failures, moment.to_http_date() == "Sun, 06 Nov 1994 08:49:37 GMT", "date de référence")
    check(failures, files::parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap() == 784111777, "lecture d'une date HTTP")
    check(failures, files::parse_http_date("Sunday, 06-Nov-94 08:49:37 GMT").is_none() && files::parse_http_date("n'importe quoi").is_none() && files::parse_http_date("").is_none(), "formats obsolètes ou faux : None")
    check(failures, files::parse_http_date("Sun, 31 Feb 1994 08:49:37 GMT").is_none() && files::parse_http_date("Sun, 06 Nov 1994 25:49:37 GMT").is_none(), "dates impossibles : None")
    check(failures, files::parse_http_date("Sun, 06 Xxx 1994 08:49:37 GMT").is_none() && files::parse_http_date("Sun, 06 Nov 1994 08:49:37 UTC").is_none(), "mois ou fuseau inconnus : None")
    check(failures, files::hex_of(0) == "0" && files::hex_of(255) == "ff" && files::hex_of(4096) == "1000", "hexadécimal")
    check(failures, files::etag_of(255, 4096) == "\"ff-1000\"", "ETag")
    check(failures, files::etag_matches("\"a\", \"b\"", "\"b\"", true) && files::etag_matches("*", "\"b\"", true) && !files::etag_matches("\"a\"", "\"b\"", true), "listes d'ETag")
    check(failures, files::etag_matches("W/\"b\"", "\"b\"", true) && !files::etag_matches("W/\"b\"", "\"b\"", false), "comparaison faible / forte")

    // intervalles
    check(failures, range_text("bytes=0-9", 100) == "1:0-9", "0-9")
    check(failures, range_text("bytes=10-", 100) == "1:10-99", "10-")
    check(failures, range_text("bytes=-10", 100) == "1:90-99", "-10 (suffixe)")
    check(failures, range_text("bytes=-500", 100) == "1:0-99", "suffixe plus long que le fichier")
    check(failures, range_text("bytes=90-500", 100) == "1:90-99", "fin au-delà : ramenée")
    check(failures, range_text("bytes=99-99", 100) == "1:99-99", "dernier octet")
    check(failures, range_text("  BYTES=5-6 ", 100) == "1:5-6", "unité insensible à la casse")
    check(failures, range_text("bytes=100-", 100) == "2:0-0", "début = taille : 416")
    check(failures, range_text("bytes=100-200", 100) == "2:0-0", "début au-delà : 416")
    check(failures, range_text("bytes=5-2", 100) == "2:0-0", "fin avant début : 416")
    check(failures, range_text("bytes=-0", 100) == "2:0-0", "suffixe nul : 416")
    check(failures, range_text("bytes=abc", 100) == "2:0-0" && range_text("bytes=", 100) == "2:0-0" && range_text("bytes=a-b", 100) == "2:0-0" && range_text("bytes=--5", 100) == "2:0-0" && range_text("bytes=1-2-3", 100) == "2:0-0", "syntaxe fausse : 416")
    check(failures, range_text("bytes=0-0", 0) == "2:0-0" && range_text("bytes=-5", 0) == "2:0-0", "fichier vide : 416")
    check(failures, range_text("bytes=0-1,5-6", 100) == "0:0-0", "plusieurs intervalles : ignoré")
    check(failures, range_text("items=0-1", 100) == "0:0-0" && range_text("", 100) == "0:0-0", "autre unité : ignoré")
    check(failures, range_text("bytes=99999999999999999999-", 100) == "2:0-0", "nombre énorme : 416")
    check(failures, range_text("bytes=0-9223372036854775807", 100) == "2:0-0" || range_text("bytes=0-9223372036854775807", 100) == "1:0-99", "borne énorme : sans débordement")

    // décision conditionnelle
    plan_status(failures, Vec::new(), "sans condition : 200", 200, 0, 100)
    plan_status(failures, hv("If-None-Match", "\"1f-2a\""), "If-None-Match identique : 304", 304, 0, 0)
    plan_status(failures, hv("If-None-Match", "\"x\", W/\"1f-2a\""), "If-None-Match faible dans une liste : 304", 304, 0, 0)
    plan_status(failures, hv("If-None-Match", "*"), "If-None-Match * : 304", 304, 0, 0)
    plan_status(failures, hv("If-None-Match", "\"autre\""), "If-None-Match différent : 200", 200, 0, 100)
    plan_status(failures, hv("If-Modified-Since", "Sun, 06 Nov 1994 08:49:37 GMT"), "If-Modified-Since égal : 304", 304, 0, 0)
    plan_status(failures, hv("If-Modified-Since", "Mon, 07 Nov 1994 08:49:37 GMT"), "If-Modified-Since plus récent : 304", 304, 0, 0)
    plan_status(failures, hv("If-Modified-Since", "Sat, 05 Nov 1994 08:49:37 GMT"), "If-Modified-Since plus ancien : 200", 200, 0, 100)
    plan_status(failures, hv("If-Modified-Since", "pas une date"), "If-Modified-Since illisible : 200", 200, 0, 100)
    let mut both: Vec<Header> = hv("If-None-Match", "\"autre\"")
    both.push(Header { name: String.from("If-Modified-Since"), value: String.from("Mon, 07 Nov 1994 08:49:37 GMT") })
    plan_status(failures, both, "If-None-Match l'emporte sur If-Modified-Since", 200, 0, 100)
    plan_status(failures, hv("If-Match", "\"autre\""), "If-Match faux : 412", 412, 0, 0)
    plan_status(failures, hv("If-Match", "\"1f-2a\""), "If-Match vrai : 200", 200, 0, 100)
    plan_status(failures, hv("If-Unmodified-Since", "Sat, 05 Nov 1994 08:49:37 GMT"), "If-Unmodified-Since dépassé : 412", 412, 0, 0)
    plan_status(failures, hv("Range", "bytes=10-19"), "Range : 206", 206, 10, 10)
    plan_status(failures, hv("Range", "bytes=200-"), "Range hors fichier : 416", 416, 0, 0)
    plan_status(failures, hv("Range", "bytes=0-1,4-5"), "Range multiple : 200 entier", 200, 0, 100)
    let mut ifrange: Vec<Header> = hv("Range", "bytes=10-19")
    ifrange.push(Header { name: String.from("If-Range"), value: String.from("\"1f-2a\"") })
    plan_status(failures, ifrange, "If-Range ETag identique : 206", 206, 10, 10)
    let mut ifrange2: Vec<Header> = hv("Range", "bytes=10-19")
    ifrange2.push(Header { name: String.from("If-Range"), value: String.from("\"périmé\"") })
    plan_status(failures, ifrange2, "If-Range ETag différent : 200 entier", 200, 0, 100)
    let mut ifrange3: Vec<Header> = hv("Range", "bytes=10-19")
    ifrange3.push(Header { name: String.from("If-Range"), value: String.from("Sun, 06 Nov 1994 08:49:37 GMT") })
    plan_status(failures, ifrange3, "If-Range date identique : 206", 206, 10, 10)
    let mut ifrange4: Vec<Header> = hv("Range", "bytes=10-19")
    ifrange4.push(Header { name: String.from("If-Range"), value: String.from("W/\"1f-2a\"") })
    plan_status(failures, ifrange4, "If-Range faible : 200 entier", 200, 0, 100)
    let mut cond_range: Vec<Header> = hv("Range", "bytes=10-19")
    cond_range.push(Header { name: String.from("If-None-Match"), value: String.from("\"1f-2a\"") })
    plan_status(failures, cond_range, "304 avant Range", 304, 0, 0)
}

fn preflight(cors: &guard::Cors, method: &str, origin: &str, with_method: bool) -> Option<Response> {
    let request = origin_request(method, origin, with_method)
    return guard::cors_preflight(cors, &request)
}

fn apply_cors(cors: &guard::Cors, origin: &str, response: &mut Response) {
    let request = origin_request("GET", origin, false)
    guard::cors_apply(cors, &request, response)
}

fn limited(limit: &guard::RateLimit, key: &str, now: i64) -> i64 {
    return limit.check(key, now)
}

fn origin_request(method: &str, origin: &str, with_method: bool) -> Request {
    let mut request = Request::new(method, "/x")
    add(&mut request, "Origin", origin)
    if with_method {
        add(&mut request, "Access-Control-Request-Method", "POST")
    }
    return request
}

fn test_guard(failures: &mut i64) {
    // limiteur : fenêtre fixe
    let limit = guard::RateLimit::new(3, 1000)
    check(failures, limited(&limit, "1.2.3.4", 0) == 0 && limited(&limit, "1.2.3.4", 10) == 0 && limited(&limit, "1.2.3.4", 20) == 0, "trois requêtes passent")
    check(failures, limited(&limit, "1.2.3.4", 30) == 1, "la quatrième est refusée (Retry-After 1)")
    check(failures, limited(&limit, "1.2.3.4", 900) == 1, "toujours refusée dans la fenêtre")
    check(failures, limited(&limit, "5.6.7.8", 30) == 0, "une autre IP est indépendante")
    check(failures, limited(&limit, "1.2.3.4", 1000) == 0, "fenêtre échue : compteur remis à zéro")
    check(failures, limited(&limit, "1.2.3.4", 1001) == 0 && limited(&limit, "1.2.3.4", 1002) == 0 && limited(&limit, "1.2.3.4", 1003) == 1, "nouvelle fenêtre : trois de plus")
    let slow = guard::RateLimit::new(1, 5000)
    check(failures, limited(&slow, "ip", 0) == 0 && limited(&slow, "ip", 1) == 5 && limited(&slow, "ip", 2500) == 3, "Retry-After arrondi vers le haut")
    let wide = guard::RateLimit::new(1, 0)
    check(failures, limited(&wide, "ip", 0) == 0 && limited(&wide, "ip", 1) >= 1, "fenêtre nulle : valeur par défaut")
    // beaucoup de clients : la table reste bornée et correcte
    let many = guard::RateLimit::new(1, 1000)
    let mut i: i64 = 0
    let mut refused: i64 = 0
    while i < 25000 {
        let key: string = text::from_i64(i)
        if many.check(&key, 5) != 0 {
            refused += 1
        }
        i += 1
    }
    check(failures, refused == 0, "25 000 clients distincts : aucun refusé à tort")
    check(failures, many.check("0", 5) == 0 || many.check("0", 5) >= 1, "table vidée sans erreur")

    // CORS
    let mut cors = guard::Cors::new("https://a.example, https://b.example", "GET, POST", "Content-Type")
    let pre = preflight(&cors, "OPTIONS", "https://b.example", true)
    check(failures, pre.is_some(), "préflight reconnu")
    let answer: Response = pre.unwrap()
    check(failures, answer.status == 204 && answer.header("Access-Control-Allow-Origin").unwrap() == "https://b.example", "préflight : origine renvoyée")
    check(failures, answer.header("Access-Control-Allow-Methods").unwrap() == "GET, POST" && answer.header("Access-Control-Allow-Headers").unwrap() == "Content-Type" && answer.header("Access-Control-Max-Age").unwrap() == "600", "préflight : méthodes, en-têtes, durée")
    check(failures, answer.header("Vary").unwrap() == "Origin", "préflight : Vary: Origin")
    let refused_pre = preflight(&cors, "OPTIONS", "https://evil.example", true).unwrap()
    check(failures, refused_pre.status == 204 && refused_pre.header("Access-Control-Allow-Origin").is_none() && refused_pre.header("Access-Control-Allow-Methods").is_none(), "préflight d'une origine inconnue : aucun en-tête CORS")
    check(failures, preflight(&cors, "OPTIONS", "https://a.example", false).is_none(), "OPTIONS sans Access-Control-Request-Method : pas un préflight")
    check(failures, preflight(&cors, "GET", "https://a.example", true).is_none(), "GET n'est pas un préflight")
    let bare_options = Request::new("OPTIONS", "/")
    check(failures, guard::cors_preflight(&cors, &bare_options).is_none(), "OPTIONS sans Origin")
    let mut plain = Response::text(200, "ok")
    apply_cors(&cors, "https://a.example", &mut plain)
    check(failures, plain.header("Access-Control-Allow-Origin").unwrap() == "https://a.example" && plain.header("Vary").unwrap() == "Origin", "requête simple : origine permise")
    let mut denied = Response::text(200, "ok")
    apply_cors(&cors, "https://evil.example", &mut denied)
    check(failures, denied.header("Access-Control-Allow-Origin").is_none(), "requête simple : origine refusée")
    let mut noorigin = Response::text(200, "ok")
    let bare_get = Request::new("GET", "/")
    guard::cors_apply(&cors, &bare_get, &mut noorigin)
    check(failures, noorigin.header("Access-Control-Allow-Origin").is_none(), "sans Origin : rien")
    let star = guard::Cors::new("*", "GET", "*")
    let mut starred = Response::text(200, "ok")
    apply_cors(&star, "https://x.example", &mut starred)
    check(failures, starred.header("Access-Control-Allow-Origin").unwrap() == "*" && starred.header("Vary").is_none(), "* : pas de Vary")
    cors.credentials = true
    let mut cred = Response::text(200, "ok")
    let creds_cors = guard::Cors { enabled: true, origins: String.from("*"), methods: String.from("GET"), headers: String.from(""), credentials: true, max_age: 0 }
    apply_cors(&creds_cors, "https://x.example", &mut cred)
    check(failures, cred.header("Access-Control-Allow-Origin").unwrap() == "https://x.example" && cred.header("Access-Control-Allow-Credentials").unwrap() == "true", "* avec identifiants : origine renvoyée, jamais *")
    let off = guard::Cors::disabled()
    check(failures, preflight(&off, "OPTIONS", "https://a.example", true).is_none(), "CORS inactif")
    let mut untouched = Response::text(200, "ok")
    apply_cors(&off, "https://a.example", &mut untouched)
    check(failures, untouched.header("Access-Control-Allow-Origin").is_none(), "CORS inactif : rien posé")

    // en-têtes de sécurité
    let sec = guard::Security { enabled: true, csp: String.from("default-src 'self'") }
    let mut secured = Response::text(200, "ok")
    secured.set_header("X-Frame-Options", "SAMEORIGIN")
    guard::security_apply(&sec, &mut secured)
    check(failures, secured.header("X-Content-Type-Options").unwrap() == "nosniff" && secured.header("Referrer-Policy").unwrap() == "no-referrer", "en-têtes de sécurité")
    check(failures, secured.header("X-Frame-Options").unwrap() == "SAMEORIGIN", "un en-tête déjà posé n'est pas écrasé")
    check(failures, secured.header("Content-Security-Policy").unwrap() == "default-src 'self'", "CSP")
    let mut bare = Response::text(200, "ok")
    let disabled = guard::Security::disabled()
    guard::security_apply(&disabled, &mut bare)
    check(failures, bare.header("X-Content-Type-Options").is_none(), "inactifs : rien")

    // journal
    check(failures, guard::log_line("127.0.0.1", "GET", "/a?b", 200, 3) == "127.0.0.1 GET /a?b 200 3ms", "ligne de journal")
    check(failures, guard::log_line("::1", "GET", "/a\r\nFAUX 200 0ms\r\n", 404, 0) == "::1 GET /a??FAUX 200 0ms?? 404 0ms", "octets de contrôle remplacés dans le journal")
}

fn error_code(result: Result<Response, HttpError>) -> i32 {
    match result {
        Ok(response) => { return 0 },
        Err(e) => {
            match e {
                Malformed => { return 1 },
                TooLarge => { return 2 },
                HeaderTooLarge => { return 3 },
                Network(io) => { return 4 },
                Closed => { return 5 },
                Unsupported => { return 6 },
                BadUrl(u) => { return 7 },
            }
        },
    }
    return -1
}

fn parse_code(input: &str) -> i32 {
    return error_code(http::parse_response_text(input))
}

fn parse_code_sb(input: &StringBuilder) -> i32 {
    let wire: string = input.to_string()
    return parse_code(&wire)
}

fn test_parse_response(failures: &mut i64) {
    let simple = http::parse_response_text("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/plain\r\n\r\nhello")
    check(failures, simple.is_ok(), "Content-Length")
    let r: Response = simple.unwrap()
    check(failures, r.status == 200 && r.body == "hello" && r.header("content-type").unwrap() == "text/plain", "statut, corps, en-tête")
    let extra = http::parse_response_text("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokHTTP/1.1 200 OK\r\n").unwrap()
    check(failures, extra.body == "ok", "octets en trop ignorés")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc") == 5, "corps tronqué : Closed")
    let chunked = http::parse_response_text("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n monde\r\n0\r\nX-Trailer: 1\r\n\r\n").unwrap()
    check(failures, chunked.body == "hello monde", "chunked avec extension et trailer")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n") == 5, "chunked tronqué : Closed")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nx\r\n0\r\n\r\n") == 1, "taille de bloc invalide")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcde\r\n0\r\n\r\n") == 1, "bloc plus long que sa taille")
    let tocl = http::parse_response_text("HTTP/1.1 200 OK\r\nServer: x\r\n\r\ncorps jusqu'à la fin").unwrap()
    check(failures, tocl.body == "corps jusqu'à la fin", "sans longueur : jusqu'à la fin du texte")
    let nobody = http::parse_response_text("HTTP/1.1 204 No Content\r\nContent-Length: 5\r\n\r\nabcde").unwrap()
    check(failures, nobody.status == 204 && nobody.body == "", "204 : pas de corps")
    let unmod = http::parse_response_text("HTTP/1.1 304 Not Modified\r\nETag: \"a\"\r\n\r\n").unwrap()
    check(failures, unmod.status == 304 && unmod.body == "", "304 : pas de corps")
    let interim = http::parse_response_text("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 1\r\n\r\nx").unwrap()
    check(failures, interim.status == 201 && interim.body == "x", "réponse intermédiaire 100 passée")
    let cookies = http::parse_response_text("HTTP/1.0 200 OK\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Length: 0\r\n\r\n").unwrap()
    check(failures, cookies.header_all("set-cookie").len() == 2, "Set-Cookie répétés conservés")
    check(failures, parse_code("") == 5, "texte vide : Closed")
    check(failures, parse_code("HTTP/1.1 200 OK") == 5, "ligne d'état sans fin : Closed")
    check(failures, parse_code("pas http\r\n\r\n") == 1, "ligne d'état invalide")
    check(failures, parse_code("HTTP/1.1 abc OK\r\n\r\n") == 1 && parse_code("HTTP/1.1 99 X\r\n\r\n") == 1 && parse_code("HTTP/1.1 600 X\r\n\r\n") == 1, "code invalide")
    check(failures, parse_code("HTTP/2.0 200 OK\r\n\r\n") == 1 || parse_code("HTTP/2.0 200 OK\r\n\r\n") == 6, "version inconnue refusée")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab") == 1, "Content-Length en conflit")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nab") == 0, "Content-Length répété mais identique")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n") == 1, "Content-Length avec chunked")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n") == 1, "Transfer-Encoding autre que chunked seul")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\nab") == 1 && parse_code("HTTP/1.1 200 OK\r\nContent-Length: 0x2\r\n\r\nab") == 1 && parse_code("HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n") == 1 && parse_code("HTTP/1.1 200 OK\r\nContent-Length: 2, 2\r\n\r\nab") == 1, "Content-Length non décimal")
    check(failures, parse_code("HTTP/1.1 200 OK\r\n Folded: x\r\n\r\n") == 1, "en-tête replié refusé")
    check(failures, parse_code("HTTP/1.1 200 OK\r\nBad Name: x\r\n\r\n") == 1 && parse_code("HTTP/1.1 200 OK\r\n: x\r\n\r\n") == 1 && parse_code("HTTP/1.1 200 OK\r\nsans-deux-points\r\n\r\n") == 1, "nom d'en-tête invalide")
    let mut tower = StringBuilder::new()
    tower.push_str("HTTP/1.1 200 OK\r\n")
    let mut n: i64 = 0
    while n < 120 {
        tower.push_str("X: v\r\n")
        n += 1
    }
    tower.push_str("\r\n")
    check(failures, parse_code_sb(&tower) == 3, "plus de 100 en-têtes")
    let mut line = StringBuilder::new()
    line.push_str("HTTP/1.1 200 OK\r\nX: ")
    let mut k: i64 = 0
    while k < 9000 {
        line.push_str("a")
        k += 1
    }
    line.push_str("\r\n\r\n")
    check(failures, parse_code_sb(&line) == 3, "ligne d'en-tête trop longue")
    let mut trailers = StringBuilder::new()
    trailers.push_str("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n")
    let mut t: i64 = 0
    while t < 150 {
        trailers.push_str("T: v\r\n")
        t += 1
    }
    trailers.push_str("\r\n")
    check(failures, parse_code_sb(&trailers) == 3, "trailers en nombre borné")
    let mut nul = StringBuilder::new()
    nul.push_str("HTTP/1.1 200 OK\r\nX: a")
    nul.push_byte(0)
    nul.push_str("b\r\nContent-Length: 0\r\n\r\n")
    check(failures, parse_code_sb(&nul) == 1, "NUL dans une valeur d'en-tête")
    check(failures, http::parse_response_text("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc").unwrap().is_success(), "is_success")
}

fn test_wire(failures: &mut i64) {
    // injection par un en-tête de réponse
    let mut response = Response::text(200, "corps")
    response.set_header("X-Bon", "ok")
    response.set_header("Location", "/ici\r\nSet-Cookie: pwned=1")
    response.set_header("X-Nul", "a\nb")
    response.headers.push(Header { name: String.from("X-Mauvais\r\nNom"), value: String.from("v") })
    response.headers.push(Header { name: String.from("Bad Name"), value: String.from("v") })
    response.set_header("Content-Length", "999")
    response.set_header("Transfer-Encoding", "chunked")
    response.set_header("Connection", "upgrade")
    let wire: string = http::response_text(&response, true, false)
    check(failures, text::starts_with(&wire, "HTTP/1.1 200 OK\r\n"), "ligne d'état")
    check(failures, !text::contains(&wire, "\r\nSet-Cookie"), "CRLF d'une valeur : pas de nouvel en-tête")
    check(failures, text::contains(&wire, "Location: /ici  Set-Cookie: pwned=1\r\n"), "valeur nettoyée (CR et LF → espace)")
    check(failures, text::contains(&wire, "X-Nul: a b\r\n"), "LF isolé nettoyé")
    check(failures, !text::contains(&wire, "X-Mauvais") && !text::contains(&wire, "Bad Name"), "nom invalide : en-tête omis")
    check(failures, text::contains(&wire, "Content-Length: 5\r\n") && !text::contains(&wire, "999") && !text::contains(&wire, "chunked"), "Content-Length et Transfer-Encoding de l'application ignorés")
    check(failures, text::contains(&wire, "Connection: keep-alive\r\n") && !text::contains(&wire, "upgrade"), "Connection posé par le serveur")
    check(failures, text::ends_with(&wire, "\r\n\r\ncorps"), "corps")
    let head: string = http::response_text(&response, false, true)
    check(failures, text::ends_with(&head, "\r\n\r\n") && text::contains(&head, "Content-Length: 5\r\n") && text::contains(&head, "Connection: close\r\n"), "HEAD : longueur du corps, sans corps")
    // statuts sans corps
    let none = Response::new(204)
    let w204: string = http::response_text(&none, true, false)
    check(failures, !text::contains(&w204, "Content-Length") && text::ends_with(&w204, "\r\n\r\n"), "204 : ni longueur ni corps")
    let mut not_modified = Response::text(304, "ne doit pas partir")
    not_modified.set_header("ETag", "\"a\"")
    let w304: string = http::response_text(&not_modified, true, false)
    check(failures, !text::contains(&w304, "Content-Length") && !text::contains(&w304, "ne doit pas") && text::contains(&w304, "ETag: \"a\"\r\n"), "304 : en-têtes seulement")
    let partial = Response::text(206, "ab")
    let w206: string = http::response_wire(&partial, true, 10, false)
    check(failures, text::contains(&w206, "Content-Length: 10\r\n") && text::ends_with(&w206, "\r\n\r\n"), "longueur imposée (fichier envoyé ensuite)")
    check(failures, text::contains(&w206, "206 Partial Content"), "phrase de 206")
    let refusal = Response::text(416, "x")
    let w416: string = http::response_text(&refusal, true, false)
    check(failures, text::starts_with(&w416, "HTTP/1.1 416 Range Not Satisfiable\r\n"), "phrase de 416")
    // requête du client : mêmes protections
    let mut message = Request::new("GET", "/")
    message.set_header("X-Evil", "a\r\nHost: evil")
    let sent: string = http::request_text(&message)
    check(failures, !text::contains(&sent, "\r\nHost: evil"), "requête : valeur d'en-tête nettoyée")
    check(failures, !http::request_valid(&message), "requête avec CRLF dans un en-tête : invalide")
    let spaced = Request::new("GET", "/a b")
    check(failures, !http::request_valid(&spaced), "cible avec espace : invalide")
    let mut method = Request::new("GET\r\nX: y", "/")
    check(failures, !http::request_valid(&method), "méthode avec CRLF : invalide")
    let fine = Request::new("GET", "/ok?q=1")
    check(failures, http::request_valid(&fine), "requête ordinaire valide")
    check(failures, error_code(http::get("http://127.0.0.1:1/a\r\nX-Evil: 1")) == 1, "http::get d'une URL avec CRLF : refusé avant toute connexion")
    let no_headers: Vec<Header> = Vec::new()
    check(failures, error_code(http::request("GET\r\nX: y", "http://127.0.0.1:1/", &no_headers, "")) == 1, "méthode avec CRLF refusée")
    let mut bad_headers: Vec<Header> = Vec::new()
    bad_headers.push(Header { name: String.from("X"), value: String.from("a\nb") })
    check(failures, error_code(http::request("GET", "http://127.0.0.1:1/", &bad_headers, "")) == 1, "en-tête avec LF refusé")
    // authentification Basic
    check(failures, http::basic_auth_value("Aladdin", "open sesame") == "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==", "Basic : vecteur de la RFC 7617")
    let mut auth = Request::new("GET", "/")
    add(&mut auth, "Authorization", "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==")
    let creds = auth.basic_auth().unwrap()
    check(failures, creds.user == "Aladdin" && creds.password == "open sesame", "Basic lu")
    let mut colon = Request::new("GET", "/")
    let value: string = http::basic_auth_value("u", "a:b:c")
    add(&mut colon, "Authorization", &value)
    let colon_creds = colon.basic_auth().unwrap()
    check(failures, colon_creds.password == "a:b:c" && colon_creds.user == "u", "mot de passe avec :")
    let mut lower = Request::new("GET", "/")
    add(&mut lower, "authorization", "basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==")
    check(failures, lower.basic_auth().is_some(), "schéma insensible à la casse")
    let mut broken = Request::new("GET", "/")
    add(&mut broken, "Authorization", "Basic !!!pas-du-base64")
    check(failures, broken.basic_auth().is_none(), "base64 invalide : None")
    let mut nocolon = Request::new("GET", "/")
    add(&mut nocolon, "Authorization", "Basic c2Fucy1kZXV4LXBvaW50cw==")
    check(failures, nocolon.basic_auth().is_none(), "sans deux-points : None")
    let mut bearer = Request::new("GET", "/")
    add(&mut bearer, "Authorization", "Bearer abc")
    check(failures, bearer.basic_auth().is_none() && Request::new("GET", "/").basic_auth().is_none(), "autre schéma ou absent : None")
    let mut empty = Request::new("GET", "/")
    add(&mut empty, "Authorization", "Basic ")
    check(failures, empty.basic_auth().is_none(), "Basic sans identifiants : None")
    // redirections relatives
    check(failures, http::resolve_location("http://h:8080/a/b", "/c").unwrap() == "http://h:8080/c", "Location absolue sur l'hôte")
    check(failures, http::resolve_location("http://h/a", "c").unwrap() == "http://h/c", "Location relative")
    check(failures, http::resolve_location("http://h/a", "http://autre/z").unwrap() == "http://autre/z", "Location absolue")
    check(failures, http::resolve_location("http://h/a", "//autre/z").unwrap() == "http://autre/z", "Location relative au schéma")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_cookies(&mut failures)
    test_forms(&mut failures)
    test_multipart(&mut failures)
    test_sse(&mut failures)
    test_files(&mut failures)
    test_guard(&mut failures)
    test_parse_response(&mut failures)
    test_wire(&mut failures)
    return finish(failures)
}
"####;

const SERVEUR_ETENDU: &str = r####"
// `std::http::Server` étendu, sur 127.0.0.1 port 0 : fichiers statiques
// (chemins hostiles, liens symboliques, Range, 304, HEAD, flux de gros
// fichiers), durcissement du protocole (Content-Length en conflit, CL +
// chunked, Host double, en-têtes mal formés, trailers, lignes vides, injection
// par un gestionnaire, Expect), intergiciels (before/after, court-circuit,
// CORS préflight, en-têtes de sécurité, limitation de débit, journal d'accès),
// formulaires, multipart et cookies côté serveur, flux SSE.
use std::collections::vec::Vec;
use std::filesystem;
use std::http;
use std::http::Header;
use std::http::Request;
use std::http::Response;
use std::http::Server;
use std::http::CookieOptions;
use std::http::sse;
use std::io;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::AtomicI64;
use std::threading::Mutex;
use std::time;

@extern("C")
fn symlink(target: *mut u8, linkpath: *mut u8) -> i32

@extern("C")
fn unlink(path: *mut u8) -> i32

@extern("C")
fn creat(path: *mut u8, mode: i32) -> i32

@extern("C")
fn dup2(old: i32, new: i32) -> i32

@extern("C")
fn dup(old: i32) -> i32

struct Etat {
    hits: AtomicI64,
    journal: Mutex<Vec<string>>,
}

fn noter(etat: &Etat, mot: &str) {
    let mut garde = etat.journal.lock()
    garde.get_mut().push(String.from(mot))
}

// ----- gestionnaires -----

fn api(etat: &Etat, requete: &Request) -> Response {
    let n: i64 = etat.hits.fetch_add(1)
    return Response::text(200, "api")
}

fn prioritaire(etat: &Etat, requete: &Request) -> Response {
    return Response::text(200, "route prioritaire")
}

fn redirige(etat: &Etat, requete: &Request) -> Response {
    match requete.query_get("to") {
        Some(cible) => { return Response::redirect(302, &cible) },
        None => { return Response::text(400, "to manquant") },
    }
    return Response::text(500, "?")
}

fn menteur(etat: &Etat, requete: &Request) -> Response {
    let mut reponse = Response::text(200, "hello world")
    reponse.set_header("Content-Length", "3")
    reponse.set_header("Transfer-Encoding", "chunked")
    return reponse
}

fn vide(etat: &Etat, requete: &Request) -> Response {
    return Response::new(204)
}

fn ferme(etat: &Etat, requete: &Request) -> Response {
    let mut reponse = Response::text(200, "au revoir")
    reponse.set_header("Connection", "close")
    return reponse
}

fn echo(etat: &Etat, requete: &Request) -> Response {
    return Response::text(200, &requete.body)
}

fn formulaire(etat: &Etat, requete: &Request) -> Response {
    let champs = requete.form()
    let mut sortie = StringBuilder::new()
    let mut i: usize = 0
    while i < champs.len() {
        let champ = champs.get(i)
        sortie.push_str(&champ.name)
        sortie.push_str("=")
        sortie.push_str(&champ.value)
        sortie.push_str(";")
        i += 1
    }
    let texte: string = sortie.to_string()
    return Response::text(200, &texte)
}

fn televersement(etat: &Etat, requete: &Request) -> Response {
    match requete.multipart() {
        Ok(parts) => {
            let mut sortie = StringBuilder::new()
            let mut i: usize = 0
            while i < parts.len() {
                let part = parts.get(i)
                sortie.push_str(&part.name)
                sortie.push_str(":")
                match &part.filename {
                    Some(nom) => { sortie.push_str(nom) },
                    None => { sortie.push_str("-") },
                }
                sortie.push_str(":")
                let taille: string = text::from_i64(try_as<i64>(mem.str_len(&part.data)).unwrap())
                sortie.push_str(&taille)
                sortie.push_str(";")
                i += 1
            }
            let texte: string = sortie.to_string()
            return Response::text(200, &texte)
        },
        Err(e) => {
            let message: string = e.message()
            return Response::text(400, &message)
        },
    }
    return Response::text(500, "?")
}

fn cookies(etat: &Etat, requete: &Request) -> Response {
    let mut reponse = Response::text(200, "ok")
    let options = CookieOptions::new()
    let a = reponse.set_cookie("session", "abc 123", &options)
    let b = reponse.set_cookie("theme", "sombre", &options)
    let vu: string = requete.cookie("session").unwrap_or(String.from("(aucun)"))
    reponse.set_header("X-Vu", &vu)
    return reponse
}

fn journal(etat: &Etat, requete: &Request) -> Response {
    let garde = etat.journal.lock()
    let entrees: &Vec<string> = garde.get()
    let texte: string = http::join_strings(entrees, ",")
    return Response::text(200, &texte)
}

fn vider(etat: &Etat, requete: &Request) -> Response {
    let mut garde = etat.journal.lock()
    garde.get_mut().clear()
    return Response::text(200, "vide")
}

fn avant1(etat: &Etat, requete: &mut Request) -> Option<Response> {
    noter(etat, "b1")
    if requete.path == "/ancien" {
        requete.path = String.from("/api")
    }
    return None
}

fn avant2(etat: &Etat, requete: &mut Request) -> Option<Response> {
    noter(etat, "b2")
    match requete.header("x-deny") {
        Some(raison) => { return Some(Response::text(401, "refusé")) },
        None => {},
    }
    return None
}

fn avant3(etat: &Etat, requete: &mut Request) -> Option<Response> {
    noter(etat, "b3")
    return None
}

fn apres1(etat: &Etat, requete: &Request, reponse: &mut Response) {
    noter(etat, "a1")
    reponse.set_header("X-After", "1")
}

fn apres2(etat: &Etat, requete: &Request, reponse: &mut Response) {
    noter(etat, "a2")
}

fn flux(etat: &Etat, requete: &Request, connexion: TcpStream) {
    let mut c: TcpStream = connexion
    let a = sse::send_with_id(&mut c, "1", "tick", "un")
    let b = sse::send(&mut c, "", "ligne 1\nligne 2")
    let k = sse::keepalive(&mut c)
    let r = sse::retry(&mut c, 1500)
    match requete.header("last-event-id") {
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

fn lent(etat: &Etat, requete: &Request, connexion: TcpStream) {
    let mut c: TcpStream = connexion
    let a = sse::send(&mut c, "", "premier")
    threading::sleep_ms(500)
    let b = sse::send(&mut c, "", "second")
}

fn ouvert(etat: &Etat, requete: &Request) -> Response {
    return Response::text(200, "ouvert")
}

// ----- client brut -----

fn raw(port: u16, requete: &str) -> string {
    let mut sortie = StringBuilder::new()
    match TcpStream::connect("127.0.0.1", port) {
        Ok(flux) => {
            let mut conn: TcpStream = flux
            let t = conn.set_read_timeout(4000)
            let w = conn.write(requete)
            let mut encore = true
            while encore {
                match conn.read(65536) {
                    Ok(morceau) => {
                        if mem.str_len(&morceau) == 0 {
                            encore = false
                        } else {
                            sortie.push_str(&morceau)
                        }
                    },
                    Err(e) => { encore = false },
                }
            }
        },
        Err(e) => {},
    }
    return sortie.to_string()
}

fn rawsb(port: u16, requete: &StringBuilder) -> string {
    let texte: string = requete.to_string()
    return raw(port, &texte)
}

fn codesb(port: u16, requete: &StringBuilder) -> i64 {
    let reponse: string = rawsb(port, requete)
    return statut(&reponse)
}

fn code_raw(port: u16, requete: &str) -> i64 {
    let reponse: string = raw(port, requete)
    return statut(&reponse)
}

fn req(port: u16, methode: &str, chemin: &str, extra: &str) -> string {
    let texte: string = requete(methode, chemin, extra)
    return raw(port, &texte)
}

fn code_req(port: u16, methode: &str, chemin: &str, extra: &str) -> i64 {
    let reponse: string = req(port, methode, chemin, extra)
    return statut(&reponse)
}

fn lire_sb(port: u16, chemin: &StringBuilder, extra: &str) -> string {
    let texte: string = chemin.to_string()
    return lire(port, &texte, extra)
}

fn code_sb(port: u16, chemin: &StringBuilder, extra: &str) -> i64 {
    let reponse: string = lire_sb(port, chemin, extra)
    return statut(&reponse)
}

fn lire_extra(port: u16, chemin: &str, extra: &StringBuilder) -> string {
    let texte: string = extra.to_string()
    return lire(port, chemin, &texte)
}

fn code(port: u16, chemin: &str, extra: &str) -> i64 {
    let reponse: string = lire(port, chemin, extra)
    return statut(&reponse)
}

fn analyse_get(port: u16, chemin: &str, extra: &str) -> Response {
    let reponse: string = lire(port, chemin, extra)
    return analyser(&reponse)
}

fn body_get(port: u16, chemin: &str, extra: &str) -> string {
    let reponse: string = lire(port, chemin, extra)
    let analysee: Response = analyser(&reponse)
    return String.from(&analysee.body)
}

fn header_get(port: u16, chemin: &str, extra: &str, nom: &str) -> string {
    let reponse: string = lire(port, chemin, extra)
    return en_tete(&reponse, nom)
}

fn has_get(port: u16, chemin: &str, extra: &str, aiguille: &str) -> bool {
    let reponse: string = lire(port, chemin, extra)
    return text::contains(&reponse, aiguille)
}

fn requete(methode: &str, chemin: &str, extra: &str) -> string {
    let mut r = StringBuilder::new()
    r.push_str(methode)
    r.push_str(" ")
    r.push_str(chemin)
    r.push_str(" HTTP/1.1\r\nHost: x\r\n")
    r.push_str(extra)
    r.push_str("Connection: close\r\n\r\n")
    return r.to_string()
}

fn lire(port: u16, chemin: &str, extra: &str) -> string {
    let r: string = requete("GET", chemin, extra)
    return raw(port, &r)
}

// Statut de la première ligne `HTTP/1.1 NNN …` (0 si illisible).
fn statut(wire: &str) -> i64 {
    if mem.str_len(wire) < 12 {
        return 0
    }
    let code: string = text::substring(wire, 9, 12)
    return text::parse_i64(&code).unwrap_or(0)
}

fn analyser(wire: &str) -> Response {
    match http::parse_response_text(wire) {
        Ok(reponse) => { return reponse },
        Err(e) => { return Response::new(0) },
    }
    return Response::new(0)
}

fn corps_de(wire: &str) -> string {
    match text::find(wire, "\r\n\r\n") {
        Some(at) => { return text::substring(wire, at + 4, mem.str_len(wire)) },
        None => { return String.from("") },
    }
    return String.from("")
}

fn aleatoire(i: usize) -> u8 {
    let v: usize = (i * 7 + i / 251) % 256
    return try_as<u8>(v).unwrap()
}

fn gros_contenu() -> string {
    let mut sortie = StringBuilder::with_capacity(200000)
    let mut i: usize = 0
    while i < 200000 {
        sortie.push_byte(aleatoire(i))
        i += 1
    }
    return sortie.to_string()
}

fn lien(cible: &str, chemin: &str) -> i32 {
    let a = io::c_string(cible)
    let b = io::c_string(chemin)
    let mut code: i32 = -1
    unsafe { code = symlink(a.ptr, b.ptr) }
    return code
}

fn lien_sous(cible: &str, base: &str, suite: &str) -> i32 {
    let chemin: string = chemin_sous(base, suite)
    return lien(cible, &chemin)
}

fn supprimer_sous(base: &str, suite: &str) {
    let chemin: string = chemin_sous(base, suite)
    supprimer(&chemin)
}

fn supprimer(chemin: &str) {
    let a = io::c_string(chemin)
    unsafe { let r = unlink(a.ptr) }
}

fn chemin_sous(base: &str, suite: &str) -> string {
    let mut b = StringBuilder::from(base)
    b.push_str(suite)
    return b.to_string()
}

fn ecrire(base: &str, nom: &str, contenu: &str) {
    let chemin: string = chemin_sous(base, nom)
    let n = filesystem::write(&chemin, contenu)
}

fn lancer(serveur: Server<Etat>, fils: usize) -> http::Running {
    match serveur.listen("127.0.0.1", 0, fils) {
        Ok(en_marche) => { return en_marche },
        Err(e) => {
            print("listen", e.message())
            panic("listen impossible")
        },
    }
    panic("inatteignable")
}

fn nouvel_etat() -> Etat {
    let vide: Vec<string> = Vec::new()
    return Etat { hits: AtomicI64::new(0), journal: Mutex::new(vide) }
}

fn en_tete(wire: &str, nom: &str) -> string {
    let r: Response = analyser(wire)
    return r.header(nom).unwrap_or(String.from("<absent>"))
}

// ----- fichiers statiques -----

fn test_statique(failures: &mut i64, port: u16, racine: &str, data: &str) {
    let w = lire(port, "/static/a.txt", "")
    let r: Response = analyser(&w)
    check(failures, r.status == 200 && r.body == "0123456789", "GET d'un fichier")
    check(failures, r.header("content-type").unwrap() == "text/plain; charset=utf-8", "Content-Type par extension")
    check(failures, r.header("content-length").unwrap() == "10" && r.header("accept-ranges").unwrap() == "bytes", "Content-Length et Accept-Ranges")
    check(failures, r.header("x-content-type-options").unwrap() == "nosniff", "nosniff sur les fichiers")
    let etag: string = r.header("etag").unwrap()
    let modifie: string = r.header("last-modified").unwrap()
    check(failures, text::starts_with(&etag, "\"") && text::ends_with(&etag, "\""), "ETag entre guillemets")
    check(failures, text::ends_with(&modifie, " GMT") && mem.str_len(&modifie) == 29, "Last-Modified au format HTTP")

    // HEAD
    let h = req(port, "HEAD", "/static/a.txt", "")
    check(failures, statut(&h) == 200 && text::contains(&h, "Content-Length: 10\r\n") && text::ends_with(&h, "\r\n\r\n"), "HEAD : en-têtes sans corps")
    check(failures, text::contains(&h, "ETag: ") && text::contains(&h, "Content-Type: text/plain"), "HEAD : validateurs et type")

    // index et redirection de répertoire
    let i1 = analyse_get(port, "/static/", "")
    let i1_type: string = i1.header("content-type").unwrap()
    check(failures, i1.status == 200 && i1.body == "<h1>accueil</h1>" && text::starts_with(&i1_type, "text/html"), "répertoire : index.html")
    let i2 = analyse_get(port, "/static", "")
    check(failures, i2.status == 301 && i2.header("location").unwrap() == "/static/", "préfixe sans / : 301 vers /static/")
    let i3 = analyse_get(port, "/static/sub", "")
    check(failures, i3.status == 301 && i3.header("location").unwrap() == "/static/sub/", "sous-répertoire sans / : 301")
    let i3b = analyse_get(port, "/static/sub?x=1", "")
    check(failures, i3b.status == 301 && i3b.header("location").unwrap() == "/static/sub/?x=1", "301 garde la requête")
    let i4 = analyse_get(port, "/static/sub/", "")
    check(failures, i4.status == 200 && i4.body == "sous-index", "sous-répertoire : son index")
    let i5 = analyse_get(port, "/static/vide/", "")
    check(failures, i5.status == 404, "répertoire sans index : 404 (pas de liste)")
    let i6 = analyse_get(port, "/static//sub", "")
    check(failures, i6.status == 301 && i6.header("location").unwrap() == "/static/sub/", "// n'ouvre pas de redirection ouverte")
    check(failures, i6.header("location").unwrap() != "//sub/", "redirection reconstruite")

    // types
    check(failures, header_get(port, "/static/style.css", "", "content-type") == "text/css; charset=utf-8", "css")
    check(failures, header_get(port, "/static/sub/page.html", "", "content-type") == "text/html; charset=utf-8", "html")
    check(failures, header_get(port, "/static/data.bin", "Range: bytes=0-0\r\n", "content-type") == "application/octet-stream", "type inconnu")

    // gros fichier : plusieurs blocs de 64 Kio, octet pour octet
    let big = lire(port, "/static/data.bin", "")
    let rb: Response = analyser(&big)
    check(failures, rb.status == 200 && rb.header("content-length").unwrap() == "200000" && mem.str_len(&rb.body) == 200000, "gros fichier : longueur")
    check(failures, rb.body == data, "gros fichier : contenu identique")

    // 304
    let c1 = analyse_get(port, "/static/a.txt", "If-None-Match: \"autre\"\r\n")
    check(failures, c1.status == 200 && c1.body == "0123456789", "If-None-Match différent : 200")
    let mut m1 = StringBuilder::new()
    m1.push_str("If-None-Match: ")
    m1.push_str(&etag)
    m1.push_str("\r\n")
    let c2w = lire_extra(port, "/static/a.txt", &m1)
    check(failures, statut(&c2w) == 304 && corps_de(&c2w) == "" && text::contains(&c2w, "ETag: "), "If-None-Match identique : 304 sans corps")
    check(failures, !text::contains(&c2w, "Content-Length"), "304 sans Content-Length")
    let mut m2 = StringBuilder::new()
    m2.push_str("If-Modified-Since: ")
    m2.push_str(&modifie)
    m2.push_str("\r\n")
    let c3w = lire_extra(port, "/static/a.txt", &m2)
    check(failures, statut(&c3w) == 304 && corps_de(&c3w) == "", "If-Modified-Since identique : 304")
    let c4w = lire(port, "/static/a.txt", "If-Modified-Since: Mon, 01 Jan 1990 00:00:00 GMT\r\n")
    check(failures, statut(&c4w) == 200, "If-Modified-Since ancien : 200")
    let c5w = lire(port, "/static/a.txt", "If-Match: \"faux\"\r\n")
    check(failures, statut(&c5w) == 412, "If-Match faux : 412")
    // un 304 laisse la connexion utilisable : deux requêtes à la suite
    let mut paire = StringBuilder::new()
    paire.push_str("GET /static/a.txt HTTP/1.1\r\nHost: x\r\nIf-None-Match: ")
    paire.push_str(&etag)
    paire.push_str("\r\n\r\nGET /static/a.txt HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    let pw = rawsb(port, &paire)
    check(failures, text::contains(&pw, "HTTP/1.1 304 Not Modified\r\n") && text::contains(&pw, "HTTP/1.1 200 OK\r\n") && text::ends_with(&pw, "0123456789"), "304 puis 200 sur la même connexion")

    // Range
    let r1 = analyse_get(port, "/static/a.txt", "Range: bytes=2-5\r\n")
    check(failures, r1.status == 206 && r1.body == "2345" && r1.header("content-range").unwrap() == "bytes 2-5/10" && r1.header("content-length").unwrap() == "4", "Range 2-5 : 206")
    let r2 = analyse_get(port, "/static/a.txt", "Range: bytes=-3\r\n")
    check(failures, r2.status == 206 && r2.body == "789" && r2.header("content-range").unwrap() == "bytes 7-9/10", "Range -3 : 206")
    let r3 = analyse_get(port, "/static/a.txt", "Range: bytes=5-\r\n")
    check(failures, r3.status == 206 && r3.body == "56789" && r3.header("content-range").unwrap() == "bytes 5-9/10", "Range 5- : 206")
    let r4 = analyse_get(port, "/static/a.txt", "Range: bytes=8-100\r\n")
    check(failures, r4.status == 206 && r4.body == "89" && r4.header("content-range").unwrap() == "bytes 8-9/10", "Range au-delà de la fin : ramené")
    let r5w = lire(port, "/static/a.txt", "Range: bytes=20-30\r\n")
    check(failures, statut(&r5w) == 416 && text::contains(&r5w, "Content-Range: bytes */10\r\n"), "Range hors fichier : 416 avec Content-Range")
    check(failures, code(port, "/static/a.txt", "Range: bytes=5-2\r\n") == 416, "Range 5-2 : 416")
    check(failures, code(port, "/static/a.txt", "Range: bytes=abc\r\n") == 416, "Range illisible : 416")
    let r6 = analyse_get(port, "/static/a.txt", "Range: bytes=0-1,4-5\r\n")
    check(failures, r6.status == 200 && r6.body == "0123456789", "Range multiple : ignoré, 200 entier")
    let r7 = analyse_get(port, "/static/a.txt", "Range: lignes=0-1\r\n")
    check(failures, r7.status == 200 && r7.body == "0123456789", "Range d'une autre unité : ignoré")
    // Range à cheval sur plusieurs blocs de 64 Kio
    let r8 = analyse_get(port, "/static/data.bin", "Range: bytes=65530-65545\r\n")
    check(failures, r8.status == 206 && r8.body == text::substring(data, 65530, 65546), "Range à cheval sur la limite d'un bloc")
    let r9 = analyse_get(port, "/static/data.bin", "Range: bytes=60000-190000\r\n")
    check(failures, r9.status == 206 && mem.str_len(&r9.body) == 130001 && r9.body == text::substring(data, 60000, 190001), "Range de plusieurs blocs")
    let r10 = analyse_get(port, "/static/data.bin", "Range: bytes=-100\r\n")
    check(failures, r10.status == 206 && r10.body == text::substring(data, 199900, 200000), "Range suffixe sur un gros fichier")
    // If-Range
    let r11 = analyse_get(port, "/static/a.txt", "Range: bytes=0-1\r\nIf-Range: \"périmé\"\r\n")
    check(failures, r11.status == 200 && r11.body == "0123456789", "If-Range périmé : fichier entier")
    let mut m3 = StringBuilder::new()
    m3.push_str("Range: bytes=0-1\r\nIf-Range: ")
    m3.push_str(&etag)
    m3.push_str("\r\n")
    let r12w: string = lire_extra(port, "/static/a.txt", &m3)
    let r12 = analyser(&r12w)
    check(failures, r12.status == 206 && r12.body == "01", "If-Range identique : 206")
    // HEAD + Range
    let r13 = req(port, "HEAD", "/static/a.txt", "Range: bytes=2-5\r\n")
    check(failures, statut(&r13) == 206 && text::contains(&r13, "Content-Length: 4\r\n") && text::ends_with(&r13, "\r\n\r\n"), "HEAD avec Range : 206 sans corps")

    // méthodes
    let p = req(port, "POST", "/static/a.txt", "Content-Length: 0\r\n")
    check(failures, statut(&p) == 405 && text::contains(&p, "Allow: GET, HEAD, OPTIONS\r\n"), "POST : 405 avec Allow")
    check(failures, code_req(port, "DELETE", "/static/a.txt", "") == 405, "DELETE : 405")
    let o = req(port, "OPTIONS", "/static/a.txt", "")
    check(failures, statut(&o) == 204 && text::contains(&o, "Allow: GET, HEAD, OPTIONS\r\n"), "OPTIONS : 204 avec Allow")

    // routes prioritaires sur les fichiers
    check(failures, body_get(port, "/static/override.txt", "") == "route prioritaire", "une route enregistrée passe avant le montage")
    check(failures, code(port, "/staticx/a.txt", "") == 404, "/staticx n'est pas sous /static")
    check(failures, code(port, "/stat", "") == 404, "préfixe incomplet : 404")

    // noms spéciaux
    check(failures, body_get(port, "/static/my%20file.txt", "") == "avec espace", "nom avec espace (%20)")
    check(failures, body_get(port, "/static/%C3%A9t%C3%A9.txt", "") == "ete", "nom UTF-8 (%C3%A9)")
    check(failures, body_get(port, "/static/./a.txt", "") == "0123456789", "/./ normalisé")
    check(failures, code(port, "/static/sub/../a.txt", "") == 403, "/sub/../ refusé même s'il resterait sous la racine")

    // cache
    let k = analyse_get(port, "/cache/a.txt", "")
    check(failures, k.status == 200 && k.header("cache-control").unwrap() == "public, max-age=3600", "Cache-Control du montage")
    check(failures, code(port, "/cache/", "") == 404, "montage sans index : 404 sur le répertoire")
    check(failures, header_get(port, "/static/a.txt", "", "cache-control") == "<absent>", "pas de Cache-Control par défaut")

    // le fichier change : nouvelle taille, nouveau validateur
    ecrire(racine, "/a.txt", "abcdef")
    let n1 = analyse_get(port, "/static/a.txt", "")
    check(failures, n1.body == "abcdef" && n1.header("content-length").unwrap() == "6" && n1.header("etag").unwrap() != etag, "fichier modifié : corps, longueur et ETag à jour")
    ecrire(racine, "/a.txt", "0123456789")
}

fn test_evasions(failures: &mut i64, port: u16) {
    // tout chemin hors de la racine donne 403/404/400, jamais le contenu
    let essais: Vec<string> = text::split("/static/../../etc/passwd\n/static/..%2f..%2fetc%2fpasswd\n/static/%2e%2e/%2e%2e/etc/passwd\n/static/%2E%2E/%2E%2E/etc/passwd\n/static/%2e%2e%2f%2e%2e%2fetc%2fpasswd\n/static/.%2e/.%2e/etc/passwd\n/static/a/..%2f..%2f..%2fetc/passwd\n/static/%252e%252e/%252e%252e/etc/passwd\n/static//etc/passwd\n/static/%2fetc%2fpasswd\n/static/..%5c..%5cetc%5cpasswd\n/static/..\\..\\etc\\passwd\n/static/%c0%ae%c0%ae/%c0%ae%c0%ae/etc/passwd\n/static/%00\n/static/a.txt%00.png\n/static/a.txt%00/../../../etc/passwd\n/static/%0d%0aSet-Cookie:%20x=1\n/static/....//....//etc/passwd\n/static/link_out\n/static/linkdir_out/secret.txt\n/static/linkdir_out/\n/static/linkdir_out\n/static/lien_cassé\n/static/.secret\n/static/sub/.hidden/x\n/dots/../../etc/passwd", "\n")
    let mut i: usize = 0
    while i < essais.len() {
        let chemin: &string = essais.get(i)
        let w = lire(port, chemin, "")
        let code: i64 = statut(&w)
        let corps: string = corps_de(&w)
        let sans_fuite: bool = !text::contains(&corps, "root:") && !text::contains(&corps, "SECRET") && !text::contains(&corps, "hidden")
        let mut nom = StringBuilder::new()
        nom.push_str("évasion refusée : ")
        nom.push_str(chemin)
        let texte: string = nom.to_string()
        check(failures, (code == 400 || code == 403 || code == 404) && sans_fuite, &texte)
        i += 1
    }
    check(failures, code(port, "/static/link_out", "") == 403, "lien symbolique sortant : 403")
    check(failures, code(port, "/static/linkdir_out/secret.txt", "") == 403, "répertoire lié sortant : 403")
    check(failures, code(port, "/static/%2e%2e/%2e%2e/etc/passwd", "") == 403, "%2e%2e : 403")
    check(failures, code(port, "/static/%00", "") == 400, "NUL : 400")
    check(failures, code(port, "/static/.secret", "") == 404, "fichier caché : 404")
    check(failures, code(port, "/static/%252e%252e/etc/passwd", "") == 404, "double encodage : nom littéral, 404")
    // liens qui restent dans la racine : permis
    let l = analyse_get(port, "/static/link_in", "")
    check(failures, l.status == 200 && l.body == "0123456789", "lien symbolique interne permis")
    // fichiers cachés sur demande
    let d = analyse_get(port, "/dots/.secret", "")
    check(failures, d.status == 200 && d.body == "hidden", "montage avec dotfiles")
    check(failures, code(port, "/dots/../../etc/passwd", "") == 403, "montage dotfiles : .. refusé quand même")

    // chemins très longs
    let mut long = StringBuilder::new()
    long.push_str("/static/")
    let mut n: i64 = 0
    while n < 4000 {
        long.push_str("a")
        n += 1
    }
    check(failures, code_sb(port, &long, "") == 404, "nom de 4 000 octets : 404")
    let mut enorme = StringBuilder::new()
    enorme.push_str("/static/")
    n = 0
    while n < 9000 {
        enorme.push_str("a")
        n += 1
    }
    check(failures, code_sb(port, &enorme, "") == 431, "ligne de 9 000 octets : 431")
    let mut profond = StringBuilder::new()
    profond.push_str("/static")
    n = 0
    while n < 1500 {
        profond.push_str("/d")
        n += 1
    }
    check(failures, code_sb(port, &profond, "") == 404, "1 500 segments : 404, sans planter")

    // un client qui part au milieu d'un gros fichier ne bloque pas le serveur
    let mut conn: TcpStream = TcpStream::connect("127.0.0.1", port).unwrap()
    let demande: string = requete("GET", "/static/data.bin", "")
    let w = conn.write(&demande)
    let premier = conn.read(100)
    check(failures, premier.is_ok(), "début du gros fichier reçu")
    let mut fermee: TcpStream = conn
    let apres = analyse_get(port, "/static/a.txt", "")
    check(failures, apres.status == 200, "serveur utilisable pendant qu'un client lit lentement")
}

// ----- durcissement du protocole -----

fn test_durcissement(failures: &mut i64, port: u16) {
    let base: &str = "POST /echo HTTP/1.1\r\nHost: x\r\n"
    let fin: &str = "Connection: close\r\n\r\n"
    let mut a = StringBuilder::new()
    a.push_str(base)
    a.push_str("Content-Length: 5\r\nContent-Length: 6\r\n")
    a.push_str(fin)
    a.push_str("hello!")
    check(failures, codesb(port, &a) == 400, "Content-Length en conflit : 400")
    let mut b = StringBuilder::new()
    b.push_str(base)
    b.push_str("Content-Length: 5\r\nContent-Length: 5\r\n")
    b.push_str(fin)
    b.push_str("hello")
    let bw = rawsb(port, &b)
    check(failures, statut(&bw) == 200 && text::ends_with(&bw, "hello"), "Content-Length répété identique : accepté")
    let mut c = StringBuilder::new()
    c.push_str(base)
    c.push_str("Content-Length: 5\r\nTransfer-Encoding: chunked\r\n")
    c.push_str(fin)
    c.push_str("0\r\n\r\n")
    check(failures, codesb(port, &c) == 400, "Content-Length + chunked : 400")
    let mut d = StringBuilder::new()
    d.push_str(base)
    d.push_str("Transfer-Encoding: gzip, chunked\r\n")
    d.push_str(fin)
    d.push_str("0\r\n\r\n")
    check(failures, codesb(port, &d) == 400, "Transfer-Encoding: gzip, chunked : 400")
    let mut e = StringBuilder::new()
    e.push_str(base)
    e.push_str("Transfer-Encoding: identity\r\n")
    e.push_str(fin)
    check(failures, codesb(port, &e) == 400, "Transfer-Encoding inconnu : 400")
    let mut f = StringBuilder::new()
    f.push_str(base)
    f.push_str("Content-Length: +5\r\n")
    f.push_str(fin)
    f.push_str("hello")
    check(failures, codesb(port, &f) == 400, "Content-Length: +5 : 400")
    let mut g = StringBuilder::new()
    g.push_str(base)
    g.push_str("Content-Length: 5 5\r\n")
    g.push_str(fin)
    g.push_str("hello")
    check(failures, codesb(port, &g) == 400, "Content-Length: 5 5 : 400")
    let mut h = StringBuilder::new()
    h.push_str(base)
    h.push_str("Content-Length: 0x5\r\n")
    h.push_str(fin)
    check(failures, codesb(port, &h) == 400, "Content-Length hexadécimal : 400")
    let mut hh = StringBuilder::new()
    hh.push_str(base)
    hh.push_str("Content-Length: 99999999999999999999999\r\n")
    hh.push_str(fin)
    let hhw = codesb(port, &hh)
    check(failures, hhw == 400 || hhw == 413, "Content-Length démesuré : refusé")
    check(failures, code_raw(port, "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\nConnection: close\r\n\r\n") == 400, "deux Host : 400")
    check(failures, code_raw(port, "GET / HTTP/1.1\r\nHost: x\r\nBad Name: v\r\nConnection: close\r\n\r\n") == 400, "nom d'en-tête avec espace : 400")
    check(failures, code_raw(port, "GET / HTTP/1.1\r\nHost: x\r\nBad(Name): v\r\nConnection: close\r\n\r\n") == 400, "nom d'en-tête avec parenthèse : 400")
    check(failures, code_raw(port, "GET / HTTP/1.1\r\nHost: x\r\n X: folded\r\nConnection: close\r\n\r\n") == 400, "en-tête replié : 400")
    check(failures, code_raw(port, "GET / HTTP/1.1\r\nHost: x\r\nsans-deux-points\r\nConnection: close\r\n\r\n") == 400, "en-tête sans deux-points : 400")
    let mut nul = StringBuilder::new()
    nul.push_str("GET / HTTP/1.1\r\nHost: x\r\nX: a")
    nul.push_byte(0)
    nul.push_str("b\r\nConnection: close\r\n\r\n")
    check(failures, codesb(port, &nul) == 400, "NUL dans une valeur : 400")
    let mut cr = StringBuilder::new()
    cr.push_str("GET / HTTP/1.1\r\nHost: x\r\nX: a")
    cr.push_byte(13)
    cr.push_str("b\r\nConnection: close\r\n\r\n")
    check(failures, codesb(port, &cr) == 400, "CR isolé dans une valeur : 400")
    check(failures, code_raw(port, "get / HTTP/1.1\r\nHost: x\r\n\r\n") == 400, "méthode en minuscules : 400")
    check(failures, code_raw(port, "GET relatif HTTP/1.1\r\nHost: x\r\n\r\n") == 400, "cible sans / : 400")
    check(failures, code_raw(port, "GET / HTTP/1.1 extra\r\nHost: x\r\n\r\n") == 400, "ligne de requête à quatre champs : 400")
    // trailers en nombre excessif
    let mut t = StringBuilder::new()
    t.push_str(base)
    t.push_str("Transfer-Encoding: chunked\r\n")
    t.push_str(fin)
    t.push_str("0\r\n")
    let mut n: i64 = 0
    while n < 300 {
        t.push_str("T: v\r\n")
        n += 1
    }
    t.push_str("\r\n")
    check(failures, codesb(port, &t) == 431, "trailers en excès : 431")
    // lignes vides avant la requête
    let mut blancs = StringBuilder::new()
    n = 0
    while n < 50 {
        blancs.push_str("\r\n")
        n += 1
    }
    blancs.push_str("GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    check(failures, codesb(port, &blancs) == 400, "50 lignes vides avant la requête : 400")
    check(failures, code_raw(port, "\r\nGET /api HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n") == 200, "une ligne vide avant la requête : tolérée")
    // Expect: 100-continue
    match TcpStream::connect("127.0.0.1", port) {
        Ok(flux) => {
            let mut conn: TcpStream = flux
            let t1 = conn.set_read_timeout(3000)
            let w1 = conn.write("POST /echo HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: 5\r\nConnection: close\r\n\r\n")
            let mut recu = StringBuilder::new()
            let mut vu = false
            while !vu {
                match conn.read(1024) {
                    Ok(morceau) => {
                        if mem.str_len(&morceau) == 0 {
                            vu = true
                        } else {
                            recu.push_str(&morceau)
                            let vu_texte: string = recu.to_string()
                            if text::contains(&vu_texte, "\r\n\r\n") {
                                vu = true
                            }
                        }
                    },
                    Err(e) => { vu = true },
                }
            }
            check(failures, recu.to_string() == "HTTP/1.1 100 Continue\r\n\r\n", "Expect: 100-continue : 100 Continue avant le corps")
            let w2 = conn.write("hello")
            let mut fin_ok = StringBuilder::new()
            let mut encore = true
            while encore {
                match conn.read(1024) {
                    Ok(morceau) => {
                        if mem.str_len(&morceau) == 0 { encore = false } else { fin_ok.push_str(&morceau) }
                    },
                    Err(e) => { encore = false },
                }
            }
            let final_text: string = fin_ok.to_string()
            check(failures, statut(&final_text) == 200 && text::ends_with(&final_text, "hello"), "réponse finale après le corps")
        },
        Err(e) => { check(failures, false, "connexion pour Expect") },
    }
    // Expect sur un corps trop grand : refusé sans 100
    let mut gros = StringBuilder::new()
    gros.push_str("POST /echo HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\n")
    let gw = rawsb(port, &gros)
    check(failures, statut(&gw) == 413 && !text::contains(&gw, "100 Continue"), "Expect avec un corps trop grand : 413 sans 100")

    // injection par un gestionnaire
    let inj = lire(port, "/redirige?to=/ok%0d%0aSet-Cookie:%20pwned=1%0d%0aX-Evil:%201", "")
    check(failures, statut(&inj) == 302 && !text::contains(&inj, "\r\nSet-Cookie") && !text::contains(&inj, "\r\nX-Evil"), "redirection avec CRLF dans Location : pas d'en-tête injecté")
    check(failures, text::contains(&inj, "Location: /ok"), "Location conservé, nettoyé")
    // Content-Length mensonger
    let m = lire(port, "/menteur", "")
    let mr: Response = analyser(&m)
    check(failures, mr.status == 200 && mr.body == "hello world" && mr.header("content-length").unwrap() == "11", "Content-Length de l'application ignoré")
    check(failures, !text::contains(&m, "chunked"), "Transfer-Encoding de l'application ignoré")
    // 204
    let v = lire(port, "/vide", "")
    check(failures, statut(&v) == 204 && !text::contains(&v, "Content-Length") && corps_de(&v) == "", "204 sans Content-Length ni corps")
    // Connection: close demandé par le gestionnaire
    let mut deux = StringBuilder::new()
    deux.push_str("GET /ferme HTTP/1.1\r\nHost: x\r\n\r\nGET /api HTTP/1.1\r\nHost: x\r\n\r\n")
    let dw = rawsb(port, &deux)
    check(failures, text::contains(&dw, "Connection: close\r\n") && !text::contains(&dw, "api"), "Connection: close du gestionnaire : la connexion se ferme")
    // plusieurs en-têtes Connection
    let mut multi = StringBuilder::new()
    multi.push_str("GET /api HTTP/1.1\r\nHost: x\r\nConnection: keep-alive\r\nConnection: close\r\n\r\nGET /api HTTP/1.1\r\nHost: x\r\n\r\n")
    let mw = rawsb(port, &multi)
    check(failures, text::contains(&mw, "Connection: close\r\n") && text::contains(&mw, "api") && !text::contains(&mw, "apiHTTP"), "plusieurs Connection : close l'emporte")
}

// ----- formulaires, multipart, cookies côté serveur -----

fn test_requetes(failures: &mut i64, port: u16) {
    let mut f = StringBuilder::new()
    f.push_str("POST /formulaire HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 28\r\nConnection: close\r\n\r\n")
    f.push_str("nom=Awa+Diop&age=30&x=%C3%A9")
    let fw = rawsb(port, &f)
    check(failures, statut(&fw) == 200 && corps_de(&fw) == "nom=Awa Diop;age=30;x=é;", "formulaire url-encodé")
    // multipart avec binaire
    let mut corps = StringBuilder::new()
    corps.push_str("--LIM\r\nContent-Disposition: form-data; name=\"titre\"\r\n\r\nbonjour\r\n")
    corps.push_str("--LIM\r\nContent-Disposition: form-data; name=\"fichier\"; filename=\"..\\..\\x.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n")
    let mut k: i64 = 0
    while k < 3000 {
        corps.push_byte(try_as<u8>(k % 256).unwrap())
        k += 1
    }
    corps.push_str("\r\n--LIM--\r\n")
    let texte: string = corps.to_string()
    let mut r = StringBuilder::new()
    r.push_str("POST /televersement HTTP/1.1\r\nHost: x\r\nContent-Type: multipart/form-data; boundary=LIM\r\nContent-Length: ")
    let longueur: string = text::from_i64(try_as<i64>(mem.str_len(&texte)).unwrap())
    r.push_str(&longueur)
    r.push_str("\r\nConnection: close\r\n\r\n")
    r.push_str(&texte)
    let rw = rawsb(port, &r)
    check(failures, statut(&rw) == 200 && corps_de(&rw) == "titre:-:7;fichier:x.bin:3000;", "multipart : champ et fichier binaire")
    // multipart cassé : 400
    let mut casse = StringBuilder::new()
    casse.push_str("--LIM\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nsans fin")
    let casse_texte: string = casse.to_string()
    let mut rc = StringBuilder::new()
    rc.push_str("POST /televersement HTTP/1.1\r\nHost: x\r\nContent-Type: multipart/form-data; boundary=LIM\r\nContent-Length: ")
    let longueur_c: string = text::from_i64(try_as<i64>(mem.str_len(&casse_texte)).unwrap())
    rc.push_str(&longueur_c)
    rc.push_str("\r\nConnection: close\r\n\r\n")
    rc.push_str(&casse_texte)
    check(failures, codesb(port, &rc) == 400, "multipart sans délimiteur de fin : 400 par le gestionnaire")
    // cookies
    let cw = lire(port, "/cookies", "Cookie: session=envoye%20par%20le%20client; autre=1\r\n")
    let cr: Response = analyser(&cw)
    check(failures, cr.header("x-vu").unwrap() == "envoyé par le client" || cr.header("x-vu").unwrap() == "envoye par le client", "cookie reçu et décodé")
    let lignes: Vec<string> = cr.header_all("set-cookie")
    check(failures, lignes.len() == 2 && *lignes.get(0) == "session=abc%20123; Path=/; HttpOnly; SameSite=Lax" && *lignes.get(1) == "theme=sombre; Path=/; HttpOnly; SameSite=Lax", "deux Set-Cookie indépendants sur le fil")
}

// ----- intergiciels -----

fn test_intergiciels(failures: &mut i64, port: u16) {
    let v = analyse_get(port, "/journal/reset", "")
    check(failures, v.status == 200, "journal vidé")
    let d = lire(port, "/api", "X-Deny: 1\r\n")
    check(failures, statut(&d) == 401 && text::contains(&d, "X-After: 1\r\n"), "before court-circuite (401) et after s'applique quand même")
    let j = analyse_get(port, "/journal", "")
    check(failures, j.body == "a1,a2,b1,b2,a1,a2,b1,b2,b3", "ordre : b1 b2 (b3 sauté) a1 a2")
    check(failures, j.header("x-after").unwrap() == "1", "after sur une réponse ordinaire")
    check(failures, body_get(port, "/ancien", "") == "api", "before modifie le chemin avant l'aiguillage")
    check(failures, code(port, "/inconnu", "") == 404 && has_get(port, "/inconnu", "", "X-After: 1"), "after sur un 404")

    // en-têtes de sécurité
    let s = lire(port, "/api", "")
    check(failures, text::contains(&s, "X-Content-Type-Options: nosniff\r\n") && text::contains(&s, "X-Frame-Options: DENY\r\n") && text::contains(&s, "Referrer-Policy: no-referrer\r\n"), "en-têtes de sécurité")
    check(failures, text::contains(&s, "Content-Security-Policy: default-src 'self'\r\n"), "Content-Security-Policy")
    check(failures, has_get(port, "/static/a.txt", "", "X-Frame-Options: DENY\r\n"), "en-têtes de sécurité aussi sur les fichiers")

    // CORS
    let c1 = lire(port, "/api", "Origin: https://a.example\r\n")
    check(failures, text::contains(&c1, "Access-Control-Allow-Origin: https://a.example\r\n") && text::contains(&c1, "Vary: Origin\r\n"), "CORS : origine permise")
    let c2 = lire(port, "/api", "Origin: https://evil.example\r\n")
    check(failures, !text::contains(&c2, "Access-Control-Allow-Origin") && statut(&c2) == 200, "CORS : origine inconnue, pas d'en-tête")
    let c3 = lire(port, "/api", "")
    check(failures, !text::contains(&c3, "Access-Control-Allow-Origin"), "CORS : sans Origin")
    let mut pf = StringBuilder::new()
    pf.push_str("OPTIONS /api HTTP/1.1\r\nHost: x\r\nOrigin: https://b.example\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\nConnection: close\r\n\r\n")
    let pw = rawsb(port, &pf)
    check(failures, statut(&pw) == 204, "préflight : 204")
    check(failures, text::contains(&pw, "Access-Control-Allow-Origin: https://b.example\r\n") && text::contains(&pw, "Access-Control-Allow-Methods: GET, POST\r\n") && text::contains(&pw, "Access-Control-Allow-Headers: Content-Type\r\n") && text::contains(&pw, "Access-Control-Max-Age: 600\r\n"), "préflight : en-têtes CORS")
    // le préflight n'atteint ni les routes (405 sinon) ni les before
    let mut pf2 = StringBuilder::new()
    pf2.push_str("OPTIONS /journal/reset HTTP/1.1\r\nHost: x\r\nOrigin: https://a.example\r\nAccess-Control-Request-Method: GET\r\nConnection: close\r\n\r\n")
    let pw2 = rawsb(port, &pf2)
    check(failures, statut(&pw2) == 204, "préflight sur une route sans OPTIONS : 204")
    let mut pf3 = StringBuilder::new()
    pf3.push_str("OPTIONS /api HTTP/1.1\r\nHost: x\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Method: POST\r\nConnection: close\r\n\r\n")
    let pw3 = rawsb(port, &pf3)
    check(failures, statut(&pw3) == 204 && !text::contains(&pw3, "Access-Control-Allow"), "préflight d'une origine inconnue : aucun en-tête CORS")
    check(failures, code_req(port, "OPTIONS", "/api", "") == 405, "OPTIONS ordinaire (sans Origin) : suit les routes (405)")
}

fn test_flux(failures: &mut i64, port: u16) {
    let w = lire(port, "/events", "Accept: text/event-stream\r\n")
    check(failures, statut(&w) == 200, "flux : 200")
    check(failures, text::contains(&w, "Content-Type: text/event-stream\r\n") && text::contains(&w, "Cache-Control: no-cache\r\n") && text::contains(&w, "Connection: keep-alive\r\n"), "flux : en-têtes SSE")
    check(failures, !text::contains(&w, "Content-Length") && !text::contains(&w, "chunked"), "flux : sans longueur")
    check(failures, text::contains(&w, "X-After: 1\r\n") && text::contains(&w, "X-Frame-Options: DENY\r\n"), "flux : intergiciels after appliqués à l'en-tête")
    check(failures, corps_de(&w) == "id: 1\nevent: tick\ndata: un\n\ndata: ligne 1\ndata: ligne 2\n\n: keepalive\n\nretry: 1500\n\n", "flux : événements, multiligne, commentaire, retry")
    // reprise avec Last-Event-ID et CORS sur le flux
    let w2 = lire(port, "/events", "Last-Event-ID: 41\r\nOrigin: https://a.example\r\n")
    check(failures, text::ends_with(&w2, "id: 2\nevent: tick\ndata: reprise apres 41\n\n"), "flux : Last-Event-ID transmis")
    check(failures, text::contains(&w2, "Access-Control-Allow-Origin: https://a.example\r\n"), "flux : CORS sur le flux")
    // un before peut refuser le flux
    let w3 = lire(port, "/events", "X-Deny: 1\r\n")
    check(failures, statut(&w3) == 401 && !text::contains(&w3, "event-stream"), "flux : refusé par un before")
    // les événements arrivent au fur et à mesure (pas de tampon jusqu'à la fin)
    match TcpStream::connect("127.0.0.1", port) {
        Ok(flux) => {
            let mut conn: TcpStream = flux
            let t = conn.set_read_timeout(3000)
            let demande: string = requete("GET", "/lent", "")
            let e = conn.write(&demande)
            let mut recu = StringBuilder::new()
            let debut = time::Instant::now()
            let mut premier = false
            let mut second_trop_tot = false
            let mut fini = false
            while !fini {
                match conn.read(4096) {
                    Ok(morceau) => {
                        if mem.str_len(&morceau) == 0 {
                            fini = true
                        } else {
                            recu.push_str(&morceau)
                            let vu: string = recu.to_string()
                            if text::contains(&vu, "data: premier\n\n") && !premier {
                                premier = true
                                if text::contains(&vu, "data: second") {
                                    second_trop_tot = true
                                }
                                if debut.elapsed_ms() > 400 {
                                    second_trop_tot = true
                                }
                            }
                        }
                    },
                    Err(e2) => { fini = true },
                }
            }
            check(failures, premier && !second_trop_tot, "flux : premier événement reçu avant le second (pas de tampon)")
            let tout: string = recu.to_string()
            check(failures, text::contains(&tout, "data: second\n\n"), "flux : second événement reçu ensuite")
        },
        Err(e) => { check(failures, false, "connexion au flux lent") },
    }
}

fn test_limiteur(failures: &mut i64, port: u16) {
    check(failures, code(port, "/", "") == 200 && code(port, "/", "") == 200 && code(port, "/", "") == 200, "trois requêtes passent")
    let w = lire(port, "/", "")
    check(failures, statut(&w) == 429, "la quatrième : 429")
    let retry: string = en_tete(&w, "retry-after")
    let attente: i64 = text::parse_i64(&retry).unwrap_or(0)
    check(failures, attente >= 1 && attente <= 2, "Retry-After entre 1 et 2 secondes")
    check(failures, code(port, "/", "") == 429, "toujours limité dans la fenêtre")
    threading::sleep_ms(2200)
    check(failures, code(port, "/", "") == 200, "après la fenêtre : 200 de nouveau")
}

// ----- principal -----

fn main() -> i32 {
    let mut failures: i64 = 0
    let jeton: string = text::from_i64(time::unix_nanos())
    let base: string = chemin_sous("/tmp/nova_http_serveur_", &jeton)
    let racine: string = chemin_sous(&base, "/racine")
    let dehors: string = chemin_sous(&base, "/dehors")
    let a = filesystem::create_dir(&base)
    let b = filesystem::create_dir(&racine)
    let c = filesystem::create_dir(&dehors)
    let sub: string = chemin_sous(&racine, "/sub")
    let vide_dir: string = chemin_sous(&racine, "/vide")
    let cache_dir: string = chemin_sous(&racine, "/sub/.hidden")
    let d1 = filesystem::create_dir(&sub)
    let d2 = filesystem::create_dir(&vide_dir)
    let d3 = filesystem::create_dir(&cache_dir)
    let data: string = gros_contenu()
    ecrire(&racine, "/index.html", "<h1>accueil</h1>")
    ecrire(&racine, "/a.txt", "0123456789")
    ecrire(&racine, "/style.css", "body { color: red }")
    ecrire(&racine, "/data.bin", &data)
    ecrire(&racine, "/sub/index.html", "sous-index")
    ecrire(&racine, "/sub/page.html", "<p>page</p>")
    ecrire(&racine, "/sub/.hidden/x", "hidden")
    ecrire(&racine, "/.secret", "hidden")
    ecrire(&racine, "/my file.txt", "avec espace")
    ecrire(&racine, "/été.txt", "ete")
    ecrire(&dehors, "/secret.txt", "SECRET")
    let sortant: string = chemin_sous(&dehors, "/secret.txt")
    let l1 = lien_sous(&sortant, &racine, "/link_out")
    let l2 = lien_sous(&dehors, &racine, "/linkdir_out")
    let l3 = lien_sous("a.txt", &racine, "/link_in")
    let l4 = lien_sous("/inexistant/nulle/part", &racine, "/lien_cassé")
    check(&mut failures, l1 == 0 && l2 == 0 && l3 == 0 && l4 == 0, "liens symboliques créés")

    // journal d'accès : stderr redirigé vers un fichier
    let fichier_journal: string = chemin_sous(&base, "/acces.log")
    let nom_journal = io::c_string(&fichier_journal)
    let mut log_ok = false
    let mut stderr_initial: i32 = -1
    unsafe {
        let fd: i32 = creat(nom_journal.ptr, 420)
        if fd >= 0 {
            stderr_initial = dup(2)
            let r = dup2(fd, 2)
            log_ok = r == 2
        }
    }
    check(&mut failures, log_ok, "stderr redirigé vers un fichier")

    // serveur principal
    let mut serveur: Server<Etat> = Server::new(nouvel_etat())
    serveur.get("/api", api)
    serveur.get("/", ouvert)
    serveur.get("/static/override.txt", prioritaire)
    serveur.get("/redirige", redirige)
    serveur.get("/menteur", menteur)
    serveur.get("/vide", vide)
    serveur.get("/ferme", ferme)
    serveur.post("/echo", echo)
    serveur.post("/formulaire", formulaire)
    serveur.post("/televersement", televersement)
    serveur.get("/cookies", cookies)
    serveur.get("/journal", journal)
    serveur.get("/journal/reset", vider)
    serveur.stream("/events", flux)
    serveur.stream("/lent", lent)
    serveur.serve_dir("/static", &racine)
    let mut cache = http::files::StaticOptions::new()
    cache.max_age = 3600
    cache.index = String.from("")
    serveur.serve_dir_with("/cache", &racine, &cache)
    let mut points = http::files::StaticOptions::new()
    points.dotfiles = true
    serveur.serve_dir_with("/dots", &racine, &points)
    serveur.before(avant1)
    serveur.before(avant2)
    serveur.before(avant3)
    serveur.after(apres1)
    serveur.after(apres2)
    serveur.cors("https://a.example, https://b.example", "GET, POST", "Content-Type")
    serveur.security_headers(true)
    serveur.content_security_policy("default-src 'self'")
    serveur.request_log(true)
    serveur.idle_ms = 1000
    let en_marche = lancer(serveur, 4)
    let port: u16 = en_marche.port()

    test_statique(&mut failures, port, &racine, &data)
    test_evasions(&mut failures, port)
    test_durcissement(&mut failures, port)
    test_requetes(&mut failures, port)
    test_intergiciels(&mut failures, port)
    test_flux(&mut failures, port)

    // limiteur sur un autre serveur
    let mut limite: Server<Etat> = Server::new(nouvel_etat())
    limite.get("/", ouvert)
    limite.rate_limit(3, 2000)
    let lim_marche = lancer(limite, 2)
    test_limiteur(&mut failures, lim_marche.port())
    let servies_limite: i64 = lim_marche.stop()
    check(&mut failures, servies_limite >= 6, "serveur à limiteur arrêté")

    let servies: i64 = en_marche.stop()
    check(&mut failures, servies > 100, "serveur principal arrêté")

    // stderr rétabli : les messages de panique et de LeakSanitizer reparaissent
    unsafe {
        if stderr_initial >= 0 {
            let r = dup2(stderr_initial, 2)
        }
    }
    // journal d'accès : lu après l'arrêt
    let journal_texte: string = filesystem::read_to_string(&fichier_journal).unwrap_or(String.from(""))
    check(&mut failures, text::contains(&journal_texte, "127.0.0.1 GET /api 200 "), "journal : ligne d'une requête réussie")
    check(&mut failures, text::contains(&journal_texte, "127.0.0.1 GET /static/a.txt 200 ") && text::contains(&journal_texte, "127.0.0.1 GET /static/a.txt 304 ") && text::contains(&journal_texte, "127.0.0.1 GET /static/a.txt 206 "), "journal : statuts 200, 304, 206")
    check(&mut failures, text::contains(&journal_texte, "GET /api 401 "), "journal : réponse d'un before")
    check(&mut failures, text::contains(&journal_texte, "ms\n"), "journal : durée en ms")
    check(&mut failures, !text::contains(&journal_texte, "\r"), "journal : aucun retour chariot")

    // nettoyage
    supprimer_sous(&racine, "/link_out")
    supprimer_sous(&racine, "/linkdir_out")
    supprimer_sous(&racine, "/link_in")
    supprimer_sous(&racine, "/lien_cassé")
    supprimer_sous(&racine, "/index.html")
    supprimer_sous(&racine, "/a.txt")
    supprimer_sous(&racine, "/style.css")
    supprimer_sous(&racine, "/data.bin")
    supprimer_sous(&racine, "/sub/index.html")
    supprimer_sous(&racine, "/sub/page.html")
    supprimer_sous(&racine, "/sub/.hidden/x")
    supprimer_sous(&racine, "/.secret")
    supprimer_sous(&racine, "/my file.txt")
    supprimer_sous(&racine, "/été.txt")
    supprimer_sous(&dehors, "/secret.txt")
    supprimer(&fichier_journal)
    let r1 = filesystem::remove_dir(&cache_dir)
    let r2 = filesystem::remove_dir(&sub)
    let r3 = filesystem::remove_dir(&vide_dir)
    let r4 = filesystem::remove_dir(&racine)
    let r5 = filesystem::remove_dir(&dehors)
    let r6 = filesystem::remove_dir(&base)
    return finish(failures)
}
"####;

const CLIENT_PERSISTANT: &str = r####"
// `std::http::Client` : connexions réutilisées (comptées côté client et côté
// serveur), connexion périmée, méthodes, authentification, pot à cookies,
// redirections (méthode, hôte différent), délai, corps trop grand, réponses
// chunked / jusqu'à fermeture / 100-continue lues sur un faux serveur, réponses
// invalides rejetées.
use std::collections::vec::Vec;
use std::http;
use std::http::Client;
use std::http::CookieOptions;
use std::http::Header;
use std::http::HttpError;
use std::http::Request;
use std::http::Response;
use std::http::Server;
use std::networking::TcpListener;
use std::networking::TcpStream;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::AtomicI64;
use std::time;

struct Etat {
    hits: AtomicI64,
    autre: i64,
}

fn url(port: u16, chemin: &str) -> string {
    let mut b = StringBuilder::new()
    let numero: string = text::from_i64(port as i64)
    b.push_str("http://127.0.0.1:")
    b.push_str(&numero)
    b.push_str(chemin)
    return b.to_string()
}

// ----- gestionnaires du vrai serveur -----

fn compte(etat: &Etat, requete: &Request) -> Response {
    let n: i64 = etat.hits.fetch_add(1) + 1
    let texte: string = text::from_i64(n)
    return Response::text(200, &texte)
}

fn qui(etat: &Etat, requete: &Request) -> Response {
    let vu: string = requete.header("authorization").unwrap_or(String.from("(aucune)"))
    return Response::text(200, &vu)
}

fn defaut(etat: &Etat, requete: &Request) -> Response {
    let vu: string = requete.header("x-defaut").unwrap_or(String.from("(aucun)"))
    return Response::text(200, &vu)
}

fn methode(etat: &Etat, requete: &Request) -> Response {
    let mut b = StringBuilder::new()
    b.push_str(&requete.method)
    b.push_str(":")
    b.push_str(&requete.body)
    b.push_str(":")
    let genre: string = requete.header("content-type").unwrap_or(String.from("-"))
    b.push_str(&genre)
    let texte: string = b.to_string()
    return Response::text(200, &texte)
}

fn poser(etat: &Etat, requete: &Request) -> Response {
    let mut reponse = Response::text(200, "pose")
    let options = CookieOptions::new()
    let a = reponse.set_cookie("a", "1", &options)
    let b = reponse.set_cookie("b", "deux mots", &options)
    let mut sous = CookieOptions::new()
    sous.path = String.from("/sous")
    let c = reponse.set_cookie("c", "3", &sous)
    return reponse
}

fn montrer(etat: &Etat, requete: &Request) -> Response {
    let vu: string = requete.header("cookie").unwrap_or(String.from("(aucun)"))
    return Response::text(200, &vu)
}

fn effacer(etat: &Etat, requete: &Request) -> Response {
    let mut reponse = Response::text(200, "efface")
    let r = reponse.delete_cookie("a")
    return reponse
}

fn redir_303(etat: &Etat, requete: &Request) -> Response {
    return Response::redirect(303, "/methode")
}

fn redir_302(etat: &Etat, requete: &Request) -> Response {
    return Response::redirect(302, "/methode")
}

fn redir_307(etat: &Etat, requete: &Request) -> Response {
    return Response::redirect(307, "/methode")
}

fn boucle(etat: &Etat, requete: &Request) -> Response {
    return Response::redirect(302, "/boucle")
}

fn ailleurs(etat: &Etat, requete: &Request) -> Response {
    match requete.query_get("to") {
        Some(cible) => { return Response::redirect(302, &cible) },
        None => { return Response::text(400, "to manquant") },
    }
    return Response::text(500, "?")
}

fn lent(etat: &Etat, requete: &Request) -> Response {
    threading::sleep_ms(700)
    return Response::text(200, "enfin")
}

fn gros(etat: &Etat, requete: &Request) -> Response {
    let mut b = StringBuilder::with_capacity(100000)
    let mut i: i64 = 0
    while i < 100000 {
        b.push_str("x")
        i += 1
    }
    let texte: string = b.to_string()
    return Response::text(200, &texte)
}

fn vide(etat: &Etat, requete: &Request) -> Response {
    return Response::new(204)
}

fn serveur(idle: i64, fils: usize) -> http::Running {
    let mut s: Server<Etat> = Server::new(Etat { hits: AtomicI64::new(0), autre: 0 })
    s.get("/n", compte)
    s.get("/qui", qui)
    s.get("/defaut", defaut)
    s.get("/vide", vide)
    s.get("/poser", poser)
    s.get("/montrer", montrer)
    s.get("/sous/montrer", montrer)
    s.get("/effacer", effacer)
    s.get("/lent", lent)
    s.get("/gros", gros)
    s.get("/redir302", redir_302)
    s.post("/redir302", redir_302)
    s.post("/redir303", redir_303)
    s.get("/redir303", redir_303)
    s.post("/redir307", redir_307)
    s.get("/boucle", boucle)
    s.get("/ailleurs", ailleurs)
    s.post("/methode", methode)
    s.get("/methode", methode)
    s.put("/methode", methode)
    s.delete("/methode", methode)
    s.idle_ms = idle
    match s.listen("127.0.0.1", 0, fils) {
        Ok(r) => { return r },
        Err(e) => { panic("listen impossible") },
    }
    panic("inatteignable")
}

// ----- faux serveur HTTP brut (réponses scriptées) -----

struct Faux {
    ecoute: TcpListener,
}

fn chemin_de(ligne: &str) -> string {
    let parts: Vec<string> = text::split(ligne, " ")
    if parts.len() < 2 {
        return String.from("")
    }
    return String.from(parts.get(1))
}

fn reponse_de(chemin: &str) -> string {
    if chemin == "/chunked" {
        return String.from("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n monde\r\n0\r\nX-Trailer: oui\r\n\r\n")
    }
    if chemin == "/ferme" {
        return String.from("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ncorps jusqu'a la fermeture")
    }
    if chemin == "/continue" {
        return String.from("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
    }
    if chemin == "/conflit" {
        return String.from("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nabc")
    }
    if chemin == "/double" {
        return String.from("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n")
    }
    if chemin == "/court" {
        return String.from("HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc")
    }
    if chemin == "/version" {
        return String.from("HTTP/2.0 200 OK\r\nContent-Length: 0\r\n\r\n")
    }
    if chemin == "/statut" {
        return String.from("HTTP/1.1 20 OK\r\nContent-Length: 0\r\n\r\n")
    }
    if chemin == "/sans-corps" {
        return String.from("HTTP/1.1 304 Not Modified\r\nContent-Length: 50\r\nETag: \"x\"\r\n\r\n")
    }
    if chemin == "/entete-nul" {
        return String.from("HTTP/1.1 200 OK\r\nX-A: a\r\nContent-Length: 0\r\n\r\n")
    }
    if chemin == "/cookies" {
        return String.from("HTTP/1.1 200 OK\r\nSet-Cookie: k1=v1; Path=/; HttpOnly\r\nSet-Cookie: k2=v2; Path=/; Max-Age=0\r\nSet-Cookie: k3=v3; Path=/profond; Secure\r\nContent-Length: 0\r\n\r\n")
    }
    if chemin == "/ordinaire" {
        return String.from("HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nvalide")
    }
    return String.from("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
}

// Sert des connexions jusqu'à la requête `/fin` ; rend le nombre de requêtes lues.
fn faux_serveur(faux: Faux) -> i64 {
    let mut lues: i64 = 0
    let mut fini = false
    while !fini {
        match faux.ecoute.accept() {
            Ok(flux) => {
                let mut conn: TcpStream = flux
                let t = conn.set_read_timeout(5000)
                let mut vivant = true
                while vivant {
                    // ligne de requête
                    let mut chemin: string = String.from("")
                    match conn.read_line() {
                        Ok(Some(ligne)) => { chemin = chemin_de(&ligne) },
                        Ok(None) => { vivant = false },
                        Err(e) => { vivant = false },
                    }
                    if vivant {
                        lues += 1
                        // en-têtes jusqu'à la ligne vide
                        let mut longueur: i64 = 0
                        let mut lisant = true
                        while lisant {
                            match conn.read_line() {
                                Ok(Some(ligne)) => {
                                    if mem.str_len(&ligne) == 0 {
                                        lisant = false
                                    } else {
                                        let minuscule: string = text::to_lowercase(&ligne)
                                        if text::starts_with(&minuscule, "content-length:") {
                                            let reste: string = text::substring(&ligne, 15, mem.str_len(&ligne))
                                            let valeur: string = text::trim(&reste)
                                            longueur = text::parse_i64(&valeur).unwrap_or(0)
                                        }
                                    }
                                },
                                Ok(None) => { lisant = false
                                    vivant = false },
                                Err(e) => { lisant = false
                                    vivant = false },
                            }
                        }
                        if longueur > 0 {
                            let corps = conn.read(try_as<usize>(longueur).unwrap())
                        }
                        if chemin == "/fin" {
                            let w = conn.write("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            fini = true
                            vivant = false
                        } else {
                            let reponse: string = reponse_de(&chemin)
                            let w = conn.write(&reponse)
                            if chemin == "/ferme" || chemin == "/court" {
                                vivant = false
                            }
                        }
                    }
                }
            },
            Err(e) => { fini = true },
        }
    }
    return lues
}

fn corps_de(resultat: Result<Response, HttpError>) -> string {
    match resultat {
        Ok(r) => { return String.from(&r.body) },
        Err(e) => {
            let mut b = StringBuilder::new()
            let message: string = e.message()
            b.push_str("ERREUR ")
            b.push_str(&message)
            return b.to_string()
        },
    }
    return String.from("?")
}

fn statut_de(resultat: Result<Response, HttpError>) -> i64 {
    match resultat {
        Ok(r) => { return r.status as i64 },
        Err(e) => { return -1 },
    }
    return -2
}

fn erreur_de(resultat: Result<Response, HttpError>) -> i32 {
    match resultat {
        Ok(r) => { return 0 },
        Err(e) => {
            match e {
                Malformed => { return 1 },
                TooLarge => { return 3 },
                Network(inner) => {
                    match inner {
                        TimedOut => { return 4 },
                        ConnectionRefused => { return 7 },
                        _ => { return 8 },
                    }
                },
                Closed => { return 5 },
                Unsupported => { return 6 },
                _ => { return 9 },
            }
        },
    }
    return -1
}

fn lire_corps(client: &mut Client, port: u16, chemin: &str) -> string {
    let adresse: string = url(port, chemin)
    return corps_de(client.get(&adresse))
}

fn lire_statut(client: &mut Client, port: u16, chemin: &str) -> i64 {
    let adresse: string = url(port, chemin)
    return statut_de(client.get(&adresse))
}

fn lire_erreur(client: &mut Client, port: u16, chemin: &str) -> i32 {
    let adresse: string = url(port, chemin)
    return erreur_de(client.get(&adresse))
}

fn lire_taille(client: &mut Client, port: u16, chemin: &str) -> usize {
    let corps: string = lire_corps(client, port, chemin)
    return mem.str_len(&corps)
}

fn envoyer(client: &mut Client, methode: &str, port: u16, chemin: &str, genre: &str, corps: &str) -> string {
    let adresse: string = url(port, chemin)
    if methode == "POST" {
        return corps_de(client.post(&adresse, genre, corps))
    }
    if methode == "PUT" {
        return corps_de(client.put(&adresse, genre, corps))
    }
    if methode == "DELETE" {
        return corps_de(client.delete(&adresse))
    }
    return corps_de(client.get(&adresse))
}

fn requete_avec(client: &mut Client, methode: &str, port: u16, chemin: &str, entetes: &Vec<Header>) -> Result<Response, HttpError> {
    let adresse: string = url(port, chemin)
    return client.request(methode, &adresse, entetes, "")
}

// ----- tests -----

fn test_reutilisation(failures: &mut i64) {
    let en_marche = serveur(2000, 2)
    let port: u16 = en_marche.port()
    let adresse: string = url(port, "/n")
    let mut client = Client::new()
    check(failures, corps_de(client.get(&adresse)) == "1", "premier GET")
    check(failures, corps_de(client.get(&adresse)) == "2", "deuxième GET sur la même connexion")
    check(failures, corps_de(client.get(&adresse)) == "3", "troisième GET")
    check(failures, client.connections_opened() == 1 && client.connections_reused() == 2, "une connexion ouverte, deux réutilisations")
    // un autre hôte:port a sa propre connexion
    let autre = serveur(2000, 1)
    let adresse2: string = url(autre.port(), "/n")
    check(failures, corps_de(client.get(&adresse2)) == "1", "autre serveur")
    check(failures, corps_de(client.get(&adresse)) == "4", "retour au premier serveur : sa connexion est toujours là")
    check(failures, client.connections_opened() == 2 && client.connections_reused() == 3, "une connexion par hôte:port")
    // POST et HEAD réutilisent aussi la connexion
    let methode_url: string = url(port, "/methode")
    check(failures, corps_de(client.post(&methode_url, "text/plain", "salut")) == "POST:salut:text/plain", "POST sur la connexion réutilisée")
    check(failures, statut_de(client.head(&adresse)) == 200, "HEAD")
    check(failures, corps_de(client.get(&adresse)) == "6", "GET après HEAD (le HEAD a exécuté le gestionnaire) : réponse non décalée")
    check(failures, client.connections_opened() == 2, "toujours deux connexions")
    check(failures, corps_de(client.put(&methode_url, "application/json", "{}")) == "PUT:{}:application/json", "PUT")
    check(failures, corps_de(client.delete(&methode_url)) == "DELETE::-", "DELETE")
    check(failures, lire_statut(&mut client, port, "/vide") == 204, "204 sans corps")
    check(failures, corps_de(client.get(&adresse)) == "7", "GET après 204 : flux resynchronisé")
    client.close_idle()
    let servies_autre: i64 = autre.stop()
    let servies: i64 = en_marche.stop()
    check(failures, servies == 1, "côté serveur : une seule connexion acceptée pour 11 requêtes")
    check(failures, servies_autre == 1, "côté second serveur : une connexion")
    // sans client persistant : une connexion par requête
    let isole = serveur(2000, 2)
    let adresse3: string = url(isole.port(), "/n")
    let r1 = http::get(&adresse3)
    let r2 = http::get(&adresse3)
    check(failures, corps_de(r1) == "1" && corps_de(r2) == "2", "http::get : deux requêtes")
    check(failures, isole.stop() == 2, "http::get : une connexion par appel")
}

fn test_perimee(failures: &mut i64) {
    // le serveur ferme les connexions inactives au bout de 300 ms
    let en_marche = serveur(300, 2)
    let port: u16 = en_marche.port()
    let adresse: string = url(port, "/n")
    let methode_url: string = url(port, "/methode")
    let mut client = Client::new()
    check(failures, corps_de(client.get(&adresse)) == "1", "avant la pause")
    threading::sleep_ms(900)
    check(failures, corps_de(client.get(&adresse)) == "2", "après fermeture par le serveur : GET réussi")
    check(failures, client.connections_opened() == 2 && client.connections_reused() == 0, "connexion périmée écartée, nouvelle connexion ouverte")
    threading::sleep_ms(900)
    check(failures, corps_de(client.post(&methode_url, "text/plain", "x")) == "POST:x:text/plain", "POST après fermeture par le serveur : réussi")
    check(failures, client.connections_opened() == 3, "POST sur une nouvelle connexion (jamais rejoué)")
    // la requête suivante, sans pause, réutilise
    check(failures, corps_de(client.get(&adresse)) == "3", "GET suivant")
    check(failures, client.connections_opened() == 3 && client.connections_reused() == 1, "réutilisation immédiate")
    client.close_idle()
    check(failures, en_marche.stop() == 3, "côté serveur : trois connexions")
}

fn test_entetes(failures: &mut i64) {
    let en_marche = serveur(2000, 2)
    let port: u16 = en_marche.port()
    let mut client = Client::new()
    check(failures, lire_corps(&mut client, port, "/qui") == "(aucune)", "pas d'Authorization par défaut")
    client.basic_auth("awa", "s3cr:et")
    // base64("awa:s3cr:et") = YXdhOnMzY3I6ZXQ=
    check(failures, lire_corps(&mut client, port, "/qui") == "Basic YXdhOnMzY3I6ZXQ=", "basic_auth")
    client.bearer_auth("jeton123")
    check(failures, lire_corps(&mut client, port, "/qui") == "Bearer jeton123", "bearer_auth remplace basic_auth")
    client.set_header("X-Defaut", "valeur")
    check(failures, lire_corps(&mut client, port, "/defaut") == "valeur", "en-tête par défaut")
    let mut propres: Vec<Header> = Vec::new()
    propres.push(Header { name: String.from("X-Defaut"), value: String.from("propre") })
    check(failures, corps_de(requete_avec(&mut client, "GET", port, "/defaut", &propres)) == "propre", "l'en-tête de la requête l'emporte")
    client.set_header("X-Defaut", "remplace")
    check(failures, lire_corps(&mut client, port, "/defaut") == "remplace", "set_header remplace")
    // injection refusée avant l'envoi
    let mut vilains: Vec<Header> = Vec::new()
    vilains.push(Header { name: String.from("X-A"), value: String.from("b\r\nX-Injecte: 1") })
    check(failures, erreur_de(requete_avec(&mut client, "GET", port, "/qui", &vilains)) == 1, "CRLF dans une valeur d'en-tête : refusé")
    check(failures, erreur_de(requete_avec(&mut client, "GET\r\nX: y", port, "/qui", &propres)) == 1, "CRLF dans la méthode : refusé")
    check(failures, lire_erreur(&mut client, port, "/qui\r\nX-Injecte: 1") == 1, "CRLF dans l'URL : refusé")
    check(failures, erreur_de(client.get("ftp://127.0.0.1/x")) != 0, "schéma ftp refusé")
    check(failures, erreur_de(client.get("pas une url")) != 0, "URL invalide")
    client.close_idle()
    let servies: i64 = en_marche.stop()
    check(failures, servies >= 1, "serveur arrêté")
}

fn test_cookies(failures: &mut i64) {
    let en_marche = serveur(2000, 2)
    let port: u16 = en_marche.port()
    let mut client = Client::new()
    // sans pot : rien n'est mémorisé
    let rien = lire_statut(&mut client, port, "/poser")
    check(failures, client.cookie_count() == 0, "pot désactivé : aucun cookie mémorisé")
    check(failures, lire_corps(&mut client, port, "/montrer") == "(aucun)", "pot désactivé : aucun Cookie envoyé")
    client.enable_cookies()
    let pose = lire_statut(&mut client, port, "/poser")
    check(failures, client.cookie_count() == 3, "trois cookies mémorisés")
    check(failures, client.cookie("b").unwrap() == "deux mots", "valeur décodée")
    let vu: string = lire_corps(&mut client, port, "/montrer")
    check(failures, text::contains(&vu, "a=1") && text::contains(&vu, "b=deux%20mots") && !text::contains(&vu, "c=3"), "Cookie renvoyé sur /, pas le cookie de /sous")
    let vu_sous: string = lire_corps(&mut client, port, "/sous/montrer")
    check(failures, text::contains(&vu_sous, "a=1") && text::contains(&vu_sous, "c=3"), "Cookie de /sous renvoyé sous /sous")
    // suppression par Max-Age=0
    let supprime = lire_statut(&mut client, port, "/effacer")
    check(failures, client.cookie_count() == 2 && client.cookie("a").is_none(), "delete_cookie efface du pot")
    let apres: string = lire_corps(&mut client, port, "/montrer")
    check(failures, !text::contains(&apres, "a=1") && text::contains(&apres, "b="), "le cookie effacé n'est plus envoyé")
    client.clear_cookies()
    check(failures, client.cookie_count() == 0 && lire_corps(&mut client, port, "/montrer") == "(aucun)", "clear_cookies")
    // un cookie explicite de la requête n'est pas écrasé par le pot
    let pose2 = lire_statut(&mut client, port, "/poser")
    let mut explicite: Vec<Header> = Vec::new()
    explicite.push(Header { name: String.from("Cookie"), value: String.from("a=explicite") })
    let ex: string = corps_de(requete_avec(&mut client, "GET", port, "/montrer", &explicite))
    check(failures, text::starts_with(&ex, "a=explicite"), "Cookie explicite conservé")
    client.close_idle()
    let servies: i64 = en_marche.stop()
    check(failures, servies >= 1, "serveur arrêté")
}

fn test_redirections(failures: &mut i64) {
    let en_marche = serveur(2000, 3)
    let port: u16 = en_marche.port()
    let mut client = Client::new()
    check(failures, envoyer(&mut client, "POST", port, "/redir303", "text/plain", "corps") == "GET::-", "POST + 303 : GET sans corps")
    check(failures, envoyer(&mut client, "POST", port, "/redir302", "text/plain", "corps") == "GET::-", "POST + 302 : GET sans corps")
    check(failures, envoyer(&mut client, "POST", port, "/redir307", "text/plain", "corps") == "POST:corps:text/plain", "POST + 307 : méthode et corps conservés")
    check(failures, lire_corps(&mut client, port, "/redir302") == "GET::-", "GET + 302")
    check(failures, lire_statut(&mut client, port, "/boucle") == 302, "boucle : s'arrête après 5 redirections avec la dernière réponse")
    client.set_follow_redirects(false)
        check(failures, lire_statut(&mut client, port, "/redir302") == 302, "redirections non suivies")
    client.set_follow_redirects(true)
    // hôte différent : l'en-tête Authorization n'est pas transmis
    let autre = serveur(2000, 1)
    let cible: string = url(autre.port(), "/qui")
    let mut via = StringBuilder::new()
    via.push_str("/ailleurs?to=")
    via.push_str(&cible)
    let chemin_via: string = via.to_string()
    client.basic_auth("awa", "x")
    check(failures, lire_corps(&mut client, port, "/qui") == "Basic YXdhOng=", "Authorization envoyé à l'origine")
    check(failures, lire_corps(&mut client, port, &chemin_via) == "(aucune)", "redirection vers un autre hôte:port : Authorization retiré")
    client.close_idle()
    let a: i64 = autre.stop()
    let b: i64 = en_marche.stop()
    check(failures, a >= 1 && b >= 1, "serveurs arrêtés")
}

fn test_limites(failures: &mut i64) {
    let en_marche = serveur(2000, 3)
    let port: u16 = en_marche.port()
    let mut client = Client::new()
    client.set_timeout(200)
    let debut = time::Instant::now()
    check(failures, lire_erreur(&mut client, port, "/lent") == 4, "délai dépassé : Timeout")
    check(failures, debut.elapsed_ms() < 650, "le délai coupe avant la fin du gestionnaire lent")
    client.set_timeout(5000)
    check(failures, lire_corps(&mut client, port, "/n") == "1", "le client reste utilisable après un délai")
    client.set_max_body(1000)
    check(failures, lire_erreur(&mut client, port, "/gros") == 3, "corps de 100 000 octets avec max_body 1 000 : TooLarge")
    check(failures, lire_corps(&mut client, port, "/n") == "2", "utilisable après TooLarge")
    client.set_max_body(200000)
    check(failures, lire_taille(&mut client, port, "/gros") == 100000, "corps de 100 000 octets accepté")
    check(failures, erreur_de(client.get("http://127.0.0.1:1/")) != 0, "connexion refusée : erreur")
    client.close_idle()
    let servies: i64 = en_marche.stop()
    check(failures, servies >= 1, "serveur arrêté")
}

fn test_faux(failures: &mut i64) {
    let ecoute: TcpListener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let locale = ecoute.local_addr().unwrap()
    let port: u16 = locale.port
    let fil = threading::spawn(faux_serveur, Faux { ecoute: ecoute })
    let mut client = Client::new()
    client.set_timeout(3000)
    check(failures, lire_corps(&mut client, port, "/ordinaire") == "valide", "réponse ordinaire")
    check(failures, lire_corps(&mut client, port, "/chunked") == "hello monde", "réponse chunked (extension et trailer ignorés)")
    check(failures, lire_corps(&mut client, port, "/ordinaire") == "valide", "réponse suivante sur la même connexion après chunked")
    check(failures, client.connections_opened() == 1, "tout sur une connexion")
    check(failures, lire_corps(&mut client, port, "/continue") == "ok", "100 Continue ignoré")
    check(failures, lire_statut(&mut client, port, "/sans-corps") == 304, "304 : pas de corps malgré Content-Length")
    check(failures, lire_corps(&mut client, port, "/ordinaire") == "valide", "flux resynchronisé après le 304")
    check(failures, lire_corps(&mut client, port, "/ferme") == "corps jusqu'a la fermeture", "corps jusqu'à la fermeture")
    check(failures, lire_corps(&mut client, port, "/ordinaire") == "valide", "nouvelle connexion après Connection: close")
    check(failures, client.connections_opened() == 2, "deux connexions")
    check(failures, lire_erreur(&mut client, port, "/conflit") == 1, "Content-Length en conflit : Malformed")
    check(failures, lire_erreur(&mut client, port, "/double") == 1, "Content-Length + chunked : Malformed")
    check(failures, lire_erreur(&mut client, port, "/court") == 5, "corps tronqué : Closed")
    check(failures, lire_erreur(&mut client, port, "/version") == 6, "HTTP/2.0 : Unsupported")
    check(failures, lire_erreur(&mut client, port, "/statut") == 1, "code de statut à deux chiffres : Malformed")
    // une réponse invalide ne laisse pas la connexion dans le pot
    check(failures, lire_corps(&mut client, port, "/ordinaire") == "valide", "client utilisable après les réponses invalides")
    // cookies posés par le faux serveur : Max-Age=0 efface, Secure jamais renvoyé en clair
    client.enable_cookies()
    let c = lire_statut(&mut client, port, "/cookies")
    check(failures, client.cookie("k1").unwrap() == "v1" && client.cookie("k2").is_none(), "k1 mémorisé, k2 (Max-Age=0) non")
    check(failures, client.cookie_count() == 1, "k3 (Secure) n'est pas gardé : jamais renvoyé en clair")
    client.close_idle()
    let fin = lire_statut(&mut client, port, "/fin")
    let lues: i64 = fil.join()
    check(failures, lues >= 14, "le faux serveur a lu toutes les requêtes")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_reutilisation(&mut failures)
    test_perimee(&mut failures)
    test_entetes(&mut failures)
    test_cookies(&mut failures)
    test_redirections(&mut failures)
    test_limites(&mut failures)
    test_faux(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn fonctions_pures() {
    support::verifier("http_etendu_fonctions_pures", FONCTIONS_PURES);
}

#[test]
fn serveur_etendu() {
    support::verifier("http_etendu_serveur_etendu", SERVEUR_ETENDU);
}

#[test]
fn client_persistant() {
    support::verifier("http_etendu_client_persistant", CLIENT_PERSISTANT);
}
