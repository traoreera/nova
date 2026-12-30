//! `std::log` (nova.md §23.35) : niveaux, destinations, champs structurés et écritures concurrentes sans ligne coupée.

mod support;

const JOURNAL_DE_BORD: &str = r####"
// Tests de `std::log` : niveaux, formats, champs, filtrage, fichier, threads,
// environnement, sorties standard.

use std::cmp::Ord;
use std::collections::vec::Vec;
use std::env;
use std::filesystem;
use std::json;
use std::json::Json;
use std::log;
use std::log::Field;
use std::log::Format;
use std::log::Level;
use std::log::Logger;
use std::path;
use std::process::Command;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::Shared;
use std::threading::Thread;
use std::time;

fn is(failures: &mut i64, got: string, want: &str, name: &str) {
    if got == want {
        check(failures, true, name)
    } else {
        print("  obtenu :", got, "attendu :", want)
        check(failures, false, name)
    }
}

fn no_fields() -> Vec<Field> {
    return Vec::new()
}

// `Level::Info.name()` sur une variante nue échoue à `nova build` (voir RAPPORT.md).
fn name_of(level: Level) -> string {
    return level.name()
}

fn rank_of(level: Level) -> i64 {
    return level.rank()
}

fn opt_level(text: &str) -> string {
    match Level::parse(text) {
        Some(l) => { return l.name() },
        None => { return String.from("aucun") },
    }
    return String.from("?")
}

fn test_levels(failures: &mut i64) {
    is(failures, name_of(Level::Trace), "TRACE", "nom Trace")
    is(failures, name_of(Level::Debug), "DEBUG", "nom Debug")
    is(failures, name_of(Level::Info), "INFO", "nom Info")
    is(failures, name_of(Level::Warn), "WARN", "nom Warn")
    is(failures, name_of(Level::Error), "ERROR", "nom Error")
    check(failures, rank_of(Level::Trace) == 0 && rank_of(Level::Error) == 4, "rangs extremes")
    check(failures, rank_of(Level::Debug) == 1 && rank_of(Level::Info) == 2 && rank_of(Level::Warn) == 3, "rangs")
    is(failures, opt_level("debug"), "DEBUG", "parse debug")
    is(failures, opt_level("INFO"), "INFO", "parse INFO")
    is(failures, opt_level("WaRn"), "WARN", "parse WaRn")
    is(failures, opt_level("warning"), "WARN", "parse warning")
    is(failures, opt_level("Error"), "ERROR", "parse Error")
    is(failures, opt_level("trace"), "TRACE", "parse trace")
    is(failures, opt_level(""), "aucun", "parse vide")
    is(failures, opt_level("verbose"), "aucun", "parse inconnu")
    is(failures, opt_level(" info"), "aucun", "parse espace")
    is(failures, name_of(Level::from_rank(-5)), "TRACE", "from_rank negatif")
    is(failures, name_of(Level::from_rank(2)), "INFO", "from_rank 2")
    is(failures, name_of(Level::from_rank(99)), "ERROR", "from_rank grand")
    let debug = Level::Debug
    let info = Level::Info
    check(failures, debug.less(&info), "Ord : Debug < Info")
    check(failures, !info.less(&debug), "Ord : Info !< Debug")
    check(failures, !info.less(&info), "Ord : irreflexif")
    check(failures, info.greater_eq(&debug), "Ord : greater_eq")
    let copy: Level = info.copy()
    check(failures, copy.rank() == 2, "copy")
}

