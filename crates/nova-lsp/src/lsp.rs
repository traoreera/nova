//! Plomberie LSP : trames `Content-Length` sur stdio, positions et URI.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use nova_frontend::diagnostic::{Diagnostic, DiagnosticPhase};
use nova_frontend::source::{SourceFile, Span};

use crate::json::{self, Json};

/// Encodage des positions annoncé par le client (`general.positionEncodings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionEncoding {
    /// UTF-8 : la colonne est un nombre d'octets (défaut LSP).
    Utf8,
    /// UTF-16 : la colonne est un nombre d'unités de code UTF-16.
    Utf16,
    /// UTF-32 : la colonne est un nombre de caractères.
    Utf32,
}

/// Position LSP : ligne et colonne nulles à l'origine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

/// Étendue LSP (`start` inclus, `end` exclu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

/// Convertit un `Span` NOVA (lignes/colonnes 1-based en caractères) en
/// `Range` LSP (0-based, dans l'encodage négocié).
pub fn range_of(source: &SourceFile, span: Span, encoding: PositionEncoding) -> Option<Range> {
    Some(Range {
        start: position_of(source, span.start, encoding)?,
        end: position_of(source, span.end, encoding)?,
    })
}

/// Offset en octets → position LSP.
pub fn position_of(
    source: &SourceFile,
    offset: usize,
    encoding: PositionEncoding,
) -> Option<Position> {
    let text = source.text();
    if offset > text.len() || !text.is_char_boundary(offset) {
        return None;
    }
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line = text[..line_start].bytes().filter(|b| *b == b'\n').count() as u32;
    let column_text = &text[line_start..offset];
    let character = match encoding {
        PositionEncoding::Utf8 => column_text.len() as u32,
        PositionEncoding::Utf16 => column_text.chars().map(|c| c.len_utf16() as u32).sum(),
        PositionEncoding::Utf32 => column_text.chars().count() as u32,
    };
    Some(Position { line, character })
}

/// Position LSP → offset en octets dans `text`.
pub fn offset_of(text: &str, position: Position, encoding: PositionEncoding) -> Option<usize> {
    let mut line = 0u32;
    let mut line_start = 0usize;
    let bytes = text.as_bytes();
    while line < position.line {
        // avance jusqu'au prochain \n
        let mut i = line_start;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        line_start = i + 1;
        line += 1;
    }
    let line_end = bytes[line_start..]
        .iter()
        .position(|b| *b == b'\n')
        .map_or(bytes.len(), |i| line_start + i);
    let mut character = 0u32;
    let mut offset = line_start;
    while offset < line_end {
        let ch = text[offset..].chars().next()?;
        let width = match encoding {
            PositionEncoding::Utf8 => ch.len_utf8() as u32,
            PositionEncoding::Utf16 => ch.len_utf16() as u32,
            PositionEncoding::Utf32 => 1,
        };
        if character + width > position.character {
            break;
        }
        character += width;
        offset += ch.len_utf8();
    }
    Some(offset)
}

/// `file:///chemin` ↔ chemin filesystem. Les URI LSP sont des URL : on
/// gère le minimum (`file://` + chemin, `%XX` pour les octets non ASCII).
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file://localhost/…` est équivalent à `file:///…`
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let mut bytes: Vec<u8> = Vec::new();
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            let hex = std::str::from_utf8(&raw[i + 1..i + 3]).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8(bytes).ok()?))
}

/// Chemin filesystem → `file:///…` URI (encodage `%XX` des octets non
/// ASCII et des caractères réservés). Les chemins relatifs (stdlib
/// trouvée via `./std`) sont d'abord rendus absolus.
pub fn path_to_uri(path: &Path) -> String {
    let absolute;
    let path = if path.is_absolute() {
        path
    } else {
        absolute = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path);
        &absolute
    };
    let text = path.to_string_lossy();
    let mut out = String::from("file://");
    for &byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b => {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("%{b:02X}"));
            }
        }
    }
    out
}

