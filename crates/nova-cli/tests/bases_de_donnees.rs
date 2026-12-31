//! `std::sqlite`, `std::postgres` et `std::mysql` (nova.md §23.45).
//!
//! SQLite et la partie « sans serveur » de MySQL tournent telles quelles.
//! PostgreSQL s'exécute contre un cluster jetable (`initdb` et `pg_ctl`,
//! port libre, arrêté à la fin du test) : sans ces outils, le test est
//! ignoré avec un message. MySQL s'exécute contre `support/fake_mysql.py`,
//! un serveur factice qui parle le vrai protocole (moteur SQLite) : il valide
//! l'usage de l'API cliente, pas la sémantique d'un vrai MySQL. Pour l'exercer,
//! lancer `MYSQL_B` à la main contre un vrai serveur (variables
//! `NOVA_MYSQL_HOST/PORT/USER/PASSWORD/DB`, sans `NOVA_MYSQL_FAKE`) : c'est ce
//! qui a été fait contre MySQL 8.4 et MariaDB 11 (V0.2.md). Sans `python3`,
//! ce test est ignoré.

mod support;

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn port_libre() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("port libre")
        .local_addr()
        .expect("adresse locale")
        .port()
}

fn outil_present(nom: &str) -> bool {
    Command::new(nom)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Cluster PostgreSQL jetable : `initdb`, `pg_ctl start`, puis `pg_ctl stop`
/// à la destruction (seulement celui-là).
struct PostgresJetable {
    dossier: support::Bac,
    port: u16,
}

impl PostgresJetable {
    fn demarrer() -> Option<PostgresJetable> {
        if !outil_present("initdb") || !outil_present("pg_ctl") {
            return None;
        }
        let dossier = support::Bac::nouveau("postgres_jetable");
        let donnees = dossier.0.join("data");
        let mot_de_passe = dossier.0.join("pw.txt");
        std::fs::write(&mot_de_passe, "nova\n").expect("mot de passe");
        let init = Command::new("initdb")
            .arg("-D")
            .arg(&donnees)
            .args([
                "-U",
                "nova",
                "--auth-local=trust",
                "--auth-host=scram-sha-256",
            ])
            .args(["-E", "UTF8", "--locale=C.UTF-8"])
            .arg(format!("--pwfile={}", mot_de_passe.display()))
            .output()
            .expect("lancement d'initdb");
        if !init.status.success() {
            eprintln!(
                "initdb a échoué, test PostgreSQL ignoré : {}",
                String::from_utf8_lossy(&init.stderr)
            );
            return None;
        }
        let port = port_libre();
        let sockets = dossier.0.join("sock");
        std::fs::create_dir_all(&sockets).expect("répertoire des sockets");
        let options = format!(
            "-p {port} -k {} -c listen_addresses=127.0.0.1 -c fsync=off",
            sockets.display()
        );
        let demarrage = Command::new("pg_ctl")
            .arg("-D")
            .arg(&donnees)
            .arg("-o")
            .arg(options)
            .arg("-l")
            .arg(dossier.0.join("pg.log"))
            .args(["-w", "start"])
            .stdout(Stdio::null())
            .output()
            .expect("lancement de pg_ctl");
        if !demarrage.status.success() {
            eprintln!(
                "pg_ctl start a échoué, test PostgreSQL ignoré : {}",
                String::from_utf8_lossy(&demarrage.stderr)
            );
            return None;
        }
        Some(PostgresJetable { dossier, port })
    }

    fn environnement(&self) -> Vec<(String, String)> {
        [
            ("NOVA_PG_HOST", "127.0.0.1".to_string()),
            ("NOVA_PG_PORT", self.port.to_string()),
            ("NOVA_PG_USER", "nova".to_string()),
            ("NOVA_PG_PASSWORD", "nova".to_string()),
            ("NOVA_PG_DB", "postgres".to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }
}

impl Drop for PostgresJetable {
    fn drop(&mut self) {
        let _ = Command::new("pg_ctl")
            .arg("-D")
            .arg(self.dossier.0.join("data"))
            .args(["-m", "fast", "-w", "stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Faux serveur MySQL (`support/fake_mysql.py`), tué à la destruction.
struct FauxMysql {
    enfant: Child,
    port: u16,
    _dossier: support::Bac,
}

impl FauxMysql {
    fn demarrer() -> Option<FauxMysql> {
        if !outil_present("python3") {
            return None;
        }
        let dossier = support::Bac::nouveau("faux_mysql");
        let script = dossier.0.join("fake_mysql.py");
        std::fs::write(&script, include_str!("support/fake_mysql.py")).expect("script");
        let port = port_libre();
        let enfant = Command::new("python3")
            .arg(&script)
            .arg(port.to_string())
            .args(["nova", "nova"])
            .env("FAKE_MYSQL_DB", dossier.0.join("fake.db"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let faux = FauxMysql {
            enfant,
            port,
            _dossier: dossier,
        };
        // attend que le port réponde
        for _ in 0..100 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return Some(faux);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("le faux serveur MySQL ne répond pas, test ignoré");
        None
    }

    fn environnement(&self) -> Vec<(String, String)> {
        [
            ("NOVA_MYSQL_HOST", "127.0.0.1".to_string()),
            ("NOVA_MYSQL_PORT", self.port.to_string()),
            ("NOVA_MYSQL_USER", "nova".to_string()),
            ("NOVA_MYSQL_PASSWORD", "nova".to_string()),
            ("NOVA_MYSQL_FAKE", "1".to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }
}

impl Drop for FauxMysql {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

const SQLITE_A: &str = r####"
// Tests de std::sqlite (1/2) : valeurs, NULL, erreurs, transactions.
use std::collections::vec::Vec;
use std::io::Done;
use std::sqlite;
use std::sqlite::Connection;
use std::sqlite::ErrorKind;
use std::sqlite::ColumnType;
use std::sqlite::SqliteError;
use std::sqlite::Statement;
use std::text;
use std::text::StringBuilder;

fn fails_with(result: Result<Done, SqliteError>, code: i32) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.code() == code }
    }
}

fn prepare_fails(result: Result<Statement, SqliteError>, code: i32) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.code() == code }
    }
}

fn is_constraint(result: Result<Done, SqliteError>) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => {
            match e.kind() {
                ErrorKind::Constraint => { return true }
                _ => { return false }
            }
        }
    }
}

fn scalar(db: &mut Connection, sql: &str) -> Result<i64, SqliteError> {
    let mut query = db.prepare(sql)?
    if !query.next()? {
        return Ok(-1)
    }
    return Ok(query.column_int(0))
}

fn add_name(db: &mut Connection, name: &string) -> Result<Done, SqliteError> {
    let mut insert = db.prepare("INSERT INTO u(name) VALUES(?1)")?
    insert.bind_text(1, name)?
    insert.run()?
    return Ok(Done { })
}

// Le second run() viole UNIQUE : la première ligne doit être annulée.
fn add_twice(db: &mut Connection, name: &string) -> Result<Done, SqliteError> {
    let mut insert = db.prepare("INSERT INTO u(name) VALUES(?1)")?
    insert.bind_text(1, name)?
    insert.run()?
    insert.run()?
    return Ok(Done { })
}

fn test_values(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE t(n INTEGER, x REAL, s TEXT, b BLOB, z TEXT, e TEXT, eb BLOB)")?

    let mut blob: Vec<u8> = Vec::new()
    blob.push(0)
    blob.push(255)
    blob.push(7)
    let none: Vec<u8> = Vec::new()

    let mut insert = db.prepare("INSERT INTO t VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
    check(failures, insert.parameter_count() == 7, "parameter_count")
    insert.bind_int(1, -9_000_000_000)?
    insert.bind_double(2, 2.5)?
    insert.bind_text(3, "é'); DROP TABLE t; --")?
    insert.bind_blob(4, &blob)?
    insert.bind_null(5)?
    insert.bind_text(6, "")?
    insert.bind_blob(7, &none)?
    insert.run()?
    check(failures, db.changes() == 1, "une ligne insérée")
    check(failures, db.last_insert_rowid() == 1, "last_insert_rowid")

    let mut select = db.prepare("SELECT n, x, s, b, z, e, eb FROM t")?
    check(failures, select.next()?, "ligne relue")
    check(failures, select.column_int(0) == -9_000_000_000, "entier 64 bits")
    check(failures, select.column_double(1) == 2.5, "flottant")
    check(failures, select.column_text(2) == "é'); DROP TABLE t; --", "texte stocké tel quel (pas d'injection)")
    let back = select.column_blob(3)
    check(failures, back.len() == 3 && *back.get(0) == 0 && *back.get(1) == 255 && *back.get(2) == 7, "blob avec octet nul")
    check(failures, select.column_is_null(4), "NULL")
    check(failures, !select.column_is_null(5) && select.column_text(5) == "", "texte vide différent de NULL")
    check(failures, !select.column_is_null(6) && select.column_blob(6).len() == 0, "blob vide différent de NULL")
    check(failures, select.column_name(2) == "s" && select.column_count() == 7, "noms de colonnes")
    check(failures, !select.next()?, "fin du résultat")
    return Ok(0)
}

fn test_types_et_limites(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE v(a)")?
    let mut insert = db.prepare("INSERT INTO v VALUES(?1)")?
    // entiers extrêmes
    let big: i64 = 9223372036854775807
    let small: i64 = -9223372036854775807 - 1
    insert.bind_int(1, big)?
    insert.run()?
    insert.bind_int(1, small)?
    insert.run()?
    insert.bind_bool(1, true)?
    insert.run()?
    insert.bind_double(1, 0.1 + 0.2)?
    insert.run()?
    insert.bind_text(1, "12abc")?
    insert.run()?
    insert.bind_double(1, 1e308)?
    insert.run()?
    insert.bind_double(1, -0.0)?
    insert.run()?
    let mut select = db.prepare("SELECT a FROM v ORDER BY rowid")?
    check(failures, select.next()? && select.column_int(0) == big && matches_type(&select, 0, 1), "i64::MAX")
    check(failures, select.next()? && select.column_int(0) == small, "i64::MIN")
    check(failures, select.next()? && select.column_bool(0), "bool vrai stocké 1")
    check(failures, select.next()? && select.column_double(0) == 0.1 + 0.2 && matches_type(&select, 0, 2), "0.1 + 0.2 exact")
    check(failures, select.next()? && select.column_int(0) == 12 && select.column_text(0) == "12abc" && matches_type(&select, 0, 3), "texte « 12abc » lu en entier = 12")
    check(failures, select.next()? && select.column_double(0) == 1e308, "1e308")
    check(failures, select.next()? && select.column_double(0) == 0.0, "-0.0")
    check(failures, !select.next()?, "7 lignes")
    select.reset()

    // un entier lu en texte, un texte lu en flottant
    let mut conv = db.prepare("SELECT 42, 'x', 3.5, NULL, x'00ff'")?
    check(failures, conv.next()?, "ligne de conversions")
    check(failures, conv.column_text(0) == "42" && conv.column_double(0) == 42.0, "entier → texte/flottant")
    check(failures, conv.column_int(1) == 0 && conv.column_double(1) == 0.0, "texte non numérique → 0")
    check(failures, conv.column_int(2) == 3, "flottant → entier tronqué")
    check(failures, conv.column_text(3) == "" && conv.column_int(3) == 0 && conv.column_blob(3).len() == 0, "NULL → valeurs neutres")
    check(failures, conv.column_blob(4).len() == 2, "blob littéral")
    let mut kinds: i32 = 0
    match conv.column_type(0) { ColumnType::Integer => { kinds += 1 }, _ => {} }
    match conv.column_type(1) { ColumnType::Text => { kinds += 1 }, _ => {} }
    match conv.column_type(2) { ColumnType::Real => { kinds += 1 }, _ => {} }
    match conv.column_type(3) { ColumnType::Null => { kinds += 1 }, _ => {} }
    match conv.column_type(4) { ColumnType::Blob => { kinds += 1 }, _ => {} }
    check(failures, kinds == 5, "column_type : les cinq types")

    // NaN devient NULL (règle de SQLite), l'infini est conservé
    let mut nan = db.prepare("SELECT ?1, ?2")?
    let zero: f64 = 0.0
    nan.bind_double(1, zero / zero)?
    let inf: f64 = 1.0 / zero
    nan.bind_double(2, inf)?
    check(failures, nan.next()? && nan.column_is_null(0) && nan.column_double(1) == inf, "NaN → NULL, +inf conservé")
    return Ok(0)
}

fn matches_type(q: &Statement, index: i32, code: i32) -> bool {
    match q.column_type(index) {
        ColumnType::Integer => { return code == 1 }
        ColumnType::Real => { return code == 2 }
        ColumnType::Text => { return code == 3 }
        ColumnType::Blob => { return code == 4 }
        ColumnType::Null => { return code == 5 }
    }
}

fn test_texte_special(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE t(s TEXT)")?
    // texte avec NUL au milieu, UTF-8 multi-octets et 4 octets
    let mut sb = StringBuilder::new()
    sb.push_str("a")
    sb.push_byte(0)
    sb.push_str("b é 日本語 🙂")
    sb.push_byte(0)
    let with_nul: string = sb.to_string()
    let mut insert = db.prepare("INSERT INTO t VALUES(?1)")?
    insert.bind_text(1, &with_nul)?
    insert.run()?
    insert.bind_text(1, "日本語 🙂 ñ")?
    insert.run()?
    let mut select = db.prepare("SELECT s, length(CAST(s AS BLOB)), hex(s) FROM t ORDER BY rowid")?
    check(failures, select.next()?, "texte avec NUL relu")
    let read: string = select.column_text(0)
    check(failures, read == with_nul, "texte avec NUL identique")
    check(failures, select.column_int(1) == 22, "longueur en octets conservée (NUL compris)")
    let hexed: string = select.column_text(2)
    check(failures, text::starts_with(&hexed, "61006220C3A920E697"), "octets stockés : NUL puis UTF-8")
    check(failures, select.next()?, "texte unicode relu")
    check(failures, select.column_text(0) == "日本語 🙂 ñ", "unicode identique")
    return Ok(0)
}

fn test_erreurs(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    check(failures, fails_with(db.execute("SELEC 1"), 1), "erreur de syntaxe SQL")
    match db.execute("SELEC 1") {
        Ok(_) => check(failures, false, "message de syntaxe"),
        Err(e) => {
            check(failures, e.message() == "near \"SELEC\": syntax error", "message SQL de SQLite")
            let mut sql = false
            match e.kind() { ErrorKind::Sql => { sql = true }, _ => {} }
            check(failures, sql, "kind() = Sql")
        },
    }
    check(failures, prepare_fails(db.prepare("SELECT * FROM absente"), 1), "table inconnue à la préparation")
    check(failures, prepare_fails(db.prepare("SELECT 1; SELECT 2"), 21), "prepare refuse deux instructions")
    check(failures, prepare_fails(db.prepare(""), 21), "prepare refuse un texte vide")
    check(failures, prepare_fails(db.prepare("   -- rien"), 21), "prepare refuse un commentaire seul")
    let mut one = db.prepare("SELECT 1; -- commentaire")?
    check(failures, one.next()?, "prepare accepte ';' et commentaire")
    check(failures, fails_with(one.bind_int(1, 1), 21), "lier un paramètre en cours d'exécution : Misuse")
    let mut fresh = db.prepare("SELECT ?1")?
    check(failures, fails_with(fresh.bind_int(9, 1), 25), "paramètre inexistant : Range")
    check(failures, fails_with(fresh.bind_int(0, 1), 25), "paramètre 0 : Range")
    check(failures, fails_with(fresh.bind_text(-1, "x"), 25), "paramètre négatif : Range")
    check(failures, fresh.bind_int(1, 5).is_ok(), "paramètre valide accepté")

    // octet NUL dans le SQL : refusé, pas tronqué
    let mut sb = StringBuilder::new()
    sb.push_str("CREATE TABLE trunc(a)")
    sb.push_byte(0)
    sb.push_str("; DROP TABLE x")
    let sql_nul: string = sb.to_string()
    check(failures, fails_with(db.execute(&sql_nul), 21), "execute refuse un NUL")
    check(failures, prepare_fails(db.prepare(&sql_nul), 21), "prepare refuse un NUL")
    check(failures, scalar(&mut db, "SELECT count(*) FROM sqlite_master WHERE name = 'trunc'")? == 0, "rien n'a été créé")

    db.execute("CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE c(p INTEGER REFERENCES p(id))")?
    check(failures, is_constraint(db.execute("INSERT INTO c VALUES(42)")), "clé étrangère vérifiée")
    db.execute("CREATE TABLE nn(a INTEGER NOT NULL, b TEXT UNIQUE)")?
    check(failures, is_constraint(db.execute("INSERT INTO nn(a) VALUES(NULL)")), "NOT NULL vérifié")
    db.execute("INSERT INTO nn VALUES(1, 'x')")?
    check(failures, fails_with(db.execute("INSERT INTO nn VALUES(2, 'x')"), 19), "UNIQUE : code 19")
    check(failures, scalar(&mut db, "SELECT count(*) FROM nn")? == 1, "la base reste utilisable après une erreur")

    check(failures, db.close().is_ok() && db.close().is_ok(), "double close")
    check(failures, !db.is_open(), "is_open après close")
    check(failures, fails_with(db.execute("SELECT 1"), 21), "execute après close")
    check(failures, prepare_fails(db.prepare("SELECT 1"), 21), "prepare après close")
    check(failures, db.changes() == 0 && db.last_insert_rowid() == 0 && !db.in_transaction(), "accesseurs après close")
    return Ok(0)
}

fn test_null_partout(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE n(i INTEGER, r REAL, t TEXT, b BLOB)")?
    let mut ins = db.prepare("INSERT INTO n VALUES(?1, ?2, ?3, ?4)")?
    ins.bind_null(1)?
    ins.bind_null(2)?
    ins.bind_null(3)?
    ins.bind_null(4)?
    ins.run()?
    // sans rien lier : tout reste NULL
    ins.clear_bindings()
    ins.run()?
    // via les Option
    let no_i: Option<i64> = None
    let no_r: Option<f64> = None
    let no_t: Option<string> = None
    ins.bind_option_int(1, no_i)?
    ins.bind_option_double(2, no_r)?
    ins.bind_option_text(3, &no_t)?
    ins.bind_null(4)?
    ins.run()?
    let yes_t: Option<string> = Some(String.from("ok"))
    ins.bind_option_int(1, Some(7))?
    ins.bind_option_double(2, Some(1.5))?
    ins.bind_option_text(3, &yes_t)?
    ins.bind_null(4)?
    ins.run()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM n")? == 4, "4 lignes insérées")
    check(failures, scalar(&mut db, "SELECT count(*) FROM n WHERE i IS NULL AND r IS NULL AND t IS NULL AND b IS NULL")? == 3, "3 lignes toutes NULL")
    check(failures, scalar(&mut db, "SELECT count(i) FROM n")? == 1, "count(col) ignore NULL")
    check(failures, scalar(&mut db, "SELECT count(*) FROM n WHERE i = NULL")? == 0, "NULL = NULL n'est jamais vrai")
    let mut q = db.prepare("SELECT i, r, t, b FROM n ORDER BY rowid")?
    check(failures, q.next()?, "ligne NULL")
    check(failures, q.column_option_int(0).is_none() && q.column_option_double(1).is_none(), "options None (nombres)")
    check(failures, q.column_option_text(2).is_none() && q.column_option_blob(3).is_none(), "options None (texte, blob)")
    q.next()?
    q.next()?
    q.next()?
    check(failures, q.column_option_int(0).unwrap() == 7 && q.column_option_double(1).unwrap() == 1.5, "options Some (nombres)")
    check(failures, q.column_option_text(2).unwrap() == "ok", "option Some (texte)")
    check(failures, !q.next()?, "fin")
    // agrégat sur table vide : une ligne, valeur NULL
    let mut agg = db.prepare("SELECT max(i) FROM n WHERE 0")?
    check(failures, agg.next()? && agg.column_is_null(0), "max() d'un ensemble vide = NULL")
    return Ok(0)
}

fn test_injection(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE users(id INTEGER PRIMARY KEY, name TEXT); INSERT INTO users(name) VALUES('Awa'),('Ali')")?
    let mut find = db.prepare("SELECT count(*) FROM users WHERE name = ?1")?
    find.bind_text(1, "x'; DROP TABLE users; --")?
    check(failures, find.next()? && find.column_int(0) == 0, "injection : aucune ligne")
    find.reset()
    find.bind_text(1, "' OR '1'='1")?
    check(failures, find.next()? && find.column_int(0) == 0, "injection OR 1=1 : aucune ligne")
    find.reset()
    find.bind_text(1, "Awa")?
    check(failures, find.next()? && find.column_int(0) == 1, "valeur normale trouvée")
    let mut add = db.prepare("INSERT INTO users(name) VALUES(?1)")?
    add.bind_text(1, "Robert'); DROP TABLE users;--")?
    add.run()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "la table users existe encore")
    let mut get = db.prepare("SELECT name FROM users WHERE id = 3")?
    check(failures, get.next()? && get.column_text(0) == "Robert'); DROP TABLE users;--", "valeur hostile stockée telle quelle")
    // plusieurs instructions dans prepare : refusé
    check(failures, prepare_fails(db.prepare("SELECT 1; DROP TABLE users"), 21), "prepare refuse l'instruction supplémentaire")
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "toujours là")
    return Ok(0)
}

fn test_transactions(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE u(name TEXT UNIQUE)")?

    let awa = String.from("Awa")
    db.transaction(&awa, add_name)?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "transaction validée")

    let ali = String.from("Ali")
    check(failures, is_constraint(db.transaction(&ali, add_twice)), "erreur remontée par la transaction")
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "transaction annulée en entier")
    check(failures, !db.in_transaction(), "aucune transaction restée ouverte")

    db.begin()?
    check(failures, db.in_transaction(), "in_transaction après begin")
    db.execute("INSERT INTO u VALUES('Bob')")?
    db.rollback()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "rollback explicite")
    db.begin()?
    db.execute("INSERT INTO u VALUES('Bob')")?
    db.commit()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 2, "commit explicite")
    check(failures, fails_with(db.commit(), 1), "commit sans transaction : erreur")
    db.execute("INSERT INTO u VALUES('Cy'); INSERT INTO u VALUES('Di')")?
    check(failures, db.total_changes() >= 5, "total_changes cumule")
    check(failures, db.changes() == 1, "changes = dernière instruction")
    db.execute("DELETE FROM u")?
    check(failures, db.changes() == 4, "changes d'un DELETE")
    return Ok(0)
}

