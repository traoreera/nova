;; Coloration syntaxique NOVA — la grammaire est plate (un nœud par jeton),
;; donc les captures se font sur les nœuds nommés et sur les littéraux
;; anonymes de ponctuation.

(comment) @comment

(string) @string
(cstring) @string
(char) @string
(lifetime) @variable.special
(number) @number

(identifier) @variable
(keyword) @keyword
(boolean) @boolean
(type_name) @type.builtin
(self_token) @variable.special
(underscore) @variable.special

"::" @punctuation.delimiter
".." @operator
"->" @operator
"=>" @operator
"==" @operator
"!=" @operator
"<=" @operator
"<<" @operator
">=" @operator
">>" @operator
"&&" @operator
"||" @operator
"+=" @operator
"-=" @operator
"*=" @operator
"/=" @operator
"%=" @operator

"(" @punctuation.bracket
")" @punctuation.bracket
"{" @punctuation.bracket
"}" @punctuation.bracket
"[" @punctuation.bracket
"]" @punctuation.bracket

"," @punctuation.delimiter
"." @punctuation.delimiter
":" @punctuation.delimiter
";" @punctuation.delimiter
"@" @punctuation.special

"=" @operator
"!" @operator
"<" @operator
">" @operator
"+" @operator
"-" @operator
"*" @operator
"/" @operator
"%" @operator
"&" @operator
"|" @operator
"^" @operator
"~" @operator
"?" @operator