fn test_timestamp(failures: &mut i64) {
    is(failures, log::format_timestamp(0), "1970-01-01T00:00:00.000Z", "horodatage 0")
    is(failures, log::format_timestamp(1798621200123), "2026-12-30T09:00:00.123Z", "horodatage 2026")
    is(failures, log::format_timestamp(951868799007), "2000-02-29T23:59:59.007Z", "horodatage bissextile")
    is(failures, log::format_timestamp(-1), "1969-12-31T23:59:59.999Z", "horodatage avant 1970")
    is(failures, log::format_timestamp(999), "1970-01-01T00:00:00.999Z", "horodatage 999 ms")
    is(failures, log::format_timestamp(1000), "1970-01-01T00:00:01.000Z", "horodatage 1000 ms")
    is(failures, log::format_timestamp(9223372036854), "2262-04-11T23:47:16.854Z", "horodatage lointain")
    let now: string = log::format_timestamp(time::unix_millis())
    check(failures, mem.str_len(&now) == 24 && text::ends_with(&now, "Z"), "horodatage actuel")
}

fn test_text_format(failures: &mut i64) {
    let logger = Logger::new_stderr(Level::Trace)
    let none = no_fields()
    let at: i64 = 1798621200123
    is(failures, logger.format_line(at, Level::Info, "message", &none), "2026-12-30T09:00:00.123Z INFO message", "ligne simple")
    is(failures, logger.format_line(at, Level::Error, "", &none), "2026-12-30T09:00:00.123Z ERROR", "message vide")
    is(failures, logger.format_line(at, Level::Warn, "a b  c", &none), "2026-12-30T09:00:00.123Z WARN a b  c", "message avec espaces")
    is(failures, logger.format_line(at, Level::Debug, "déjà vu", &none), "2026-12-30T09:00:00.123Z DEBUG déjà vu", "message UTF-8")

    // champs
    let mut f: Vec<Field> = Vec::new()
    f.push(log::field("user", "awa"))
    f.push(log::field("name", "Awa K."))
    f.push(log::field("empty", ""))
    f.push(log::field("eq", "a=b"))
    f.push(log::field("quote", "dit \"oui\""))
    f.push(log::field("back", "c:\\dir"))
    f.push(log::field_i64("n", -42))
    f.push(log::field_bool("ok", true))
    f.push(log::field_bool("ko", false))
    f.push(log::field_f64("pi", 3.5))
    f.push(log::field("accent", "café"))
    is(failures, logger.format_line(at, Level::Info, "m", &f),
        "2026-12-30T09:00:00.123Z INFO m user=awa name=\"Awa K.\" empty=\"\" eq=\"a=b\" quote=\"dit \\\"oui\\\"\" back=\"c:\\\\dir\" n=-42 ok=true ko=false pi=3.5 accent=café",
        "champs et guillemets")

    // contrôles : la ligne reste une ligne
    let mut g: Vec<Field> = Vec::new()
    g.push(log::field("multi", "l1\nl2\r\n\tfin"))
    let mut ctl = StringBuilder::new()
    ctl.push_str("a\nb\rc\td")
    ctl.push_byte(1)
    ctl.push_str("e")
    ctl.push_byte(127)
    let l: string = logger.format_line(at, Level::Info, ctl.as_str(), &g)
    is(failures, String.from(&l), "2026-12-30T09:00:00.123Z INFO a\\nb\\rc\\td\\x01e\\x7f multi=\"l1\\nl2\\r\\n\\tfin\"", "controles echappes")
    let mut raw = true
    let mut i: usize = 0
    while i < mem.str_len(&l) {
        if text::byte_at(&l, i) < 32 {
            raw = false
        }
        i += 1
    }
    check(failures, raw, "aucun octet de controle dans la ligne")

    // clés
    let mut k: Vec<Field> = Vec::new()
    k.push(log::field("with space", "1"))
    k.push(log::field("a=b", "2"))
    k.push(log::field("", "3"))
    k.push(log::field("clé", "4"))
    k.push(log::field("q\"x", "5"))
    is(failures, logger.format_line(at, Level::Info, "m", &k),
        "2026-12-30T09:00:00.123Z INFO m with_space=1 a_b=2 _=3 clé=4 q_x=5", "cles assainies")
}