fn test_requete_reutilisee(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE t(a INTEGER, b TEXT)")?
    let mut ins = db.prepare("INSERT INTO t VALUES(:a, :b)")?
    check(failures, ins.parameter_index(":a") == 1 && ins.parameter_index(":b") == 2, "paramètres nommés")
    check(failures, ins.parameter_index(":zzz") == 0, "paramètre nommé inconnu = 0")
    let mut i: i64 = 0
    while i < 5 {
        ins.bind_int(ins.parameter_index(":a"), i)?
        ins.bind_text(ins.parameter_index(":b"), "x")?
        ins.run()?
        i += 1
    }
    let mut q = db.prepare("SELECT a FROM t WHERE a >= ?1 ORDER BY a")?
    q.bind_int(1, 3)?
    let mut seen: i64 = 0
    while q.next()? { seen += q.column_int(0) }
    check(failures, seen == 7, "lecture 3,4")
    q.reset()
    q.bind_int(1, 0)?
    seen = 0
    while q.next()? { seen += 1 }
    check(failures, seen == 5, "même requête relancée avec un autre paramètre")
    q.reset()
    check(failures, q.column_count() == 1 && q.column_name(0) == "a", "column_count / column_name")
    let mut dml = db.prepare("DELETE FROM t")?
    check(failures, dml.column_count() == 0, "column_count d'un DELETE = 0")
    return Ok(0)
}

fn run(failures: &mut i64) -> Result<i32, SqliteError> {
    test_values(failures)?
    test_types_et_limites(failures)?
    test_texte_special(failures)?
    test_erreurs(failures)?
    test_null_partout(failures)?
    test_injection(failures)?
    test_transactions(failures)?
    test_requete_reutilisee(failures)?
    return Ok(0)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    match run(&mut failures) {
        Ok(_) => {}
        Err(e) => {
            print("erreur inattendue :", e.message())
            return 1
        }
    }
    return finish(failures)
}
"####;

const SQLITE_B: &str = r####"
// Tests de std::sqlite (2/2) : fichiers, verrous, volumes, blobs, threads.
use std::collections::vec::Vec;
use std::filesystem;
use std::io::Done;
use std::sqlite;
use std::sqlite::Connection;
use std::sqlite::ErrorKind;
use std::sqlite::Options;
use std::sqlite::SqliteError;
use std::sqlite::Statement;
use std::text;
use std::threading;
use std::threading::Thread;
use std::time;
use std::time::Instant;

fn fails_with(result: Result<Done, SqliteError>, code: i32) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.code() == code }
    }
}

fn open_fails_with(result: Result<Connection, SqliteError>, code: i32) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.code() == code }
    }
}

fn scalar(db: &mut Connection, sql: &str) -> Result<i64, SqliteError> {
    let mut query = db.prepare(sql)?
    if !query.next()? {
        return Ok(-1)
    }
    return Ok(query.column_int(0))
}

fn cat(a: &str, b: &str) -> string {
    let mut out = text::StringBuilder::from(a)
    out.push_str(b)
    return out.to_string()
}

// Chemin unique sous /tmp, sans créer de fichier.
fn temp_base(label: &str) -> string {
    let stamp: string = text::from_i64(time::unix_nanos())
    let head: string = cat("/tmp/nova_sqlite_", label)
    let mid: string = cat(&head, "_")
    return cat(&mid, &stamp)
}

fn remove_quietly(path: &str) {
    match filesystem::remove_file(path) {
        Ok(_) => {}
        Err(_) => {}
    }
}

fn cleanup(base: &str) {
    remove_quietly(base)
    let wal: string = cat(base, "-wal")
    let shm: string = cat(base, "-shm")
    let journal: string = cat(base, "-journal")
    remove_quietly(&wal)
    remove_quietly(&shm)
    remove_quietly(&journal)
}

fn kind_is_busy(e: &SqliteError) -> bool {
    match e.kind() {
        ErrorKind::Busy => { return true }
        _ => { return false }
    }
}

fn ecrire_base(failures: &mut i64, base: &str) -> Result<i32, SqliteError> {
    let mut db = sqlite::open(base)?
    db.execute("CREATE TABLE u(id INTEGER PRIMARY KEY, name TEXT)")?
    db.execute("INSERT INTO u(name) VALUES('Awa'),('Ali')")?
    let mut mode = db.prepare("PRAGMA journal_mode")?
    check(failures, mode.next()? && mode.column_text(0) == "wal", "WAL actif par défaut")
    mode.reset()
    let mut fk = db.prepare("PRAGMA foreign_keys")?
    check(failures, fk.next()? && fk.column_int(0) == 1, "clés étrangères actives par défaut")
    fk.reset()
    check(failures, db.close().is_ok(), "close explicite")
    return Ok(0)
}

fn test_persistance(failures: &mut i64) -> Result<i32, SqliteError> {
    let base: string = temp_base("persist")
    ecrire_base(failures, &base)?
    check(failures, filesystem::exists(&base), "le fichier existe")
    let mut again = sqlite::open(&base)?
    check(failures, scalar(&mut again, "SELECT count(*) FROM u")? == 2, "données relues après réouverture")
    check(failures, again.close().is_ok(), "fermeture")
    cleanup(&base)

    // sans WAL : journal classique, pas de fichier -wal
    let mut options = Options::new(&base)
    options.wal = false
    options.foreign_keys = false
    let mut plain = Connection::open_with(options)?
    let mut mode = plain.prepare("PRAGMA journal_mode")?
    check(failures, mode.next()? && mode.column_text(0) == "delete", "wal = false : journal delete")
    mode.reset()
    plain.execute("CREATE TABLE t(a)")?
    let wal: string = cat(&base, "-wal")
    check(failures, !filesystem::exists(&wal), "pas de fichier -wal")
    let mut fk = plain.prepare("PRAGMA foreign_keys")?
    check(failures, fk.next()? && fk.column_int(0) == 0, "foreign_keys = false respecté")
    fk.reset()
    cleanup(&base)
    return Ok(0)
}

fn test_ouvertures(failures: &mut i64) -> Result<i32, SqliteError> {
    let base: string = temp_base("open")
    // fichier absent, création interdite
    let mut missing = Options::new(&base)
    missing.create_if_missing = false
    match Connection::open_with(missing) {
        Ok(_) => check(failures, false, "base absente non créée"),
        Err(e) => {
            check(failures, e.code() == 14, "base absente : CantOpen (14)")
            let mut cant = false
            match e.kind() { ErrorKind::CantOpen => { cant = true }, _ => {} }
            check(failures, cant, "kind() = CantOpen")
        },
    }
    check(failures, !filesystem::exists(&base), "rien n'a été créé")
    let mut ro_missing = Options::new(&base)
    ro_missing.readonly = true
    check(failures, open_fails_with(Connection::open_with(ro_missing), 14), "lecture seule sur fichier absent")

    // répertoire, dossier inexistant, NUL dans le chemin
    check(failures, open_fails_with(sqlite::open("/tmp"), 14), "un répertoire n'est pas une base")
    check(failures, open_fails_with(sqlite::open("/nova_inexistant_xyz/sous/dossier.db"), 14), "dossier parent inexistant")
    let mut path = text::StringBuilder::new()
    path.push_str("/tmp/nova_nul")
    path.push_byte(0)
    path.push_str("_suite.db")
    let nul_path: string = path.to_string()
    check(failures, open_fails_with(sqlite::open(&nul_path), 21), "chemin avec NUL refusé")
    check(failures, !filesystem::exists("/tmp/nova_nul"), "le chemin n'a pas été tronqué")
    // chemin vide : base temporaire privée
    let mut temp = sqlite::open("")?
    temp.execute("CREATE TABLE t(a); INSERT INTO t VALUES(1)")?
    check(failures, scalar(&mut temp, "SELECT a FROM t")? == 1, "chemin vide = base temporaire")

    // fichier qui n'est pas une base SQLite
    let line: string = String.from("Ceci n'est pas une base SQLite. ")
    let two: string = cat(&line, &line)
    let junk: string = cat(&two, &two)
    let written = filesystem::write(&base, &junk)
    check(failures, written.is_ok(), "fichier de test écrit")
    match sqlite::open(&base) {
        Ok(_) => check(failures, false, "fichier invalide : erreur attendue"),
        Err(e) => {
            check(failures, e.code() == 26, "fichier invalide : NotADatabase (26) à l'ouverture (WAL)")
            let mut ok = false
            match e.kind() { ErrorKind::NotADatabase => { ok = true }, _ => {} }
            check(failures, ok, "kind() = NotADatabase")
        },
    }
    let mut lazy = Options::new(&base)
    lazy.wal = false
    lazy.foreign_keys = false
    let mut db = Connection::open_with(lazy)?
    check(failures, fails_with(db.execute("CREATE TABLE t(a)"), 26), "fichier invalide : erreur au premier accès")
    check(failures, db.prepare("SELECT * FROM sqlite_master").is_err(), "fichier invalide : prepare échoue")
    cleanup(&base)

    // fichier vide : devient une base
    let empty = filesystem::write(&base, "")
    check(failures, empty.is_ok(), "fichier vide écrit")
    let mut fresh = sqlite::open(&base)?
    fresh.execute("CREATE TABLE t(a)")?
    check(failures, scalar(&mut fresh, "SELECT count(*) FROM t")? == 0, "un fichier vide devient une base")
    cleanup(&base)
    return Ok(0)
}

fn test_lecture_seule(failures: &mut i64) -> Result<i32, SqliteError> {
    let base: string = temp_base("ro")
    let mut db = sqlite::open(&base)?
    db.execute("CREATE TABLE u(name TEXT); INSERT INTO u VALUES('Awa')")?
    let mut read_options = Options::new(&base)
    read_options.readonly = true
    let mut reader = Connection::open_with(read_options)?
    check(failures, scalar(&mut reader, "SELECT count(*) FROM u")? == 1, "lecture seule : lit")
    match reader.execute("DELETE FROM u") {
        Ok(_) => check(failures, false, "lecture seule : écriture refusée"),
        Err(e) => {
            check(failures, e.code() == 8, "lecture seule : ReadOnly (8)")
            let mut ok = false
            match e.kind() { ErrorKind::ReadOnly => { ok = true }, _ => {} }
            check(failures, ok, "kind() = ReadOnly")
        },
    }
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "la base n'a pas bougé")
    cleanup(&base)
    return Ok(0)
}

fn test_verrous(failures: &mut i64) -> Result<i32, SqliteError> {
    let base: string = temp_base("busy")
    let mut db = sqlite::open(&base)?
    db.execute("CREATE TABLE u(name TEXT); INSERT INTO u VALUES('Awa')")?

    let mut other_options = Options::new(&base)
    other_options.timeout_ms = 0
    let mut other = Connection::open_with(other_options)?
    db.begin()?
    db.execute("INSERT INTO u VALUES('Ali')")?
    // un second écrivain est refusé tout de suite
    match other.begin() {
        Ok(_) => check(failures, false, "base verrouillée : Busy"),
        Err(e) => {
            check(failures, e.code() == 5 && kind_is_busy(&e), "base verrouillée : Busy (5)")
        },
    }
    // en WAL, un lecteur voit l'état validé, pas la transaction en cours
    check(failures, scalar(&mut other, "SELECT count(*) FROM u")? == 1, "WAL : le lecteur voit l'ancien état")
    // l'attente est bornée par busy_timeout
    check(failures, other.busy_timeout(150).is_ok(), "busy_timeout")
    let started = Instant::now()
    check(failures, fails_with(other.begin(), 5), "Busy après l'attente")
    let waited: i64 = started.elapsed_ms()
    check(failures, waited >= 100 && waited < 5000, "l'attente dure à peu près busy_timeout")
    db.rollback()?
    check(failures, other.begin().is_ok(), "verrou libéré après rollback")
    other.rollback()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "l'écriture annulée n'est pas visible")

    // rollback-journal : un lecteur est bloqué quand l'écrivain valide
    cleanup(&base)
    let mut options = Options::new(&base)
    options.wal = false
    options.timeout_ms = 0
    let mut writer = Connection::open_with(options)?
    writer.execute("CREATE TABLE t(a); INSERT INTO t VALUES(1)")?
    let mut reader_options = Options::new(&base)
    reader_options.wal = false
    reader_options.timeout_ms = 0
    let mut reader = Connection::open_with(reader_options)?
    let mut pending = reader.prepare("SELECT a FROM t")?
    check(failures, pending.next()?, "lecteur en cours")
    writer.begin()?
    writer.execute("INSERT INTO t VALUES(2)")?
    check(failures, fails_with(writer.commit(), 5), "COMMIT refusé tant qu'un lecteur lit (Busy)")
    pending.reset()
    check(failures, writer.commit().is_ok(), "COMMIT accepté une fois le lecteur terminé")
    cleanup(&base)
    return Ok(0)
}

// ----- volumes -----

fn bulk_insert(db: &mut Connection, count: &i64) -> Result<Done, SqliteError> {
    let mut insert = db.prepare("INSERT INTO big(n, label, score, payload) VALUES(?1, ?2, ?3, ?4)")?
    let mut payload: Vec<u8> = Vec::new()
    payload.push(1)
    payload.push(0)
    payload.push(2)
    let mut i: i64 = 0
    while i < *count {
        insert.bind_int(1, i)?
        let number: string = text::from_i64(i)
        let label: string = cat("ligne ", &number)
        insert.bind_text(2, &label)?
        insert.bind_double(3, 0.5)?
        insert.bind_blob(4, &payload)?
        insert.run()?
        i += 1
    }
    return Ok(Done { })
}

