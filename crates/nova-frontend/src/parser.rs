use crate::ast::{
    AssignmentOp, AstFile, Attribute, AttributeArg, BinaryOp, Block, ElseBranch, EnumDecl,
    EnumVariant, ExceptClause, Expr, ExprKind, FieldPattern, FunctionDecl, Identifier, ImplDecl,
    InterfaceDecl, Lifetime, Literal, MatchArm, MatchArmBody, ModDecl, Param, ParamKind, Path,
    PathSegment, Pattern, Receiver, ReceiverKind, Statement, StatementKind, StructDecl,
    StructField, StructLiteralField, TopLevelItem, Type, TypeArg, TypeParam, UnaryOp, UseDecl,
};
use crate::diagnostic::{Diagnostic, DiagnosticPhase};
use crate::lexer::{lex, Keyword, Punctuation, Token, TokenKind};
use crate::source::{SourceFile, Span};

pub struct ParseOutput {
    pub file: AstFile,
    pub diagnostics: Vec<Diagnostic>,
}

impl ParseOutput {
    pub fn is_valid(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// Analyse un fichier isolé : syntaxe, noms de liaisons uniques, puis
/// méthodes par défaut et appels qualifiés des interfaces déclarées dans ce
/// même fichier.
pub fn parse(source: &SourceFile) -> ParseOutput {
    let mut output = parse_unexpanded(source);
    crate::interfaces::expand_defaults(&mut [&mut output.file]);
    output
}

/// Comme `parse`, sans l'expansion des interfaces. Le chargeur de projet
/// l'utilise : l'expansion y a lieu après la normalisation des noms
/// (`project::resolve_imports`), quand le nom d'une interface est qualifié
/// (`std::cmp::Ord`) et que celles des autres fichiers sont connues.
pub fn parse_unexpanded(source: &SourceFile) -> ParseOutput {
    let ParseOutput {
        mut file,
        diagnostics,
    } = parse_raw(source);
    // noms de liaisons uniques par fonction : le TypeEnv, l'ownership et le
    // codegen les indexent par nom (voir `unique`)
    crate::unique::uniquify_file(&mut file);
    ParseOutput { file, diagnostics }
}

/// Sortie brute du parseur, avant tout renommage (`unique`) ni expansion :
/// c'est ce qu'écrit `nova ast` (`ast_dump`) et ce que reproduit le parseur
/// écrit en NOVA (`selfhost/parser.nx`).
pub fn parse_raw(source: &SourceFile) -> ParseOutput {
    let (tokens, mut diagnostics) = lex(source);
    let mut parser = Parser::new(source, tokens);
    let file = parser.parse_file();
    diagnostics.append(&mut parser.diagnostics);
    ParseOutput { file, diagnostics }
}

#[derive(Clone, Copy)]
struct Checkpoint {
    pos: usize,
    splits: usize,
    diagnostics: usize,
}

struct Parser<'a> {
    source: &'a SourceFile,
    tokens: Vec<Token>,
    pos: usize,
    diagnostics: Vec<Diagnostic>,
    splits: Vec<(usize, Token)>,
    last_end: usize,
    /// paramètres de type de l'`impl` en cours d'analyse (pour expliquer
    /// qu'une clause `where` de méthode ne peut pas les borner)
    impl_params: Vec<String>,
    /// le fichier déclare ou importe sa propre fonction `format` : l'appel
    /// `format("…", …)` n'est alors pas réécrit en chaîne de `std::fmt`
    format_shadowed: bool,
}

/// `true` si les jetons déclarent une fonction libre `fn format` ou importent
/// un nom `format` par `use` (nova.md §23.48). Une méthode (`fn format(&self…)`,
/// `fn format(self…)`) ne compte pas : elle s'appelle avec un receveur.
fn shadows_format(tokens: &[Token]) -> bool {
    let named_format = |token: Option<&Token>| {
        token.is_some_and(|t| t.kind == TokenKind::Identifier && t.lexeme == "format")
    };
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i].kind {
            TokenKind::Keyword(Keyword::Fn) if named_format(tokens.get(i + 1)) => {
                let method = tokens
                    .get(i + 2)
                    .is_some_and(|t| t.kind == TokenKind::Punctuation(Punctuation::LeftParen))
                    && tokens.get(i + 3).is_some_and(|t| {
                        t.kind == TokenKind::Punctuation(Punctuation::Ampersand)
                            || t.kind == TokenKind::Keyword(Keyword::SelfValue)
                    });
                if !method {
                    return true;
                }
            }
            TokenKind::Keyword(Keyword::Use) => {
                let mut j = i + 1;
                while j < tokens.len()
                    && tokens[j].kind != TokenKind::Punctuation(Punctuation::Semicolon)
                {
                    if named_format(tokens.get(j)) {
                        return true;
                    }
                    j += 1;
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

impl<'a> Parser<'a> {
    fn new(source: &'a SourceFile, tokens: Vec<Token>) -> Self {
        let format_shadowed = shadows_format(&tokens);
        Self {
            source,
            tokens,
            pos: 0,
            diagnostics: Vec::new(),
            splits: Vec::new(),
            last_end: 0,
            impl_params: Vec::new(),
            format_shadowed,
        }
    }

    // ----- accès aux tokens -----

    fn cur(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn kind(&self) -> TokenKind {
        self.cur().kind
    }

    fn at_kind(&self, kind: TokenKind) -> bool {
        self.kind() == kind
    }

    fn at_kw(&self, keyword: Keyword) -> bool {
        self.kind() == TokenKind::Keyword(keyword)
    }

    fn at_punct(&self, punct: Punctuation) -> bool {
        self.kind() == TokenKind::Punctuation(punct)
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        self.last_end = token.span.end;
        token
    }

    fn span_from(&self, start: usize, end: usize) -> Span {
        self.source.span(start, end.max(start)).expect("valid span")
    }

    fn node_span(&self, start: usize) -> Span {
        self.span_from(start, self.last_end.max(start))
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            pos: self.pos,
            splits: self.splits.len(),
            diagnostics: self.diagnostics.len(),
        }
    }

    fn restore(&mut self, checkpoint: Checkpoint) {
        while self.splits.len() > checkpoint.splits {
            let (index, original) = self.splits.pop().expect("split recorded");
            if index + 1 < self.tokens.len() {
                self.tokens.remove(index + 1);
            }
            self.tokens[index] = original;
        }
        self.diagnostics.truncate(checkpoint.diagnostics);
        self.pos = checkpoint.pos;
        self.last_end = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span.end)
            .unwrap_or(0);
    }

    fn split_shift_right(&mut self) {
        self.split_double(Punctuation::Greater, ">");
    }

    /// Coupe le jeton courant à deux caractères (`>>`, `&&`) en deux jetons
    /// d'un caractère, `kind`/`text` chacun. Annulable par `restore`.
    fn split_double(&mut self, kind: Punctuation, text: &str) {
        let index = self.pos;
        let token = self.tokens[index].clone();
        let mid = token.span.start + 1;
        let first = Token::new(
            TokenKind::Punctuation(kind),
            text,
            self.source.span(token.span.start, mid).expect("valid span"),
        );
        let second = Token::new(
            TokenKind::Punctuation(kind),
            text,
            self.source.span(mid, token.span.end).expect("valid span"),
        );
        self.tokens[index] = first;
        self.tokens.insert(index + 1, second);
        self.splits.push((index, token));
    }

    // ----- diagnostics -----

    fn describe(token: &Token) -> String {
        match token.kind {
            TokenKind::Newline => "fin de ligne".to_string(),
            TokenKind::Eof => "fin de fichier".to_string(),
            TokenKind::Error => "token invalide".to_string(),
            _ => format!("'{}'", token.lexeme),
        }
    }

    fn error(&mut self, span: Span, cause: impl Into<String>, expected: Option<&str>) {
        let mut diagnostic = Diagnostic::new(DiagnosticPhase::Syntax, span, cause);
        if let Some(expected) = expected {
            diagnostic = diagnostic.with_expected(expected);
        }
        diagnostic = diagnostic.with_found(Self::describe(self.cur()));
        self.diagnostics.push(diagnostic);
    }

    fn expected_error(&mut self, expected: &str) {
        let span = self.cur().span;
        self.error(span, format!("{expected} attendu"), Some(expected));
    }

    fn recover(&mut self, top_level: bool) {
        loop {
            match self.kind() {
                TokenKind::Newline | TokenKind::Eof => return,
                TokenKind::Punctuation(Punctuation::RightBrace) => {
                    if top_level {
                        self.bump();
                    }
                    return;
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    // ----- utilitaires -----

    fn skip_newlines(&mut self) -> usize {
        let mut count = 0;
        while self.at_kind(TokenKind::Newline) {
            self.bump();
            count += 1;
        }
        count
    }

    fn at_line_end(&self) -> bool {
        matches!(
            self.kind(),
            TokenKind::Newline | TokenKind::Eof | TokenKind::Punctuation(Punctuation::RightBrace)
        )
    }

    fn expect_punct(&mut self, punct: Punctuation, what: &str) -> Result<Token, ()> {
        if self.at_punct(punct) {
            Ok(self.bump())
        } else {
            self.expected_error(what);
            Err(())
        }
    }

    fn expect_keyword(&mut self, keyword: Keyword, what: &str) -> Result<Token, ()> {
        if self.at_kw(keyword) {
            Ok(self.bump())
        } else {
            self.expected_error(what);
            Err(())
        }
    }

    fn expect_identifier(&mut self, what: &str) -> Result<Identifier, ()> {
        if self.at_kind(TokenKind::Identifier) {
            let token = self.bump();
            Ok(Identifier {
                name: token.lexeme.clone(),
                span: token.span,
            })
        } else {
            self.expected_error(what);
            Err(())
        }
    }

    // ----- fichier source -----

    fn parse_file(&mut self) -> AstFile {
        let file_start = self.tokens.first().map(|t| t.span.start).unwrap_or(0);
        self.skip_newlines();

        let mut items = Vec::new();
        loop {
            self.skip_newlines();
            if self.at_kind(TokenKind::Eof) {
                break;
            }
            match self.parse_top_level_item() {
                Ok(item) => {
                    items.push(item);
                    if self.skip_newlines() == 0 && !self.at_kind(TokenKind::Eof) {
                        self.expected_error("retour à la ligne entre les déclarations");
                        self.recover(true);
                    }
                }
                Err(()) => self.recover(true),
            }
        }

        AstFile {
            span: self.span_from(file_start, self.last_end.max(file_start)),
            items,
            visible_interfaces: None,
        }
    }

    fn parse_mod_decl(&mut self) -> Result<ModDecl, ()> {
        let start = self.expect_keyword(Keyword::Mod, "'mod'")?.span.start;
        let name = self.expect_identifier("nom de module")?;
        self.expect_punct(Punctuation::Semicolon, "';' après la déclaration de module")?;
        Ok(ModDecl {
            span: self.node_span(start),
            name,
        })
    }

    fn parse_path(&mut self) -> Result<Path, ()> {
        let first = self.expect_path_segment()?;
        let start = first.span.start;
        let mut segments = vec![PathSegment {
            name: first.name,
            span: first.span,
        }];
        while self.at_punct(Punctuation::DoubleColon) {
            self.bump();
            let segment = self.expect_path_segment()?;
            segments.push(PathSegment {
                name: segment.name,
                span: segment.span,
            });
        }
        Ok(Path {
            span: self.span_from(start, self.last_end),
            segments,
        })
    }

    fn expect_path_segment(&mut self) -> Result<Identifier, ()> {
        if self.at_kind(TokenKind::Identifier) || self.at_kw(Keyword::SelfValue) {
            let token = self.bump();
            Ok(Identifier {
                name: token.lexeme,
                span: token.span,
            })
        } else {
            self.expected_error("segment de chemin");
            Err(())
        }
    }

    // ----- déclarations de premier niveau -----

    fn parse_top_level_item(&mut self) -> Result<TopLevelItem, ()> {
        let start = self.cur().span.start;
        let attributes = self.parse_attributes()?;
        let has_attributes = !attributes.is_empty();

        let item = if self.at_kw(Keyword::Mod) {
            if has_attributes {
                self.expected_error("'struct' ou 'fn' après les attributs");
                return Err(());
            }
            TopLevelItem::Mod(self.parse_mod_decl()?)
        } else if self.at_kw(Keyword::Use) {
            if has_attributes {
                self.expected_error("'struct' ou 'fn' après les attributs");
                return Err(());
            }
            TopLevelItem::Use(self.parse_use_decl(start)?)
        } else if self.at_kw(Keyword::Struct) {
            TopLevelItem::Struct(self.parse_struct_decl(start, attributes)?)
        } else if self.at_kw(Keyword::Enum) {
            if has_attributes {
                self.expected_error("'struct' ou 'fn' après les attributs");
                return Err(());
            }
            TopLevelItem::Enum(self.parse_enum_decl(start)?)
        } else if self.at_kw(Keyword::Interface) {
            if has_attributes {
                self.expected_error("'struct' ou 'fn' après les attributs");
                return Err(());
            }
            TopLevelItem::Interface(self.parse_interface_decl(start)?)
        } else if self.at_kw(Keyword::Impl) {
            if has_attributes {
                self.expected_error("'struct' ou 'fn' après les attributs");
                return Err(());
            }
            TopLevelItem::Impl(self.parse_impl_decl(start)?)
        } else if self.at_kw(Keyword::Fn)
            || self.at_kw(Keyword::Async)
            || self.at_kw(Keyword::Unsafe)
        {
            TopLevelItem::Function(self.parse_function_decl(start, attributes)?)
        } else {
            self.expected_error("déclaration de premier niveau");
            return Err(());
        };
        Ok(item)
    }

    fn parse_attributes(&mut self) -> Result<Vec<Attribute>, ()> {
        let mut attributes = Vec::new();
        if !self.at_punct(Punctuation::At) {
            return Ok(attributes);
        }
        loop {
            attributes.push(self.parse_attribute()?);
            let checkpoint = self.checkpoint();
            let newlines = self.skip_newlines();
            if newlines > 0 && self.at_punct(Punctuation::At) {
                continue;
            }
            self.restore(checkpoint);
            break;
        }
        if self.skip_newlines() == 0 {
            self.expected_error("retour à la ligne après les attributs");
            return Err(());
        }
        Ok(attributes)
    }

    fn parse_attribute(&mut self) -> Result<Attribute, ()> {
        let start = self.expect_punct(Punctuation::At, "'@'")?.span.start;
        let name = self.expect_identifier("nom d'attribut")?;
        let mut args = Vec::new();
        if self.at_punct(Punctuation::LeftParen) {
            self.bump();
            if !self.at_punct(Punctuation::RightParen) {
                loop {
                    args.push(self.parse_attribute_arg()?);
                    if self.at_punct(Punctuation::Comma) {
                        self.bump();
                        if self.at_punct(Punctuation::RightParen) {
                            break;
                        }
                        continue;
                    }
                    break;
                }
            }
            self.expect_punct(Punctuation::RightParen, "')'")?;
        }
        Ok(Attribute {
            span: self.node_span(start),
            name,
            args,
        })
    }

    fn parse_attribute_arg(&mut self) -> Result<AttributeArg, ()> {
        match self.kind() {
            TokenKind::Identifier => {
                let ident = self.expect_identifier("argument d'attribut")?;
                Ok(AttributeArg::Identifier(ident))
            }
            TokenKind::IntegerLiteral => {
                let token = self.bump();
                Ok(AttributeArg::IntegerLiteral(Literal::Integer {
                    text: token.lexeme.clone(),
                    span: token.span,
                }))
            }
            TokenKind::StringLiteral | TokenKind::CStringLiteral => {
                let token = self.bump();
                Ok(AttributeArg::StringLiteral(Literal::String {
                    text: decode_string(&token.lexeme),
                    span: token.span,
                }))
            }
            _ => {
                self.expected_error("identifiant ou littéral dans l'attribut");
                Err(())
            }
        }
    }

    fn parse_use_decl(&mut self, start: usize) -> Result<UseDecl, ()> {
        self.expect_keyword(Keyword::Use, "'use'")?;
        let path = self.parse_path()?;
        let alias = if self.at_kw(Keyword::As) {
            self.bump();
            Some(self.expect_identifier("alias d'import")?)
        } else {
            None
        };
        self.expect_punct(Punctuation::Semicolon, "';' après l'import")?;
        Ok(UseDecl {
            span: self.node_span(start),
            path,
            alias,
        })
    }

    fn parse_struct_decl(
        &mut self,
        start: usize,
        attributes: Vec<Attribute>,
    ) -> Result<StructDecl, ()> {
        self.expect_keyword(Keyword::Struct, "'struct'")?;
        let name = self.expect_identifier("nom de structure")?;
        let type_params = self.parse_type_params()?;
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        let fields = self.parse_member_list(Self::parse_struct_field)?;
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(StructDecl {
            span: self.node_span(start),
            attributes,
            name,
            type_params,
            fields,
        })
    }

    fn parse_struct_field(&mut self) -> Result<StructField, ()> {
        let start = self.cur().span.start;
        let name = self.expect_identifier("nom de champ")?;
        self.expect_punct(Punctuation::Colon, "':'")?;
        let ty = self.parse_type()?;
        Ok(StructField {
            span: self.node_span(start),
            name,
            ty,
        })
    }

    fn parse_enum_decl(&mut self, start: usize) -> Result<EnumDecl, ()> {
        self.expect_keyword(Keyword::Enum, "'enum'")?;
        let name = self.expect_identifier("nom d'enum")?;
        let type_params = self.parse_type_params()?;
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        let variants = self.parse_member_list(Self::parse_enum_variant)?;
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(EnumDecl {
            span: self.node_span(start),
            name,
            type_params,
            variants,
        })
    }

    fn parse_enum_variant(&mut self) -> Result<EnumVariant, ()> {
        let start = self.cur().span.start;
        let name = self.expect_identifier("nom de variante")?;
        let fields = if self.at_punct(Punctuation::LeftParen) {
            self.bump();
            let types = self.parse_type_list()?;
            self.expect_punct(Punctuation::RightParen, "')'")?;
            Some(types)
        } else {
            None
        };
        Ok(EnumVariant {
            span: self.node_span(start),
            name,
            fields,
        })
    }

    fn parse_type_list(&mut self) -> Result<Vec<Type>, ()> {
        let mut types = Vec::new();
        if self.at_punct(Punctuation::RightParen) {
            return Ok(types);
        }
        loop {
            types.push(self.parse_type()?);
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                if self.at_punct(Punctuation::RightParen) {
                    break;
                }
                continue;
            }
            break;
        }
        Ok(types)
    }

    /// `interface Nom<P> { fn requise(&self) -> R \n fn fournie(&self) { … } }`
    fn parse_interface_decl(&mut self, start: usize) -> Result<InterfaceDecl, ()> {
        self.expect_keyword(Keyword::Interface, "'interface'")?;
        let name = self.expect_identifier("nom d'interface")?;
        let type_params = self.parse_type_params()?;
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        self.skip_newlines();
        let mut methods = Vec::new();
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            match self.parse_method_decl() {
                Ok(method) => methods.push(method),
                Err(()) => self.recover(false),
            }
            if self.at_punct(Punctuation::RightBrace) || self.at_kind(TokenKind::Eof) {
                break;
            }
            if self.skip_newlines() == 0 {
                self.expected_error("retour à la ligne entre les méthodes");
                self.recover(false);
            }
        }
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(InterfaceDecl {
            span: self.node_span(start),
            name,
            type_params,
            methods,
        })
    }

    fn parse_impl_decl(&mut self, start: usize) -> Result<ImplDecl, ()> {
        self.expect_keyword(Keyword::Impl, "'impl'")?;
        let type_params = self.parse_type_params()?;
        let first = self.parse_type()?;
        // `impl Interface for Type` : le premier type était l'interface
        let (interface, ty) = if self.at_kw(Keyword::For) {
            self.bump();
            (Some(first), self.parse_type()?)
        } else {
            (None, first)
        };
        let mut type_params = type_params;
        self.parse_where_clause(&mut type_params)?;
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        self.skip_newlines();
        let mut methods = Vec::new();
        let outer_impl_params = std::mem::replace(
            &mut self.impl_params,
            type_params
                .iter()
                .filter_map(|param| match param {
                    TypeParam::Ident(name, _) => Some(name.name.clone()),
                    TypeParam::Lifetime(_) => None,
                })
                .collect(),
        );
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            match self.parse_method_decl() {
                Ok(method) => methods.push(method),
                Err(()) => self.recover(false),
            }
            if self.at_punct(Punctuation::RightBrace) || self.at_kind(TokenKind::Eof) {
                break;
            }
            if self.skip_newlines() == 0 {
                self.expected_error("retour à la ligne entre les méthodes");
                self.recover(false);
            }
        }
        self.impl_params = outer_impl_params;
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(ImplDecl {
            span: self.node_span(start),
            type_params,
            interface,
            ty,
            methods,
        })
    }

    fn parse_method_decl(&mut self) -> Result<FunctionDecl, ()> {
        let start = self.cur().span.start;
        let attributes = self.parse_attributes()?;
        self.parse_function_tail(start, attributes)
    }

    fn parse_function_decl(
        &mut self,
        start: usize,
        attributes: Vec<Attribute>,
    ) -> Result<FunctionDecl, ()> {
        self.parse_function_tail(start, attributes)
    }

    fn parse_function_tail(
        &mut self,
        start: usize,
        attributes: Vec<Attribute>,
    ) -> Result<FunctionDecl, ()> {
        let mut is_async = false;
        let mut is_unsafe = false;
        if self.at_kw(Keyword::Async) {
            self.bump();
            is_async = true;
        }
        if self.at_kw(Keyword::Unsafe) {
            self.bump();
            is_unsafe = true;
        }
        self.expect_keyword(Keyword::Fn, "'fn'")?;
        let name = self.expect_identifier("nom de fonction")?;
        let mut type_params = self.parse_type_params()?;
        self.expect_punct(Punctuation::LeftParen, "'('")?;
        let params = self.parse_parameter_list()?;
        self.expect_punct(Punctuation::RightParen, ")")?;
        let return_type = if self.at_punct(Punctuation::Arrow) {
            self.bump();
            Some(self.parse_type()?)
        } else {
            None
        };
        self.parse_where_clause(&mut type_params)?;
        let body = if self.at_punct(Punctuation::LeftBrace) {
            Some(self.parse_block()?)
        } else {
            None
        };
        Ok(FunctionDecl {
            span: self.node_span(start),
            attributes,
            is_async,
            is_unsafe,
            name,
            type_params,
            params,
            return_type,
            body,
        })
    }

    fn parse_parameter_list(&mut self) -> Result<Vec<Param>, ()> {
        let mut params = Vec::new();
        if self.at_punct(Punctuation::RightParen) {
            return Ok(params);
        }
        loop {
            params.push(self.parse_parameter()?);
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                if self.at_punct(Punctuation::RightParen) {
                    break;
                }
                continue;
            }
            break;
        }
        Ok(params)
    }

    fn parse_parameter(&mut self) -> Result<Param, ()> {
        let start = self.cur().span.start;
        if self.at_punct(Punctuation::Ampersand) || self.at_kw(Keyword::SelfValue) {
            let receiver = self.parse_receiver()?;
            return Ok(Param {
                span: self.node_span(start),
                kind: ParamKind::Receiver(receiver),
            });
        }
        let name = self.expect_identifier("paramètre")?;
        self.expect_punct(Punctuation::Colon, "':'")?;
        let ty = self.parse_type()?;
        Ok(Param {
            span: self.node_span(start),
            kind: ParamKind::Named { name, ty },
        })
    }

    fn parse_receiver(&mut self) -> Result<Receiver, ()> {
        let start = self.cur().span.start;
        if self.at_kw(Keyword::SelfValue) {
            self.bump();
            return Ok(Receiver {
                span: self.node_span(start),
                lifetime: None,
                kind: ReceiverKind::Value,
            });
        }
        self.expect_punct(Punctuation::Ampersand, "'&'")?;
        let lifetime = self.parse_lifetime()?;
        let mutable = if self.at_kw(Keyword::Mut) {
            self.bump();
            true
        } else {
            false
        };
        self.expect_keyword(Keyword::SelfValue, "'self'")?;
        Ok(Receiver {
            span: self.node_span(start),
            lifetime,
            kind: ReceiverKind::Ref { mutable },
        })
    }

    fn parse_lifetime(&mut self) -> Result<Option<Lifetime>, ()> {
        if self.at_kind(TokenKind::Lifetime) {
            let token = self.bump();
            let name = token.lexeme.trim_start_matches('\'').to_string();
            Ok(Some(Lifetime {
                name,
                span: token.span,
            }))
        } else {
            Ok(None)
        }
    }

    // ----- paramètres et arguments de type -----

    fn parse_type_params(&mut self) -> Result<Vec<TypeParam>, ()> {
        if !self.at_punct(Punctuation::Less) {
            return Ok(Vec::new());
        }
        self.bump();
        let mut params = Vec::new();
        loop {
            params.push(self.parse_type_param()?);
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                if self.at_type_close() {
                    break;
                }
                continue;
            }
            break;
        }
        self.expect_type_close("'>'")?;
        Ok(params)
    }

    /// `where T: Interface + Autre<A>, U: Troisième` : sucre pour les bornes
    /// `fn f<T: Interface + Autre<A>, U: Troisième>`. Chaque borne est ajoutée
    /// au paramètre de type du même nom, déclaré dans la même liste. La clause
    /// peut commencer sur la ligne suivante.
    fn parse_where_clause(&mut self, type_params: &mut [TypeParam]) -> Result<(), ()> {
        // `where` éventuellement sur une ligne à part : sans lui, les fins de
        // ligne qui suivent (fonction sans corps, `{` plus bas) sont conservées
        let checkpoint = self.checkpoint();
        self.skip_newlines();
        if !self.at_kw(Keyword::Where) {
            self.restore(checkpoint);
            return Ok(());
        }
        self.bump();
        loop {
            self.skip_newlines();
            if self.at_punct(Punctuation::LeftBrace) {
                break;
            }
            let name = self.expect_identifier("paramètre de type après 'where'")?;
            if !self.at_punct(Punctuation::Colon) {
                self.error(
                    self.cur().span,
                    "seule une borne `T: Interface` est acceptée dans une clause `where`",
                    Some("':'"),
                );
                return Err(());
            }
            self.bump();
            let mut bounds = Vec::new();
            loop {
                bounds.push(self.parse_type()?);
                if self.at_punct(Punctuation::Plus) {
                    self.bump();
                    continue;
                }
                break;
            }
            let target = type_params.iter_mut().find_map(|param| match param {
                TypeParam::Ident(declared, existing) if declared.name == name.name => {
                    Some(existing)
                }
                _ => None,
            });
            match target {
                Some(existing) => existing.extend(bounds),
                None if self.impl_params.contains(&name.name) => {
                    self.diagnostics.push(
                        Diagnostic::new(
                            DiagnosticPhase::Syntax,
                            name.span,
                            format!(
                                "'{}' est un paramètre de l'`impl` : la borne se pose sur l'`impl`",
                                name.name
                            ),
                        )
                        .with_help(
                            "écrire `impl<T: Interface> …` ou `impl<T> … where T: Interface`",
                        ),
                    );
                }
                None => {
                    self.diagnostics.push(
                        Diagnostic::new(
                            DiagnosticPhase::Syntax,
                            name.span,
                            format!(
                                "paramètre de type '{}' inconnu dans la clause `where`",
                                name.name
                            ),
                        )
                        .with_help(
                            "le paramètre doit être déclaré dans la liste `<…>` de cet élément",
                        ),
                    );
                }
            }
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                continue;
            }
            break;
        }
        // `{` sur la ligne suivante, comme `where` : fins de ligne avalées
        // seulement si le corps commence bien là
        let checkpoint = self.checkpoint();
        self.skip_newlines();
        if !self.at_punct(Punctuation::LeftBrace) {
            self.restore(checkpoint);
        }
        Ok(())
    }

    fn parse_type_param(&mut self) -> Result<TypeParam, ()> {
        if self.at_kind(TokenKind::Lifetime) {
            Ok(TypeParam::Lifetime(
                self.parse_lifetime()?.expect("lifetime présent"),
            ))
        } else {
            let name = self.expect_identifier("paramètre de type")?;
            // bornes : `T: Interface + Autre<A>`
            let mut bounds = Vec::new();
            if self.at_punct(Punctuation::Colon) {
                self.bump();
                loop {
                    bounds.push(self.parse_type()?);
                    if self.at_punct(Punctuation::Plus) {
                        self.bump();
                        continue;
                    }
                    break;
                }
            }
            Ok(TypeParam::Ident(name, bounds))
        }
    }

    fn parse_type_args_after_lt(&mut self) -> Result<Vec<TypeArg>, ()> {
        let mut args = Vec::new();
        loop {
            args.push(self.parse_type_arg()?);
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                if self.at_type_close() {
                    break;
                }
                continue;
            }
            break;
        }
        self.expect_type_close("'>'")?;
        Ok(args)
    }

