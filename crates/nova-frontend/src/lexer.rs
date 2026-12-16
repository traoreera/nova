use crate::source::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Keyword {
    As,
    Async,
    Await,
    Bool,
    Break,
    Char,
    Const,
    Continue,
    Dyn,
    Else,
    Enum,
    Except,
    False,
    Fn,
    For,
    If,
    Impl,
    In,
    Interface,
    Let,
    Match,
    Mod,
    Mut,
    Raise,
    Return,
    SelfValue,
    SelfType,
    Static,
    Struct,
    True,
    Try,
    Type,
    Unsafe,
    Use,
    Void,
    While,
    Where,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Punctuation {
    At,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Comma,
    Colon,
    DoubleColon,
    Semicolon,
    Dot,
    DotDot,
    Arrow,
    FatArrow,
    Question,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Tilde,
    Ampersand,
    AmpersandAmpersand,
    Pipe,
    PipePipe,
    Caret,
    EqualEqual,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    ShiftLeft,
    ShiftRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Identifier,
    Underscore,
    IntegerLiteral,
    FloatLiteral,
    StringLiteral,
    CStringLiteral,
    CharLiteral,
    Lifetime,
    Keyword(Keyword),
    Punctuation(Punctuation),
    Newline,
    Eof,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, lexeme: impl Into<String>, span: Span) -> Self {
        Self {
            kind,
            lexeme: lexeme.into(),
            span,
        }
    }
}

use crate::diagnostic::{Diagnostic, DiagnosticPhase};
use crate::source::SourceFile;

pub struct Lexer<'a> {
    source: &'a SourceFile,
    pos: usize,
    paren_depth: usize,
    bracket_depth: usize,
    last_emitted_was_nl: bool,
}