fn volume(failures: &mut i64, db: &mut Connection, name: &str) -> Result<i32, SqliteError> {
    db.execute("CREATE TABLE big(id INTEGER PRIMARY KEY, n INTEGER, label TEXT, score REAL, payload BLOB)")?
    let count: i64 = 100000
    let started = Instant::now()
    db.transaction(&count, bulk_insert)?
    let ms: i64 = started.elapsed_ms()
    print(name, ": 100000 lignes insérées en", ms, "ms")
    check(failures, scalar(db, "SELECT count(*) FROM big")? == 100000, "100000 lignes comptées")
    check(failures, scalar(db, "SELECT sum(n) FROM big")? == 4999950000, "somme des n")
    check(failures, db.total_changes() >= 100000, "total_changes")
    // relecture complète, colonne par colonne
    let mut all = db.prepare("SELECT n, label, score, payload FROM big ORDER BY id")?
    let mut rows: i64 = 0
    let mut sum: i64 = 0
    let mut label_bytes: usize = 0
    let mut bad: i64 = 0
    while all.next()? {
        sum += all.column_int(0)
        let label: string = all.column_text(1)
        label_bytes += mem.str_len(&label)
        if all.column_double(2) != 0.5 { bad += 1 }
        let payload: Vec<u8> = all.column_blob(3)
        if payload.len() != 3 || *payload.get(1) != 0 { bad += 1 }
        rows += 1
    }
    check(failures, rows == 100000 && sum == 4999950000 && bad == 0, "relecture des 100000 lignes")
    check(failures, label_bytes > 1000000, "textes relus")
    // un échec au milieu annule tout le lot
    let mut ins = db.prepare("INSERT INTO big(id, n) VALUES(?1, 0)")?
    db.begin()?
    ins.bind_int(1, 200000)?
    ins.run()?
    ins.bind_int(1, 1)?   // id déjà pris
    check(failures, ins.run().is_err(), "doublon refusé")
    db.rollback()?
    check(failures, scalar(db, "SELECT count(*) FROM big WHERE id = 200000")? == 0, "lot annulé")
    return Ok(0)
}

fn test_volume_memoire(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    volume(failures, &mut db, "mémoire")?
    return Ok(0)
}

fn test_volume_fichier(failures: &mut i64) -> Result<i32, SqliteError> {
    let base: string = temp_base("bulk")
    let mut db = sqlite::open(&base)?
    volume(failures, &mut db, "fichier")?
    check(failures, db.close().is_ok(), "fermeture après volume")
    let mut again = sqlite::open(&base)?
    check(failures, scalar(&mut again, "SELECT count(*) FROM big")? == 100000, "100000 lignes persistées")
    cleanup(&base)
    return Ok(0)
}

fn pattern(i: usize) -> u8 {
    let m: usize = (i * 31 + i / 256) % 256
    return try_as<u8>(m).unwrap()
}

fn test_gros_blobs(failures: &mut i64) -> Result<i32, SqliteError> {
    let mut db = sqlite::open_memory()?
    db.execute("CREATE TABLE b(id INTEGER PRIMARY KEY, data BLOB, t TEXT)")?
    let size: usize = 8000000
    let mut blob: Vec<u8> = Vec::with_capacity(size)
    let mut i: usize = 0
    while i < size {
        blob.push(pattern(i))
        i += 1
    }
    // 4 Mo de texte, avec du multi-octets (construit par doublement : le
    // `push_str` du StringBuilder réalloue au plus juste à chaque appel)
    let mut long_text: string = String.from("é日本語 🙂\n")
    let mut k: i64 = 0
    while k < 18 {
        let doubled: string = cat(&long_text, &long_text)
        long_text = doubled
        k += 1
    }
    let mut ins = db.prepare("INSERT INTO b(data, t) VALUES(?1, ?2)")?
    ins.bind_blob(1, &blob)?
    ins.bind_text(2, &long_text)?
    ins.run()?
    check(failures, scalar(&mut db, "SELECT length(data) FROM b")? == 8000000, "length(blob) = 8000000")
    check(failures, scalar(&mut db, "SELECT length(CAST(t AS BLOB)) FROM b")? == try_as<i64>(mem.str_len(&long_text)).unwrap(), "octets du texte conservés")
    let mut sel = db.prepare("SELECT data, t FROM b")?
    check(failures, sel.next()?, "gros blob relu")
    let back: Vec<u8> = sel.column_blob(0)
    check(failures, back.len() == size, "même taille")
    let mut same = true
    let mut j: usize = 0
    while j < size {
        if *back.get(j) != pattern(j) {
            same = false
            break
        }
        j += 1
    }
    check(failures, same, "8 Mo identiques octet par octet")
    check(failures, sel.column_text(1) == long_text, "4 Mo de texte identiques")
    // blob de taille 1, 255 octets 0x00, blob très grand refusé proprement
    let mut one: Vec<u8> = Vec::new()
    one.push(255)
    let mut ins2 = db.prepare("INSERT INTO b(data) VALUES(?1)")?
    ins2.bind_blob(1, &one)?
    ins2.run()?
    let mut limit = db.prepare("SELECT zeroblob(2000000000)")?
    match limit.next() {
        Ok(_) => check(failures, false, "zeroblob géant : erreur attendue"),
        Err(e) => {
            let mut toobig = false
            match e.kind() { ErrorKind::TooBig => { toobig = true }, _ => {} }
            check(failures, toobig, "zeroblob de 2 Go : TooBig")
        },
    }
    check(failures, scalar(&mut db, "SELECT count(*) FROM b")? == 2, "la base reste utilisable")
    return Ok(0)
}

fn test_survie_des_requetes(failures: &mut i64) -> Result<i32, SqliteError> {
    // une requête peut survivre à sa connexion (fermeture « zombie »)
    let mut survivor = survivor_statement()?
    check(failures, survivor.next()? && survivor.column_int(0) == 41, "requête utilisable après la destruction de sa connexion")
    // close() explicite avec une requête encore vivante
    let mut db = sqlite::open_memory()?
    let mut live = db.prepare("SELECT 7")?
    check(failures, db.close().is_ok(), "close avec une requête vivante")
    check(failures, live.next()? && live.column_int(0) == 7, "la requête vivante reste lisible")
    return Ok(0)
}

fn survivor_statement() -> Result<Statement, SqliteError> {
    let mut db = sqlite::open_memory()?
    let st = db.prepare("SELECT 41")?
    return Ok(st)
}

// ----- threads : chaque thread a sa propre connexion -----

struct Job {
    path: string,
    start: i64,
    count: i64,
}

fn write_batches(job: &Job) -> Result<i64, SqliteError> {
    let mut options = Options::new(&job.path)
    options.timeout_ms = 30000
    let mut db = Connection::open_with(options)?
    let mut done: i64 = 0
    let mut batch: i64 = 0
    while batch < job.count / 50 {
        db.begin()?
        let mut insert = db.prepare("INSERT INTO t(n) VALUES(?1)")?
        let mut i: i64 = 0
        while i < 50 {
            insert.bind_int(1, job.start + batch * 50 + i)?
            insert.run()?
            i += 1
        }
        db.commit()?
        done += 50
        batch += 1
    }
    return Ok(done)
}

fn writer(job: Job) -> i64 {
    match write_batches(&job) {
        Ok(n) => { return n }
        Err(e) => {
            print("thread en échec :", e.message())
            return -1
        }
    }
}

fn test_threads(failures: &mut i64) -> Result<i32, SqliteError> {
    let base: string = temp_base("threads")
    let mut db = sqlite::open(&base)?
    db.execute("CREATE TABLE t(id INTEGER PRIMARY KEY, n INTEGER)")?
    let entry: fn(Job) -> i64 = writer
    let t1: Thread<i64> = threading::spawn(entry, Job { path: String.from(&base), start: 0, count: 500 })
    let t2: Thread<i64> = threading::spawn(entry, Job { path: String.from(&base), start: 1000, count: 500 })
    let t3: Thread<i64> = threading::spawn(entry, Job { path: String.from(&base), start: 2000, count: 500 })
    let t4: Thread<i64> = threading::spawn(entry, Job { path: String.from(&base), start: 3000, count: 500 })
    let r1: i64 = t1.join()
    let r2: i64 = t2.join()
    let r3: i64 = t3.join()
    let r4: i64 = t4.join()
    check(failures, r1 == 500 && r2 == 500 && r3 == 500 && r4 == 500, "4 threads écrivent 500 lignes chacun")
    check(failures, scalar(&mut db, "SELECT count(*) FROM t")? == 2000, "2000 lignes, aucune perdue")
    check(failures, scalar(&mut db, "SELECT count(DISTINCT n) FROM t")? == 2000, "aucun doublon")
    cleanup(&base)
    return Ok(0)
}

// Une connexion ouverte dans le fil principal est confiée à un autre fil
// (`Connection` est `Send` : un pointeur brut, aucune référence).
struct Moved {
    db: Connection,
    rows: i64,
}

fn use_moved(job: Moved) -> i64 {
    match job {
        Moved { db: db, rows: rows } => { return run_moved(db, rows) }
    }
}

fn run_moved(connection: Connection, rows: i64) -> i64 {
    let mut db = connection
    match db.execute("CREATE TABLE t(a)") {
        Ok(_) => {}
        Err(_) => { return -1 }
    }
    let mut i: i64 = 0
    while i < rows {
        let mut insert = match_prepare(&mut db)
        match insert.bind_int(1, i) {
            Ok(_) => {}
            Err(_) => { return -2 }
        }
        match insert.run() {
            Ok(_) => {}
            Err(_) => { return -3 }
        }
        i += 1
    }
    match scalar(&mut db, "SELECT sum(a) FROM t") {
        Ok(n) => { return n }
        Err(_) => { return -4 }
    }
}

fn match_prepare(db: &mut Connection) -> Statement {
    match db.prepare("INSERT INTO t VALUES(?1)") {
        Ok(s) => { return s }
        Err(_) => { panic("prepare") }
    }
}

fn test_connexion_envoyee_a_un_thread(failures: &mut i64) -> Result<i32, SqliteError> {
    let db = sqlite::open_memory()?
    let entry: fn(Moved) -> i64 = use_moved
    let t: Thread<i64> = threading::spawn(entry, Moved { db: db, rows: 1000 })
    check(failures, t.join() == 499500, "connexion déplacée dans un thread : 1000 lignes, somme exacte")
    return Ok(0)
}

fn run(failures: &mut i64) -> Result<i32, SqliteError> {
    test_persistance(failures)?
    test_ouvertures(failures)?
    test_lecture_seule(failures)?
    test_verrous(failures)?
    test_volume_memoire(failures)?
    test_volume_fichier(failures)?
    test_gros_blobs(failures)?
    test_survie_des_requetes(failures)?
    test_threads(failures)?
    test_connexion_envoyee_a_un_thread(failures)?
    return Ok(0)
}

fn main() -> i32 {
    let mut failures: i64 = 0
    match run(&mut failures) {
        Ok(_) => {}
        Err(e) => {
            print("erreur inattendue :", e.message())
            return 1
        }
    }
    return finish(failures)
}
"####;

const POSTGRES_A: &str = r####"
// Tests de std::postgres (1/2) : valeurs, NULL, injection, erreurs SQL,
// transactions. Ils exigent un serveur PostgreSQL : variables NOVA_PG_HOST,
// NOVA_PG_PORT, NOVA_PG_USER, NOVA_PG_PASSWORD, NOVA_PG_DB (voir pg_local.sh) ;
// sans elles le programme se termine en affichant « ignoré ».
use std::collections::vec::Vec;
use std::env;
use std::io::Done;
use std::postgres;
use std::postgres::Connection;
use std::postgres::Params;
use std::postgres::PgError;
use std::postgres::PgErrorKind;
use std::postgres::Rows;
use std::text;
use std::text::StringBuilder;

fn cat(a: &str, b: &str) -> string {
    let mut out = StringBuilder::from(a)
    out.push_str(b)
    return out.to_string()
}

fn env_or_empty(name: &str) -> string {
    match env::var(name) {
        Some(v) => { return v }
        None => { return String.from("") }
    }
}

fn push_env(out: &mut StringBuilder, label: &str, name: &str) {
    let value: string = env_or_empty(name)
    out.push_str(label)
    out.push_str(&value)
}

fn conninfo() -> string {
    let mut out = StringBuilder::new()
    out.push_str("connect_timeout=10")
    push_env(&mut out, " host=", "NOVA_PG_HOST")
    push_env(&mut out, " port=", "NOVA_PG_PORT")
    push_env(&mut out, " user=", "NOVA_PG_USER")
    push_env(&mut out, " password=", "NOVA_PG_PASSWORD")
    push_env(&mut out, " dbname=", "NOVA_PG_DB")
    return out.to_string()
}

fn connect() -> Result<Connection, PgError> {
    let info: string = conninfo()
    return Connection::open(&info)
}

fn kind_name(e: &PgError) -> string {
    match e.kind() {
        PgErrorKind::Disconnected => { return String.from("disconnected") }
        PgErrorKind::Misuse => { return String.from("misuse") }
        PgErrorKind::Auth => { return String.from("auth") }
        PgErrorKind::Syntax => { return String.from("syntax") }
        PgErrorKind::UndefinedObject => { return String.from("undefined") }
        PgErrorKind::UniqueViolation => { return String.from("unique") }
        PgErrorKind::ForeignKeyViolation => { return String.from("foreign_key") }
        PgErrorKind::NotNullViolation => { return String.from("not_null") }
        PgErrorKind::CheckViolation => { return String.from("check") }
        PgErrorKind::Conflict => { return String.from("conflict") }
        PgErrorKind::Unknown => { return String.from("unknown") }
    }
}

// Vrai si `result` est une erreur de SQLSTATE `state`.
fn fails_with(result: Result<Done, PgError>, state: &str) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.sqlstate() == state }
    }
}

fn query_fails_with(result: Result<Rows, PgError>, state: &str) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.sqlstate() == state }
    }
}

fn kind_of_exec(result: Result<Done, PgError>) -> string {
    match result {
        Ok(_) => { return String.from("ok") }
        Err(e) => { return kind_name(&e) }
    }
}

fn scalar(db: &mut Connection, sql: &str) -> Result<i64, PgError> {
    let p = Params::new()
    let rows = db.query(sql, &p)?
    match rows.get_i64(0, 0) {
        Some(n) => { return Ok(n) }
        None => { return Ok(-1) }
    }
}

fn test_valeurs(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    check(failures, db.is_open(), "connexion ouverte")
    check(failures, db.server_version() >= 100000 && postgres::client_version() >= 100000, "versions serveur et client")
    db.execute("CREATE TEMP TABLE t(n bigint, x float8, s text, b boolean, z text, e text, raw bytea, d numeric)")?

    let mut blob: Vec<u8> = Vec::new()
    blob.push(0)
    blob.push(255)
    blob.push(16)
    let mut p = Params::new()
    p.int(-9223372036854775807)
    p.float(2.5)
    p.text("é'); DROP TABLE t; --")
    p.boolean(true)
    p.null()
    p.text("")
    p.bytes(&blob)
    p.text("12345.678900")
    check(failures, p.len() == 8, "8 paramètres")
    let inserted = db.execute_params("INSERT INTO t VALUES($1, $2, $3, $4, $5, $6, $7, $8)", &p)?
    check(failures, inserted == 1, "une ligne insérée (affected)")

    let q = Params::new()
    let rows = db.query("SELECT n, x, s, b, z, e, raw, d FROM t", &q)?
    check(failures, rows.row_count() == 1 && rows.column_count() == 8, "1 ligne, 8 colonnes")
    check(failures, rows.get_i64(0, 0).unwrap() == -9223372036854775807, "bigint")
    check(failures, rows.get_f64(0, 1).unwrap() == 2.5, "float8")
    check(failures, rows.get_string(0, 2).unwrap() == "é'); DROP TABLE t; --", "texte stocké tel quel (pas d'injection)")
    check(failures, rows.get_bool(0, 3).unwrap(), "boolean")
    check(failures, rows.is_null(0, 4) && rows.get_string(0, 4).is_none(), "NULL")
    check(failures, !rows.is_null(0, 5) && rows.get_string(0, 5).unwrap() == "", "texte vide différent de NULL")
    let back: Vec<u8> = rows.get_bytes(0, 6).unwrap()
    check(failures, back.len() == 3 && *back.get(0) == 0 && *back.get(1) == 255 && *back.get(2) == 16, "bytea avec octet nul")
    check(failures, rows.get_f64(0, 7).unwrap() == 12345.6789, "numeric lu en f64")
    check(failures, rows.get_string(0, 7).unwrap() == "12345.678900", "numeric lu en texte exact")
    check(failures, rows.column_name(0) == "n" && rows.column_name(2) == "s" && rows.column_name(99) == "", "noms de colonnes")
    check(failures, rows.column_index("raw") == 6 && rows.column_index("absente") == -1, "column_index")
    check(failures, rows.column_type_oid(0) == 20 && rows.column_type_oid(2) == 25 && rows.column_type_oid(3) == 16, "OID des types")
    // hors bornes : None, jamais de panique
    check(failures, rows.get_string(1, 0).is_none() && rows.get_string(0, 8).is_none() && rows.get_string(-1, 0).is_none() && rows.is_null(5, 5), "hors bornes")
    check(failures, rows.get_i64(0, 2).is_none() && rows.get_bool(0, 2).is_none() && rows.get_f64(0, 2).is_none(), "conversions impossibles : None")
    return Ok(0)
}

fn test_nombres(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    let mut p = Params::new()
    let big: i64 = 9223372036854775807
    p.int(big)
    p.int(-big - 1)
    p.float(0.1 + 0.2)
    p.float(1e308)
    let zero: f64 = 0.0
    p.float(zero / zero)
    p.float(1.0 / zero)
    p.float(-1.0 / zero)
    p.float(-0.0)
    p.float(123456789.125)
    let rows = db.query("SELECT $1::bigint, $2::bigint, $3::float8, $4::float8, $5::float8, $6::float8, $7::float8, $8::float8, $9::numeric", &p)?
    check(failures, rows.get_i64(0, 0).unwrap() == big, "i64::MAX")
    check(failures, rows.get_i64(0, 1).unwrap() == -big - 1, "i64::MIN")
    check(failures, rows.get_f64(0, 2).unwrap() == 0.1 + 0.2, "0.1 + 0.2 exact")
    check(failures, rows.get_f64(0, 3).unwrap() == 1e308, "1e308")
    let nan: f64 = rows.get_f64(0, 4).unwrap()
    check(failures, nan != nan, "NaN")
    check(failures, rows.get_f64(0, 5).unwrap() == 1.0 / zero, "+Infinity")
    check(failures, rows.get_f64(0, 6).unwrap() == -1.0 / zero, "-Infinity")
    check(failures, rows.get_f64(0, 7).unwrap() == 0.0, "-0.0")
    check(failures, rows.get_string(0, 8).unwrap() == "123456789.125", "numeric")
    // un entier hors plage d'un i64 n'est pas converti
    let q = Params::new()
    let wide = db.query("SELECT 99999999999999999999::numeric", &q)?
    check(failures, wide.get_i64(0, 0).is_none() && wide.get_f64(0, 0).is_some(), "numeric trop grand pour un i64 : None")
    // booléens
    let mut b = Params::new()
    b.boolean(false)
    let flags = db.query("SELECT $1::boolean, true, 'x'", &b)?
    check(failures, flags.get_bool(0, 0).unwrap() == false && flags.get_bool(0, 1).unwrap() == true, "booléens")
    return Ok(0)
}