    fn parse_type_arg(&mut self) -> Result<TypeArg, ()> {
        if self.at_kind(TokenKind::Lifetime) {
            Ok(TypeArg::Lifetime(
                self.parse_lifetime()?.expect("lifetime présent"),
            ))
        } else {
            Ok(TypeArg::Type(self.parse_type()?))
        }
    }

    fn at_type_close(&self) -> bool {
        self.at_punct(Punctuation::Greater) || self.at_punct(Punctuation::ShiftRight)
    }

    fn expect_type_close(&mut self, what: &str) -> Result<(), ()> {
        if self.at_punct(Punctuation::Greater) {
            self.bump();
            return Ok(());
        }
        if self.at_punct(Punctuation::ShiftRight) {
            self.split_shift_right();
            self.bump();
            return Ok(());
        }
        self.expected_error(what);
        Err(())
    }

    // ----- types -----

    fn parse_type(&mut self) -> Result<Type, ()> {
        let start = self.cur().span.start;
        match self.kind() {
            TokenKind::Keyword(Keyword::Void) => {
                let token = self.bump();
                Ok(Type::Void { span: token.span })
            }
            TokenKind::Keyword(Keyword::Bool) => {
                let token = self.bump();
                Ok(Type::Bool { span: token.span })
            }
            TokenKind::Keyword(Keyword::Char) => {
                let token = self.bump();
                Ok(Type::Char { span: token.span })
            }
            TokenKind::Keyword(Keyword::SelfType) => {
                let token = self.bump();
                Ok(Type::SelfType { span: token.span })
            }
            // `dyn Interface<A>` : objet-interface (derrière une référence)
            TokenKind::Keyword(Keyword::Dyn) => {
                self.bump();
                let interface = self.parse_type()?;
                if !matches!(interface, Type::Path { .. }) {
                    let span = interface.span();
                    self.error(span, "une interface est attendue après `dyn`", None);
                    return Err(());
                }
                Ok(Type::Dyn {
                    interface: Box::new(interface),
                    span: self.node_span(start),
                })
            }
            // `fn(A, B) -> R` : pointeur de fonction (sans capture)
            TokenKind::Keyword(Keyword::Fn) => self.parse_fn_ptr_type(start, false),
            // `extern fn(A) -> R` : pointeur de fonction C (`extern` n'est un
            // mot réservé que devant `fn`, en position de type)
            TokenKind::Identifier
                if self.cur().lexeme == "extern"
                    && self
                        .tokens
                        .get(self.pos + 1)
                        .is_some_and(|t| t.kind == TokenKind::Keyword(Keyword::Fn)) =>
            {
                self.bump();
                self.parse_fn_ptr_type(start, true)
            }
            // `&&T` : le lexeur produit `&&` ; c'est une référence vers une
            // référence, on coupe en deux `&`
            TokenKind::Punctuation(Punctuation::AmpersandAmpersand) => {
                self.split_double(Punctuation::Ampersand, "&");
                self.parse_type()
            }
            TokenKind::Punctuation(Punctuation::Ampersand) => {
                self.bump();
                let lifetime = self.parse_lifetime()?;
                let mutable = if self.at_kw(Keyword::Mut) {
                    self.bump();
                    true
                } else {
                    false
                };
                let inner = self.parse_type()?;
                Ok(Type::Ref {
                    lifetime,
                    mutable,
                    inner: Box::new(inner),
                    span: self.node_span(start),
                })
            }
            TokenKind::Punctuation(Punctuation::Star) => {
                self.bump();
                let mutable = if self.at_kw(Keyword::Mut) {
                    self.bump();
                    true
                } else if self.at_kw(Keyword::Const) {
                    self.bump();
                    false
                } else {
                    self.expected_error("'const' ou 'mut'");
                    return Err(());
                };
                let inner = self.parse_type()?;
                Ok(Type::RawPtr {
                    mutable,
                    inner: Box::new(inner),
                    span: self.node_span(start),
                })
            }
            TokenKind::Punctuation(Punctuation::LeftBracket) => self.parse_array_type(start),
            TokenKind::Identifier => self.parse_named_type(),
            _ => {
                self.expected_error("type");
                Err(())
            }
        }
    }

