use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn check_reports_each_lexical_diagnostic_once() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let path = std::env::temp_dir().join(format!("nova_lexical_diagnostic_{nonce}.nova"));
    fs::write(&path, "fn main() -> void {\n    §\n}\n").expect("write source fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("run nova check");
    fs::remove_file(&path).expect("remove source fixture");

    let stderr = String::from_utf8(output.stderr).expect("diagnostics are UTF-8");
    assert!(
        !output.status.success(),
        "invalid source should fail checking"
    );
    assert_eq!(stderr.matches("lexical error").count(), 1, "{stderr}");
}