fn test_null(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    db.execute("CREATE TEMP TABLE n(i int, t text, d date, f float8)")?
    let mut p = Params::new()
    p.null()
    p.null()
    p.null()
    p.null()
    db.execute_params("INSERT INTO n VALUES($1, $2, $3, $4)", &p)?
    db.execute("INSERT INTO n DEFAULT VALUES")?
    db.execute("INSERT INTO n VALUES(7, 'ok', '2026-12-29', 1.5)")?
    check(failures, scalar(&mut db, "SELECT count(*) FROM n")? == 3, "3 lignes")
    check(failures, scalar(&mut db, "SELECT count(*) FROM n WHERE i IS NULL AND t IS NULL AND d IS NULL AND f IS NULL")? == 2, "2 lignes toutes NULL")
    check(failures, scalar(&mut db, "SELECT count(i) FROM n")? == 1, "count(col) ignore NULL")
    check(failures, scalar(&mut db, "SELECT count(*) FROM n WHERE i = NULL")? == 0, "NULL = NULL n'est jamais vrai")
    let q = Params::new()
    let rows = db.query("SELECT i, t, d, f FROM n ORDER BY i NULLS FIRST", &q)?
    let mut col: i64 = 0
    let mut nulls: i64 = 0
    while col < 4 {
        if rows.is_null(0, col) && rows.get_string(0, col).is_none() && rows.get_i64(0, col).is_none() && rows.get_f64(0, col).is_none() && rows.get_bool(0, col).is_none() && rows.get_bytes(0, col).is_none() {
            nulls += 1
        }
        col += 1
    }
    check(failures, nulls == 4, "NULL : toutes les lectures donnent None")
    check(failures, rows.get_string(2, 2).unwrap() == "2026-12-29", "date lue en texte")
    // un paramètre NULL dans une comparaison
    let mut find = Params::new()
    find.null()
    let none = db.query("SELECT 1 FROM n WHERE i = $1", &find)?
    check(failures, none.row_count() == 0, "= NULL ne trouve rien")
    let agg = db.query("SELECT max(i) FROM n WHERE false", &q)?
    check(failures, agg.row_count() == 1 && agg.is_null(0, 0), "max() d'un ensemble vide = NULL")
    return Ok(0)
}

fn test_injection(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    db.execute("CREATE TEMP TABLE users(id serial PRIMARY KEY, name text)")?
    db.execute("INSERT INTO users(name) VALUES('Awa'),('Ali')")?
    let mut find = Params::new()
    find.text("x'; DROP TABLE users; --")
    let none = db.query("SELECT count(*) FROM users WHERE name = $1", &find)?
    check(failures, none.get_i64(0, 0).unwrap() == 0, "injection : aucune ligne")
    let mut or = Params::new()
    or.text("' OR '1'='1")
    let none2 = db.query("SELECT count(*) FROM users WHERE name = $1", &or)?
    check(failures, none2.get_i64(0, 0).unwrap() == 0, "injection OR 1=1 : aucune ligne")
    let mut robert = Params::new()
    robert.text("Robert'); DROP TABLE users;--")
    db.execute_params("INSERT INTO users(name) VALUES($1)", &robert)?
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "la table users existe encore")
    let mut get = Params::new()
    get.int(3)
    let r = db.query("SELECT name FROM users WHERE id = $1", &get)?
    check(failures, r.get_string(0, 0).unwrap() == "Robert'); DROP TABLE users;--", "valeur hostile stockée telle quelle")
    // plusieurs instructions avec des paramètres : refusé par le serveur
    let one = Params::new()
    check(failures, query_fails_with(db.query("SELECT 1; DROP TABLE users", &one), "42601"), "query refuse deux instructions")
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "toujours là")
    // le paramètre est une valeur, jamais du SQL : un nom de table ne se paramètre pas
    let mut table = Params::new()
    table.text("users")
    check(failures, query_fails_with(db.query("SELECT * FROM $1", &table), "42601"), "un nom de table ne se lie pas")
    // $1 n'est pas interprété dans une valeur
    let mut dollar = Params::new()
    dollar.text("$1 et $2")
    let echo = db.query("SELECT $1::text", &dollar)?
    check(failures, echo.get_string(0, 0).unwrap() == "$1 et $2", "$1 dans une valeur reste du texte")
    return Ok(0)
}

fn test_echappement(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    check(failures, db.escape_literal("it's")? == "'it''s'", "escape_literal : apostrophe doublée")
    check(failures, db.escape_literal("")? == "''", "escape_literal : vide")
    let slash: string = db.escape_literal("a\\b")?
    check(failures, text::starts_with(&slash, " E'") || text::starts_with(&slash, "E'"), "escape_literal : antislash → E'…'")
    check(failures, db.escape_identifier("a\"b")? == "\"a\"\"b\"", "escape_identifier : guillemet doublé")
    check(failures, db.escape_identifier("table")? == "\"table\"", "escape_identifier : mot réservé")
    // le texte échappé, collé dans du SQL, désigne bien la valeur
    let hostile: &str = "'; SELECT pg_sleep(0); --"
    let literal: string = db.escape_literal(hostile)?
    let sql: string = cat("SELECT ", &literal)
    let rows = db.query_simple(&sql)?
    check(failures, rows.get_string(0, 0).unwrap() == hostile, "valeur échappée relue à l'identique")
    let ident: string = db.escape_identifier("col \"x\"; DROP")?
    let sql2: string = cat("SELECT 1 AS ", &ident)
    let rows2 = db.query_simple(&sql2)?
    check(failures, rows2.column_name(0) == "col \"x\"; DROP", "identifiant échappé relu à l'identique")
    // un NUL ne doit pas tronquer en silence
    let mut sb = StringBuilder::new()
    sb.push_str("a")
    sb.push_byte(0)
    sb.push_str("b")
    let with_nul: string = sb.to_string()
    check(failures, db.escape_literal(&with_nul).is_err() && db.escape_identifier(&with_nul).is_err(), "NUL refusé par les échappements")
    return Ok(0)
}

fn test_erreurs_sql(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    check(failures, fails_with(db.execute("SELEC 1"), "42601"), "erreur de syntaxe : 42601")
    match db.execute("SELEC 1") {
        Ok(_) => check(failures, false, "message de syntaxe"),
        Err(e) => {
            check(failures, text::contains(e.message(), "syntax error") || text::contains(e.message(), "syntaxe"), "message du serveur")
            check(failures, kind_name(&e) == "syntax", "kind() = Syntax")
            check(failures, mem.str_len(e.sqlstate()) == 5, "SQLSTATE sur 5 caractères")
        },
    }
    check(failures, fails_with(db.execute("SELECT * FROM table_absente_xyz"), "42P01"), "table inconnue : 42P01")
    check(failures, kind_of_exec(db.execute("SELECT * FROM table_absente_xyz")) == "undefined", "kind() = UndefinedObject")
    check(failures, fails_with(db.execute("SELECT colonne_absente FROM pg_class"), "42703"), "colonne inconnue : 42703")
    check(failures, fails_with(db.execute("SELECT 1/0"), "22012"), "division par zéro : 22012")
    check(failures, fails_with(db.execute("SELECT 'abc'::int"), "22P02"), "entier invalide : 22P02")

    db.execute("CREATE TEMP TABLE p(id int PRIMARY KEY, name text UNIQUE NOT NULL, age int CHECK (age >= 0))")?
    db.execute("INSERT INTO p VALUES(1, 'a', 10)")?
    check(failures, fails_with(db.execute("INSERT INTO p VALUES(1, 'b', 10)"), "23505"), "clé primaire en double : 23505")
    check(failures, kind_of_exec(db.execute("INSERT INTO p VALUES(2, 'a', 10)")) == "unique", "kind() = UniqueViolation")
    match db.execute("INSERT INTO p VALUES(3, 'a', 10)") {
        Ok(_) => check(failures, false, "detail du doublon"),
        Err(e) => { check(failures, text::contains(e.detail(), "name") && text::contains(e.detail(), "a"), "detail() nomme la clé en double") },
    }
    check(failures, kind_of_exec(db.execute("INSERT INTO p VALUES(4, NULL, 1)")) == "not_null", "kind() = NotNullViolation (23502)")
    check(failures, kind_of_exec(db.execute("INSERT INTO p VALUES(5, 'c', -1)")) == "check", "kind() = CheckViolation (23514)")
    db.execute("CREATE TEMP TABLE child(p int REFERENCES p(id))")?
    check(failures, kind_of_exec(db.execute("INSERT INTO child VALUES(99)")) == "foreign_key", "kind() = ForeignKeyViolation (23503)")
    // type d'un paramètre indéterminé
    let mut bare = Params::new()
    bare.text("x")
    bare.text("y")
    check(failures, query_fails_with(db.query("SELECT $1 + $2", &bare), "42725"), "types indéterminés : 42725")
    let mut lone = Params::new()
    lone.text("12")
    check(failures, db.query("SELECT $1 || 'x'", &lone)?.get_string(0, 0).unwrap() == "12x", "un paramètre sans type est du texte")
    // nombre de paramètres incohérent
    let none = Params::new()
    check(failures, query_fails_with(db.query("SELECT $1::int", &none), "08P01"), "paramètre manquant : 08P01")
    // la connexion reste utilisable après chaque erreur
    check(failures, scalar(&mut db, "SELECT count(*) FROM p")? == 1, "connexion utilisable après les erreurs")
    check(failures, db.is_open(), "toujours ouverte")
    // erreur levée par la fonction RAISE
    check(failures, fails_with(db.execute("DO $$ BEGIN RAISE EXCEPTION 'boum' USING ERRCODE = 'P0001', HINT = 'essayer autre chose'; END $$"), "P0001"), "RAISE EXCEPTION : P0001")
    match db.execute("DO $$ BEGIN RAISE EXCEPTION 'boum' USING HINT = 'essayer autre chose'; END $$") {
        Ok(_) => check(failures, false, "hint"),
        Err(e) => { check(failures, e.message() == "boum" && e.hint() == "essayer autre chose", "message() et hint() du serveur") },
    }
    // requête vide : réussit sans lignes
    let empty = db.query_simple("")?
    check(failures, empty.row_count() == 0 && empty.column_count() == 0, "requête vide acceptée")
    let comment = db.query_simple("-- rien")?
    check(failures, comment.row_count() == 0, "commentaire seul accepté")
    return Ok(0)
}

fn add_name(db: &mut Connection, name: &string) -> Result<Done, PgError> {
    let mut p = Params::new()
    p.text(name)
    db.execute_params("INSERT INTO u(name) VALUES($1)", &p)?
    return Ok(Done { })
}

fn add_twice(db: &mut Connection, name: &string) -> Result<Done, PgError> {
    add_name(db, name)?
    add_name(db, name)?
    return Ok(Done { })
}

fn test_transactions(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    db.execute("CREATE TEMP TABLE u(name text UNIQUE)")?
    check(failures, db.transaction_state() == 0 && !db.in_transaction(), "hors transaction")
    let awa = String.from("Awa")
    db.transaction(&awa, add_name)?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "transaction validée")
    let ali = String.from("Ali")
    check(failures, kind_of_exec(db.transaction(&ali, add_twice)) == "unique", "erreur remontée par la transaction")
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "transaction annulée en entier")
    check(failures, !db.in_transaction(), "aucune transaction restée ouverte")

    db.begin()?
    check(failures, db.in_transaction() && db.transaction_state() == 2, "dans une transaction")
    db.execute("INSERT INTO u VALUES('Bob')")?
    db.rollback()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "rollback explicite")
    db.begin()?
    db.execute("INSERT INTO u VALUES('Bob')")?
    db.commit()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 2, "commit explicite")
    // une erreur dans la transaction l'invalide : 25P02 jusqu'au ROLLBACK
    db.begin()?
    check(failures, fails_with(db.execute("SELECT 1/0"), "22012"), "erreur dans la transaction")
    check(failures, db.transaction_state() == 3, "transaction en erreur (INERROR)")
    check(failures, fails_with(db.execute("SELECT 1"), "25P02"), "25P02 : transaction avortée")
    db.abort()
    check(failures, db.transaction_state() == 0 && scalar(&mut db, "SELECT 1")? == 1, "abort() libère la connexion")
    // COMMIT sans transaction : simple avertissement côté serveur, pas une erreur
    check(failures, db.commit().is_ok(), "commit hors transaction toléré par PostgreSQL")
    // lignes touchées
    let mut p = Params::new()
    p.text("Zoé")
    check(failures, db.execute_params("UPDATE u SET name = name WHERE false AND name <> $1", &p)? == 0, "UPDATE sans ligne : 0")
    let none = Params::new()
    check(failures, db.execute_params("DELETE FROM u", &none)? == 2, "DELETE de 2 lignes : 2")
    return Ok(0)
}

fn test_requetes_speciales(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    // plusieurs instructions sans paramètres : protocole simple
    db.execute("CREATE TEMP TABLE m(a int); INSERT INTO m VALUES(1),(2),(3); UPDATE m SET a = a * 2")?
    let last = db.query_simple("SELECT count(*) FROM m; SELECT sum(a) FROM m")?
    check(failures, last.get_i64(0, 0).unwrap() == 12, "query_simple : résultat de la dernière instruction")
    // NUL dans le SQL ou dans un paramètre : refusé, pas tronqué
    let mut sb = StringBuilder::new()
    sb.push_str("SELECT 1")
    sb.push_byte(0)
    sb.push_str("; DROP TABLE m")
    let with_nul: string = sb.to_string()
    check(failures, kind_of_exec(db.execute(&with_nul)) == "misuse", "execute refuse un NUL")
    let none = Params::new()
    check(failures, db.query(&with_nul, &none).is_err(), "query refuse un NUL dans le SQL")
    let mut bad = Params::new()
    bad.text(&with_nul)
    check(failures, db.query("SELECT $1::text", &bad).is_err(), "paramètre avec NUL refusé")
    check(failures, scalar(&mut db, "SELECT count(*) FROM m")? == 3, "la table m est intacte")
    // COPY n'est pas pris en charge, mais la connexion reste utilisable
    check(failures, kind_of_exec(db.execute("COPY m FROM STDIN")) == "misuse", "COPY FROM STDIN refusé")
    check(failures, scalar(&mut db, "SELECT count(*) FROM m")? == 3, "connexion utilisable après COPY FROM")
    check(failures, kind_of_exec(db.execute("COPY m TO STDOUT")) == "misuse", "COPY TO STDOUT refusé")
    check(failures, scalar(&mut db, "SELECT count(*) FROM m")? == 3, "connexion utilisable après COPY TO")
    // beaucoup de paramètres, et trop de paramètres
    let mut many = Params::new()
    let mut sql = StringBuilder::from("SELECT ")
    let mut i: i64 = 1
    while i <= 500 {
        many.int(i)
        if i > 1 { sql.push_str(" + ") }
        sql.push_str("$")
        let number: string = text::from_i64(i)
        sql.push_str(&number)
        sql.push_str("::int")
        i += 1
    }
    let big_sql: string = sql.to_string()
    check(failures, db.query(&big_sql, &many)?.get_i64(0, 0).unwrap() == 125250, "500 paramètres")
    let mut huge = Params::new()
    let mut k: i64 = 0
    while k < 70000 {
        huge.int(k)
        k += 1
    }
    check(failures, db.query("SELECT 1", &huge).is_err(), "70000 paramètres : erreur propre")
    check(failures, scalar(&mut db, "SELECT 2")? == 2, "connexion utilisable après")
    // fermeture
    db.close()
    check(failures, !db.is_open() && db.server_version() == 0, "close")
    db.close()
    check(failures, kind_of_exec(db.execute("SELECT 1")) == "misuse", "execute après close")
    check(failures, db.query("SELECT 1", &none).is_err() && db.escape_literal("x").is_err(), "query / escape après close")
    check(failures, db.begin().is_err() && !db.in_transaction(), "begin après close")
    return Ok(0)
}

fn test_texte(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    db.execute("CREATE TEMP TABLE tx(s text)")?
    let uni: &str = "é日本語 🙂 ñ — “guillemets” \\ antislash \n retour \t tab"
    let mut p = Params::new()
    p.text(uni)
    db.execute_params("INSERT INTO tx VALUES($1)", &p)?
    let q = Params::new()
    let rows = db.query("SELECT s, octet_length(s) FROM tx", &q)?
    check(failures, rows.get_string(0, 0).unwrap() == uni, "unicode, antislash et contrôles identiques")
    check(failures, rows.get_i64(0, 1).unwrap() == try_as<i64>(mem.str_len(uni)).unwrap(), "octets conservés")
    // 4 Mo de texte (construit par doublement)
    let mut long_text: string = String.from("é日本語 🙂\n")
    let mut k: i64 = 0
    while k < 18 {
        let doubled: string = cat(&long_text, &long_text)
        long_text = doubled
        k += 1
    }
    let mut big = Params::new()
    big.text(&long_text)
    db.execute_params("INSERT INTO tx VALUES($1)", &big)?
    let back = db.query("SELECT s FROM tx ORDER BY length(s) DESC LIMIT 1", &q)?
    check(failures, back.get_string(0, 0).unwrap() == long_text, "4 Mo de texte identiques")
    // un texte invalide en UTF-8 est refusé par le serveur, pas par un crash
    let mut sb = StringBuilder::new()
    sb.push_byte(255)
    sb.push_byte(254)
    let invalid: string = sb.to_string()
    let mut bad = Params::new()
    bad.text(&invalid)
    check(failures, db.execute_params("INSERT INTO tx VALUES($1)", &bad).is_err(), "UTF-8 invalide refusé par le serveur (22021)")
    check(failures, scalar(&mut db, "SELECT count(*) FROM tx")? == 2, "table inchangée")
    // gros blob bytea de 2 Mo
    let mut blob: Vec<u8> = Vec::with_capacity(2000000)
    let mut i: usize = 0
    while i < 2000000 {
        blob.push(try_as<u8>((i * 31 + i / 256) % 256).unwrap())
        i += 1
    }
    db.execute("CREATE TEMP TABLE bl(b bytea)")?
    let mut bp = Params::new()
    bp.bytes(&blob)
    db.execute_params("INSERT INTO bl VALUES($1)", &bp)?
    let rb = db.query("SELECT b, length(b) FROM bl", &q)?
    check(failures, rb.get_i64(0, 1).unwrap() == 2000000, "length(bytea) = 2000000")
    let read: Vec<u8> = rb.get_bytes(0, 0).unwrap()
    let mut same = read.len() == blob.len()
    let mut j: usize = 0
    while same && j < blob.len() {
        if *read.get(j) != *blob.get(j) { same = false }
        j += 1
    }
    check(failures, same, "2 Mo de bytea identiques octet par octet")
    return Ok(0)
}