    /// `fn(A, B) -> R` : type pointeur de fonction (le mot-clé `fn` est le
    /// jeton courant ; `c_abi` : précédé de `extern`).
    fn parse_fn_ptr_type(&mut self, start: usize, c_abi: bool) -> Result<Type, ()> {
        self.bump();
        self.expect_punct(Punctuation::LeftParen, "'('")?;
        let mut params = Vec::new();
        if !self.at_punct(Punctuation::RightParen) {
            loop {
                params.push(self.parse_type()?);
                if self.at_punct(Punctuation::Comma) {
                    self.bump();
                    if self.at_punct(Punctuation::RightParen) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect_punct(Punctuation::RightParen, "')'")?;
        let ret = if self.at_punct(Punctuation::Arrow) {
            self.bump();
            Some(Box::new(self.parse_type()?))
        } else {
            None
        };
        Ok(Type::FnPtr {
            params,
            ret,
            c_abi,
            span: self.node_span(start),
        })
    }

    /// `[T; N]` : type tableau de taille fixe (le `[` est le jeton courant).
    fn parse_array_type(&mut self, start: usize) -> Result<Type, ()> {
        self.bump();
        let elem = self.parse_type()?;
        self.expect_punct(Punctuation::Semicolon, "';'")?;
        let len_token = if self.at_kind(TokenKind::IntegerLiteral) {
            self.bump()
        } else {
            self.expected_error("taille de tableau");
            return Err(());
        };
        self.expect_punct(Punctuation::RightBracket, "']'")?;
        Ok(Type::Array {
            elem: Box::new(elem),
            len: len_token.lexeme.clone(),
            len_span: len_token.span,
            span: self.node_span(start),
        })
    }

    /// Type désigné par un identifiant : primitif numérique ou textuel, sinon
    /// chemin de type.
    fn parse_named_type(&mut self) -> Result<Type, ()> {
        let name = self.cur().lexeme.clone();
        match name.as_str() {
            "i8" | "i16" | "i32" | "i64" | "i128" | "u8" | "u16" | "u32" | "u64" | "u128"
            | "isize" | "usize" => {
                let token = self.bump();
                Ok(Type::Int {
                    name: token.lexeme.clone(),
                    span: token.span,
                })
            }
            "f32" | "f64" => {
                let token = self.bump();
                Ok(Type::Float {
                    name: token.lexeme.clone(),
                    span: token.span,
                })
            }
            "string" => {
                let token = self.bump();
                Ok(Type::String { span: token.span })
            }
            "str" => {
                let token = self.bump();
                Ok(Type::Str { span: token.span })
            }
            _ => self.parse_path_type(),
        }
    }

    fn parse_path_type(&mut self) -> Result<Type, ()> {
        let path = self.parse_path()?;
        let mut type_args = Vec::new();
        if self.at_punct(Punctuation::Less) {
            let checkpoint = self.checkpoint();
            self.bump();
            match self.parse_type_args_after_lt() {
                Ok(args) => type_args = args,
                Err(()) => self.restore(checkpoint),
            }
        }
        Ok(Type::Path { path, type_args })
    }

    // ----- listes à séparateurs (member_sep) -----

    fn parse_member_list<T>(&mut self, item: fn(&mut Self) -> Result<T, ()>) -> Result<Vec<T>, ()> {
        self.skip_newlines();
        let mut items = Vec::new();
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            items.push(item(self)?);
            let checkpoint = self.checkpoint();
            let had_newline = self.skip_newlines() > 0;
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                self.skip_newlines();
                if self.at_punct(Punctuation::RightBrace) {
                    break;
                }
                continue;
            }
            if self.at_punct(Punctuation::RightBrace) {
                break;
            }
            if had_newline {
                continue;
            }
            self.restore(checkpoint);
            self.expected_error("séparateur entre les membres");
            self.recover(false);
        }
        Ok(items)
    }

    // ----- blocs et instructions -----

    fn parse_block(&mut self) -> Result<Block, ()> {
        let start = self.expect_punct(Punctuation::LeftBrace, "'{'")?.span.start;
        self.skip_newlines();
        let mut statements = Vec::new();
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            match self.parse_statement() {
                Ok(statement) => statements.push(statement),
                Err(()) => self.recover(false),
            }
            let newlines = self.skip_newlines();
            if self.at_punct(Punctuation::RightBrace) || self.at_kind(TokenKind::Eof) {
                break;
            }
            if newlines == 0 {
                self.expected_error("retour à la ligne entre les instructions");
                self.recover(false);
            }
        }
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(Block {
            span: self.node_span(start),
            statements,
        })
    }