pub fn lex(source: &SourceFile) -> (Vec<Token>, Vec<Diagnostic>) {
    Lexer::new(source).tokenize()
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn keyword_kind(text: &str) -> Option<Keyword> {
    Some(match text {
        "as" => Keyword::As,
        "async" => Keyword::Async,
        "await" => Keyword::Await,
        "bool" => Keyword::Bool,
        "break" => Keyword::Break,
        "char" => Keyword::Char,
        "const" => Keyword::Const,
        "continue" => Keyword::Continue,
        "dyn" => Keyword::Dyn,
        "else" => Keyword::Else,
        "enum" => Keyword::Enum,
        "except" => Keyword::Except,
        "false" => Keyword::False,
        "fn" => Keyword::Fn,
        "for" => Keyword::For,
        "if" => Keyword::If,
        "impl" => Keyword::Impl,
        "interface" => Keyword::Interface,
        "where" => Keyword::Where,
        "in" => Keyword::In,
        "let" => Keyword::Let,
        "match" => Keyword::Match,
        "mod" => Keyword::Mod,
        "mut" => Keyword::Mut,
        "raise" => Keyword::Raise,
        "return" => Keyword::Return,
        "self" => Keyword::SelfValue,
        "Self" => Keyword::SelfType,
        "static" => Keyword::Static,
        "struct" => Keyword::Struct,
        "true" => Keyword::True,
        "try" => Keyword::Try,
        "type" => Keyword::Type,
        "unsafe" => Keyword::Unsafe,
        "use" => Keyword::Use,
        "void" => Keyword::Void,
        "while" => Keyword::While,
        _ => return None,
    })
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a SourceFile) -> Self {
        Self {
            source,
            pos: 0,
            paren_depth: 0,
            bracket_depth: 0,
            last_emitted_was_nl: false,
        }
    }

    pub fn tokenize(mut self) -> (Vec<Token>, Vec<Diagnostic>) {
        let mut tokens = Vec::new();
        let mut diagnostics = Vec::new();
        loop {
            let token = self.next_token(&mut diagnostics);
            let is_eof = token.kind == TokenKind::Eof;
            self.last_emitted_was_nl = token.kind == TokenKind::Newline;
            tokens.push(token);
            if is_eof {
                break;
            }
        }
        (tokens, diagnostics)
    }

    fn text(&self) -> &'a str {
        self.source.text()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text().len()
    }

    fn peek_char(&self) -> Option<char> {
        self.text().get(self.pos..)?.chars().next()
    }

    fn peek_byte(&self, offset: usize) -> Option<u8> {
        self.text().as_bytes().get(self.pos + offset).copied()
    }

    fn starts_with(&self, s: &str) -> bool {
        self.text()[self.pos..].starts_with(s)
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.text()[self.pos..].chars().next()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn span(&self, start: usize, end: usize) -> Span {
        self.source
            .span(start, end)
            .expect("lexer offsets are char boundaries")
    }

    fn make_token(&self, start: usize, kind: TokenKind) -> Token {
        let end = self.pos;
        Token::new(
            kind,
            self.text()[start..end].to_string(),
            self.span(start, end),
        )
    }

    fn error_token(
        &mut self,
        start: usize,
        cause: impl Into<String>,
        diagnostics: &mut Vec<Diagnostic>,
        expected: Option<&str>,
        found: Option<String>,
        help: Option<&str>,
    ) -> Token {
        let end = self.pos;
        let span = self.span(start, end);
        let mut diagnostic = Diagnostic::new(DiagnosticPhase::Lexical, span, cause);
        if let Some(expected) = expected {
            diagnostic = diagnostic.with_expected(expected);
        }
        if let Some(found) = found {
            diagnostic = diagnostic.with_found(found);
        }
        if let Some(help) = help {
            diagnostic = diagnostic.with_help(help);
        }
        diagnostics.push(diagnostic);
        Token::new(TokenKind::Error, self.text()[start..end].to_string(), span)
    }

    fn next_token(&mut self, diagnostics: &mut Vec<Diagnostic>) -> Token {
        loop {
            if self.at_end() {
                if !self.last_emitted_was_nl {
                    let start = self.pos;
                    self.last_emitted_was_nl = true;
                    return Token::new(TokenKind::Newline, String::new(), self.span(start, start));
                }
                let start = self.pos;
                return Token::new(TokenKind::Eof, String::new(), self.span(start, start));
            }

            let Some(ch) = self.peek_char() else {
                let start = self.pos;
                return Token::new(TokenKind::Eof, String::new(), self.span(start, start));
            };

            if ch == '\n' {
                let start = self.pos;
                self.bump_char();
                if self.paren_depth == 0 && self.bracket_depth == 0 {
                    return self.make_token(start, TokenKind::Newline);
                }
                continue;
            }
            if ch == '\r' {
                let start = self.pos;
                self.bump_char();
                if self.peek_char() == Some('\n') {
                    self.bump_char();
                }
                if self.paren_depth == 0 && self.bracket_depth == 0 {
                    return self.make_token(start, TokenKind::Newline);
                }
                continue;
            }

            if ch == ' ' || ch == '\t' {
                self.bump_char();
                continue;
            }

            if self.starts_with("//") {
                while let Some(c) = self.peek_char() {
                    if c == '\n' || c == '\r' {
                        break;
                    }
                    self.bump_char();
                }
                continue;
            }

            let start = self.pos;

            if ch == 'c' && self.peek_byte(1) == Some(b'"') {
                self.bump_char();
                return self.lex_string(start, true, diagnostics);
            }

            if is_ident_start(ch) {
                return self.lex_ident_or_keyword(start);
            }
            if ch == '_' {
                let next = self.text()[self.pos + 1..].chars().next();
                if next.map(is_ident_continue).unwrap_or(false) {
                    return self.lex_ident_or_keyword(start);
                }
                self.bump_char();
                return self.make_token(start, TokenKind::Underscore);
            }

            if ch.is_ascii_digit() {
                return self.lex_number(start, diagnostics);
            }

            if ch == '"' {
                return self.lex_string(start, false, diagnostics);
            }

            if ch == '\'' {
                return self.lex_char_or_lifetime(start, diagnostics);
            }

            return self.lex_punct(start, diagnostics);
        }
    }

    fn lex_ident_or_keyword(&mut self, start: usize) -> Token {
        while let Some(ch) = self.peek_char() {
            if is_ident_continue(ch) {
                self.bump_char();
            } else {
                break;
            }
        }
        let text = self.text()[start..self.pos].to_string();
        let kind = keyword_kind(&text)
            .map(TokenKind::Keyword)
            .unwrap_or(TokenKind::Identifier);
        self.make_token(start, kind)
    }

    fn consume_decimal_digits(&mut self) {
        while let Some(ch) = self.peek_char() {
            if ch.is_ascii_digit() {
                self.bump_char();
            } else if ch == '_' {
                let next = self.text()[self.pos + 1..].chars().next();
                if next.map(|c| c.is_ascii_digit()).unwrap_or(false) {
                    self.bump_char();
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }

    /// Chiffres de base `radix` (`_` admis s'il précède un chiffre) ; rend
    /// leur nombre (séparateurs exclus).
    fn consume_radix_digits(&mut self, radix: u32) -> usize {
        let mut count = 0;
        while let Some(ch) = self.peek_char() {
            if ch.is_digit(radix) {
                self.bump_char();
                count += 1;
            } else if ch == '_' {
                let next = self.text()[self.pos + 1..].chars().next();
                if next.map(|c| c.is_digit(radix)).unwrap_or(false) {
                    self.bump_char();
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        count
    }

    /// Littéral entier préfixé (nova.md §23.22) : `0x` hexadécimal, `0o`
    /// octal, `0b` binaire, puis un suffixe entier éventuel. `pos` est sur
    /// le `0`.
    fn lex_prefixed_integer(
        &mut self,
        start: usize,
        prefix: char,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Token {
        let (radix, name, digits_help) = match prefix {
            'x' | 'X' => (16, "hexadécimal", "chiffres 0-9, a-f ou A-F"),
            'o' | 'O' => (8, "octal", "chiffres 0 à 7"),
            _ => (2, "binaire", "chiffres 0 et 1"),
        };
        self.bump_char();
        self.bump_char();
        let count = self.consume_radix_digits(radix);
        // un chiffre décimal hors base (`0b102`, `0o8`), ou une lettre juste
        // après le préfixe (`0xZ`) : tout le mot forme un littéral invalide
        let next = self.peek_char();
        let stray = next.map(|c| c.is_ascii_digit()).unwrap_or(false)
            || (count == 0 && next.map(|c| c.is_ascii_alphabetic()).unwrap_or(false));
        if stray {
            while let Some(c) = self.peek_char() {
                if c.is_ascii_alphanumeric() || c == '_' {
                    self.bump_char();
                } else {
                    break;
                }
            }
            return self.error_token(
                start,
                format!("chiffre invalide dans un littéral {name}"),
                diagnostics,
                Some(digits_help),
                Some(self.text()[start..self.pos].to_string()),
                Some("retirer les chiffres hors de la base, ou changer de préfixe"),
            );
        }
        if count == 0 {
            return self.error_token(
                start,
                format!("littéral {name} sans chiffre"),
                diagnostics,
                Some(digits_help),
                Some(self.text()[start..self.pos].to_string()),
                Some("écrire au moins un chiffre après le préfixe, par exemple 0x1F"),
            );
        }
        self.finish_number(start, false, diagnostics)
    }

    fn lex_number(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        if self.peek_char() == Some('0') {
            if let Some(prefix @ ('x' | 'X' | 'o' | 'O' | 'b' | 'B')) =
                self.peek_byte(1).map(|b| b as char)
            {
                return self.lex_prefixed_integer(start, prefix, diagnostics);
            }
        }
        self.consume_decimal_digits();

        let mut is_float = false;

        if self.peek_char() == Some('.')
            && self
                .peek_byte(1)
                .map(|b| (b as char).is_ascii_digit())
                .unwrap_or(false)
        {
            is_float = true;
            self.bump_char();
            self.consume_decimal_digits();
        }

        if matches!(self.peek_char(), Some('e') | Some('E')) {
            is_float = true;
            self.bump_char();
            if matches!(self.peek_char(), Some('+') | Some('-')) {
                self.bump_char();
            }
            if !self
                .peek_char()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
            {
                return self.error_token(
                    start,
                    "exposant décimal incomplet",
                    diagnostics,
                    Some("chiffre attendu après l'exposant"),
                    Some(self.text()[start..self.pos].to_string()),
                    Some("ajouter au moins un chiffre après l'exposant"),
                );
            }
            self.consume_decimal_digits();
        }
        self.finish_number(start, is_float, diagnostics)
    }

    /// Suffixe de type éventuel, puis le jeton du littéral.
    fn finish_number(
        &mut self,
        start: usize,
        is_float: bool,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Token {
        let suffix_start = self.pos;
        if let Some(ch) = self.peek_char() {
            if is_ident_start(ch) || ch == '_' {
                while let Some(c) = self.peek_char() {
                    if is_ident_continue(c) {
                        self.bump_char();
                    } else {
                        break;
                    }
                }
            }
        }
        let has_suffix = self.pos > suffix_start;
        let suffix = self.text()[suffix_start..self.pos].to_string();

        if has_suffix {
            let valid = if is_float {
                suffix == "f32" || suffix == "f64"
            } else {
                matches!(
                    suffix.as_str(),
                    "i8" | "i16"
                        | "i32"
                        | "i64"
                        | "i128"
                        | "u8"
                        | "u16"
                        | "u32"
                        | "u64"
                        | "u128"
                        | "isize"
                        | "usize"
                        | "f32"
                        | "f64"
                )
            };
            if !valid {
                return self.error_token(
                    start,
                    format!("suffixe de littéral numérique invalide '{suffix}'"),
                    diagnostics,
                    Some(if is_float {
                        "suffixe 'f32' ou 'f64'"
                    } else {
                        "suffixe entier valide (i32, u64, usize, ...)"
                    }),
                    Some(suffix.clone()),
                    Some("utiliser un suffixe de type numérique valide"),
                );
            }
        }

        let kind = if is_float {
            TokenKind::FloatLiteral
        } else {
            TokenKind::IntegerLiteral
        };
        self.make_token(start, kind)
    }

    fn lex_escape(
        &mut self,
        diagnostics: &mut Vec<Diagnostic>,
        string_start: usize,
    ) -> Option<char> {
        debug_assert_eq!(self.peek_char(), Some('\\'));
        self.bump_char();
        let esc = self.peek_char()?;
        let escaped = match esc {
            '\\' => '\\',
            '"' => '"',
            '\'' => '\'',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            _ => {
                self.bump_char();
                let span = self.span(string_start, self.pos);
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticPhase::Lexical,
                        span,
                        format!("séquence d'échappement inconnue '\\{esc}'"),
                    )
                    .with_expected("\\\\, \\\", \\', \\n, \\r, \\t ou \\0")
                    .with_found(format!("\\{esc}"))
                    .with_help("utiliser une séquence d'échappement reconnue"),
                );
                return None;
            }
        };
        self.bump_char();
        Some(escaped)
    }

    fn lex_string(
        &mut self,
        start: usize,
        c_string: bool,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Token {
        if self.peek_char() != Some('"') {
            return self.error_token(
                start,
                "guillemet ouvrant attendu",
                diagnostics,
                Some("chaîne délimitée par '\"'"),
                None,
                None,
            );
        }
        self.bump_char();
        let mut value = String::new();
        let mut failed = false;
        loop {
            let Some(ch) = self.peek_char() else {
                return self.error_token(
                    start,
                    "chaîne non terminée",
                    diagnostics,
                    Some("guillemet fermant '\"'"),
                    None,
                    Some("ajouter un guillemet fermant"),
                );
            };
            if ch == '"' {
                self.bump_char();
                let end = self.pos;
                let lexeme = self.text()[start..end].to_string();
                if failed {
                    return Token::new(TokenKind::Error, lexeme, self.span(start, end));
                }
                if c_string && value.contains('\0') {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticPhase::Lexical,
                            self.span(start, end),
                            "la chaîne C ne peut pas contenir de zéro intérieur",
                        )
                        .with_help("retirer le caractère nul intérieur"),
                    );
                    return Token::new(TokenKind::Error, lexeme, self.span(start, end));
                }
                let kind = if c_string {
                    TokenKind::CStringLiteral
                } else {
                    TokenKind::StringLiteral
                };
                return Token::new(kind, lexeme, self.span(start, end));
            }
            if ch == '\n' || ch == '\r' {
                return self.error_token(
                    start,
                    "chaîne non terminée avant la fin de ligne",
                    diagnostics,
                    Some("guillemet fermant '\"' sur la même ligne"),
                    None,
                    Some("ajouter un guillemet fermant"),
                );
            }
            if ch == '\\' {
                match self.lex_escape(diagnostics, start) {
                    Some(escaped) => value.push(escaped),
                    None => failed = true,
                }
                continue;
            }
            self.bump_char();
            value.push(ch);
        }
    }

    fn lex_char_or_lifetime(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        let after_quote = self.pos + 1;
        let is_char = if self.text()[after_quote..].starts_with('\\') {
            let mut j = after_quote + 1;
            if let Some(esc_char) = self.text()[j..].chars().next() {
                j += esc_char.len_utf8();
                self.text()[j..].starts_with('\'')
            } else {
                false
            }
        } else {
            let Some(ch) = self.text()[after_quote..].chars().next() else {
                self.bump_char();
                return self.error_token(
                    start,
                    "littéral de caractère non terminé",
                    diagnostics,
                    Some("'x' ou 'a"),
                    None,
                    Some("fermer le caractère ou écrire une durée de vie"),
                );
            };
            let j = after_quote + ch.len_utf8();
            self.text()[j..].starts_with('\'')
        };

        if is_char {
            self.bump_char();
            let ch = self.peek_char().unwrap();
            let mut escape_failed = false;
            if ch == '\\' {
                match self.lex_escape(diagnostics, start) {
                    Some(_) => {}
                    None => escape_failed = true,
                }
            } else {
                if ch == '\n' || ch == '\r' || ch == '\t' {
                    self.bump_char();
                    return self.error_token(
                        start,
                        "caractère littéral invalide",
                        diagnostics,
                        Some("un scalaire Unicode entre apostrophes"),
                        None,
                        None,
                    );
                }
                self.bump_char();
            }
            if self.peek_char() != Some('\'') {
                return self.error_token(
                    start,
                    "littéral de caractère non terminé",
                    diagnostics,
                    Some("apostrophe fermante"),
                    None,
                    Some("ajouter l'apostrophe fermante"),
                );
            }
            self.bump_char();
            if escape_failed {
                let end = self.pos;
                return Token::new(
                    TokenKind::Error,
                    self.text()[start..end].to_string(),
                    self.span(start, end),
                );
            }
            return self.make_token(start, TokenKind::CharLiteral);
        }

        self.bump_char();
        let name_start = self.pos;

        let Some(ch) = self.peek_char() else {
            return self.error_token(
                start,
                "durée de vie invalide",
                diagnostics,
                Some("'a ou 'static"),
                None,
                Some("écrire un nom après l'apostrophe"),
            );
        };
        if is_ident_start(ch) || ch == '_' {
            while let Some(c) = self.peek_char() {
                if is_ident_continue(c) {
                    self.bump_char();
                } else {
                    break;
                }
            }
            let name = &self.text()[name_start..self.pos];
            if name.is_empty() || name == "_" {
                return self.error_token(
                    start,
                    "durée de vie invalide",
                    diagnostics,
                    Some("'a ou 'static"),
                    Some(name.to_string()),
                    None,
                );
            }
            return self.make_token(start, TokenKind::Lifetime);
        }

        self.error_token(
            start,
            "littéral de caractère ou durée de vie invalide",
            diagnostics,
            Some("'x' pour un caractère ou 'a pour une durée de vie"),
            Some(ch.to_string()),
            None,
        )
    }

    fn lex_punct(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        let b0 = self.peek_byte(0).unwrap();
        let b1 = self.peek_byte(1);

        let kind = match (b0, b1) {
            (b':', Some(b':')) => Punctuation::DoubleColon,
            (b'.', Some(b'.')) => Punctuation::DotDot,
            (b'-', Some(b'>')) => Punctuation::Arrow,
            (b'=', Some(b'>')) => Punctuation::FatArrow,
            (b'=', Some(b'=')) => Punctuation::EqualEqual,
            (b'!', Some(b'=')) => Punctuation::BangEqual,
            (b'<', Some(b'=')) => Punctuation::LessEqual,
            (b'<', Some(b'<')) => Punctuation::ShiftLeft,
            (b'>', Some(b'=')) => Punctuation::GreaterEqual,
            (b'>', Some(b'>')) => Punctuation::ShiftRight,
            (b'&', Some(b'&')) => Punctuation::AmpersandAmpersand,
            (b'|', Some(b'|')) => Punctuation::PipePipe,
            (b'+', Some(b'=')) => Punctuation::PlusAssign,
            (b'-', Some(b'=')) => Punctuation::MinusAssign,
            (b'*', Some(b'=')) => Punctuation::StarAssign,
            (b'/', Some(b'=')) => Punctuation::SlashAssign,
            (b'%', Some(b'=')) => Punctuation::PercentAssign,
            _ => {
                let kind = match b0 {
                    b'(' => {
                        self.paren_depth += 1;
                        Punctuation::LeftParen
                    }
                    b')' => {
                        self.paren_depth = self.paren_depth.saturating_sub(1);
                        Punctuation::RightParen
                    }
                    b'{' => Punctuation::LeftBrace,
                    b'}' => Punctuation::RightBrace,
                    b'[' => {
                        self.bracket_depth += 1;
                        Punctuation::LeftBracket
                    }
                    b']' => {
                        self.bracket_depth = self.bracket_depth.saturating_sub(1);
                        Punctuation::RightBracket
                    }
                    b',' => Punctuation::Comma,
                    b'.' => Punctuation::Dot,
                    b':' => Punctuation::Colon,
                    b';' => Punctuation::Semicolon,
                    b'=' => Punctuation::Assign,
                    b'!' => Punctuation::Bang,
                    b'<' => Punctuation::Less,
                    b'>' => Punctuation::Greater,
                    b'+' => Punctuation::Plus,
                    b'-' => Punctuation::Minus,
                    b'*' => Punctuation::Star,
                    b'/' => Punctuation::Slash,
                    b'%' => Punctuation::Percent,
                    b'&' => Punctuation::Ampersand,
                    b'|' => Punctuation::Pipe,
                    b'^' => Punctuation::Caret,
                    b'~' => Punctuation::Tilde,
                    b'?' => Punctuation::Question,
                    b'@' => Punctuation::At,
                    _ => {
                        let ch = self.bump_char().unwrap();
                        return self.error_token(
                            start,
                            format!("caractère lexical inattendu '{ch}'"),
                            diagnostics,
                            Some("un token NOVA valide"),
                            Some(ch.to_string()),
                            Some("retirer ou remplacer ce caractère"),
                        );
                    }
                };
                self.bump_char();
                return self.make_token(start, TokenKind::Punctuation(kind));
            }
        };
        self.bump_char();
        self.bump_char();
        self.make_token(start, TokenKind::Punctuation(kind))
    }
}