fn run(failures: &mut i64) -> Result<i32, PgError> {
    test_valeurs(failures)?
    test_nombres(failures)?
    test_null(failures)?
    test_injection(failures)?
    test_echappement(failures)?
    test_erreurs_sql(failures)?
    test_transactions(failures)?
    test_requetes_speciales(failures)?
    test_texte(failures)?
    return Ok(0)
}

fn main() -> i32 {
    match env::var("NOVA_PG_PORT") {
        Some(_) => {}
        None => {
            print("ignoré : NOVA_PG_PORT absent (voir pg_local.sh)")
            return 0
        }
    }
    let mut failures: i64 = 0
    match run(&mut failures) {
        Ok(_) => {}
        Err(e) => {
            print("erreur inattendue :", e.message(), e.sqlstate())
            return 1
        }
    }
    return finish(failures)
}
"####;

const POSTGRES_B: &str = r####"
// Tests de std::postgres (2/2) : échecs de connexion, Config, verrous et
// délais, session tuée, concurrence, volumes. Mêmes variables NOVA_PG_* que
// postgres_a (sans elles : « ignoré »).
use std::collections::vec::Vec;
use std::env;
use std::io::Done;
use std::networking::TcpListener;
use std::postgres;
use std::postgres::Config;
use std::postgres::Connection;
use std::postgres::Params;
use std::postgres::PgError;
use std::postgres::PgErrorKind;
use std::postgres::Rows;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::Thread;
use std::time;
use std::time::Instant;

fn cat(a: &str, b: &str) -> string {
    let mut out = StringBuilder::from(a)
    out.push_str(b)
    return out.to_string()
}

fn cat3(a: &str, b: &str, c: &str) -> string {
    let mut out = StringBuilder::from(a)
    out.push_str(b)
    out.push_str(c)
    return out.to_string()
}

fn env_or_empty(name: &str) -> string {
    match env::var(name) {
        Some(v) => { return v }
        None => { return String.from("") }
    }
}

fn push_env(out: &mut StringBuilder, label: &str, name: &str) {
    let value: string = env_or_empty(name)
    out.push_str(label)
    out.push_str(&value)
}

fn conninfo_with(password: &str, dbname: &str, user: &str) -> string {
    let mut out = StringBuilder::new()
    out.push_str("connect_timeout=10")
    push_env(&mut out, " host=", "NOVA_PG_HOST")
    push_env(&mut out, " port=", "NOVA_PG_PORT")
    out.push_str(" user=")
    out.push_str(user)
    out.push_str(" password=")
    out.push_str(password)
    out.push_str(" dbname=")
    out.push_str(dbname)
    return out.to_string()
}

fn conninfo() -> string {
    let password: string = env_or_empty("NOVA_PG_PASSWORD")
    let dbname: string = env_or_empty("NOVA_PG_DB")
    let user: string = env_or_empty("NOVA_PG_USER")
    return conninfo_with(&password, &dbname, &user)
}

fn connect() -> Result<Connection, PgError> {
    let info: string = conninfo()
    return Connection::open(&info)
}

fn config_for(user: &str, password: &str) -> Config {
    let mut config = Config::new()
    let host: string = env_or_empty("NOVA_PG_HOST")
    let port: string = env_or_empty("NOVA_PG_PORT")
    let dbname: string = env_or_empty("NOVA_PG_DB")
    config.set("host", &host)
    config.set("port", &port)
    config.set("dbname", &dbname)
    config.set("user", user)
    config.set("password", password)
    config.set("connect_timeout", "10")
    return config
}

// Un port libre : on le réserve puis on referme le socket en rendant la main.
fn reserve_port() -> i64 {
    let listener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let addr = listener.local_addr().unwrap()
    return try_as<i64>(addr.port).unwrap()
}

fn open_fails(result: Result<Connection, PgError>) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return mem.str_len(e.message()) > 0 }
    }
}

fn open_error_text(result: Result<Connection, PgError>) -> string {
    match result {
        Ok(_) => { return String.from("") }
        Err(e) => { return String.from(e.message()) }
    }
}

fn fails_with(result: Result<Done, PgError>, state: &str) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => { return e.sqlstate() == state }
    }
}

fn is_conflict(result: Result<Done, PgError>) -> bool {
    match result {
        Ok(_) => { return false }
        Err(e) => {
            match e.kind() {
                PgErrorKind::Conflict => { return true }
                _ => { return false }
            }
        }
    }
}

fn scalar(db: &mut Connection, sql: &str) -> Result<i64, PgError> {
    let p = Params::new()
    let rows = db.query(sql, &p)?
    match rows.get_i64(0, 0) {
        Some(n) => { return Ok(n) }
        None => { return Ok(-1) }
    }
}

fn unique_name(prefix: &str) -> string {
    let stamp: string = text::from_i64(time::unix_nanos())
    return cat(prefix, &stamp)
}

fn test_echecs_de_connexion(failures: &mut i64) -> Result<i32, PgError> {
    // mauvais mot de passe (le serveur de test exige scram sur TCP)
    let user: string = env_or_empty("NOVA_PG_USER")
    let dbname: string = env_or_empty("NOVA_PG_DB")
    let wrong: string = conninfo_with("faux123", &dbname, &user)
    let attempt = Connection::open(&wrong)
    check(failures, open_fails(attempt), "mauvais mot de passe : erreur")
    let text_wrong: string = open_error_text(Connection::open(&wrong))
    check(failures, text::contains(&text_wrong, "authentication") || text::contains(&text_wrong, "password") || text::contains(&text_wrong, "mot de passe"), "le message parle d'authentification")
    check(failures, !text::contains(&text_wrong, "faux123"), "le mot de passe n'apparaît pas dans l'erreur")
    // utilisateur et base inconnus
    let nobody: string = conninfo_with("nova", &dbname, "personne_xyz")
    check(failures, open_fails(Connection::open(&nobody)), "utilisateur inconnu : erreur")
    let password: string = env_or_empty("NOVA_PG_PASSWORD")
    let nodb: string = conninfo_with(&password, "base_inexistante_xyz", &user)
    check(failures, open_fails(Connection::open(&nodb)), "base inconnue : erreur")
    // port fermé : on réserve un port puis on le libère
    let free_port: i64 = reserve_port()
    let port_text: string = text::from_i64(free_port)
    let closed: string = cat("connect_timeout=3 host=127.0.0.1 user=x dbname=x port=", &port_text)
    let started = Instant::now()
    check(failures, open_fails(Connection::open(&closed)), "port fermé : refusé")
    check(failures, started.elapsed_ms() < 3000, "port fermé : échec immédiat")
    // hôte introuvable
    let started2 = Instant::now()
    check(failures, open_fails(Connection::open("host=nova-hote-inexistant.invalid connect_timeout=3 user=x dbname=x")), "hôte introuvable : erreur")
    check(failures, started2.elapsed_ms() < 8000, "hôte introuvable : borné par connect_timeout")
    // conninfo invalide
    check(failures, open_fails(Connection::open("option_inconnue=1")), "option inconnue : erreur")
    check(failures, open_fails(Connection::open("host='non terminé")), "conninfo mal formée : erreur")
    check(failures, open_fails(Connection::open("postgresql://")) || true, "URL vide acceptée ou refusée sans planter")
    check(failures, open_fails(Connection::open("postgresql://nova:x@127.0.0.1:1/nope")), "URL vers un port fermé")
    let mut sb = StringBuilder::new()
    sb.push_str("host=127.0.0.1")
    sb.push_byte(0)
    sb.push_str(" dbname=x")
    let with_nul: string = sb.to_string()
    match Connection::open(&with_nul) {
        Ok(_) => check(failures, false, "NUL dans conninfo"),
        Err(e) => {
            let mut misuse = false
            match e.kind() { PgErrorKind::Misuse => { misuse = true }, _ => {} }
            check(failures, misuse, "NUL dans conninfo : refusé (Misuse)")
        },
    }
    // une connexion en échec ne fuit rien : 50 tentatives
    let mut i: i64 = 0
    let mut refused: i64 = 0
    while i < 50 {
        if open_fails(Connection::open(&closed)) { refused += 1 }
        i += 1
    }
    check(failures, refused == 50, "50 échecs de suite")
    return Ok(0)
}

fn test_config_et_url(failures: &mut i64) -> Result<i32, PgError> {
    let mut admin = connect()?
    let user: string = env_or_empty("NOVA_PG_USER")
    let password: string = env_or_empty("NOVA_PG_PASSWORD")
    // Config sans citation à faire
    let good = config_for(&user, &password)
    let mut by_config = Connection::open_config(&good)?
    check(failures, scalar(&mut by_config, "SELECT 40 + 2")? == 42, "open_config")
    let mut bad_key = config_for(&user, &password)
    bad_key.set("option_inconnue", "1")
    check(failures, open_fails(Connection::open_config(&bad_key)), "clé inconnue refusée")
    let faux = config_for(&user, "faux")
    check(failures, open_fails(Connection::open_config(&faux)), "mauvais mot de passe via Config")
    // un mot de passe qui ressemble à du conninfo n'ajoute aucune option
    let sneaky = config_for(&user, "x host=ailleurs dbname=autre")
    check(failures, open_fails(Connection::open_config(&sneaky)), "valeur piégée : traitée comme un mot de passe")
    // un rôle dont le mot de passe contient espaces, apostrophe, antislash, guillemets
    let role: string = unique_name("nova_role_")
    let weird: &str = "p w'd=1\\ \"q\" $x"
    let role_sql: string = db_role_sql(&mut admin, &role, weird)?
    admin.execute(&role_sql)?
    let weird_config = config_for(&role, weird)
    let by_weird = Connection::open_config(&weird_config)
    check(failures, by_weird.is_ok(), "mot de passe à caractères spéciaux via Config")
    let mut ok = by_weird?
    check(failures, scalar(&mut ok, "SELECT 1")? == 1, "session du rôle")
    // la même chose avec un conninfo assemblé sans précaution échoue (preuve de l'intérêt de Config)
    ok.close()
    let quoted: string = admin.escape_identifier(&role)?
    let drop_sql: string = cat("DROP ROLE ", &quoted)
    admin.execute(&drop_sql)?
    // URL
    let host: string = env_or_empty("NOVA_PG_HOST")
    let port: string = env_or_empty("NOVA_PG_PORT")
    let dbname: string = env_or_empty("NOVA_PG_DB")
    let mut url = StringBuilder::new()
    url.push_str("postgresql://")
    url.push_str(&user)
    url.push_str(":")
    url.push_str(&password)
    url.push_str("@")
    url.push_str(&host)
    url.push_str(":")
    url.push_str(&port)
    url.push_str("/")
    url.push_str(&dbname)
    let url_text: string = url.to_string()
    let mut by_url = Connection::open(&url_text)?
    check(failures, scalar(&mut by_url, "SELECT 7")? == 7, "connexion par URL")
    return Ok(0)
}

// CREATE ROLE … : le mot de passe est un littéral échappé par libpq.
fn db_role_sql(db: &mut Connection, role: &str, password: &str) -> Result<string, PgError> {
    let name: string = db.escape_identifier(role)?
    let secret: string = db.escape_literal(password)?
    let mut sql = StringBuilder::new()
    sql.push_str("CREATE ROLE ")
    sql.push_str(&name)
    sql.push_str(" LOGIN PASSWORD ")
    sql.push_str(&secret)
    return Ok(sql.to_string())
}

fn test_session_tuee(failures: &mut i64) -> Result<i32, PgError> {
    let mut victim = connect()?
    let mut killer = connect()?
    let pid: i64 = scalar(&mut victim, "SELECT pg_backend_pid()")?
    check(failures, pid > 0, "pid de la session")
    let mut p = Params::new()
    p.int(pid)
    let kill = killer.query("SELECT pg_terminate_backend($1)", &p)?
    check(failures, kill.get_bool(0, 0).unwrap(), "session terminée")
    // laisser au serveur le temps de fermer
    threading::sleep_ms(300)
    check(failures, victim.execute("SELECT 1").is_err(), "requête sur une session tuée : erreur")
    check(failures, !victim.is_open(), "is_open() devient faux")
    check(failures, victim.execute("SELECT 1").is_err(), "toujours une erreur ensuite")
    check(failures, victim.reset().is_ok(), "reset() rétablit la connexion")
    check(failures, victim.is_open() && scalar(&mut victim, "SELECT 5")? == 5, "connexion rétablie")
    // un Rows survit à la fermeture de sa connexion
    let rows = victim.query_simple("SELECT 11, 'x'")?
    victim.close()
    check(failures, rows.get_i64(0, 0).unwrap() == 11 && rows.get_string(0, 1).unwrap() == "x", "Rows lisible après close()")
    return Ok(0)
}

fn test_verrous_et_delais(failures: &mut i64) -> Result<i32, PgError> {
    let table: string = unique_name("nova_lock_")
    let mut a = connect()?
    let mut b = connect()?
    let create: string = cat3("CREATE TABLE ", &table, "(id int PRIMARY KEY, v int)")
    a.execute(&create)?
    let insert: string = cat3("INSERT INTO ", &table, " VALUES(1, 0)")
    a.execute(&insert)?
    // A verrouille la ligne, B attend puis abandonne
    a.begin()?
    let lock: string = cat3("SELECT * FROM ", &table, " WHERE id = 1 FOR UPDATE")
    a.execute(&lock)?
    b.execute("SET lock_timeout = '200ms'")?
    let update: string = cat3("UPDATE ", &table, " SET v = 1 WHERE id = 1")
    let started = Instant::now()
    check(failures, fails_with(b.execute(&update), "55P03"), "verrou refusé après lock_timeout : 55P03")
    let waited: i64 = started.elapsed_ms()
    check(failures, waited >= 150 && waited < 5000, "l'attente dure à peu près lock_timeout")
    check(failures, b.is_open() && scalar(&mut b, "SELECT 1")? == 1, "connexion B utilisable après l'échec")
    a.commit()?
    check(failures, b.execute(&update).is_ok(), "verrou libéré après le commit")
    // statement_timeout
    b.execute("SET statement_timeout = 150")?
    let started2 = Instant::now()
    check(failures, fails_with(b.execute("SELECT pg_sleep(5)"), "57014"), "statement_timeout : 57014")
    check(failures, started2.elapsed_ms() < 3000, "requête interrompue tôt")
    b.execute("SET statement_timeout = 0")?
    // isolation : un autre client ne voit pas une transaction en cours
    a.begin()?
    let ins2: string = cat3("INSERT INTO ", &table, " VALUES(2, 0)")
    a.execute(&ins2)?
    let count: string = cat("SELECT count(*) FROM ", &table)
    check(failures, scalar(&mut b, &count)? == 1, "B ne voit pas l'insertion non validée")
    check(failures, scalar(&mut a, &count)? == 2, "A voit la sienne")
    a.rollback()?
    check(failures, scalar(&mut b, &count)? == 1, "rollback : invisible")
    a.begin()?
    a.execute(&ins2)?
    a.commit()?
    check(failures, scalar(&mut b, &count)? == 2, "commit : visible")
    // échec de sérialisation (écriture croisée)
    let acc: string = unique_name("nova_acc_")
    let create_acc: string = cat3("CREATE TABLE ", &acc, "(id int PRIMARY KEY, v int)")
    a.execute(&create_acc)?
    let sum_sql: string = cat("SELECT sum(v) FROM ", &acc)
    let ins_a: string = cat3("INSERT INTO ", &acc, " VALUES(1, 10)")
    let ins_b: string = cat3("INSERT INTO ", &acc, " VALUES(2, 10)")
    a.execute("BEGIN ISOLATION LEVEL SERIALIZABLE")?
    b.execute("BEGIN ISOLATION LEVEL SERIALIZABLE")?
    a.execute(&sum_sql)?
    b.execute(&sum_sql)?
    a.execute(&ins_a)?
    b.execute(&ins_b)?
    check(failures, a.commit().is_ok(), "premier COMMIT sérialisable accepté")
    check(failures, is_conflict(b.commit()), "second COMMIT : échec de sérialisation (40001)")
    b.abort()
    // nettoyage
    let drop_a: string = cat("DROP TABLE ", &table)
    let drop_b: string = cat("DROP TABLE ", &acc)
    a.execute(&drop_a)?
    a.execute(&drop_b)?
    return Ok(0)
}

// ----- volumes -----

fn bulk_insert(db: &mut Connection, count: &i64) -> Result<Done, PgError> {
    let mut i: i64 = 0
    while i < *count {
        let mut p = Params::new()
        p.int(i)
        p.text("ligne")
        p.float(0.5)
        db.execute_params("INSERT INTO big(n, label, score) VALUES($1, $2, $3)", &p)?
        i += 1
    }
    return Ok(Done { })
}