fn test_context_and_json(failures: &mut i64) {
    let at: i64 = 1798621200123
    let ctx = Logger::new_stderr(Level::Trace).with_field("app", "nova").with_field("version", "0.2 beta")
    let mut f: Vec<Field> = Vec::new()
    f.push(log::field("user", "awa"))
    is(failures, ctx.format_line(at, Level::Info, "go", &f),
        "2026-12-30T09:00:00.123Z INFO go app=nova version=\"0.2 beta\" user=awa", "champs fixes avant les champs de l'appel")

    let jl = Logger::new_stderr(Level::Trace).with_format(Format::JsonLines).with_field("app", "nova")
    let mut g: Vec<Field> = Vec::new()
    g.push(log::field("user", "Awa \"K\""))
    g.push(log::field("note", "a\nb"))
    g.push(log::field("level", "x"))
    g.push(log::field("msg", "y"))
    g.push(log::field("time", "z"))
    g.push(log::field("user", "bis"))
    let line: string = jl.format_line(at, Level::Warn, "a\tb \"q\"", &g)
    check(failures, !text::contains(&line, "\n"), "json : une seule ligne")
    match json::parse(&line) {
        Ok(doc) => {
            is(failures, doc.get("time").unwrap().as_str().unwrap(), "2026-12-30T09:00:00.123Z", "json : time")
            is(failures, doc.get("level").unwrap().as_str().unwrap(), "WARN", "json : level")
            is(failures, doc.get("msg").unwrap().as_str().unwrap(), "a\tb \"q\"", "json : msg")
            is(failures, doc.get("app").unwrap().as_str().unwrap(), "nova", "json : champ fixe")
            is(failures, doc.get("user").unwrap().as_str().unwrap(), "bis", "json : doublon, le dernier gagne")
            is(failures, doc.get("note").unwrap().as_str().unwrap(), "a\nb", "json : saut de ligne")
            is(failures, doc.get("_level").unwrap().as_str().unwrap(), "x", "json : level reserve")
            is(failures, doc.get("_msg").unwrap().as_str().unwrap(), "y", "json : msg reserve")
            is(failures, doc.get("_time").unwrap().as_str().unwrap(), "z", "json : time reserve")
            check(failures, doc.len() == 9, "json : 9 membres")
        },
        Err(e) => {
            print(e.describe())
            check(failures, false, "json : analyse de la ligne")
        },
    }
    let empty = no_fields()
    is(failures, jl.format_line(at, Level::Info, "x", &empty),
        "{\"time\":\"2026-12-30T09:00:00.123Z\",\"level\":\"INFO\",\"msg\":\"x\",\"app\":\"nova\"}", "json : forme exacte")
}

fn read_lines(file: &str) -> Vec<string> {
    let content: string = filesystem::read_to_string(file).unwrap()
    let mut lines: Vec<string> = text::split(&content, "\n")
    // le dernier morceau (après le dernier `\n`) est vide
    let last: string = lines.pop().unwrap()
    if mem.str_len(&last) != 0 {
        lines.push(last)
        lines.push(String.from("<<fin sans retour a la ligne>>"))
    }
    return lines
}

fn temp_file(tag: &str) -> string {
    let mut name = StringBuilder::new()
    name.push_str("nova_log_")
    name.push_str(tag)
    name.push_byte(95)
    let stamp: string = text::from_i64(time::unix_nanos())
    name.push_str(&stamp)
    name.push_str(".log")
    let dir: string = path::temp_dir()
    return path::join(&dir, name.as_str())
}

