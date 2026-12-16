/// <reference types="tree-sitter-cli/dsl" />
// Grammaire tree-sitter de NOVA (.nx), volontairement plate : chaque jeton
// lexical est un nœud de premier niveau, sans analyse syntaxique. Elle
// n'a pour but que la coloration syntaxique et reste tolérante aux erreurs
// (les diagnostics sont assurés par le serveur `novalsp`).
//
// La liste des mots-clés suit `keyword_kind` dans
// crates/nova-frontend/src/lexer.rs — source de vérité unique.

module.exports = grammar({
  name: "nova",

  word: $ => $.identifier,

  extras: _ => [/\s/],

  rules: {
    source_file: $ => repeat($._token),

    _token: $ => choice(
      $.comment,
      $.string,
      $.cstring,
      $.char,
      $.lifetime,
      $.number,
      $.identifier,
      $.keyword,
      $.boolean,
      $.type_name,
      $.self_token,
      $.underscore,
      // Ponctuation : jetons anonymes pour que highlights.scm et
      // brackets.scm puissent les capturer par leur littéral.
      "::", "..", "->", "=>", "==", "!=", "<=", "<<", ">=", ">>",
      "&&", "||", "+=", "-=", "*=", "/=", "%=",
      "(", ")", "{", "}", "[", "]", ",", ".", ":", ";", "=", "!",
      "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "~", "?", "@",
    ),

    comment: _ => token(seq("//", /[^\r\n]*/)),

    string: _ =>
      token(seq('"', repeat(choice(/[^"\\\n\r]/, /\\./)), '"')),

    cstring: _ =>
      token(prec(1, seq("c", '"', repeat(choice(/[^"\\\n\r]/, /\\./)), '"'))),

    char: _ => token(prec(2, /'(\\.|[^'\\\n\r])'/)),

    lifetime: _ => token(prec(1, /'[A-Za-z_][A-Za-z0-9_]*/)),

    number: _ =>
      token(
        /[0-9][0-9A-Za-z_]*(\.[0-9][0-9A-Za-z_]*)?([eE][+-]?[0-9][0-9A-Za-z_]*)?/,
      ),

    identifier: _ => /[A-Za-z][A-Za-z0-9_]*|_[A-Za-z0-9_]+/,

    keyword: _ =>
      choice(
        "as", "async", "await", "break", "const", "continue", "dyn",
        "else", "enum", "except", "fn", "for", "if", "impl", "interface",
        "where", "in", "let", "match", "mod", "mut", "raise", "return",
        "static", "struct", "try", "type", "unsafe", "use", "while",
      ),

    boolean: _ => choice("true", "false"),

    type_name: _ => choice("bool", "char", "void", "Self"),

    self_token: _ => "self",

    underscore: _ => "_",
  },
});