    fn parse_statement(&mut self) -> Result<Statement, ()> {
        let start = self.cur().span.start;
        if self.at_kw(Keyword::If) {
            return self.parse_if_statement(start);
        }
        let kind = match self.kind() {
            TokenKind::Keyword(Keyword::Let) => self.parse_let_stmt()?,
            TokenKind::Keyword(Keyword::Return) => self.parse_return_stmt()?,
            TokenKind::Keyword(Keyword::While) => self.parse_while_stmt()?,
            TokenKind::Keyword(Keyword::For) => self.parse_for_stmt()?,
            TokenKind::Keyword(Keyword::Match) => self.parse_match_stmt()?,
            TokenKind::Keyword(Keyword::Break) => {
                self.bump();
                StatementKind::Break
            }
            TokenKind::Keyword(Keyword::Continue) => {
                self.bump();
                StatementKind::Continue
            }
            TokenKind::Keyword(Keyword::Unsafe) => {
                self.bump();
                StatementKind::UnsafeBlock(self.parse_block()?)
            }
            TokenKind::Keyword(Keyword::Try) => self.parse_try_stmt()?,
            TokenKind::Keyword(Keyword::Raise) => {
                self.bump();
                let value = self.parse_expression(0, false)?;
                StatementKind::Raise { value }
            }
            TokenKind::Keyword(Keyword::Else) | TokenKind::Keyword(Keyword::Except) => {
                self.expected_error("instruction");
                return Err(());
            }
            _ => self.parse_expr_or_assignment()?,
        };
        Ok(Statement {
            span: self.node_span(start),
            kind,
        })
    }