fn test_file_and_levels(failures: &mut i64) {
    let file: string = temp_file("niveaux")
    let logger = Logger::to_file(&file, Level::Info).unwrap()
    check(failures, filesystem::is_file(&file), "to_file cree le fichier")
    logger.trace("t")
    logger.debug("d")
    logger.info("i")
    logger.warn("w")
    logger.error("e")
    check(failures, logger.lines() == 3, "3 lignes ecrites a Info")
    logger.set_level(Level::Error)
    logger.warn("w2")
    logger.error("e2")
    check(failures, logger.lines() == 4, "4 lignes apres set_level Error")
    logger.set_level(Level::Trace)
    logger.trace("t3")
    check(failures, logger.level().rank() == 0, "level() relu")
    check(failures, logger.enabled(Level::Trace) && logger.enabled(Level::Error), "enabled a Trace")
    logger.set_level(Level::Warn)
    check(failures, !logger.enabled(Level::Info) && logger.enabled(Level::Warn), "enabled a Warn")
    let mut f: Vec<Field> = Vec::new()
    f.push(log::field("k", "v w"))
    logger.error_with("avec champs", &f)
    logger.info_with("filtre", &f)
    logger.warn_with("w", &f)
    logger.debug_with("filtre", &f)
    logger.trace_with("filtre", &f)
    logger.log(Level::Error, "log direct")
    logger.log_with(Level::Warn, "log_with direct", &f)
    check(failures, logger.failures() == 0, "aucun echec d'ecriture")
    let lines: Vec<string> = read_lines(&file)
    check(failures, lines.len() == 9, "9 lignes dans le fichier")
    check(failures, text::ends_with(lines.get(0), "INFO i"), "ligne Info")
    check(failures, text::ends_with(lines.get(1), "WARN w"), "ligne Warn")
    check(failures, text::ends_with(lines.get(2), "ERROR e"), "ligne Error")
    check(failures, text::ends_with(lines.get(3), "ERROR e2"), "ligne e2")
    check(failures, text::ends_with(lines.get(4), "TRACE t3"), "ligne t3")
    check(failures, text::ends_with(lines.get(5), "ERROR avec champs k=\"v w\""), "ligne avec champs")
    check(failures, text::ends_with(lines.get(8), "WARN log_with direct k=\"v w\""), "log_with")
    // ajout : un second journal sur le même fichier continue
    let again = Logger::to_file(&file, Level::Info).unwrap()
    again.info("suite")
    let after: Vec<string> = read_lines(&file)
    check(failures, after.len() == 10, "ajout a la suite")
    // le fichier supprimé en cours de route : l'écriture le recrée (rotation)
    filesystem::remove_file(&file).unwrap()
    again.info("apres rotation")
    let rotated: Vec<string> = read_lines(&file)
    check(failures, rotated.len() == 1, "rotation : fichier recree")
    filesystem::remove_file(&file).unwrap()
}

fn test_file_errors(failures: &mut i64) {
    let base: string = path::temp_dir()
    let bad: string = path::join(&base, "nova_log_absent_dir_xyz/sous/journal.log")
    match Logger::to_file(&bad, Level::Info) {
        Ok(_) => { check(failures, false, "to_file : repertoire absent refuse") },
        Err(e) => { check(failures, true, "to_file : repertoire absent refuse") },
    }
    // un répertoire n'est pas un fichier de journal
    let tmp: string = path::temp_dir()
    match Logger::to_file(&tmp, Level::Info) {
        Ok(_) => { check(failures, false, "to_file : un repertoire est refuse") },
        Err(e) => { check(failures, true, "to_file : un repertoire est refuse") },
    }
    // le fichier disparaît (répertoire supprimé) : on compte l'échec, pas de panique
    let dir: string = path::join(&tmp, "nova_log_tmpdir_a3")
    let made = filesystem::create_dir(&dir)
    let file: string = path::join(&dir, "x.log")
    let logger = Logger::to_file(&file, Level::Info).unwrap()
    logger.info("un")
    filesystem::remove_file(&file).unwrap()
    filesystem::remove_dir(&dir).unwrap()
    logger.info("deux")
    logger.warn("trois")
    check(failures, logger.failures() == 2, "echecs comptes sans panique")
    check(failures, logger.lines() == 1, "une seule ligne reussie")
}

// ----- plusieurs threads -----

struct Job {
    logger: Shared<Logger>,
    id: i64,
    count: i64,
}