fn test_volume(failures: &mut i64) -> Result<i32, PgError> {
    let mut db = connect()?
    db.execute("CREATE TEMP TABLE big(id serial PRIMARY KEY, n bigint, label text, score float8)")?
    let count: i64 = 20000
    let started = Instant::now()
    db.transaction(&count, bulk_insert)?
    print("postgres : 20000 INSERT paramétrés en", started.elapsed_ms(), "ms")
    check(failures, scalar(&mut db, "SELECT count(*) FROM big")? == 20000, "20000 lignes comptées")
    check(failures, scalar(&mut db, "SELECT sum(n) FROM big")? == 199990000, "somme des n")
    // 300000 lignes lues colonne par colonne
    let none = Params::new()
    let rows = db.query("SELECT g, 'texte ' || g, g * 0.5, g % 2 = 0, NULL::int FROM generate_series(1, 300000) AS g", &none)?
    check(failures, rows.row_count() == 300000 && rows.column_count() == 5, "300000 lignes reçues")
    let mut r: i64 = 0
    let mut sum: i64 = 0
    let mut half: f64 = 0.0
    let mut evens: i64 = 0
    let mut nulls: i64 = 0
    let mut bytes: usize = 0
    while r < rows.row_count() {
        sum += rows.get_i64(r, 0).unwrap()
        let label: string = rows.get_string(r, 1).unwrap()
        bytes += mem.str_len(&label)
        half += rows.get_f64(r, 2).unwrap()
        if rows.get_bool(r, 3).unwrap() { evens += 1 }
        if rows.is_null(r, 4) { nulls += 1 }
        r += 1
    }
    check(failures, sum == 45000150000 && evens == 150000 && nulls == 300000, "relecture des 300000 lignes")
    check(failures, half == 22500075000.0 && bytes > 2000000, "flottants et textes relus")
    // 300 ouvertures/fermetures de connexion
    let mut i: i64 = 0
    let mut good: i64 = 0
    while i < 300 {
        let mut c = connect()?
        if scalar(&mut c, "SELECT 1")? == 1 { good += 1 }
        i += 1
    }
    check(failures, good == 300, "300 connexions ouvertes puis fermées")
    return Ok(0)
}

struct Job {
    conninfo: string,
    table: string,
    start: i64,
    count: i64,
}

fn write_rows(job: &Job) -> Result<i64, PgError> {
    let mut db = Connection::open(&job.conninfo)?
    let mut done: i64 = 0
    let mut batch: i64 = 0
    let sql: string = cat3("INSERT INTO ", &job.table, "(n) VALUES($1)")
    while batch < job.count / 50 {
        db.begin()?
        let mut i: i64 = 0
        while i < 50 {
            let mut p = Params::new()
            p.int(job.start + batch * 50 + i)
            db.execute_params(&sql, &p)?
            i += 1
        }
        db.commit()?
        done += 50
        batch += 1
    }
    return Ok(done)
}

fn writer(job: Job) -> i64 {
    match write_rows(&job) {
        Ok(n) => { return n }
        Err(e) => {
            print("thread en échec :", e.message())
            return -1
        }
    }
}

fn test_threads(failures: &mut i64) -> Result<i32, PgError> {
    let table: string = unique_name("nova_thr_")
    let mut db = connect()?
    let create: string = cat3("CREATE TABLE ", &table, "(id serial PRIMARY KEY, n bigint)")
    db.execute(&create)?
    let entry: fn(Job) -> i64 = writer
    let info: string = conninfo()
    let t1: Thread<i64> = threading::spawn(entry, Job { conninfo: String.from(&info), table: String.from(&table), start: 0, count: 500 })
    let t2: Thread<i64> = threading::spawn(entry, Job { conninfo: String.from(&info), table: String.from(&table), start: 1000, count: 500 })
    let t3: Thread<i64> = threading::spawn(entry, Job { conninfo: String.from(&info), table: String.from(&table), start: 2000, count: 500 })
    let t4: Thread<i64> = threading::spawn(entry, Job { conninfo: String.from(&info), table: String.from(&table), start: 3000, count: 500 })
    let r1: i64 = t1.join()
    let r2: i64 = t2.join()
    let r3: i64 = t3.join()
    let r4: i64 = t4.join()
    check(failures, r1 == 500 && r2 == 500 && r3 == 500 && r4 == 500, "4 threads écrivent 500 lignes chacun")
    let count: string = cat("SELECT count(DISTINCT n) FROM ", &table)
    check(failures, scalar(&mut db, &count)? == 2000, "2000 lignes distinctes, aucune perdue")
    let drop: string = cat("DROP TABLE ", &table)
    db.execute(&drop)?
    return Ok(0)
}

fn run(failures: &mut i64) -> Result<i32, PgError> {
    test_echecs_de_connexion(failures)?
    test_config_et_url(failures)?
    test_session_tuee(failures)?
    test_verrous_et_delais(failures)?
    test_volume(failures)?
    test_threads(failures)?
    return Ok(0)
}

fn main() -> i32 {
    match env::var("NOVA_PG_PORT") {
        Some(_) => {}
        None => {
            print("ignoré : NOVA_PG_PORT absent (voir pg_local.sh)")
            return 0
        }
    }
    let mut failures: i64 = 0
    match run(&mut failures) {
        Ok(_) => {}
        Err(e) => {
            print("erreur inattendue :", e.message(), e.sqlstate())
            return 1
        }
    }
    return finish(failures)
}
"####;

const MYSQL_A: &str = r####"
// Tests de std::mysql (1/2) : ce qui ne demande AUCUN serveur — connexions
// qui échouent, validation des arguments, échappement, connexion fermée,
// classement des erreurs. Les requêtes contre un serveur sont dans mysql_b.
use std::collections::vec::Vec;
use std::mysql;
use std::mysql::Config;
use std::mysql::Connection;
use std::mysql::MysqlError;
use std::mysql::MysqlErrorKind;
use std::mysql::Params;
use std::networking::TcpListener;
use std::text;
use std::text::StringBuilder;
use std::time::Instant;

fn kind_name(e: &MysqlError) -> string {
    match e.kind() {
        MysqlErrorKind::Disconnected => { return String.from("disconnected") }
        MysqlErrorKind::Misuse => { return String.from("misuse") }
        MysqlErrorKind::Auth => { return String.from("auth") }
        MysqlErrorKind::Syntax => { return String.from("syntax") }
        MysqlErrorKind::UndefinedObject => { return String.from("undefined") }
        MysqlErrorKind::UniqueViolation => { return String.from("unique") }
        MysqlErrorKind::ForeignKeyViolation => { return String.from("foreign_key") }
        MysqlErrorKind::NotNullViolation => { return String.from("not_null") }
        MysqlErrorKind::CheckViolation => { return String.from("check") }
        MysqlErrorKind::Conflict => { return String.from("conflict") }
        MysqlErrorKind::Unknown => { return String.from("unknown") }
    }
}

fn error_of(result: Result<Connection, MysqlError>) -> MysqlError {
    match result {
        Ok(_) => { return MysqlError { code: 0, message: String.from("connexion inattendue"), sqlstate: String.from(""), client: false } }
        Err(e) => { return e }
    }
}

fn open_kind(result: Result<Connection, MysqlError>) -> string {
    let e: MysqlError = error_of(result)
    return kind_name(&e)
}

fn reserve_port() -> i32 {
    let listener = TcpListener::bind("127.0.0.1", 0).unwrap()
    let addr = listener.local_addr().unwrap()
    return try_as<i32>(addr.port).unwrap()
}

fn synthetic(code: i32) -> MysqlError {
    return MysqlError { code: code, message: String.from("m"), sqlstate: String.from("HY000"), client: false }
}

fn closed() -> Connection {
    return Connection { handle: mysql::null_ptr() }
}

fn test_versions(failures: &mut i64) {
    check(failures, mysql::client_version() > 0, "version de la bibliothèque cliente")
}

fn test_echecs_de_connexion(failures: &mut i64) {
    let port: i32 = reserve_port()
    // port fermé : refus immédiat
    let started = Instant::now()
    let refused: MysqlError = error_of(Connection::open("127.0.0.1", port, "x", "y", "z"))
    check(failures, refused.code() == 2002 || refused.code() == 2003, "port fermé : erreur 2002/2003")
    check(failures, kind_name(&refused) == "disconnected", "port fermé : kind() = Disconnected")
    check(failures, mem.str_len(refused.message()) > 0 && refused.sqlstate() == "HY000", "message et SQLSTATE présents")
    check(failures, started.elapsed_ms() < 3000, "port fermé : échec immédiat")
    // hôte introuvable
    let mut config = Config::new()
    config.host = String.from("nova-hote-inexistant.invalid")
    config.connect_timeout = 3
    let started2 = Instant::now()
    check(failures, open_kind(Connection::open_config(&config)) == "disconnected", "hôte introuvable : Disconnected")
    check(failures, started2.elapsed_ms() < 8000, "hôte introuvable : borné par connect_timeout")
    // socket Unix absent
    let mut local = Config::new()
    local.host = String.from("")
    local.socket = String.from("/nova_inexistant_xyz/mysql.sock")
    check(failures, open_kind(Connection::open_config(&local)) == "disconnected", "socket Unix absent : Disconnected")
    // octet NUL dans un argument : refusé, pas tronqué
    let mut sb = StringBuilder::new()
    sb.push_str("a")
    sb.push_byte(0)
    sb.push_str("b")
    let with_nul: string = sb.to_string()
    check(failures, open_kind(Connection::open(&with_nul, port, "x", "y", "z")) == "misuse", "NUL dans l'hôte : Misuse")
    check(failures, open_kind(Connection::open("127.0.0.1", port, &with_nul, "y", "z")) == "misuse", "NUL dans l'utilisateur : Misuse")
    check(failures, open_kind(Connection::open("127.0.0.1", port, "x", &with_nul, "z")) == "misuse", "NUL dans le mot de passe : Misuse")
    check(failures, open_kind(Connection::open("127.0.0.1", port, "x", "y", &with_nul)) == "misuse", "NUL dans la base : Misuse")
    // une connexion en échec ne fuit rien : 100 tentatives
    let mut i: i64 = 0
    let mut refused_count: i64 = 0
    while i < 100 {
        let e: MysqlError = error_of(Connection::open("127.0.0.1", port, "x", "y", ""))
        if e.code() == 2002 || e.code() == 2003 { refused_count += 1 }
        i += 1
    }
    check(failures, refused_count == 100, "100 échecs de suite")
}

fn test_connexion_fermee(failures: &mut i64) {
    let mut db = closed()
    let params = Params::new()
    check(failures, !db.is_open() && !db.in_transaction(), "is_open / in_transaction d'une connexion fermée")
    check(failures, db.server_version() == 0 && db.affected() == 0 && db.insert_id() == 0, "accesseurs d'une connexion fermée")
    match db.execute("SELECT 1") {
        Ok(_) => check(failures, false, "execute sur connexion fermée"),
        Err(e) => { check(failures, kind_name(&e) == "misuse" && e.code() == -1, "execute : Misuse") },
    }
    check(failures, db.query("SELECT 1", &params).is_err(), "query sur connexion fermée")
    check(failures, db.execute_params("SELECT 1", &params).is_err(), "execute_params sur connexion fermée")
    check(failures, db.ping().is_err() && db.begin().is_err() && db.commit().is_err() && db.rollback().is_err(), "ping, begin, commit, rollback")
    check(failures, db.escape_literal("x").is_err(), "escape_literal sur connexion fermée")
    db.abort()
    db.close()
    db.close()
    check(failures, !db.is_open(), "close() répété sans effet")
}

fn test_echappement(failures: &mut i64) {
    let db = closed()
    check(failures, db.escape_identifier("a`b").unwrap() == "`a``b`", "identifiant : accent grave doublé")
    check(failures, db.escape_identifier("").unwrap() == "``", "identifiant vide")
    check(failures, db.escape_identifier("select").unwrap() == "`select`", "mot réservé")
    check(failures, db.escape_identifier("é日本 🙂").unwrap() == "`é日本 🙂`", "unicode conservé")
    check(failures, db.escape_identifier("t`; DROP TABLE u; --").unwrap() == "`t``; DROP TABLE u; --`", "tentative d'injection neutralisée")
    let mut sb = StringBuilder::new()
    sb.push_str("a")
    sb.push_byte(0)
    let with_nul: string = sb.to_string()
    check(failures, db.escape_identifier(&with_nul).is_err(), "NUL refusé dans un identifiant")
}

fn test_classement_des_erreurs(failures: &mut i64) {
    let cases: Vec<i32> = vec_of_codes()
    let names: Vec<string> = vec_of_names()
    let mut i: usize = 0
    let mut good: i64 = 0
    while i < cases.len() {
        let e: MysqlError = synthetic(*cases.get(i))
        if kind_name(&e) == *names.get(i) { good += 1 }
        i += 1
    }
    check(failures, good == try_as<i64>(cases.len()).unwrap(), "classement des numéros d'erreur")
    let client = MysqlError { code: 1062, message: String.from("m"), sqlstate: String.from("23000"), client: true }
    check(failures, kind_name(&client) == "misuse", "une erreur client est toujours Misuse")
}

fn vec_of_codes() -> Vec<i32> {
    let mut v: Vec<i32> = Vec::new()
    v.push(2002)
    v.push(2003)
    v.push(2006)
    v.push(2013)
    v.push(2005)
    v.push(1045)
    v.push(1044)
    v.push(1064)
    v.push(1146)
    v.push(1054)
    v.push(1049)
    v.push(1062)
    v.push(1451)
    v.push(1452)
    v.push(1048)
    v.push(1364)
    v.push(3819)
    v.push(1213)
    v.push(1205)
    v.push(1105)
    v.push(0)
    return v
}

fn vec_of_names() -> Vec<string> {
    let mut v: Vec<string> = Vec::new()
    v.push(String.from("disconnected"))
    v.push(String.from("disconnected"))
    v.push(String.from("disconnected"))
    v.push(String.from("disconnected"))
    v.push(String.from("disconnected"))
    v.push(String.from("auth"))
    v.push(String.from("auth"))
    v.push(String.from("syntax"))
    v.push(String.from("undefined"))
    v.push(String.from("undefined"))
    v.push(String.from("undefined"))
    v.push(String.from("unique"))
    v.push(String.from("foreign_key"))
    v.push(String.from("foreign_key"))
    v.push(String.from("not_null"))
    v.push(String.from("not_null"))
    v.push(String.from("check"))
    v.push(String.from("conflict"))
    v.push(String.from("conflict"))
    v.push(String.from("unknown"))
    v.push(String.from("unknown"))
    return v
}

fn test_params(failures: &mut i64) {
    let mut p = Params::new()
    check(failures, p.len() == 0, "Params vide")
    p.text("a")
    p.int(1)
    p.float(1.5)
    p.boolean(true)
    p.null()
    let mut blob: Vec<u8> = Vec::new()
    blob.push(0)
    blob.push(255)
    p.bytes(&blob)
    check(failures, p.len() == 6, "6 valeurs ajoutées")
    // grosses listes : pas de limite côté NOVA, pas de fuite
    let mut big = Params::new()
    let mut i: i64 = 0
    while i < 100000 {
        big.int(i)
        i += 1
    }
    check(failures, big.len() == 100000, "100000 valeurs")
    let mut long_text: string = String.from("é日本語 🙂\n")
    let mut k: i64 = 0
    while k < 16 {
        let mut sb = StringBuilder::from(&long_text)
        sb.push_str(&long_text)
        long_text = sb.to_string()
        k += 1
    }
    let mut text_params = Params::new()
    text_params.text(&long_text)
    check(failures, text_params.len() == 1, "un texte de plus d'un Mo")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_versions(&mut failures)
    test_echecs_de_connexion(&mut failures)
    test_connexion_fermee(&mut failures)
    test_echappement(&mut failures)
    test_classement_des_erreurs(&mut failures)
    test_params(&mut failures)
    return finish(failures)
}
"####;

const MYSQL_B: &str = r####"
// Tests de std::mysql (2/2) : requêtes préparées contre un serveur. Variables
// NOVA_MYSQL_HOST, NOVA_MYSQL_PORT, NOVA_MYSQL_USER, NOVA_MYSQL_PASSWORD,
// NOVA_MYSQL_DB (facultative) ; NOVA_MYSQL_FAKE=1 quand le serveur est le faux
// serveur de fake_mysql.py (qui ne sait pas tout faire). Sans NOVA_MYSQL_PORT le
// programme se termine en affichant « ignoré ».
use std::collections::vec::Vec;
use std::env;
use std::io::Done;
use std::mysql;
use std::mysql::Config;
use std::mysql::Connection;
use std::mysql::MysqlError;
use std::mysql::MysqlErrorKind;
use std::mysql::Params;
use std::mysql::Rows;
use std::text;
use std::text::StringBuilder;
use std::threading;
use std::threading::Thread;
use std::time::Instant;

fn cat3(a: &str, b: &str, c: &str) -> string {
    let mut out = StringBuilder::from(a)
    out.push_str(b)
    out.push_str(c)
    return out.to_string()
}

fn cat(a: &str, b: &str) -> string {
    let mut out = StringBuilder::from(a)
    out.push_str(b)
    return out.to_string()
}

fn env_or_empty(name: &str) -> string {
    match env::var(name) {
        Some(v) => { return v }
        None => { return String.from("") }
    }
}

fn port_number() -> i32 {
    let port: string = env_or_empty("NOVA_MYSQL_PORT")
    match text::parse_i64(&port) {
        Some(n) => { return try_as<i32>(n).unwrap() }
        None => { return 3306 }
    }
}

fn is_fake() -> bool {
    let flag: string = env_or_empty("NOVA_MYSQL_FAKE")
    return flag == "1"
}

fn base_config(password: &str) -> Config {
    let mut config = Config::new()
    config.host = env_or_empty("NOVA_MYSQL_HOST")
    config.port = port_number()
    config.user = env_or_empty("NOVA_MYSQL_USER")
    config.password = String.from(password)
    config.database = env_or_empty("NOVA_MYSQL_DB")
    return config
}

fn connect() -> Result<Connection, MysqlError> {
    let password: string = env_or_empty("NOVA_MYSQL_PASSWORD")
    let config = base_config(&password)
    return Connection::open_config(&config)
}

fn kind_name(e: &MysqlError) -> string {
    match e.kind() {
        MysqlErrorKind::Disconnected => { return String.from("disconnected") }
        MysqlErrorKind::Misuse => { return String.from("misuse") }
        MysqlErrorKind::Auth => { return String.from("auth") }
        MysqlErrorKind::Syntax => { return String.from("syntax") }
        MysqlErrorKind::UndefinedObject => { return String.from("undefined") }
        MysqlErrorKind::UniqueViolation => { return String.from("unique") }
        MysqlErrorKind::ForeignKeyViolation => { return String.from("foreign_key") }
        MysqlErrorKind::NotNullViolation => { return String.from("not_null") }
        MysqlErrorKind::CheckViolation => { return String.from("check") }
        MysqlErrorKind::Conflict => { return String.from("conflict") }
        MysqlErrorKind::Unknown => { return String.from("unknown") }
    }
}

