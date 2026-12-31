//! Tests d'exécution de `std::networking` (nova.md §23.17) : TCP (écho
//! servi par un thread, lignes, fin de flux, adresses), UDP, délai de
//! lecture et classement des erreurs réseau dans `IoError`. Tout passe par
//! la boucle locale IPv4 (le conteneur de test peut ne pas avoir d'IPv6).

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COMPTEUR: AtomicUsize = AtomicUsize::new(0);

struct Execution {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Execution {
    fn lignes(&self) -> Vec<String> {
        self.stdout
            .lines()
            .map(|l| l.trim_end().to_string())
            .collect()
    }

    /// Sortie complète (le message de `panic` va sur stdout ou stderr
    /// selon le runtime).
    fn sortie(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }
}

/// Supprime les fichiers temporaires même si le test échoue.
struct Nettoyage(Vec<PathBuf>);

impl Drop for Nettoyage {
    fn drop(&mut self) {
        for chemin in &self.0 {
            let _ = fs::remove_file(chemin);
        }
    }
}

fn compiler_et_executer(source: &str) -> Execution {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
    let base = std::env::temp_dir().join(format!("nova_net_{nonce}_{numero}"));
    let fichier = base.with_extension("nx");
    let binaire = base.clone();
    let _nettoyage = Nettoyage(vec![
        fichier.clone(),
        binaire.clone(),
        base.with_extension("ll"),
    ]);

    fs::write(&fichier, source).expect("écriture de la source de test");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&fichier)
        .arg("-o")
        .arg(&binaire)
        .output()
        .expect("lancement de nova build");
    assert!(
        build.status.success(),
        "la compilation devrait réussir\nstdout: {}\nstderr: {}\nsource:\n{source}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr),
    );

    let run = Command::new(&binaire)
        .output()
        .expect("exécution du binaire de test");
    Execution {
        code: run.status.code(),
        stdout: String::from_utf8_lossy(&run.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
    }
}

fn doit_etre_refuse(source: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let numero = COMPTEUR.fetch_add(1, Ordering::SeqCst);
    let fichier = std::env::temp_dir().join(format!("nova_net_refus_{nonce}_{numero}.nx"));
    let _nettoyage = Nettoyage(vec![fichier.clone()]);
    fs::write(&fichier, source).expect("écriture de la source de test");
    let check = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&fichier)
        .output()
        .expect("lancement de nova check");
    assert!(
        !check.status.success(),
        "le programme devrait être refusé :\n{source}"
    );
    String::from_utf8_lossy(&check.stderr).into_owned()
}

#[test]
fn tcp_udp_delais_et_erreurs_sur_la_boucle_locale() {
    let execution = compiler_et_executer(PROGRAMME);
    assert_eq!(execution.code, Some(0), "{}", execution.sortie());
    assert_eq!(
        execution.lignes(),
        vec![
            "127.0.0.1 true",
            "true",
            // le serveur renvoie chaque ligne (`\r\n` retiré, dernière ligne
            // sans `\n` comprise) puis ferme : `read_to_string` s'arrête là
            "echo:bonjour",
            "echo:le monde",
            "echo:sans fin",
            "",
            "lignes 3",
            "4 ping true",
            "[::1]:8080",
            "lecture délai dépassé",
            "refus connexion refusée",
            "hote hôte introuvable 0",
            "double adresse déjà utilisée",
        ]
    );
}

#[test]
fn un_socket_est_send_mais_pas_une_reference() {
    // un `TcpListener` part dans un thread (le test ci-dessus le fait) ;
    // une référence vers lui non
    let erreurs = doit_etre_refuse(
        r#"
use std::networking::TcpListener;
use std::threading;
use std::threading::Thread;

fn servir(serveur: &TcpListener) -> i64 {
    return 0
}

fn main() -> i32 {
    match TcpListener::bind("127.0.0.1", 0) {
        Ok(serveur) => {
            let t: Thread<i64> = threading::spawn(servir, &serveur)
        }
        Err(e) => {}
    }
    return 0
}
"#,
    );
    assert!(
        erreurs.contains("n'implémente pas l'interface 'std::threading::Send'"),
        "{erreurs}"
    );
}

