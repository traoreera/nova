use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn exception_levee_dans_une_fonction_est_capturee_par_l_appelant() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_exception_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_exception_{nonce}"));
    fs::write(
        &source,
        r#"
fn fail() {
    raise 23i64
}

fn main() -> i64 {
    try {
        fail()
    }
    except i64 as error {
        return error
    }
    return 0
}
"#,
    )
    .expect("write NOVA exception fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "NOVA exception fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary)
        .output()
        .expect("run exception fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(23));
}

#[test]
fn exception_non_capturee_par_un_try_interieur_atteint_le_try_exterieur() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_nested_exception_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_nested_exception_{nonce}"));
    fs::write(
        &source,
        r#"
fn fail() {
    raise 29i64
}

fn middle() {
    try {
        fail()
    }
    except u64 as message { print(message) }
}

fn main() -> i64 {
    try {
        middle()
    }
    except i64 as error { return error }
    return 0
}
"#,
    )
    .expect("write nested NOVA exception fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "nested exception fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary)
        .output()
        .expect("run nested exception fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(29));
}

#[test]
fn exception_non_rattrapee_est_signalee_a_la_frontiere_du_programme() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_uncaught_exception_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_uncaught_exception_{nonce}"));
    fs::write(
        &source,
        "fn fail() { raise 31i64 }\nfn main() -> i32 {\n    fail()\n    return 0\n}\n",
    )
    .expect("write uncaught NOVA exception fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "uncaught exception fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary)
        .output()
        .expect("run uncaught exception fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert!(!run.status.success());
    assert!(
        String::from_utf8_lossy(&run.stdout).contains("NOVA exception non rattrapée: i64 (31)"),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn exception_dans_un_initialiseur_ne_detruit_pas_la_valeur_non_initialisee() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_init_exception_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_init_exception_{nonce}"));
    fs::write(
        &source,
        r#"
fn create() -> string {
    raise 37i64
    return String.from("unreachable")
}

fn main() -> i64 {
    try {
        let not_initialized = create()
        print(not_initialized)
    }
    except i64 as error { return error }
    return 0
}
"#,
    )
    .expect("write exception initializer fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "exception initializer fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary)
        .output()
        .expect("run exception initializer fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(37));
}

#[test]
fn exception_async_remonte_a_travers_await_et_peut_etre_rattrapee() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_async_exception_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_async_exception_{nonce}"));
    fs::write(
        &source,
        r#"
async fn fail() -> i64 {
    raise 41i64
    return 0
}

async fn rescue() -> i64 {
    try {
        let task = spawn(fail())
        return await task
    }
    except i64 as error {
        return error
    }
}

fn main() -> i64 {
    let caught_async = block_on(rescue())
    try {
        return block_on(fail()) + caught_async
    }
    except i64 as error {
        return error + caught_async
    }
    return 0
}
"#,
    )
    .expect("write async exception fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "async exception fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary)
        .output()
        .expect("run async exception fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(82));
}

/// Une exception qu'aucun `except` du `try` n'accepte (type différent, ou
/// `panic`) quitte la fonction : les locaux déclarés avant le `try` sont
/// détruits comme les autres (le bloc de propagation les oubliait).
#[test]
fn exception_non_appariee_detruit_les_locaux_d_avant_le_try() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_unmatched_exception_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_unmatched_exception_{nonce}"));
    fs::write(
        &source,
        r#"
struct Trace {
    nom: string,
}

impl Trace {
    fn drop(&mut self) {
        print(self.nom)
    }
}

fn lever() {
    raise true
}

fn milieu() {
    let a = Trace { nom: String.from("milieu") }
    try {
        let b = Trace { nom: String.from("corps") }
        lever()
    }
    except i64 as e {
        print("faux")
    }
}

fn paniquer() {
    let c = Trace { nom: String.from("paniquer") }
    try {
        panic("fin")
    }
    except bool as e {
        print("faux")
    }
}

fn main() -> i32 {
    try {
        milieu()
    }
    except bool as e {
        print("attrapé")
    }
    paniquer()
    return 0
}
"#,
    )
    .expect("write unmatched exception fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary).output().expect("run fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert!(!run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    let lignes: Vec<&str> = stdout.lines().map(str::trim_end).collect();
    assert_eq!(
        lignes,
        ["corps", "milieu", "attrapé", "paniquer", "NOVA panic: fin"],
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
}