fn kind_of_exec(result: Result<Done, MysqlError>) -> string {
    match result {
        Ok(_) => { return String.from("ok") }
        Err(e) => { return kind_name(&e) }
    }
}

fn kind_of_query(result: Result<Rows, MysqlError>) -> string {
    match result {
        Ok(_) => { return String.from("ok") }
        Err(e) => { return kind_name(&e) }
    }
}

fn kind_of_params(result: Result<i64, MysqlError>) -> string {
    match result {
        Ok(_) => { return String.from("ok") }
        Err(e) => { return kind_name(&e) }
    }
}

fn scalar(db: &mut Connection, sql: &str) -> Result<i64, MysqlError> {
    let p = Params::new()
    let rows = db.query(sql, &p)?
    match rows.get_i64(0, 0) {
        Some(n) => { return Ok(n) }
        None => { return Ok(-1) }
    }
}

fn pattern(i: usize) -> u8 {
    return try_as<u8>((i * 31 + i / 256) % 256).unwrap()
}

fn test_valeurs(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    check(failures, db.is_open() && db.server_version() > 0, "connexion ouverte")
    check(failures, db.ping().is_ok(), "ping")
    db.execute("CREATE TEMPORARY TABLE t(id INT PRIMARY KEY AUTO_INCREMENT, n BIGINT, x DOUBLE, s TEXT, z TEXT, e TEXT, b BLOB)")?
    let mut blob: Vec<u8> = Vec::new()
    blob.push(0)
    blob.push(255)
    blob.push(16)
    let mut p = Params::new()
    p.int(-9223372036854775807)
    p.float(2.5)
    p.text("é'); DROP TABLE t; --")
    p.null()
    p.text("")
    p.bytes(&blob)
    check(failures, p.len() == 6, "6 paramètres")
    let inserted = db.execute_params("INSERT INTO t(n, x, s, z, e, b) VALUES(?, ?, ?, ?, ?, ?)", &p)?
    check(failures, inserted == 1, "une ligne insérée (affected)")
    let q = Params::new()
    let rows = db.query("SELECT id, n, x, s, z, e, b FROM t", &q)?
    check(failures, rows.row_count() == 1 && rows.column_count() == 7, "1 ligne, 7 colonnes")
    check(failures, rows.get_i64(0, 0).unwrap() == 1, "AUTO_INCREMENT")
    check(failures, rows.get_i64(0, 1).unwrap() == -9223372036854775807, "bigint")
    check(failures, rows.get_f64(0, 2).unwrap() == 2.5, "double")
    check(failures, rows.get_string(0, 3).unwrap() == "é'); DROP TABLE t; --", "texte stocké tel quel (pas d'injection)")
    check(failures, rows.is_null(0, 4) && rows.get_string(0, 4).is_none(), "NULL")
    check(failures, !rows.is_null(0, 5) && rows.get_string(0, 5).unwrap() == "", "texte vide différent de NULL")
    let back: Vec<u8> = rows.get_bytes(0, 6).unwrap()
    check(failures, back.len() == 3 && *back.get(0) == 0 && *back.get(1) == 255 && *back.get(2) == 16, "blob avec octet nul")
    check(failures, rows.column_name(1) == "n" && rows.column_name(3) == "s" && rows.column_name(99) == "", "noms de colonnes")
    check(failures, rows.column_index("b") == 6 && rows.column_index("absente") == -1, "column_index")
    check(failures, rows.column_type_code(0) >= 0 && rows.column_type_code(99) == -1, "column_type_code")
    check(failures, rows.get_string(1, 0).is_none() && rows.get_string(0, 7).is_none() && rows.is_null(5, 5), "hors bornes")
    check(failures, rows.get_i64(0, 3).is_none() && rows.get_bool(0, 3).is_none(), "conversions impossibles : None")
    // insert_id et affected
    let mut more = Params::new()
    more.int(5)
    more.float(0.5)
    more.text("deux")
    more.null()
    more.text("")
    more.null()
    let ins2 = db.query("INSERT INTO t(n, x, s, z, e, b) VALUES(?, ?, ?, ?, ?, ?)", &more)?
    check(failures, ins2.affected() == 1 && ins2.insert_id() == 2, "insert_id d'un INSERT")
    check(failures, ins2.row_count() == 0 && ins2.column_count() == 0, "INSERT : aucun résultat")
    let upd = Params::new()
    check(failures, db.execute_params("UPDATE t SET n = n + 1", &upd)? == 2, "UPDATE de 2 lignes")
    check(failures, db.execute_params("DELETE FROM t WHERE id > 100", &upd)? == 0, "DELETE sans ligne : 0")
    return Ok(0)
}

fn test_bornes_de_tampon(failures: &mut i64) -> Result<i32, MysqlError> {
    // le client lit d'abord 256 octets par colonne puis relit les colonnes plus longues
    let mut db = connect()?
    db.execute("CREATE TEMPORARY TABLE w(id INT PRIMARY KEY AUTO_INCREMENT, s LONGTEXT, b LONGBLOB)")?
    let sizes: Vec<usize> = sizes_to_try()
    let mut i: usize = 0
    let mut all_good: i64 = 0
    while i < sizes.len() {
        let size: usize = *sizes.get(i)
        let mut sb = StringBuilder::with_capacity(size)
        let mut blob: Vec<u8> = Vec::with_capacity(size)
        let mut k: usize = 0
        while k < size {
            sb.push_byte(97 + try_as<u8>(k % 26).unwrap())
            blob.push(pattern(k))
            k += 1
        }
        let text_value: string = sb.to_string()
        let mut p = Params::new()
        p.text(&text_value)
        p.bytes(&blob)
        db.execute_params("INSERT INTO w(s, b) VALUES(?, ?)", &p)?
        let mut id = Params::new()
        id.int(try_as<i64>(i + 1).unwrap())
        let rows = db.query("SELECT s, b FROM w WHERE id = ?", &id)?
        let got_text: string = rows.get_string(0, 0).unwrap()
        let got_blob: Vec<u8> = rows.get_bytes(0, 1).unwrap()
        let mut same = got_text == text_value && got_blob.len() == size
        let mut j: usize = 0
        while same && j < size {
            if *got_blob.get(j) != pattern(j) { same = false }
            j += 1
        }
        if same { all_good += 1 }
        i += 1
    }
    check(failures, all_good == try_as<i64>(sizes.len()).unwrap(), "textes et blobs de 0, 1, 255, 256, 257, 1000 octets et 3 Mo")
    return Ok(0)
}

fn sizes_to_try() -> Vec<usize> {
    let mut v: Vec<usize> = Vec::new()
    v.push(0)
    v.push(1)
    v.push(255)
    v.push(256)
    v.push(257)
    v.push(1000)
    v.push(3000000)
    return v
}

fn test_nombres(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    let mut p = Params::new()
    let big: i64 = 9223372036854775807
    p.int(big)
    p.int(-big - 1)
    p.float(0.1 + 0.2)
    p.float(1e300)
    p.float(-0.0)
    p.boolean(true)
    p.boolean(false)
    let rows = db.query("SELECT ?, ?, ?, ?, ?, ?, ?", &p)?
    check(failures, rows.get_i64(0, 0).unwrap() == big, "i64::MAX")
    check(failures, rows.get_i64(0, 1).unwrap() == -big - 1, "i64::MIN")
    check(failures, rows.get_f64(0, 2).unwrap() == 0.1 + 0.2, "0.1 + 0.2 exact")
    check(failures, rows.get_f64(0, 3).unwrap() == 1e300, "1e300")
    check(failures, rows.get_f64(0, 4).unwrap() == 0.0, "-0.0")
    check(failures, rows.get_bool(0, 5).unwrap() && !rows.get_bool(0, 6).unwrap(), "booléens")
    // NaN et l'infini ne sont pas représentables : refusés avant l'envoi
    let zero: f64 = 0.0
    let mut nan = Params::new()
    nan.float(zero / zero)
    check(failures, kind_of_query(db.query("SELECT ?", &nan)) == "misuse", "NaN refusé (Misuse)")
    let mut inf = Params::new()
    inf.float(1.0 / zero)
    check(failures, kind_of_query(db.query("SELECT ?", &inf)) == "misuse", "infini refusé (Misuse)")
    check(failures, scalar(&mut db, "SELECT 1")? == 1, "connexion utilisable après")
    // un résultat vide a ses colonnes
    let none = Params::new()
    let empty = db.query("SELECT 1 AS un, 'x' AS deux FROM DUAL WHERE 1 = 0", &none)?
    check(failures, empty.row_count() == 0 && empty.column_count() == 2 && empty.column_name(1) == "deux", "résultat vide : colonnes présentes")
    // décimal exact lu en texte
    let dec = db.query("SELECT 1.5, 'x', NULL", &none)?
    check(failures, dec.get_f64(0, 0).unwrap() == 1.5 && dec.get_string(0, 1).unwrap() == "x" && dec.is_null(0, 2), "littéraux")
    return Ok(0)
}

// FLOAT (4 octets) et DOUBLE se lisent en leur plus court texte exact.
fn test_flottants(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    db.execute("CREATE TEMPORARY TABLE f(id INT PRIMARY KEY AUTO_INCREMENT, v_f32 FLOAT, w DOUBLE)")?
    let mut p = Params::new()
    p.float(0.1)
    p.float(0.1)
    db.execute_params("INSERT INTO f(v_f32, w) VALUES(?, ?)", &p)?
    let mut q = Params::new()
    q.float(1e-10)
    q.float(1.7976931348623157e308)
    db.execute_params("INSERT INTO f(v_f32, w) VALUES(?, ?)", &q)?
    let mut r = Params::new()
    r.float(16777216.0)
    r.float(0.30000000000000004)
    db.execute_params("INSERT INTO f(v_f32, w) VALUES(?, ?)", &r)?
    let none = Params::new()
    let rows = db.query("SELECT v_f32, w FROM f ORDER BY id", &none)?
    check(failures, rows.get_string(0, 0).unwrap() == "0.1" && rows.get_f64(0, 0).unwrap() == 0.1, "FLOAT 0.1 : texte et valeur")
    check(failures, rows.get_string(0, 1).unwrap() == "0.1" && rows.get_f64(0, 1).unwrap() == 0.1, "DOUBLE 0.1 : texte et valeur")
    check(failures, rows.get_string(1, 0).unwrap() == "1e-10", "FLOAT 1e-10 : écriture la plus courte")
    check(failures, rows.get_f64(1, 1).unwrap() == 1.7976931348623157e308, "DOUBLE maximal exact")
    check(failures, rows.get_f64(2, 0).unwrap() == 16777216.0, "FLOAT 2^24")
    check(failures, rows.get_f64(2, 1).unwrap() == 0.30000000000000004, "DOUBLE 0.1 + 0.2 exact")
    return Ok(0)
}

fn test_null_et_injection(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    db.execute("CREATE TEMPORARY TABLE users(id INT PRIMARY KEY AUTO_INCREMENT, name VARCHAR(100), age INT)")?
    db.execute("INSERT INTO users(name, age) VALUES('Awa', 30), ('Ali', NULL)")?
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 2, "2 lignes")
    check(failures, scalar(&mut db, "SELECT count(age) FROM users")? == 1, "count(col) ignore NULL")
    let mut find = Params::new()
    find.text("x'; DROP TABLE users; --")
    check(failures, db.query("SELECT count(*) FROM users WHERE name = ?", &find)?.get_i64(0, 0).unwrap() == 0, "injection : aucune ligne")
    let mut or = Params::new()
    or.text("' OR '1'='1")
    check(failures, db.query("SELECT count(*) FROM users WHERE name = ?", &or)?.get_i64(0, 0).unwrap() == 0, "injection OR 1=1 : aucune ligne")
    let mut robert = Params::new()
    robert.text("Robert'); DROP TABLE users;--")
    robert.null()
    db.execute_params("INSERT INTO users(name, age) VALUES(?, ?)", &robert)?
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "la table users existe encore")
    let mut get = Params::new()
    get.int(3)
    let r = db.query("SELECT name, age FROM users WHERE id = ?", &get)?
    check(failures, r.get_string(0, 0).unwrap() == "Robert'); DROP TABLE users;--" && r.is_null(0, 1), "valeur hostile stockée telle quelle, NULL relu")
    // un `?` dans un littéral n'est pas un paramètre
    let none = Params::new()
    let literal = db.query("SELECT '?' AS q", &none)?
    check(failures, literal.get_string(0, 0).unwrap() == "?", "« ? » dans un littéral")
    // plusieurs instructions : refusé, rien n'est exécuté
    check(failures, db.execute("SELECT 1; DROP TABLE users").is_err(), "execute refuse deux instructions")
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "toujours là")
    check(failures, db.query("SELECT 1; DROP TABLE users", &none).is_err(), "query refuse deux instructions")
    check(failures, scalar(&mut db, "SELECT count(*) FROM users")? == 3, "toujours là (2)")
    // échappement de secours
    check(failures, db.escape_literal("it's")? == "'it\\'s'", "escape_literal : apostrophe")
    check(failures, db.escape_literal("a\\b")? == "'a\\\\b'", "escape_literal : antislash")
    check(failures, db.escape_literal("")? == "''", "escape_literal : vide")
    let hostile: &str = "'; SELECT 1; --"
    let literal_sql: string = db.escape_literal(hostile)?
    let sql: string = cat("SELECT ", &literal_sql)
    check(failures, db.query(&sql, &none)?.get_string(0, 0).unwrap() == hostile, "valeur échappée relue à l'identique")
    let mut sb = StringBuilder::new()
    sb.push_str("a")
    sb.push_byte(0)
    sb.push_str("b")
    let with_nul: string = sb.to_string()
    check(failures, db.escape_literal(&with_nul)? == "'a\\0b'", "NUL échappé en \\0")
    // un texte avec NUL passe par un paramètre, octet pour octet
    let mut nul_param = Params::new()
    nul_param.text(&with_nul)
    check(failures, db.query("SELECT ?", &nul_param)?.get_string(0, 0).unwrap() == with_nul, "NUL dans un paramètre conservé")
    return Ok(0)
}

fn test_erreurs(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    let none = Params::new()
    check(failures, kind_of_exec(db.execute("SELEC 1")) == "syntax", "erreur de syntaxe : Syntax")
    match db.execute("SELEC 1") {
        Ok(_) => check(failures, false, "message de syntaxe"),
        Err(e) => {
            check(failures, e.code() == 1064 && e.sqlstate() == "42000" && mem.str_len(e.message()) > 0, "1064 / 42000 / message")
        },
    }
    check(failures, kind_of_query(db.query("SELEC 1", &none)) == "syntax", "syntaxe à la préparation")
    check(failures, kind_of_query(db.query("SELECT * FROM table_absente_xyz", &none)) == "undefined", "table inconnue : UndefinedObject")
    check(failures, kind_of_exec(db.execute("SELECT * FROM table_absente_xyz")) == "undefined", "table inconnue (protocole texte)")
    db.execute("CREATE TEMPORARY TABLE p(id INT PRIMARY KEY, name VARCHAR(50) NOT NULL, UNIQUE(name))")?
    db.execute("INSERT INTO p VALUES(1, 'a')")?
    let mut dup = Params::new()
    dup.int(1)
    dup.text("b")
    check(failures, kind_of_params(db.execute_params("INSERT INTO p VALUES(?, ?)", &dup)) == "unique", "clé primaire en double : UniqueViolation")
    let mut dup2 = Params::new()
    dup2.int(2)
    dup2.text("a")
    match db.execute_params("INSERT INTO p VALUES(?, ?)", &dup2) {
        Ok(_) => check(failures, false, "doublon d'une clé unique"),
        Err(e) => { check(failures, e.code() == 1062 && e.sqlstate() == "23000", "1062 / 23000") },
    }
    let mut null_name = Params::new()
    null_name.int(3)
    null_name.null()
    check(failures, kind_of_params(db.execute_params("INSERT INTO p VALUES(?, ?)", &null_name)) == "not_null", "NOT NULL : NotNullViolation")
    // mauvais nombre de paramètres : erreur du client, rien n'est envoyé
    let mut too_few = Params::new()
    too_few.int(1)
    match db.query("INSERT INTO p VALUES(?, ?)", &too_few) {
        Ok(_) => check(failures, false, "paramètre manquant"),
        Err(e) => { check(failures, kind_name(&e) == "misuse" && e.code() == -1 && text::contains(e.message(), "2"), "paramètre manquant : Misuse, le message donne le nombre attendu") },
    }
    let mut too_many = Params::new()
    too_many.int(1)
    check(failures, kind_of_query(db.query("SELECT 1", &too_many)) == "misuse", "paramètre en trop : Misuse")
    check(failures, scalar(&mut db, "SELECT count(*) FROM p")? == 1, "connexion utilisable après les erreurs")
    check(failures, db.is_open() && db.ping().is_ok(), "toujours ouverte")
    return Ok(0)
}

fn add_name(db: &mut Connection, name: &string) -> Result<Done, MysqlError> {
    let mut p = Params::new()
    p.text(name)
    db.execute_params("INSERT INTO u(name) VALUES(?)", &p)?
    return Ok(Done { })
}

fn add_twice(db: &mut Connection, name: &string) -> Result<Done, MysqlError> {
    add_name(db, name)?
    add_name(db, name)?
    return Ok(Done { })
}

fn test_transactions(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    db.execute("CREATE TEMPORARY TABLE u(name VARCHAR(50) UNIQUE)")?
    check(failures, !db.in_transaction(), "hors transaction")
    let awa = String.from("Awa")
    db.transaction(&awa, add_name)?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "transaction validée")
    let ali = String.from("Ali")
    check(failures, kind_of_exec(db.transaction(&ali, add_twice)) == "unique", "erreur remontée par la transaction")
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "transaction annulée en entier")
    check(failures, !db.in_transaction(), "aucune transaction restée ouverte")
    db.begin()?
    check(failures, db.in_transaction(), "dans une transaction")
    db.execute("INSERT INTO u VALUES('Bob')")?
    check(failures, db.affected() == 1, "affected() après execute")
    db.rollback()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 1, "rollback explicite")
    db.begin()?
    db.execute("INSERT INTO u VALUES('Bob')")?
    db.commit()?
    check(failures, scalar(&mut db, "SELECT count(*) FROM u")? == 2, "commit explicite")
    check(failures, !db.in_transaction(), "plus de transaction après commit")
    return Ok(0)
}