const PROGRAMME: &str = r#"use std::io::IoError;
use std::networking::TcpListener;
use std::networking::TcpStream;
use std::networking::UdpSocket;
use std::networking::SocketAddr;
use std::threading;
use std::threading::Thread;

fn servir(serveur: TcpListener) -> i64 {
    match serveur.accept() {
        Ok(c) => {
            let mut connexion = c
            let mut lignes: i64 = 0
            let mut fini = false
            while !fini {
                match connexion.read_line() {
                    Ok(Some(ligne)) => {
                        lignes += 1
                        let r = connexion.write("echo:")
                        let s = connexion.write(&ligne)
                        let t = connexion.write("\n")
                    }
                    Ok(None) => { fini = true }
                    Err(e) => { fini = true }
                }
            }
            return lignes
        }
        Err(e) => {
            print("accept", e.message())
            return -1
        }
    }
}

fn principal() -> Result<i32, IoError> {
    let serveur = TcpListener::bind("127.0.0.1", 0)?
    let adresse = serveur.local_addr()?
    let port = adresse.port
    print(adresse.ip, port > 0)
    let fil: Thread<i64> = threading::spawn(servir, serveur)
    let mut client = TcpStream::connect("localhost", port)?
    let pair = client.peer_addr()?
    print(pair.to_string() == adresse.to_string())
    let a = client.write("bonjour\r\nle monde\nsans fin")?
    let b = client.shutdown_write()?
    let reponse = client.read_to_string()?
    print(reponse)
    print("lignes", fil.join())

    // UDP
    let u1 = UdpSocket::bind("127.0.0.1", 0)?
    let u2 = UdpSocket::bind("127.0.0.1", 0)?
    let p2 = u2.local_addr()?.port
    let n = u1.send_to("ping", "127.0.0.1", p2)?
    let d = u2.recv_from(100)?
    let p1 = u1.local_addr()?.port
    print(n, d.data, d.from.port == p1)

    // délai
    let v6 = SocketAddr { ip: String.from("::1"), port: 8080 }
    print(v6.to_string())
    let l2 = TcpListener::bind("127.0.0.1", 0)?
    let a2 = l2.local_addr()?
    let c2 = TcpStream::connect("127.0.0.1", a2.port)?
    let mut acc = l2.accept()?
    let t = acc.set_read_timeout(50)?
    match acc.read(10) {
        Ok(x) => { print("lu ?", x) }
        Err(e) => { print("lecture", e.message()) }
    }
    return Ok(0)
}

fn main() -> i32 {
    match principal() {
        Ok(c) => {}
        Err(e) => { print("erreur", e.message(), e.code()) }
    }
    // refus et hôte introuvable
    let mut port: u16 = 0
    match TcpListener::bind("127.0.0.1", 0) {
        Ok(l) => {
            match l.local_addr() {
                Ok(a) => { port = a.port }
                Err(e) => {}
            }
        }
        Err(e) => {}
    }
    match TcpStream::connect("127.0.0.1", port) {
        Ok(s) => { print("connecté ?") }
        Err(e) => { print("refus", e.message()) }
    }
    match TcpStream::connect("", 80) {
        Ok(s) => { print("connecté ?") }
        Err(e) => { print("hote", e.message(), e.code()) }
    }
    match TcpListener::bind("127.0.0.1", port) {
        Ok(l) => {
            match TcpListener::bind("127.0.0.1", port) {
                Ok(m) => { print("double ?") }
                Err(e) => { print("double", e.message()) }
            }
        }
        Err(e) => {}
    }
    return 0
}
"#;