    fn parse_if_statement(&mut self, start: usize) -> Result<Statement, ()> {
        self.expect_keyword(Keyword::If, "'if'")?;
        let condition = self.parse_expression(0, true)?;
        let then_branch = self.parse_block()?;
        let else_branch = if self.at_kw(Keyword::Else) {
            self.bump();
            if self.at_kw(Keyword::If) {
                let nested_start = self.cur().span.start;
                let nested = self.parse_if_statement(nested_start)?;
                Some(ElseBranch::If(Box::new(nested)))
            } else {
                Some(ElseBranch::Block(self.parse_block()?))
            }
        } else {
            None
        };
        Ok(Statement {
            span: self.node_span(start),
            kind: StatementKind::If {
                condition,
                then_branch,
                else_branch,
            },
        })
    }

    fn parse_let_stmt(&mut self) -> Result<StatementKind, ()> {
        self.expect_keyword(Keyword::Let, "'let'")?;
        let mutable = if self.at_kw(Keyword::Mut) {
            self.bump();
            true
        } else {
            false
        };
        let name = self.expect_identifier("nom de variable")?;
        let ty = if self.at_punct(Punctuation::Colon) {
            self.bump();
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect_punct(Punctuation::Assign, "'='")?;
        let value = self.parse_expression(0, false)?;
        Ok(StatementKind::Let {
            mutable,
            name,
            ty,
            value,
        })
    }

    fn parse_return_stmt(&mut self) -> Result<StatementKind, ()> {
        self.expect_keyword(Keyword::Return, "'return'")?;
        let value = if self.at_line_end() {
            None
        } else {
            Some(self.parse_expression(0, false)?)
        };
        Ok(StatementKind::Return { value })
    }

    fn parse_while_stmt(&mut self) -> Result<StatementKind, ()> {
        self.expect_keyword(Keyword::While, "'while'")?;
        let condition = self.parse_expression(0, true)?;
        let body = self.parse_block()?;
        Ok(StatementKind::While { condition, body })
    }

    fn parse_for_stmt(&mut self) -> Result<StatementKind, ()> {
        let for_start = self.cur().span.start;
        self.expect_keyword(Keyword::For, "'for'")?;
        let name = self.expect_identifier("variable de boucle")?;
        self.expect_keyword(Keyword::In, "'in'")?;
        let iterable = self.parse_expression(0, true)?;
        // `for x in expr { … }` (pas de `..`) : boucle sur un itérateur
        if !self.at_punct(Punctuation::DotDot) {
            let body = self.parse_block()?;
            return Ok(self.iterator_loop(for_start, name, iterable, body));
        }
        self.expect_punct(Punctuation::DotDot, "'..'")?;
        let end = self.parse_expression(0, true)?;
        let body = self.parse_block()?;
        Ok(StatementKind::For {
            name,
            iterable,
            end,
            body,
        })
    }

    /// `for x in it { corps }` (nova.md §23.47) devient
    ///
    /// ```text
    /// if true {
    ///     let mut __nova_it_N = it
    ///     while true {
    ///         match __nova_it_N.next@std.iter.Iterator() {
    ///             Some(x) => { corps }
    ///             None => { break }
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// L'`if true` borne la durée de vie de l'itérateur à la boucle (il est
    /// détruit à sa sortie) sans nouvelle forme de bloc ; `break`/`continue` du
    /// corps agissent sur le `while`. Les étendues sont synthétiques et fixées
    /// pour que `selfhost/parser.nx` produise exactement les mêmes nœuds :
    /// instruction `let` = `for`…fin de l'itérable ; `if`/`while`/`match`/bras de
    /// `Some` = tout le `for` ; le reste = l'itérable (ou son début / sa fin).
    fn iterator_loop(
        &self,
        for_start: usize,
        name: Identifier,
        iterable: Expr,
        body: Block,
    ) -> StatementKind {
        let it_start = iterable.span.start;
        let it_end = iterable.span.end;
        let whole = self.span_from(for_start, body.span.end);
        let head = self.span_from(for_start, it_end);
        let at_start = self.span_from(it_start, it_start);
        let at_end = self.span_from(it_end, it_end);
        let iterable_span = iterable.span;
        let hidden = format!("__nova_it_{for_start}");
        let path_to = |span: Span, text: &str| Path {
            span,
            segments: vec![PathSegment {
                name: text.to_string(),
                span,
            }],
        };
        let hidden_path = |span: Span| Expr {
            span,
            kind: ExprKind::Path(path_to(span, &hidden)),
        };
        let true_literal = |span: Span| Expr {
            span,
            kind: ExprKind::Literal(Literal::Bool { value: true, span }),
        };
        let next_call = Expr {
            span: iterable_span,
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    span: iterable_span,
                    kind: ExprKind::FieldAccess {
                        base: Box::new(hidden_path(at_start)),
                        field: Identifier {
                            name: "next@std.iter.Iterator".to_string(),
                            span: at_end,
                        },
                    },
                }),
                type_args: Vec::new(),
                args: Vec::new(),
            },
        };
        let some_arm = MatchArm {
            span: whole,
            pattern: Pattern::TupleVariant {
                path: path_to(at_start, "Some"),
                args: vec![Pattern::Binding { name: name.clone() }],
                span: name.span,
            },
            guard: None,
            body: MatchArmBody::Block(body),
        };
        let none_arm = MatchArm {
            span: iterable_span,
            pattern: Pattern::Binding {
                name: Identifier {
                    name: "None".to_string(),
                    span: at_end,
                },
            },
            guard: None,
            body: MatchArmBody::Block(Block {
                span: iterable_span,
                statements: vec![Statement {
                    span: at_end,
                    kind: StatementKind::Break,
                }],
            }),
        };
        let matching = Statement {
            span: whole,
            kind: StatementKind::Match {
                scrutinee: next_call,
                arms: vec![some_arm, none_arm],
            },
        };
        let looping = Statement {
            span: whole,
            kind: StatementKind::While {
                condition: true_literal(at_start),
                body: Block {
                    span: whole,
                    statements: vec![matching],
                },
            },
        };
        let binding = Statement {
            span: head,
            kind: StatementKind::Let {
                mutable: true,
                name: Identifier {
                    name: hidden.clone(),
                    span: iterable_span,
                },
                ty: None,
                value: iterable,
            },
        };
        StatementKind::If {
            condition: true_literal(at_start),
            then_branch: Block {
                span: whole,
                statements: vec![binding, looping],
            },
            else_branch: None,
        }
    }

    fn parse_match_stmt(&mut self) -> Result<StatementKind, ()> {
        self.expect_keyword(Keyword::Match, "'match'")?;
        let scrutinee = self.parse_expression(0, true)?;
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        self.skip_newlines();
        let mut arms = Vec::new();
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            arms.push(self.parse_match_arm()?);
            let checkpoint = self.checkpoint();
            let had_newline = self.skip_newlines() > 0;
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                self.skip_newlines();
                if self.at_punct(Punctuation::RightBrace) {
                    break;
                }
                continue;
            }
            if self.at_punct(Punctuation::RightBrace) {
                break;
            }
            if had_newline {
                continue;
            }
            self.restore(checkpoint);
            self.expected_error("séparateur entre les bras de 'match'");
            self.recover(false);
        }
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(StatementKind::Match { scrutinee, arms })
    }

    fn parse_match_arm(&mut self) -> Result<MatchArm, ()> {
        let start = self.cur().span.start;
        let pattern = self.parse_pattern()?;
        let guard = if self.at_kw(Keyword::If) {
            self.bump();
            Some(self.parse_expression(0, false)?)
        } else {
            None
        };
        self.expect_punct(Punctuation::FatArrow, "'=>'")?;
        let body = if self.at_punct(Punctuation::LeftBrace) {
            MatchArmBody::Block(self.parse_block()?)
        } else {
            MatchArmBody::Expr(self.parse_expression(0, false)?)
        };
        Ok(MatchArm {
            span: self.node_span(start),
            pattern,
            guard,
            body,
        })
    }

    /// `{ a, b: motif, .. }` après le chemin d'un motif de structure.
    fn parse_struct_pattern(&mut self, path: Path) -> Result<Pattern, ()> {
        let start = path.span.start;
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        self.skip_newlines();
        let mut fields = Vec::new();
        let mut rest = false;
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            if self.at_punct(Punctuation::DotDot) {
                self.bump();
                rest = true;
                self.skip_newlines();
                break;
            }
            let name = self.expect_identifier("nom de champ")?;
            let pattern = if self.at_punct(Punctuation::Colon) {
                self.bump();
                self.parse_pattern()?
            } else {
                Pattern::Binding { name: name.clone() }
            };
            fields.push(FieldPattern { name, pattern });
            self.skip_newlines();
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                self.skip_newlines();
                continue;
            }
            break;
        }
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(Pattern::Struct {
            span: self.node_span(start),
            path,
            fields,
            rest,
        })
    }

    /// Littéral d'un motif, éventuellement négatif (`-1`, `-2.5`) : le
    /// signe est collé au texte du littéral, son étendue couvre les deux.
    fn parse_pattern_literal(&mut self) -> Result<Literal, ()> {
        if self.at_punct(Punctuation::Minus) {
            let minus = self.bump();
            let token = self.cur().clone();
            if !matches!(
                token.kind,
                TokenKind::IntegerLiteral | TokenKind::FloatLiteral
            ) {
                self.expected_error("littéral numérique");
                return Err(());
            }
            self.bump();
            let span = self.span_from(minus.span.start, token.span.end);
            let text = format!("-{}", token.lexeme);
            return Ok(if token.kind == TokenKind::IntegerLiteral {
                Literal::Integer { text, span }
            } else {
                Literal::Float { text, span }
            });
        }
        let token = self.bump();
        Ok(literal_from_token(&token))
    }

    /// `début..fin` ou `début..=fin` (nova.md §23.18) : bornes entières ou
    /// `char`, de même nature ; `..=` est lu comme `..` suivi d'un `=` collé.
    fn parse_range_pattern(&mut self, start: Literal) -> Result<Pattern, ()> {
        let first = literal_span(&start).start;
        if !matches!(start, Literal::Integer { .. } | Literal::Char { .. }) {
            let span = literal_span(&start);
            self.error(
                span,
                "une plage de motif exige des bornes entières ou char",
                Some("borne entière ou char"),
            );
            return Err(());
        }
        let dots = self.bump();
        let mut inclusive = false;
        if self.at_punct(Punctuation::Assign) && self.cur().span.start == dots.span.end {
            self.bump();
            inclusive = true;
        }
        let integer = matches!(start, Literal::Integer { .. });
        let fits = match self.kind() {
            TokenKind::IntegerLiteral | TokenKind::Punctuation(Punctuation::Minus) => integer,
            TokenKind::CharLiteral => !integer,
            _ => false,
        };
        if !fits {
            self.expected_error(if integer {
                "borne entière"
            } else {
                "borne char"
            });
            return Err(());
        }
        let end = self.parse_pattern_literal()?;
        if !matches!(end, Literal::Integer { .. } | Literal::Char { .. }) {
            self.error(
                literal_span(&end),
                "une plage de motif exige des bornes entières ou char",
                Some("borne entière ou char"),
            );
            return Err(());
        }
        Ok(Pattern::Range {
            span: self.node_span(first),
            start,
            end,
            inclusive,
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, ()> {
        let token = self.cur().clone();
        match token.kind {
            TokenKind::Underscore => {
                self.bump();
                Ok(Pattern::Wildcard { span: token.span })
            }
            TokenKind::IntegerLiteral
            | TokenKind::FloatLiteral
            | TokenKind::StringLiteral
            | TokenKind::CStringLiteral
            | TokenKind::CharLiteral
            | TokenKind::Punctuation(Punctuation::Minus) => {
                let literal = self.parse_pattern_literal()?;
                if self.at_punct(Punctuation::DotDot) {
                    return self.parse_range_pattern(literal);
                }
                Ok(Pattern::Literal {
                    span: literal_span(&literal),
                    literal,
                })
            }
            TokenKind::Keyword(Keyword::True) | TokenKind::Keyword(Keyword::False) => {
                self.bump();
                Ok(Pattern::Literal {
                    literal: Literal::Bool {
                        value: token.lexeme == "true",
                        span: token.span,
                    },
                    span: token.span,
                })
            }
            TokenKind::Identifier => {
                let path = self.parse_path()?;
                if self.at_punct(Punctuation::LeftBrace) {
                    return self.parse_struct_pattern(path);
                }
                if self.at_punct(Punctuation::LeftParen) {
                    self.bump();
                    let mut args = Vec::new();
                    if !self.at_punct(Punctuation::RightParen) {
                        loop {
                            args.push(self.parse_pattern()?);
                            if self.at_punct(Punctuation::Comma) {
                                self.bump();
                                if self.at_punct(Punctuation::RightParen) {
                                    break;
                                }
                                continue;
                            }
                            break;
                        }
                    }
                    self.expect_punct(Punctuation::RightParen, "')'")?;
                    Ok(Pattern::TupleVariant {
                        span: self.node_span(path.span.start),
                        path,
                        args,
                    })
                } else if path.segments.len() == 1 {
                    let segment = &path.segments[0];
                    Ok(Pattern::Binding {
                        name: Identifier {
                            name: segment.name.clone(),
                            span: segment.span,
                        },
                    })
                } else {
                    Ok(Pattern::Path(path))
                }
            }
            _ => {
                self.expected_error("motif");
                Err(())
            }
        }
    }

    fn parse_try_stmt(&mut self) -> Result<StatementKind, ()> {
        self.expect_keyword(Keyword::Try, "'try'")?;
        let body = self.parse_block()?;
        if self.skip_newlines() == 0 {
            self.expected_error("retour à la ligne avant 'except'");
        }
        let mut handlers = Vec::new();
        while self.at_kw(Keyword::Except) {
            handlers.push(self.parse_except_clause()?);
            let checkpoint = self.checkpoint();
            let newlines = self.skip_newlines();
            if newlines > 0 && self.at_kw(Keyword::Except) {
                continue;
            }
            self.restore(checkpoint);
            break;
        }
        if handlers.is_empty() {
            self.expected_error("clause 'except'");
            return Err(());
        }
        Ok(StatementKind::Try { body, handlers })
    }

    fn parse_except_clause(&mut self) -> Result<ExceptClause, ()> {
        let start = self.expect_keyword(Keyword::Except, "'except'")?.span.start;
        let (ty, binding) = if self.at_punct(Punctuation::LeftBrace) {
            (None, None)
        } else {
            let ty = self.parse_type()?;
            let binding = if self.at_kw(Keyword::As) {
                self.bump();
                Some(self.expect_identifier("nom de liaison")?)
            } else {
                None
            };
            (Some(ty), binding)
        };
        let body = self.parse_block()?;
        Ok(ExceptClause {
            span: self.node_span(start),
            ty,
            binding,
            body,
        })
    }

    fn parse_expr_or_assignment(&mut self) -> Result<StatementKind, ()> {
        let expr = self.parse_expression(0, false)?;
        let op = match self.kind() {
            TokenKind::Punctuation(Punctuation::Assign) => Some(AssignmentOp::Assign),
            TokenKind::Punctuation(Punctuation::PlusAssign) => Some(AssignmentOp::Add),
            TokenKind::Punctuation(Punctuation::MinusAssign) => Some(AssignmentOp::Sub),
            TokenKind::Punctuation(Punctuation::StarAssign) => Some(AssignmentOp::Mul),
            TokenKind::Punctuation(Punctuation::SlashAssign) => Some(AssignmentOp::Div),
            TokenKind::Punctuation(Punctuation::PercentAssign) => Some(AssignmentOp::Rem),
            _ => None,
        };
        if let Some(op) = op {
            if !is_place(&expr) {
                let span = self.cur().span;
                self.error(
                    span,
                    "le côté gauche d'une affectation doit être un emplacement",
                    Some("variable, champ ou indice"),
                );
                return Err(());
            }
            let op_span = self.bump().span;
            let value = self.parse_expression(0, false)?;
            return Ok(StatementKind::Assignment {
                target: expr,
                op,
                op_span,
                value,
            });
        }
        Ok(StatementKind::Expr(expr))
    }

    // ----- expressions (Pratt) -----

    fn parse_expression(&mut self, min_bp: u8, stop_at_brace: bool) -> Result<Expr, ()> {
        let mut lhs = self.parse_prefix(stop_at_brace)?;
        let mut compared = false;
        loop {
            match self.postfix_kind() {
                Some(Postfix::Simple) => {
                    lhs = self.parse_postfix(lhs)?;
                    continue;
                }
                Some(Postfix::GenericCall) => {
                    if let Some(expr) = self.try_generic_call(lhs.clone())? {
                        lhs = expr;
                        continue;
                    }
                }
                None => {}
            }

            let Some((lbp, rbp, op, is_comparison)) = self.binary_op() else {
                break;
            };
            if lbp < min_bp {
                break;
            }
            if is_comparison && compared {
                break;
            }
            let op_span = self.bump().span;
            let rhs = self.parse_expression(rbp, stop_at_brace)?;
            if is_comparison {
                compared = true;
            }
            let span = self.span_from(lhs.span.start, rhs.span.end);
            lhs = Expr {
                span,
                kind: ExprKind::Binary {
                    op,
                    op_span,
                    left: Box::new(lhs),
                    right: Box::new(rhs),
                },
            };
        }
        Ok(lhs)
    }

    fn parse_prefix(&mut self, stop_at_brace: bool) -> Result<Expr, ()> {
        let token = self.cur().clone();
        let start = token.span.start;
        let unary = |parser: &mut Self, op: UnaryOp, expr: Expr| Expr {
            span: parser.node_span(start),
            kind: ExprKind::Unary {
                op,
                op_span: token.span,
                expr: Box::new(expr),
            },
        };
        match token.kind {
            TokenKind::Punctuation(Punctuation::Bang) => {
                self.bump();
                let expr = self.parse_expression(100, stop_at_brace)?;
                Ok(unary(self, UnaryOp::Not, expr))
            }
            TokenKind::Punctuation(Punctuation::Minus) => {
                self.bump();
                let expr = self.parse_expression(100, stop_at_brace)?;
                Ok(unary(self, UnaryOp::Neg, expr))
            }
            TokenKind::Punctuation(Punctuation::Tilde) => {
                self.bump();
                let expr = self.parse_expression(100, stop_at_brace)?;
                Ok(unary(self, UnaryOp::BitNot, expr))
            }
            TokenKind::Punctuation(Punctuation::Star) => {
                self.bump();
                let expr = self.parse_expression(100, stop_at_brace)?;
                Ok(unary(self, UnaryOp::Deref, expr))
            }
            // `&&x` : emprunt d'un emprunt
            TokenKind::Punctuation(Punctuation::AmpersandAmpersand) => {
                self.split_double(Punctuation::Ampersand, "&");
                self.parse_prefix(stop_at_brace)
            }
            TokenKind::Punctuation(Punctuation::Ampersand) => {
                self.bump();
                let mutable = if self.at_kw(Keyword::Mut) {
                    self.bump();
                    true
                } else {
                    false
                };
                let expr = self.parse_expression(100, stop_at_brace)?;
                Ok(Expr {
                    span: self.node_span(start),
                    kind: ExprKind::Borrow {
                        mutable,
                        expr: Box::new(expr),
                        amp_span: token.span,
                    },
                })
            }
            TokenKind::Keyword(Keyword::Await) => {
                self.bump();
                let expr = self.parse_expression(100, stop_at_brace)?;
                Ok(Expr {
                    span: self.node_span(start),
                    kind: ExprKind::Await {
                        expr: Box::new(expr),
                        await_span: token.span,
                    },
                })
            }
            _ => self.parse_primary(stop_at_brace),
        }
    }

    fn parse_primary(&mut self, stop_at_brace: bool) -> Result<Expr, ()> {
        let token = self.cur().clone();
        let start = token.span.start;
        match token.kind {
            TokenKind::IntegerLiteral
            | TokenKind::FloatLiteral
            | TokenKind::StringLiteral
            | TokenKind::CStringLiteral
            | TokenKind::CharLiteral => {
                self.bump();
                Ok(Expr {
                    span: token.span,
                    kind: ExprKind::Literal(literal_from_token(&token)),
                })
            }
            TokenKind::Keyword(Keyword::True) | TokenKind::Keyword(Keyword::False) => {
                self.bump();
                Ok(Expr {
                    span: token.span,
                    kind: ExprKind::Literal(Literal::Bool {
                        value: token.lexeme == "true",
                        span: token.span,
                    }),
                })
            }
            TokenKind::Keyword(Keyword::SelfValue) => {
                self.bump();
                Ok(Expr {
                    span: token.span,
                    kind: ExprKind::Path(Path {
                        span: token.span,
                        segments: vec![PathSegment {
                            name: "self".to_string(),
                            span: token.span,
                        }],
                    }),
                })
            }
            TokenKind::Identifier => {
                let path = self.parse_path()?;
                if !stop_at_brace && self.at_punct(Punctuation::LeftBrace) {
                    let fields = self.parse_struct_literal_fields()?;
                    return Ok(Expr {
                        span: self.node_span(start),
                        kind: ExprKind::StructLiteral { path, fields },
                    });
                }
                Ok(Expr {
                    span: path.span,
                    kind: ExprKind::Path(path),
                })
            }
            TokenKind::Punctuation(Punctuation::LeftParen) => {
                self.bump();
                let inner = self.parse_expression(0, false)?;
                self.expect_punct(Punctuation::RightParen, "')'")?;
                Ok(Expr {
                    span: self.node_span(start),
                    kind: ExprKind::Paren(Box::new(inner)),
                })
            }
            TokenKind::Punctuation(Punctuation::LeftBracket) => {
                self.bump();
                let elements = self.parse_argument_list()?;
                self.expect_punct(Punctuation::RightBracket, "']'")?;
                Ok(Expr {
                    span: self.node_span(start),
                    kind: ExprKind::ArrayLiteral { elements },
                })
            }
            _ => {
                self.expected_error("expression");
                Err(())
            }
        }
    }

    fn parse_struct_literal_fields(&mut self) -> Result<Vec<StructLiteralField>, ()> {
        self.expect_punct(Punctuation::LeftBrace, "'{'")?;
        self.skip_newlines();
        let mut fields = Vec::new();
        while !self.at_punct(Punctuation::RightBrace) && !self.at_kind(TokenKind::Eof) {
            fields.push(self.parse_struct_literal_field()?);
            let checkpoint = self.checkpoint();
            let had_newline = self.skip_newlines() > 0;
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                self.skip_newlines();
                if self.at_punct(Punctuation::RightBrace) {
                    break;
                }
                continue;
            }
            if self.at_punct(Punctuation::RightBrace) {
                break;
            }
            if had_newline {
                continue;
            }
            self.restore(checkpoint);
            self.expected_error("séparateur entre les champs");
            self.recover(false);
        }
        self.expect_punct(Punctuation::RightBrace, "'}'")?;
        Ok(fields)
    }

    fn parse_struct_literal_field(&mut self) -> Result<StructLiteralField, ()> {
        let start = self.cur().span.start;
        let name = self.expect_identifier("nom de champ")?;
        self.expect_punct(Punctuation::Colon, "':'")?;
        let value = self.parse_expression(0, false)?;
        Ok(StructLiteralField {
            span: self.node_span(start),
            name,
            value,
        })
    }

    fn parse_argument_list(&mut self) -> Result<Vec<Expr>, ()> {
        // appelé après avoir consommé '(' ou '['
        let mut args = Vec::new();
        if self.at_punct(Punctuation::RightParen) || self.at_punct(Punctuation::RightBracket) {
            return Ok(args);
        }
        loop {
            args.push(self.parse_expression(0, false)?);
            if self.at_punct(Punctuation::Comma) {
                self.bump();
                if self.at_punct(Punctuation::RightParen)
                    || self.at_punct(Punctuation::RightBracket)
                {
                    break;
                }
                continue;
            }
            break;
        }
        Ok(args)
    }

    // ----- suffixes postfix -----

    fn postfix_kind(&self) -> Option<Postfix> {
        match self.kind() {
            TokenKind::Punctuation(Punctuation::Dot)
            | TokenKind::Punctuation(Punctuation::LeftBracket)
            | TokenKind::Punctuation(Punctuation::Question)
            | TokenKind::Keyword(Keyword::As)
            | TokenKind::Punctuation(Punctuation::LeftParen) => Some(Postfix::Simple),
            TokenKind::Punctuation(Punctuation::Less) => Some(Postfix::GenericCall),
            _ => None,
        }
    }

    fn parse_postfix(&mut self, lhs: Expr) -> Result<Expr, ()> {
        match self.kind() {
            TokenKind::Punctuation(Punctuation::Dot) => {
                self.bump();
                let field = self.expect_identifier("nom de champ")?;
                if matches!(
                    self.kind(),
                    TokenKind::Punctuation(Punctuation::LeftParen | Punctuation::Less)
                ) {
                    if let ExprKind::Path(mut path) = lhs.kind.clone() {
                        if path.segments.len() == 1 {
                            path.segments.push(PathSegment {
                                name: field.name,
                                span: field.span,
                            });
                            path.span = self.node_span(lhs.span.start);
                            return Ok(Expr {
                                span: path.span,
                                kind: ExprKind::Path(path),
                            });
                        }
                    }
                }
                Ok(Expr {
                    span: self.node_span(lhs.span.start),
                    kind: ExprKind::FieldAccess {
                        base: Box::new(lhs),
                        field,
                    },
                })
            }
            TokenKind::Punctuation(Punctuation::LeftBracket) => {
                self.bump();
                let index = self.parse_expression(0, false)?;
                self.expect_punct(Punctuation::RightBracket, "']'")?;
                Ok(Expr {
                    span: self.node_span(lhs.span.start),
                    kind: ExprKind::Index {
                        base: Box::new(lhs),
                        index: Box::new(index),
                    },
                })
            }
            TokenKind::Punctuation(Punctuation::Question) => {
                let question = self.bump();
                Ok(Expr {
                    span: self.node_span(lhs.span.start),
                    kind: ExprKind::Try {
                        expr: Box::new(lhs),
                        question_span: question.span,
                    },
                })
            }
            TokenKind::Keyword(Keyword::As) => {
                let as_token = self.bump();
                let ty = self.parse_type()?;
                Ok(Expr {
                    span: self.node_span(lhs.span.start),
                    kind: ExprKind::Cast {
                        expr: Box::new(lhs),
                        ty,
                        as_span: as_token.span,
                    },
                })
            }
            TokenKind::Punctuation(Punctuation::LeftParen) => {
                self.bump();
                let args = self.parse_argument_list()?;
                self.expect_punct(Punctuation::RightParen, "')'")?;
                let call = Expr {
                    span: self.node_span(lhs.span.start),
                    kind: ExprKind::Call {
                        callee: Box::new(lhs),
                        type_args: Vec::new(),
                        args,
                    },
                };
                Ok(self.expand_format(call))
            }
            _ => unreachable!("postfix_kind garde parse_postfix"),
        }
    }

    /// `format("a{}b{:>5}", x, y)` (nova.md §23.48) : réécrit l'appel en une
    /// chaîne de `std::fmt::Formatter`. Chaque argument devient le receveur d'un
    /// appel `fmt_to` (ou `debug_to` pour `{:?}`) qui prolonge la chaîne :
    ///   `y.fmt_to@std.fmt.Display(x.fmt_to@std.fmt.Display(Formatter::new().lit("a"), "").lit("b"), ">5").finish()`
    /// Un appel de méthode déréférence son receveur (`&str`, `&i64`) ; la
    /// chaîne passe en argument, donc le texte produit suit l'ordre du format.
    /// Les expressions des arguments, elles, sont évaluées du dernier au premier
    /// (un receveur se calcule avant les arguments) : `nova.md` §23.48.
    /// Les noms `{nom}` sont des variables visibles lues à cet endroit.
    fn expand_format(&mut self, call: Expr) -> Expr {
        if self.format_shadowed {
            return call;
        }
        let is_format = match &call.kind {
            ExprKind::Call {
                callee,
                type_args,
                args,
            } => {
                type_args.is_empty()
                    && matches!(&callee.kind, ExprKind::Path(path)
                        if path.segments.len() == 1 && path.segments[0].name == "format")
                    && matches!(
                        args.first(),
                        Some(Expr {
                            kind: ExprKind::Literal(Literal::String { .. }),
                            ..
                        })
                    )
            }
            _ => false,
        };
        if !is_format {
            return call;
        }
        let whole = call.span;
        let ExprKind::Call { args, .. } = call.kind.clone() else {
            return call;
        };
        let Some(Expr {
            kind:
                ExprKind::Literal(Literal::String {
                    text,
                    span: literal_span,
                }),
            ..
        }) = args.first().cloned()
        else {
            return call;
        };
        let arguments: Vec<Expr> = args[1..].to_vec();
        let pieces = match parse_format_string(&text, arguments.len()) {
            Ok(pieces) => pieces,
            Err(message) => {
                self.diagnostics.push(Diagnostic::new(
                    DiagnosticPhase::Syntax,
                    literal_span,
                    message,
                ));
                return call;
            }
        };
        // lectures de chaque argument : une expression qui n'est pas un simple
        // chemin ou accès de champ ne peut être lue qu'une fois
        let mut reads = vec![0usize; arguments.len()];
        for piece in &pieces {
            if let FormatPiece::Argument {
                source: FormatSource::Index(index),
                ..
            } = piece
            {
                reads[*index] += 1;
            }
        }
        let mut problems = false;
        for (index, argument) in arguments.iter().enumerate() {
            if reads[index] == 0 {
                self.diagnostics.push(Diagnostic::new(
                    DiagnosticPhase::Syntax,
                    argument.span,
                    format!("format : argument {index} inutilisé"),
                ));
                problems = true;
            } else if reads[index] > 1 && !is_simple_place(argument) {
                self.diagnostics.push(Diagnostic::new(
                    DiagnosticPhase::Syntax,
                    argument.span,
                    format!("format : argument {index} lu plusieurs fois, le lier d'abord à une variable"),
                ));
                problems = true;
            }
        }
        if problems {
            return call;
        }
        let path_expr = |span: Span, names: &[&str]| Expr {
            span,
            kind: ExprKind::Path(Path {
                span,
                segments: names
                    .iter()
                    .map(|name| PathSegment {
                        name: (*name).to_string(),
                        span,
                    })
                    .collect(),
            }),
        };
        let text_literal = |value: String| Expr {
            span: literal_span,
            kind: ExprKind::Literal(Literal::String {
                text: value,
                span: literal_span,
            }),
        };
        let method = |base: Expr, name: &str, arguments: Vec<Expr>, span: Span| Expr {
            span,
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    span,
                    kind: ExprKind::FieldAccess {
                        base: Box::new(base),
                        field: Identifier {
                            name: name.to_string(),
                            span,
                        },
                    },
                }),
                type_args: Vec::new(),
                args: arguments,
            },
        };
        let mut chain = Expr {
            span: whole,
            kind: ExprKind::Call {
                callee: Box::new(path_expr(whole, &["std", "fmt", "Formatter", "new"])),
                type_args: Vec::new(),
                args: Vec::new(),
            },
        };
        for piece in pieces {
            match piece {
                FormatPiece::Text(value) => {
                    chain = method(chain, "lit", vec![text_literal(value)], whole);
                }
                FormatPiece::Argument { source, spec } => {
                    let receiver = match source {
                        FormatSource::Index(index) => arguments[index].clone(),
                        FormatSource::Name(name) => path_expr(literal_span, &[name.as_str()]),
                    };
                    let name = if spec.ends_with('?') {
                        "debug_to@std.fmt.Debug"
                    } else {
                        "fmt_to@std.fmt.Display"
                    };
                    let span = receiver.span;
                    chain = method(receiver, name, vec![chain, text_literal(spec)], span);
                }
            }
        }
        method(chain, "finish", Vec::new(), whole)
    }

    fn try_generic_call(&mut self, lhs: Expr) -> Result<Option<Expr>, ()> {
        // '<...>' n'est des arguments de type que si '(' suit le '>' final
        let checkpoint = self.checkpoint();
        self.bump(); // '<'
        let type_args = match self.parse_type_args_after_lt() {
            Ok(args) => args,
            Err(()) => {
                self.restore(checkpoint);
                return Ok(None);
            }
        };
        if !self.at_punct(Punctuation::LeftParen) {
            self.restore(checkpoint);
            return Ok(None);
        }
        self.bump(); // '('
        let args = match self.parse_argument_list() {
            Ok(args) => args,
            Err(()) => {
                self.restore(checkpoint);
                return Ok(None);
            }
        };
        if !self.at_punct(Punctuation::RightParen) {
            self.restore(checkpoint);
            return Ok(None);
        }
        self.bump(); // ')'
        Ok(Some(Expr {
            span: self.node_span(lhs.span.start),
            kind: ExprKind::Call {
                callee: Box::new(lhs),
                type_args,
                args,
            },
        }))
    }

    fn binary_op(&self) -> Option<(u8, u8, BinaryOp, bool)> {
        let (lbp, op, is_cmp) = match self.kind() {
            TokenKind::Punctuation(Punctuation::PipePipe) => (10, BinaryOp::Or, false),
            TokenKind::Punctuation(Punctuation::AmpersandAmpersand) => (20, BinaryOp::And, false),
            TokenKind::Punctuation(Punctuation::EqualEqual) => (30, BinaryOp::Eq, true),
            TokenKind::Punctuation(Punctuation::BangEqual) => (30, BinaryOp::NotEq, true),
            TokenKind::Punctuation(Punctuation::Less) => (30, BinaryOp::Less, true),
            TokenKind::Punctuation(Punctuation::LessEqual) => (30, BinaryOp::LessEq, true),
            TokenKind::Punctuation(Punctuation::Greater) => (30, BinaryOp::Greater, true),
            TokenKind::Punctuation(Punctuation::GreaterEqual) => (30, BinaryOp::GreaterEq, true),
            TokenKind::Punctuation(Punctuation::Pipe) => (40, BinaryOp::BitOr, false),
            TokenKind::Punctuation(Punctuation::Caret) => (50, BinaryOp::BitXor, false),
            TokenKind::Punctuation(Punctuation::Ampersand) => (60, BinaryOp::BitAnd, false),
            TokenKind::Punctuation(Punctuation::ShiftLeft) => (70, BinaryOp::Shl, false),
            TokenKind::Punctuation(Punctuation::ShiftRight) => (70, BinaryOp::Shr, false),
            TokenKind::Punctuation(Punctuation::Plus) => (80, BinaryOp::Add, false),
            TokenKind::Punctuation(Punctuation::Minus) => (80, BinaryOp::Sub, false),
            TokenKind::Punctuation(Punctuation::Star) => (90, BinaryOp::Mul, false),
            TokenKind::Punctuation(Punctuation::Slash) => (90, BinaryOp::Div, false),
            TokenKind::Punctuation(Punctuation::Percent) => (90, BinaryOp::Rem, false),
            _ => return None,
        };
        Some((lbp, lbp + 1, op, is_cmp))
    }
}

