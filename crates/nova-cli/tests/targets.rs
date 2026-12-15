use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn fixture_name(label: &str, nonce: u128) -> (std::path::PathBuf, std::path::PathBuf) {
    (
        std::env::temp_dir().join(format!("nova_target_{label}_{nonce}.nova")),
        std::env::temp_dir().join(format!("nova_target_{label}_{nonce}.ll")),
    )
}

#[test]
fn target_emits_triple_and_data_layout() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let (source, output) = fixture_name("valid", nonce);
    fs::write(&source, "fn main() -> i64 { return 0 }\n").expect("write NOVA fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .arg("--target")
        .arg("aarch64-unknown-linux-gnu")
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "targeted IR build should succeed\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let ir = fs::read_to_string(&output).expect("read generated IR");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&output);
    assert!(ir.contains("target triple = \"aarch64-unknown-linux-gnu\""));
    assert!(
        ir.contains("target datalayout = \"e-m:e-i8:8:32-i16:16:32-i64:64-i128:128-n32:64-S128\"")
    );
}

#[test]
fn target_rejects_32_bit_architectures() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let (source, output) = fixture_name("invalid", nonce);
    fs::write(&source, "fn main() -> i64 { return 0 }\n").expect("write NOVA fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .arg("--target")
        .arg("i686-unknown-linux-gnu")
        .output()
        .expect("run nova build");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&output);
    assert!(!build.status.success());
    assert!(String::from_utf8_lossy(&build.stderr).contains("architectures 64 bits"));
}
