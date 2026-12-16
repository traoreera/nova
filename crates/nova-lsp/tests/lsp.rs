//! Test d'intégration : lance `novalsp` en sous-processus et parle LSP
//! sur ses pipes stdio (initialize → didOpen → publishDiagnostics).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

struct Server {
    child: Child,
    stdin: ChildStdin,
    messages: mpsc::Receiver<String>,
}

impl Server {
    fn spawn() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_novalsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("lancer novalsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(message)) = read_message(&mut reader) {
                if tx.send(message).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            messages: rx,
        }
    }

    fn send(&mut self, body: &str) {
        write!(self.stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        self.stdin.flush().unwrap();
    }

    fn recv(&self) -> String {
        self.messages
            .recv_timeout(Duration::from_secs(60))
            .expect("délai dépassé en attendant une réponse LSP")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_message(reader: &mut impl BufRead) -> std::io::Result<Option<String>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let length = length.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "Content-Length manquant")
    })?;
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

fn uri_for(path: &std::path::Path) -> String {
    format!("file://{}", path.display())
}

#[test]
fn did_open_sur_un_fichier_casse_publie_des_diagnostics() {
    let dir = std::env::temp_dir().join(format!("novalsp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file: PathBuf = dir.join("casse.nx");
    let source = "fn main() {\n    let x = \n}\n";
    std::fs::write(&file, source).unwrap();
    let uri = uri_for(&file);

    let mut server = Server::spawn();

    server.send(
        &r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":"ROOT","capabilities":{}}}"#
            .replace("ROOT", &uri_for(&dir)),
    );
    let mut initialized = false;
    let mut opened = false;
    let mut diagnostics = None;
    for _ in 0..200 {
        if !initialized {
            let message = server.recv();
            if message.contains("\"id\":1") {
                assert!(
                    message.contains("\"capabilities\""),
                    "la réponse initialize doit contenir result.capabilities : {message}"
                );
                initialized = true;
                server.send(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#);
            }
            continue;
        }
        if !opened {
            opened = true;
            let did_open = format!(
                r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","languageId":"nova","version":1,"text":{:?}}}}}}}"#,
                uri, source
            );
            server.send(&did_open);
        }
        let message = server.recv();
        if message.contains("\"method\":\"textDocument/publishDiagnostics\"")
            && message.contains(&format!("\"uri\":\"{}\"", uri))
        {
            // tableau non vide ⇔ au moins un objet diagnostic
            if message.contains("\"diagnostics\":[{") {
                diagnostics = Some(message);
                break;
            }
        }
    }

    diagnostics.expect("aucun publishDiagnostics avec diagnostics pour le fichier ouvert");

    server.send(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}"#);
    server.send(r#"{"jsonrpc":"2.0","method":"exit","params":null}"#);
    let _ = server.child.wait();

    let _ = std::fs::remove_dir_all(&dir);
}
