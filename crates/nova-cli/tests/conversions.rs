use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn try_as_rend_ok_out_of_range_et_inexact_a_l_execution() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_try_as_{nonce}.nova"));
    let binary = std::env::temp_dir().join(format!("nova_try_as_{nonce}"));
    fs::write(
        &source,
        r#"
fn main() -> i64 {
    let ok = try_as<u8>(200i64)
    let out = try_as<u8>(300i64)
    let inexact = try_as<i64>(1.5f64)
    let wide = try_as<i128>(9.0f64)
    let mut score: i64 = 0
    match ok {
        Ok(v) => { score = score + v as i64 }
        Err(_) => { score = score + 1000 }
    }
    match out {
        Ok(_) => { score = score + 1000 }
        Err(e) => {
            match e {
                OutOfRange => { score = score + 2 }
                Inexact => { score = score + 2000 }
            }
        }
    }
    match inexact {
        Ok(_) => { score = score + 1000 }
        Err(e) => {
            match e {
                OutOfRange => { score = score + 4000 }
                Inexact => { score = score + 4 }
            }
        }
    }
    match wide {
        Ok(v) => { score = score + try_as<i64>(v).unwrap_or(8000i64) }
        Err(_) => { score = score + 16000 }
    }
    return score
}
"#,
    )
    .expect("write NOVA conversion fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "NOVA conversion fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary)
        .output()
        .expect("run conversion fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(215));
}