fn test_connexion_et_session(failures: &mut i64) -> Result<i32, MysqlError> {
    // mauvais mot de passe
    let bad = base_config("mot de passe faux 123")
    match Connection::open_config(&bad) {
        Ok(_) => check(failures, false, "mauvais mot de passe : erreur"),
        Err(e) => {
            check(failures, kind_name(&e) == "auth" && e.code() == 1045, "mauvais mot de passe : Auth (1045)")
            check(failures, !text::contains(e.message(), "faux 123"), "le mot de passe n'apparaît pas dans l'erreur")
        },
    }
    // délai de lecture : SELECT SLEEP dépasse read_timeout → connexion perdue
    let password: string = env_or_empty("NOVA_MYSQL_PASSWORD")
    let mut slow = base_config(&password)
    slow.read_timeout = 1
    let mut db = Connection::open_config(&slow)?
    let started = Instant::now()
    let none = Params::new()
    match db.query("SELECT SLEEP(4)", &none) {
        Ok(_) => check(failures, false, "read_timeout : erreur attendue"),
        Err(e) => { check(failures, kind_name(&e) == "disconnected", "read_timeout : Disconnected (2013)") },
    }
    check(failures, started.elapsed_ms() < 3500, "requête interrompue par le délai de lecture")
    check(failures, db.ping().is_err(), "la connexion est perdue ensuite")
    if is_fake() {
        // session coupée par le serveur (le vrai serveur n'a pas KILL_ME)
        let mut victim = connect()?
        check(failures, victim.execute("KILL_ME").is_err(), "serveur qui coupe la connexion : erreur")
        check(failures, victim.query("SELECT 1", &none).is_err(), "puis toujours une erreur")
    } else {
        let mut unknown = base_config(&password)
        unknown.database = String.from("base_inexistante_xyz")
        match Connection::open_config(&unknown) {
            Ok(_) => check(failures, false, "base inconnue : erreur"),
            Err(e) => { check(failures, e.code() == 1049 || e.code() == 1044, "base inconnue : 1049 / 1044") },
        }
    }
    // Connection::open avec les arguments classiques
    let host: string = env_or_empty("NOVA_MYSQL_HOST")
    let user: string = env_or_empty("NOVA_MYSQL_USER")
    let db_name: string = env_or_empty("NOVA_MYSQL_DB")
    let mut direct = Connection::open(&host, port_number(), &user, &password, &db_name)?
    check(failures, scalar(&mut direct, "SELECT 7")? == 7, "Connection::open")
    return Ok(0)
}

fn bulk_insert(db: &mut Connection, count: &i64) -> Result<Done, MysqlError> {
    let mut i: i64 = 0
    while i < *count {
        let mut p = Params::new()
        p.int(i)
        p.text("ligne")
        p.float(0.5)
        db.execute_params("INSERT INTO big(n, label, score) VALUES(?, ?, ?)", &p)?
        i += 1
    }
    return Ok(Done { })
}

fn test_volume(failures: &mut i64) -> Result<i32, MysqlError> {
    let mut db = connect()?
    db.execute("CREATE TEMPORARY TABLE big(id INT PRIMARY KEY AUTO_INCREMENT, n BIGINT, label VARCHAR(20), score DOUBLE)")?
    let count: i64 = 5000
    let started = Instant::now()
    db.transaction(&count, bulk_insert)?
    print("mysql :", count, "INSERT paramétrés en", started.elapsed_ms(), "ms")
    check(failures, scalar(&mut db, "SELECT count(*) FROM big")? == 5000, "5000 lignes comptées")
    check(failures, scalar(&mut db, "SELECT sum(n) FROM big")? == 12497500, "somme des n")
    let none = Params::new()
    let rows = db.query("SELECT id, n, label, score FROM big ORDER BY id", &none)?
    check(failures, rows.row_count() == 5000 && rows.column_count() == 4, "5000 lignes reçues")
    let mut r: i64 = 0
    let mut sum: i64 = 0
    let mut half: f64 = 0.0
    let mut bad: i64 = 0
    while r < rows.row_count() {
        sum += rows.get_i64(r, 1).unwrap()
        half += rows.get_f64(r, 3).unwrap()
        if rows.get_string(r, 2).unwrap() != "ligne" { bad += 1 }
        r += 1
    }
    check(failures, sum == 12497500 && half == 2500.0 && bad == 0, "relecture des 5000 lignes")
    // 200 connexions ouvertes puis fermées
    let mut i: i64 = 0
    let mut good: i64 = 0
    while i < 200 {
        let mut c = connect()?
        if scalar(&mut c, "SELECT 1")? == 1 { good += 1 }
        i += 1
    }
    check(failures, good == 200, "200 connexions ouvertes puis fermées")
    // un Rows survit à la fermeture de sa connexion
    let survivor = db.query("SELECT 11, 'x'", &none)?
    db.close()
    check(failures, survivor.get_i64(0, 0).unwrap() == 11 && survivor.get_string(0, 1).unwrap() == "x", "Rows lisible après close()")
    check(failures, !db.is_open() && db.execute("SELECT 1").is_err(), "connexion fermée")
    return Ok(0)
}

struct Job {
    table: string,
    start: i64,
    count: i64,
}

fn write_rows(job: &Job) -> Result<i64, MysqlError> {
    let mut db = connect()?
    let mut done: i64 = 0
    let mut batch: i64 = 0
    let sql: string = cat3("INSERT INTO ", &job.table, "(n) VALUES(?)")
    while batch < job.count / 50 {
        db.begin()?
        let mut i: i64 = 0
        while i < 50 {
            let mut p = Params::new()
            p.int(job.start + batch * 50 + i)
            db.execute_params(&sql, &p)?
            i += 1
        }
        db.commit()?
        done += 50
        batch += 1
    }
    return Ok(done)
}

fn cat_to(a: &str, b: &str) -> string {
    return cat(a, b)
}

fn writer(job: Job) -> i64 {
    match write_rows(&job) {
        Ok(n) => { return n }
        Err(e) => {
            print("thread en échec :", e.code(), e.message())
            return -1
        }
    }
}

fn test_threads(failures: &mut i64) -> Result<i32, MysqlError> {
    let stamp: string = text::from_i64(crate_nanos())
    let table: string = cat("nova_thr_", &stamp)
    let mut db = connect()?
    let create: string = cat3("CREATE TABLE ", &table, "(id INT PRIMARY KEY AUTO_INCREMENT, n BIGINT)")
    db.execute(&create)?
    let entry: fn(Job) -> i64 = writer
    let t1: Thread<i64> = threading::spawn(entry, Job { table: String.from(&table), start: 0, count: 500 })
    let t2: Thread<i64> = threading::spawn(entry, Job { table: String.from(&table), start: 1000, count: 500 })
    let t3: Thread<i64> = threading::spawn(entry, Job { table: String.from(&table), start: 2000, count: 500 })
    let t4: Thread<i64> = threading::spawn(entry, Job { table: String.from(&table), start: 3000, count: 500 })
    let r1: i64 = t1.join()
    let r2: i64 = t2.join()
    let r3: i64 = t3.join()
    let r4: i64 = t4.join()
    check(failures, r1 == 500 && r2 == 500 && r3 == 500 && r4 == 500, "4 threads écrivent 500 lignes chacun")
    let count: string = cat("SELECT count(DISTINCT n) FROM ", &table)
    check(failures, scalar(&mut db, &count)? == 2000, "2000 lignes distinctes, aucune perdue")
    let drop: string = cat("DROP TABLE ", &table)
    db.execute(&drop)?
    return Ok(0)
}

fn crate_nanos() -> i64 {
    return std::time::unix_nanos()
}

fn run(failures: &mut i64) -> Result<i32, MysqlError> {
    test_valeurs(failures)?
    test_bornes_de_tampon(failures)?
    test_nombres(failures)?
    test_flottants(failures)?
    test_null_et_injection(failures)?
    test_erreurs(failures)?
    test_transactions(failures)?
    test_connexion_et_session(failures)?
    test_volume(failures)?
    test_threads(failures)?
    return Ok(0)
}

fn main() -> i32 {
    match env::var("NOVA_MYSQL_PORT") {
        Some(_) => {}
        None => {
            print("ignoré : NOVA_MYSQL_PORT absent (voir mysql_fake.sh)")
            return 0
        }
    }
    let mut failures: i64 = 0
    match run(&mut failures) {
        Ok(_) => {}
        Err(e) => {
            print("erreur inattendue :", e.code(), e.message(), e.sqlstate())
            return 1
        }
    }
    return finish(failures)
}
"####;

#[test]
fn sqlite_types_valeurs_et_transactions() {
    support::verifier("bdd_sqlite_a", SQLITE_A);
}

#[test]
fn sqlite_gros_volumes_fichiers_et_erreurs() {
    support::verifier("bdd_sqlite_b", SQLITE_B);
}

#[test]
fn mysql_sans_serveur_echecs_de_connexion_et_echappement() {
    support::verifier("bdd_mysql_a", MYSQL_A);
}

#[test]
fn postgres_types_valeurs_et_erreurs() {
    let Some(serveur) = PostgresJetable::demarrer() else {
        eprintln!("ignoré : initdb/pg_ctl absents");
        return;
    };
    support::verifier_avec(
        "bdd_postgres_a",
        POSTGRES_A,
        &serveur.environnement(),
        Duration::from_secs(180),
    );
}

#[test]
fn postgres_transactions_gros_volumes_et_parametres() {
    let Some(serveur) = PostgresJetable::demarrer() else {
        eprintln!("ignoré : initdb/pg_ctl absents");
        return;
    };
    support::verifier_avec(
        "bdd_postgres_b",
        POSTGRES_B,
        &serveur.environnement(),
        Duration::from_secs(180),
    );
}

const MYSQL_TYPES: &str = r####"
// Types propres à MySQL/MariaDB, relus par un vrai serveur (jamais lancé contre
// le faux serveur : DECIMAL, DATETIME(6), JSON, utf8mb4, BIGINT UNSIGNED…).
// Mêmes variables que MYSQL_B ; sans NOVA_MYSQL_PORT, le programme s'ignore.
use std::collections::vec::Vec;
use std::env;
use std::mysql::Connection;
use std::mysql::MysqlError;
use std::mysql::Params;
use std::mysql::Rows;
use std::text;

fn var(name: &str) -> string {
    match env::var(name) {
        Some(v) => { return v },
        None => { return String.from("") },
    }
}

fn cell(r: &Rows, row: i64, col: i64) -> string {
    match r.get_string(row, col) {
        Some(t) => { return t },
        None => { return String.from("<NULL>") },
    }
}

fn run(failures: &mut i64) -> Result<i64, MysqlError> {
    let host: string = var("NOVA_MYSQL_HOST")
    let user: string = var("NOVA_MYSQL_USER")
    let password: string = var("NOVA_MYSQL_PASSWORD")
    let database: string = var("NOVA_MYSQL_DB")
    let port_text: string = var("NOVA_MYSQL_PORT")
    let port: i32 = try_as<i32>(text::parse_i64(&port_text).unwrap()).unwrap()
    let mut db = Connection::open(&host, port, &user, &password, &database)?
    let none = Params::new()
    db.execute("DROP TABLE IF EXISTS nova_types_mysql")?
    db.execute("CREATE TABLE nova_types_mysql(id INT AUTO_INCREMENT PRIMARY KEY, prix DECIMAL(12,4), quand DATETIME(6), jour DATE, moment TIME, doc JSON, nom VARCHAR(200) CHARACTER SET utf8mb4, couleur ENUM('rouge','vert','bleu'), grand BIGINT UNSIGNED, petit TINYINT(1), flottant DOUBLE, binaire VARBINARY(64), annee YEAR)")?
    let mut p = Params::new()
    p.text("1234.5678")
    p.text("2026-12-30 13:45:59.123456")
    p.text("2026-12-30")
    p.text("-838:59:59")
    p.text("{\"a\": [1, 2, {\"b\": null}], \"é\": \"ü\"}")
    p.text("Zoé 😀 日本語 ñ")
    p.text("vert")
    p.text("18446744073709551615")
    p.boolean(true)
    p.float(0.1)
    let mut bytes: Vec<u8> = Vec::new()
    bytes.push(0)
    bytes.push(255)
    bytes.push(10)
    p.bytes(&bytes)
    p.int(2026)
    db.execute_params("INSERT INTO nova_types_mysql(prix, quand, jour, moment, doc, nom, couleur, grand, petit, flottant, binaire, annee) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", &p)?
    let mut q = Params::new()
    q.text("1234.5678")
    let r = db.query("SELECT prix, quand, jour, moment, doc, nom, couleur, grand, petit, flottant, annee, CHAR_LENGTH(nom), LENGTH(binaire), HEX(binaire), prix + 0.0001, flottant FROM nova_types_mysql WHERE prix = ?", &q)?
    check(failures, r.row_count() == 1, "une ligne retrouvée par DECIMAL exact")
    check(failures, cell(&r, 0, 0) == "1234.5678", "DECIMAL(12,4)")
    check(failures, cell(&r, 0, 1) == "2026-12-30 13:45:59.123456", "DATETIME(6) à la microseconde")
    check(failures, cell(&r, 0, 2) == "2026-12-30", "DATE")
    check(failures, cell(&r, 0, 3) == "-838:59:59", "TIME hors d'une journée")
    check(failures, cell(&r, 0, 4) == "{\"a\": [1, 2, {\"b\": null}], \"é\": \"ü\"}", "JSON")
    check(failures, cell(&r, 0, 5) == "Zoé 😀 日本語 ñ", "utf8mb4 (accents, emoji, CJK)")
    check(failures, cell(&r, 0, 6) == "vert", "ENUM")
    check(failures, cell(&r, 0, 7) == "18446744073709551615", "BIGINT UNSIGNED maximal")
    check(failures, r.get_bool(0, 8).unwrap_or(false), "TINYINT(1) vrai")
    check(failures, cell(&r, 0, 9) == "0.1", "DOUBLE 0.1 relu en texte")
    check(failures, r.get_f64(0, 15).unwrap_or(0.0) == 0.1, "DOUBLE 0.1 relu en f64")
    check(failures, r.get_i64(0, 10).unwrap_or(0) == 2026, "YEAR")
    check(failures, r.get_i64(0, 11).unwrap_or(0) == 11, "CHAR_LENGTH compte les caractères, pas les octets")
    check(failures, r.get_i64(0, 12).unwrap_or(0) == 3, "VARBINARY : trois octets, dont 0 et 255")
    check(failures, cell(&r, 0, 13) == "00FF0A", "octets relus à l'identique")
    check(failures, cell(&r, 0, 14) == "1234.5679", "arithmétique DECIMAL exacte")
    let mut n = Params::new()
    n.null()
    n.null()
    db.execute_params("INSERT INTO nova_types_mysql(prix, nom) VALUES(?, ?)", &n)?
    let r2 = db.query("SELECT prix IS NULL, nom IS NULL FROM nova_types_mysql WHERE id = 2", &none)?
    check(failures, cell(&r2, 0, 0) == "1" && cell(&r2, 0, 1) == "1", "NULL relu")
    db.execute("DROP TABLE nova_types_mysql")?
    return Ok(0)
}

fn main() -> i32 {
    match env::var("NOVA_MYSQL_PORT") {
        Some(_) => {},
        None => {
            print("ignoré : NOVA_MYSQL_PORT absent (voir support/mysql_docker.sh)")
            return 0
        },
    }
    let mut failures: i64 = 0
    match run(&mut failures) {
        Ok(_) => {},
        Err(e) => {
            print("erreur inattendue :", e.code(), e.message(), e.sqlstate())
            return 1
        },
    }
    return finish(failures)
}
"####;

#[test]
fn mysql_contre_un_faux_serveur_du_vrai_protocole() {
    let Some(faux) = FauxMysql::demarrer() else {
        eprintln!("ignoré : python3 absent");
        return;
    };
    support::verifier_avec(
        "bdd_mysql_b",
        MYSQL_B,
        &faux.environnement(),
        Duration::from_secs(180),
    );
}

/// Variables d'un vrai serveur MySQL/MariaDB (`NOVA_TEST_MYSQL_*`), traduites
/// en `NOVA_MYSQL_*` pour les programmes. `None` sans `NOVA_TEST_MYSQL_PORT`.
fn serveur_mysql_reel() -> Option<Vec<(String, String)>> {
    let port = std::env::var("NOVA_TEST_MYSQL_PORT").ok()?;
    let lire = |nom: &str, defaut: &str| std::env::var(nom).unwrap_or_else(|_| defaut.to_string());
    Some(vec![
        (
            "NOVA_MYSQL_HOST".to_string(),
            lire("NOVA_TEST_MYSQL_HOST", "127.0.0.1"),
        ),
        ("NOVA_MYSQL_PORT".to_string(), port),
        (
            "NOVA_MYSQL_USER".to_string(),
            lire("NOVA_TEST_MYSQL_USER", "nova"),
        ),
        (
            "NOVA_MYSQL_PASSWORD".to_string(),
            lire("NOVA_TEST_MYSQL_PASSWORD", "nova"),
        ),
        (
            "NOVA_MYSQL_DB".to_string(),
            lire("NOVA_TEST_MYSQL_DB", "app"),
        ),
    ])
}

/// Contre un VRAI MySQL ou MariaDB : le programme de requêtes préparées de
/// `mysql_contre_un_faux_serveur…` (sans `NOVA_MYSQL_FAKE`) puis les types
/// propres à MySQL. Ignoré sans `NOVA_TEST_MYSQL_PORT` ; `support/mysql_docker.sh`
/// lance MySQL 8.4 et MariaDB 11 sous Docker et l'exécute contre chacun.
#[test]
fn mysql_contre_un_vrai_serveur() {
    let Some(environnement) = serveur_mysql_reel() else {
        eprintln!("ignoré : NOVA_TEST_MYSQL_PORT absent (voir support/mysql_docker.sh)");
        return;
    };
    support::verifier_avec(
        "bdd_mysql_reel",
        MYSQL_B,
        &environnement,
        Duration::from_secs(300),
    );
    support::verifier_avec(
        "bdd_mysql_types",
        MYSQL_TYPES,
        &environnement,
        Duration::from_secs(120),
    );
}