fn worker(job: Job) -> i64 {
    let logger: &Logger = job.logger.get()
    let padding: string = String.from("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")
    let mut i: i64 = 0
    while i < job.count {
        let mut fields: Vec<Field> = Vec::new()
        fields.push(log::field_i64("t", job.id))
        fields.push(log::field_i64("i", i))
        fields.push(log::field("pad", &padding))
        logger.info_with("worker", &fields)
        i += 1
    }
    return job.id
}

// Lance `threads` fils qui écrivent `count` lignes chacun dans `logger`.
fn run_workers(logger: &Shared<Logger>, threads: i64, count: i64) -> i64 {
    let entry: fn(Job) -> i64 = worker
    let mut running: Vec<Thread<i64>> = Vec::new()
    let mut t: i64 = 0
    while t < threads {
        let job = Job { logger: logger.clone(), id: t, count: count }
        running.push(threading::spawn(entry, job))
        t += 1
    }
    let mut sum: i64 = 0
    while running.len() > 0 {
        let th: Thread<i64> = running.pop().unwrap()
        sum += th.join()
    }
    return sum
}

// Entier de `t=3` (après les deux premiers octets), `otherwise` sinon.
fn tail_i64(part: &string, otherwise: i64) -> i64 {
    let digits: string = text::substring(part, 2, mem.str_len(part))
    return text::parse_i64(&digits).unwrap_or(otherwise)
}

fn test_threads_text(failures: &mut i64) {
    let file: string = temp_file("threads")
    let shared: Shared<Logger> = Shared::new(Logger::to_file(&file, Level::Info).unwrap())
    let sum: i64 = run_workers(&shared, 8, 200)
    check(failures, sum == 28, "8 fils termines")
    check(failures, shared.get().lines() == 1600, "lines() = 1600")
    check(failures, shared.get().failures() == 0, "aucun echec")
    let lines: Vec<string> = read_lines(&file)
    check(failures, lines.len() == 1600, "1600 lignes dans le fichier")
    // chaque ligne est entière, chaque couple (fil, indice) paraît une fois
    let mut seen: Vec<i64> = Vec::new()
    let mut k: i64 = 0
    while k < 1600 {
        seen.push(0)
        k += 1
    }
    let mut bad: i64 = 0
    let mut n: usize = 0
    while n < lines.len() {
        let line: &string = lines.get(n)
        let parts: Vec<string> = text::split(line, " ")
        let mut ok = parts.len() == 6 && mem.str_len(line) > 300
        if ok {
            let stamp: &string = parts.get(0)
            ok = mem.str_len(stamp) == 24 && text::byte_at(stamp, 4) == 45 && text::byte_at(stamp, 10) == 84 && text::byte_at(stamp, 23) == 90
            ok = ok && *parts.get(1) == "INFO" && *parts.get(2) == "worker"
            ok = ok && text::starts_with(parts.get(3), "t=") && text::starts_with(parts.get(4), "i=") && text::starts_with(parts.get(5), "pad=xxx")
            if ok {
                let t: i64 = tail_i64(parts.get(3), -1)
                let i: i64 = tail_i64(parts.get(4), -1)
                if t >= 0 && t < 8 && i >= 0 && i < 200 {
                    let at: usize = try_as<usize>(t * 200 + i).unwrap()
                    let old: i64 = *seen.get(at)
                    seen.set(at, old + 1)
                } else {
                    ok = false
                }
            }
        }
        if !ok {
            bad += 1
            if bad < 4 {
                print("  ligne mauvaise :", *line)
            }
        }
        n += 1
    }
    check(failures, bad == 0, "aucune ligne coupee ou melangee")
    let mut once: i64 = 0
    let mut m: usize = 0
    while m < seen.len() {
        if *seen.get(m) == 1 {
            once += 1
        }
        m += 1
    }
    check(failures, once == 1600, "chaque (fil, indice) exactement une fois")
    // l'ordre propre à chaque fil est conservé
    let mut last: Vec<i64> = Vec::new()
    let mut z: i64 = 0
    while z < 8 {
        last.push(-1)
        z += 1
    }
    let mut ordered = true
    let mut q: usize = 0
    while q < lines.len() {
        let parts: Vec<string> = text::split(lines.get(q), " ")
        let t: i64 = tail_i64(parts.get(3), 0)
        let i: i64 = tail_i64(parts.get(4), 0)
        let slot: usize = try_as<usize>(t).unwrap()
        if i != *last.get(slot) + 1 {
            ordered = false
        }
        last.set(slot, i)
        q += 1
    }
    check(failures, ordered, "ordre par fil conserve")
    // les horodatages ne décroissent pas dans le fichier
    let mut sorted = true
    let mut previous: string = String.from("")
    let mut r: usize = 0
    while r < lines.len() {
        let stamp: string = text::substring(lines.get(r), 0, 24)
        if stamp < previous {
            sorted = false
        }
        previous = stamp
        r += 1
    }
    check(failures, sorted, "horodatages croissants")
    filesystem::remove_file(&file).unwrap()
}

