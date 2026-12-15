use crate::source::{SourceFile, Span};
use crate::unique::strip_marks;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiagnosticPhase {
    Lexical,
    Syntax,
    Semantic,
}

impl DiagnosticPhase {
    fn label(self) -> &'static str {
        match self {
            Self::Lexical => "lexical error",
            Self::Syntax => "syntax error",
            Self::Semantic => "semantic error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub phase: DiagnosticPhase,
    pub span: Span,
    pub cause: String,
    pub context: Option<String>,
    pub expected: Option<String>,
    pub found: Option<String>,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(phase: DiagnosticPhase, span: Span, cause: impl Into<String>) -> Self {
        Self {
            phase,
            span,
            // les noms de liaisons renommés par `unique` (`x·2`) s'affichent `x`
            cause: strip_marks(&cause.into()),
            context: None,
            expected: None,
            found: None,
            help: None,
        }
    }

    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(strip_marks(&context.into()));
        self
    }

    pub fn with_expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(strip_marks(&expected.into()));
        self
    }

    pub fn with_found(mut self, found: impl Into<String>) -> Self {
        self.found = Some(strip_marks(&found.into()));
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(strip_marks(&help.into()));
        self
    }

    pub fn render(&self, source: &SourceFile) -> String {
        let mut rendered = format!(
            "{}:{}:{}: {}: {}",
            source.path().display(),
            self.span.start_position.line,
            self.span.start_position.column,
            self.phase.label(),
            self.cause,
        );

        if let Some(context) = &self.context {
            rendered.push_str(&format!("\n  context: {context}"));
        }
        if let Some(expected) = &self.expected {
            rendered.push_str(&format!("\n  expected: {expected}"));
        }
        if let Some(found) = &self.found {
            rendered.push_str(&format!("\n  found: {found}"));
        }
        if let Some(help) = &self.help {
            rendered.push_str(&format!("\n  help: {help}"));
        }

        rendered
    }
}

#[cfg(test)]
mod tests {
    use crate::source::SourceFile;

    use super::{Diagnostic, DiagnosticPhase};

    #[test]
    fn renders_a_localized_diagnostic_with_cause_and_help() {
        let source = SourceFile::new("src/main.nova", "fn main() {\n  @\n}");
        let span = source.span(14, 15).unwrap();
        let diagnostic = Diagnostic::new(DiagnosticPhase::Lexical, span, "unexpected character")
            .with_context("attribute or expression")
            .with_expected("a valid NOVA token")
            .with_found("@")
            .with_help("remove the character");

        assert_eq!(
            diagnostic.render(&source),
            "src/main.nova:2:3: lexical error: unexpected character\n  context: attribute or expression\n  expected: a valid NOVA token\n  found: @\n  help: remove the character"
        );
    }
}