/// Lit une trame LSP complète (`Content-Length` + `\r\n\r\n` + corps).
/// Retourne `None` sur EOF propre.
pub fn read_message(input: &mut impl Read) -> std::io::Result<Option<String>> {
    let mut headers = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if input.read(&mut byte)? == 0 {
            if headers.is_empty() {
                return Ok(None);
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "en-têtes LSP tronqués",
            ));
        }
        headers.push(byte[0]);
        if headers.ends_with(b"\r\n\r\n") {
            break;
        }
        if headers.len() > 64 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "en-têtes LSP trop longs",
            ));
        }
    }
    let header_text = String::from_utf8_lossy(&headers);
    let mut length = None;
    for line in header_text.lines() {
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let Some(length) = length else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Content-Length manquant",
        ));
    };
    let mut body = vec![0u8; length];
    input.read_exact(&mut body)?;
    String::from_utf8(body)
        .map(Some)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "corps LSP non UTF-8"))
}

/// Écrit une trame LSP complète et vide le tampon.
pub fn write_message(output: &mut impl Write, message: &Json) -> std::io::Result<()> {
    let body = json::write(message);
    write!(output, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    output.flush()
}

/// `Diagnostic` NOVA → `Diagnostic` LSP, regroupés plus tard par URI.
pub fn diagnostic_json(
    source: &SourceFile,
    diagnostic: &Diagnostic,
    encoding: PositionEncoding,
) -> Json {
    let severity = match diagnostic.phase {
        DiagnosticPhase::Lexical | DiagnosticPhase::Syntax => 1, // Error
        DiagnosticPhase::Semantic => 1,
    };
    let mut message = diagnostic.cause.clone();
    for (label, value) in [
        ("contexte", &diagnostic.context),
        ("attendu", &diagnostic.expected),
        ("trouvé", &diagnostic.found),
        ("aide", &diagnostic.help),
    ] {
        if let Some(value) = value {
            message.push_str(&format!("\n{label} : {value}"));
        }
    }
    let range = range_of(source, diagnostic.span, encoding).unwrap_or(Range {
        start: Position {
            line: 0,
            character: 0,
        },
        end: Position {
            line: 0,
            character: 0,
        },
    });
    json::object(vec![
        ("range", range_json(range)),
        ("severity", Json::Number(severity.to_string())),
        ("source", json::string("nova")),
        ("message", json::string(message)),
    ])
}

pub fn range_json(range: Range) -> Json {
    json::object(vec![
        ("start", position_json(range.start)),
        ("end", position_json(range.end)),
    ])
}

pub fn position_json(position: Position) -> Json {
    json::object(vec![
        ("line", Json::Number(position.line.to_string())),
        ("character", Json::Number(position.character.to_string())),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_frontend::source::SourceFile;

    #[test]
    fn conversions_position_offset() {
        let source = SourceFile::new("t.nx", "ab\né😀c");
        // offsets : a=0 b=1 \n=2 é=3..5 😀=5..9 c=9
        for encoding in [
            PositionEncoding::Utf8,
            PositionEncoding::Utf16,
            PositionEncoding::Utf32,
        ] {
            let pos = position_of(&source, 9, encoding).unwrap();
            assert_eq!(pos.line, 1);
            let back = offset_of(source.text(), pos, encoding).unwrap();
            assert_eq!(back, 9);
        }
        // 😀 = 1 UTF-16? non : 2 unités ; 1 caractère ; 4 octets
        let p16 = position_of(&source, 9, PositionEncoding::Utf16).unwrap();
        let p8 = position_of(&source, 9, PositionEncoding::Utf8).unwrap();
        let p32 = position_of(&source, 9, PositionEncoding::Utf32).unwrap();
        // colonne = « é😀 » : 3 unités UTF-16, 6 octets, 2 caractères
        assert_eq!(p16.character, 3);
        assert_eq!(p8.character, 6);
        assert_eq!(p32.character, 2);
    }

    #[test]
    fn uri_allers_retours() {
        let path = Path::new("/tmp/nov a/é.nx");
        let uri = path_to_uri(path);
        assert_eq!(uri_to_path(&uri).as_deref(), Some(path));
    }
}