enum Postfix {
    Simple,
    GenericCall,
}

fn is_place(expr: &Expr) -> bool {
    matches!(
        &expr.kind,
        ExprKind::Path(_)
            | ExprKind::FieldAccess { .. }
            | ExprKind::Index { .. }
            | ExprKind::Unary {
                op: UnaryOp::Deref,
                ..
            }
    )
}

fn literal_span(literal: &Literal) -> Span {
    match literal {
        Literal::Integer { span, .. }
        | Literal::Float { span, .. }
        | Literal::String { span, .. }
        | Literal::CString { span, .. }
        | Literal::Char { span, .. }
        | Literal::Bool { span, .. } => *span,
    }
}

fn literal_from_token(token: &Token) -> Literal {
    let span = token.span;
    match token.kind {
        TokenKind::IntegerLiteral => Literal::Integer {
            text: token.lexeme.clone(),
            span,
        },
        TokenKind::FloatLiteral => Literal::Float {
            text: token.lexeme.clone(),
            span,
        },
        TokenKind::StringLiteral => Literal::String {
            text: decode_string(&token.lexeme),
            span,
        },
        TokenKind::CStringLiteral => Literal::CString {
            text: decode_string(&token.lexeme),
            span,
        },
        TokenKind::CharLiteral => Literal::Char {
            text: decode_char(&token.lexeme),
            span,
        },
        _ => unreachable!("literal_from_token sur un non-littéral"),
    }
}