fn test_threads_json(failures: &mut i64) {
    let file: string = temp_file("threads_json")
    let logger = Logger::to_file(&file, Level::Info).unwrap().with_format(Format::JsonLines).with_field("app", "test")
    let shared: Shared<Logger> = Shared::new(logger)
    let sum: i64 = run_workers(&shared, 4, 150)
    check(failures, sum == 6, "json : 4 fils termines")
    let lines: Vec<string> = read_lines(&file)
    check(failures, lines.len() == 600, "json : 600 lignes")
    let mut bad: i64 = 0
    let mut total: i64 = 0
    let mut n: usize = 0
    while n < lines.len() {
        match json::parse(lines.get(n)) {
            Ok(doc) => {
                let t: string = doc.get("t").unwrap().as_str().unwrap()
                let app: string = doc.get("app").unwrap().as_str().unwrap()
                if app == "test" && doc.len() == 7 {
                    total += text::parse_i64(&t).unwrap_or(1000)
                } else {
                    bad += 1
                }
            },
            Err(_) => { bad += 1 },
        }
        n += 1
    }
    check(failures, bad == 0, "json : chaque ligne est un objet JSON valide")
    check(failures, total == 150 * (0 + 1 + 2 + 3), "json : somme des fils")
    filesystem::remove_file(&file).unwrap()
}

// ----- processus fils : environnement et sorties -----
//
// Le programme se relance lui-même avec un mode en argument.

fn child_stderr() -> i32 {
    let shared: Shared<Logger> = Shared::new(Logger::new_stderr(Level::Info))
    let sum: i64 = run_workers(&shared, 4, 100)
    // une très grosse ligne : `write` doit être repris jusqu'au bout
    let mut big = StringBuilder::new()
    let mut i: i64 = 0
    while i < 30000 {
        big.push_str("0123456789")
        i += 1
    }
    shared.get().error(big.as_str())
    shared.get().info("fin")
    if sum != 6 {
        return 1
    }
    return 0
}

fn child_stdout() -> i32 {
    print("avant")
    let logger = Logger::new_stdout(Level::Info).with_field("c", "1")
    logger.info("dedans")
    logger.debug("filtre")
    logger.warn("encore")
    print("apres")
    return 0
}

fn child_env() -> i32 {
    let logger = Logger::from_env("LOG", Level::Warn)
    let level: Level = logger.level()
    print(level.name())
    return 0
}

fn level_of_child(program: &str, setting: Option<&str>) -> string {
    let mut cmd = Command::new(program)
    cmd.arg("env")
    match setting {
        Some(value) => { cmd.env("LOG", value) },
        None => { cmd.env_remove("LOG") },
    }
    match cmd.output() {
        Ok(out) => { return text::trim(&out.stdout) },
        Err(_) => { return String.from("<echec du lancement>") },
    }
    return String.from("?")
}

fn test_children(failures: &mut i64, program: &str) {
    is(failures, level_of_child(program, Some("debug")), "DEBUG", "LOG=debug")
    is(failures, level_of_child(program, Some("ERROR")), "ERROR", "LOG=ERROR")
    is(failures, level_of_child(program, Some("Trace")), "TRACE", "LOG=Trace")
    is(failures, level_of_child(program, None), "WARN", "LOG absent : defaut")
    is(failures, level_of_child(program, Some("bavard")), "WARN", "LOG invalide : defaut")
    is(failures, level_of_child(program, Some("")), "WARN", "LOG vide : defaut")
    is(failures, level_of_child(program, Some(" debug")), "WARN", "LOG avec espace : defaut")

    // sortie standard : dans l'ordre de `print`
    let mut cmd = Command::new(program)
    cmd.arg("stdout")
    match cmd.output() {
        Ok(out) => {
            check(failures, out.code == 0, "stdout : code 0")
            let lines: Vec<string> = text::split(&out.stdout, "\n")
            check(failures, lines.len() == 5, "stdout : 4 lignes")
            if lines.len() == 5 {
                is(failures, String.from(lines.get(0)), "avant ", "stdout : avant")
                check(failures, text::ends_with(lines.get(1), "INFO dedans c=1") && mem.str_len(lines.get(1)) == 24 + 1 + 4 + 1 + 6 + 4, "stdout : ligne info")
                check(failures, text::ends_with(lines.get(2), "WARN encore c=1"), "stdout : ligne warn")
                is(failures, String.from(lines.get(3)), "apres ", "stdout : apres")
            }
            check(failures, mem.str_len(&out.stderr) == 0, "stdout : rien sur stderr")
        },
        Err(e) => {
            print(e.message())
            check(failures, false, "stdout : lancement")
        },
    }

    // sortie d'erreur : 4 fils, une ligne de 300 Kio
    let mut cmd2 = Command::new(program)
    cmd2.arg("stderr")
    match cmd2.output() {
        Ok(out) => {
            check(failures, out.code == 0, "stderr : code 0")
            let lines: Vec<string> = text::split(&out.stderr, "\n")
            check(failures, lines.len() == 403, "stderr : 402 lignes")
            let mut worker_lines: i64 = 0
            let mut big_lines: i64 = 0
            let mut end_lines: i64 = 0
            let mut broken: i64 = 0
            let mut n: usize = 0
            while n < lines.len() {
                let line: &string = lines.get(n)
                if mem.str_len(line) == 0 {
                    if n + 1 != lines.len() {
                        broken += 1
                    }
                } else if text::contains(line, " INFO worker t=") && text::contains(line, " pad=xxx") {
                    worker_lines += 1
                } else if text::contains(line, " ERROR 0123456789") && mem.str_len(line) == 24 + 7 + 300000 {
                    big_lines += 1
                } else if text::ends_with(line, " INFO fin") {
                    end_lines += 1
                } else {
                    broken += 1
                }
                n += 1
            }
            check(failures, worker_lines == 400, "stderr : 400 lignes des fils")
            check(failures, big_lines == 1 && end_lines == 1, "stderr : grosse ligne et fin")
            check(failures, broken == 0, "stderr : aucune ligne cassee")
        },
        Err(e) => {
            print(e.message())
            check(failures, false, "stderr : lancement")
        },
    }
}

fn main() -> i32 {
    let args: Vec<string> = env::args()
    if args.len() > 1 {
        let mode: &string = args.get(1)
        if mode == "stderr" {
            return child_stderr()
        }
        if mode == "stdout" {
            return child_stdout()
        }
        if mode == "env" {
            return child_env()
        }
        return 2
    }
    let mut failures: i64 = 0
    test_levels(&mut failures)
    test_timestamp(&mut failures)
    test_text_format(&mut failures)
    test_context_and_json(&mut failures)
    test_file_and_levels(&mut failures)
    test_file_errors(&mut failures)
    test_threads_text(&mut failures)
    test_threads_json(&mut failures)
    test_children(&mut failures, args.get(0))
    return finish(failures)
}
"####;

#[test]
fn journal_de_bord() {
    support::verifier("journal_journal_de_bord", JOURNAL_DE_BORD);
}