/// Pièce d'une chaîne de format : texte littéral ou argument à écrire.
enum FormatPiece {
    Text(String),
    Argument { source: FormatSource, spec: String },
}

enum FormatSource {
    Index(usize),
    Name(String),
}

/// Découpe une chaîne de format (`nova.md` §23.48) : `{{` et `}}` donnent une
/// accolade, `{arg:spec}` un argument (`arg` : vide, indice ou nom de variable).
/// `Err` porte le message de diagnostic.
fn parse_format_string(text: &str, count: usize) -> Result<Vec<FormatPiece>, String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let mut next_implicit = 0usize;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '{' {
            if chars.get(i + 1) == Some(&'{') {
                current.push('{');
                i += 2;
                continue;
            }
            let Some(close) = chars[i + 1..].iter().position(|ch| *ch == '}') else {
                return Err("format : accolade ouvrante '{' non fermée (écrire '{{')".to_string());
            };
            let inner: String = chars[i + 1..i + 1 + close].iter().collect();
            if !current.is_empty() {
                pieces.push(FormatPiece::Text(std::mem::take(&mut current)));
            }
            let (head, spec) = match inner.find(':') {
                Some(colon) => (inner[..colon].to_string(), inner[colon + 1..].to_string()),
                None => (inner.clone(), String::new()),
            };
            let source = if head.is_empty() {
                let index = next_implicit;
                next_implicit += 1;
                FormatSource::Index(index)
            } else if head.chars().all(|ch| ch.is_ascii_digit()) {
                FormatSource::Index(head.parse().unwrap_or(usize::MAX))
            } else if head
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
                && head
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            {
                FormatSource::Name(head)
            } else {
                return Err(format!("format : nom d'argument invalide '{head}'"));
            };
            if let FormatSource::Index(index) = &source {
                if *index >= count {
                    return Err(format!("format : argument {index} absent"));
                }
            }
            pieces.push(FormatPiece::Argument { source, spec });
            i += close + 2;
        } else if c == '}' {
            if chars.get(i + 1) == Some(&'}') {
                current.push('}');
                i += 2;
            } else {
                return Err("format : accolade fermante '}' isolée (écrire '}}')".to_string());
            }
        } else {
            current.push(c);
            i += 1;
        }
    }
    if !current.is_empty() {
        pieces.push(FormatPiece::Text(current));
    }
    Ok(pieces)
}

/// Chemin ou accès de champ : relire cette expression ne change rien.
fn is_simple_place(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Path(_) => true,
        ExprKind::FieldAccess { base, .. } => is_simple_place(base),
        ExprKind::Paren(inner) => is_simple_place(inner),
        _ => false,
    }
}

fn decode_string(lexeme: &str) -> String {
    let inner = lexeme.strip_prefix("c\"").unwrap_or(lexeme);
    let inner = inner.strip_prefix('"').unwrap_or(inner);
    let inner = inner.strip_suffix('"').unwrap_or(inner);
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn decode_char(lexeme: &str) -> String {
    let inner = lexeme.strip_prefix('\'').unwrap_or(lexeme);
    let inner = inner.strip_suffix('\'').unwrap_or(inner);
    if let Some(escaped) = inner.strip_prefix('\\') {
        match escaped.chars().next() {
            Some('n') => "\n".to_string(),
            Some('r') => "\r".to_string(),
            Some('t') => "\t".to_string(),
            Some('0') => "\0".to_string(),
            Some(other) => other.to_string(),
            None => String::new(),
        }
    } else {
        inner.to_string()
    }
}
