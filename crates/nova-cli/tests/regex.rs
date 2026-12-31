//! Expressions rationnelles (`std::regex`, nova.md §23.49) : comparaison avec Python `re`, API, erreurs de syntaxe, temps linéaire.

mod support;

use std::time::Duration;

const PYTHON_1: &str = r####"
use std::regex::Regex;
use std::regex::Captures;
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;

// Sérialise toutes les correspondances : `debut-fin,debut-fin,_;…` (`_` = groupe absent).
fn ser_all(re: &Regex, source: &str, only0: bool) -> string {
    let all: Vec<Captures> = re.captures_all(source)
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < all.len() {
        if i > 0 {
            out.push_byte(59)
        }
        let caps: &Captures = all.get(i)
        let mut g: usize = 0
        let mut width: usize = caps.len()
        if only0 {
            width = 1
        }
        while g < width {
            if g > 0 {
                out.push_byte(44)
            }
            match caps.get(g) {
                Some(m) => {
                    let a: string = text::from_i64(try_as<i64>(m.start).unwrap())
                    let b: string = text::from_i64(try_as<i64>(m.end).unwrap())
                    out.push_str(&a)
                    out.push_byte(45)
                    out.push_str(&b)
                },
                None => { out.push_byte(95) },
            }
            g += 1
        }
        i += 1
    }
    return out.to_string()
}

fn ser_pieces(pieces: &Vec<string>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < pieces.len() {
        let piece: &string = pieces.get(i)
        let count: string = text::from_i64(try_as<i64>(mem.str_len(piece)).unwrap())
        out.push_str(&count)
        out.push_byte(58)
        out.push_str(piece)
        out.push_byte(124)
        i += 1
    }
    return out.to_string()
}

fn ratee(bad: &mut i64, what: &str, pat: &str, source: &str, expected: &str, got: &str) {
    print("ECHEC", what, "motif", pat, "texte", source)
    print("   attendu", expected)
    print("   obtenu ", got)
    *bad += 1
}

// Toutes les correspondances (avec groupes), `find` et `is_match` cohérents.
fn case_with(bad: &mut i64, pat: &str, source: &str, expected: &str, only0: bool) {
    match Regex::new(pat) {
        Ok(re) => {
            let got: string = ser_all(&re, source, only0)
            if got != expected {
                ratee(bad, "captures_all", pat, source, expected, &got)
            }
            if re.is_match(source) != (mem.str_len(expected) > 0) {
                ratee(bad, "is_match", pat, source, expected, "?")
            }
            match re.find(source) {
                Some(m) => {
                    if mem.str_len(expected) == 0 {
                        ratee(bad, "find (attendu: aucun)", pat, source, expected, "une correspondance")
                    } else {
                        let first: string = text::from_i64(try_as<i64>(m.start).unwrap())
                        if !text::starts_with(expected, &first) {
                            ratee(bad, "find", pat, source, expected, &first)
                        }
                    }
                },
                None => {
                    if mem.str_len(expected) > 0 {
                        ratee(bad, "find (attendu: une correspondance)", pat, source, expected, "aucune")
                    }
                },
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn case(bad: &mut i64, pat: &str, source: &str, expected: &str) {
    case_with(bad, pat, source, expected, false)
}

fn case0(bad: &mut i64, pat: &str, source: &str, expected: &str) {
    case_with(bad, pat, source, expected, true)
}

fn sub(bad: &mut i64, pat: &str, source: &str, template: &str, limit: usize, expected: &str) {
    match Regex::new(pat) {
        Ok(re) => {
            let got: string = re.replacen(source, limit, template)
            if got != expected {
                ratee(bad, "replacen", pat, source, expected, &got)
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn split(bad: &mut i64, pat: &str, source: &str, limit: usize, expected: &str) {
    match Regex::new(pat) {
        Ok(re) => {
            let pieces: Vec<string> = re.splitn(source, limit)
            let got: string = ser_pieces(&pieces)
            if got != expected {
                ratee(bad, "splitn", pat, source, expected, &got)
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn groupe_0(bad: &mut i64) {
    case(bad, "(a+)+b", "a,b;c d", "")
    case(bad, "(?i)[é]+", "a\nb\n", "")
    sub(bad, "(ab){0,2}c", "hello,world,,end", "é$0😀", 2, "hello,world,,end")
    split(bad, "(?:)", "a-b_c.d", 0, "0:|1:a|1:-|1:b|1:_|1:c|1:.|1:d|0:|")
    case(bad, "(?i)A", "\n", "")
    split(bad, "ab", "tab\tsep\tvalues", 0, "1:t|11:\tsep\tvalues|")
    split(bad, "[A-Z][a-z]*", "x=1, y=22; z=333", 2, "16:x=1, y=22; z=333|")
    sub(bad, "ab", "aaa", "<$0>", 1, "aaa")
    case(bad, "[[:alpha:]]+", "été café", "2-3;6-9")
    sub(bad, "a.*?c", "a-b_c.d", "${n}${m}", 1, ".d")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "mixed 日本 and abc 123", "0-12,0-5,6-12;13-20,13-16,17-20")
    case(bad, "\\bab", "aaa", "")
    split(bad, "\\b\\d+\\b", "aaa", 2, "3:aaa|")
    case(bad, "\\*", "Mississippi", "")
    case(bad, "(a*)b", "abc", "0-2,0-1")
    case(bad, "(?:\\w+\\s){2}", "((a)(b))", "")
    case(bad, "\\b\\w+\\b", "\n\n", "")
    case(bad, "\\b(\\w+)\\s+x\\b", "((a)(b))", "")
    case(bad, "\\z", "日本語のテキスト", "24-24")
    case(bad, "(ab){1,2}", "aaa", "")
    case(bad, "(ab){2}", "word1 word2  word3", "")
    case(bad, "(a+|b+)*c", "abc", "0-3,1-2")
    split(bad, "[]a]", "a,b;c d", 0, "0:|6:,b;c d|")
    sub(bad, "\\b", "日本語のテキスト", "[$1]", 2, "日本語のテキスト")
    case(bad, "[[:alnum:]_]+", "((a)(b))", "2-3;5-6")
    split(bad, "\\.", "xyzzy", 3, "5:xyzzy|")
    case(bad, "\\Aabc\\z", "abcabc", "")
    case(bad, "^(a+)+$", "\n\n", "")
    case(bad, "(?:a|b)*?c", "été café", "6-7")
    case(bad, "(?i)a(?s).b", "aaaaaaaaaaaab", "10-13")
    case(bad, "((a+)+)+x", "aXbxAB", "")
    case(bad, "\\w{3}", "xyzzy", "0-3")
    split(bad, "\\w+\\s*=\\s*\\w+", "aaa", 3, "3:aaa|")
    split(bad, "(a+)+b", "日本語のテキスト", 3, "24:日本語のテキスト|")
    split(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "a,b;c d", 0, "7:a,b;c d|")
    sub(bad, "(?im)^a$", "Mississippi", "$1a", 0, "Mississippi")
    split(bad, "(a|b)+?", "a", 0, "0:|0:|")
    case(bad, "(?im)^a$", "aaa", "")
    case(bad, "\\D+", "_under_score9", "0-12")
    split(bad, "a{2,}?", "aaa", 0, "0:|1:a|")
    case(bad, "[^日本語]+", "mixed 日本 and abc 123", "0-6;12-24")
    case(bad, "ab|cd|ef", "\n", "")
    case(bad, "^a", "a1b22c333", "0-1")
    sub(bad, "ab|cd|ef", "aXbxAB", "<$0>", 2, "aXbxAB")
    case(bad, "(a+)*$", "aaa", "0-3,0-3")
    split(bad, "[[:alnum:]_]+", "((a)(b))", 0, "2:((|2:)(|2:))|")
    split(bad, "[日本語]+", "mixed 日本 and abc 123", 3, "6:mixed |12: and abc 123|")
    case(bad, "\"[^\"]*\"", "\n", "")
    case(bad, "(?i)é", "abababababababababababab", "")
    split(bad, "^.*$", "a", 0, "0:|0:|")
    split(bad, "(?u)(\\w+)\\s+(\\w+)", "mixed 日本 and abc 123", 2, "0:|12: and abc 123|")
    sub(bad, "(ab){0,2}c", "<a><b></b></a>", "[$k=$v]", 0, "<a><b></b></a>")
    case(bad, "(a|ab)(c|bcd)(d*)", "((a)(b))", "")
    split(bad, "\\b(\\w+)\\s+x\\b", "_under_score9", 0, "13:_under_score9|")
    case(bad, "(?m)^.*$", "line1\nline2\r\nline3\n", "0-5;6-12;13-18;19-19")
    split(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "ab\r\ncd\r\n", 2, "0:|0:|")
    split(bad, "(?:)", "ab\r\ncd\r\n", 0, "0:|1:a|1:b|1:\r|1:\n|1:c|1:d|1:\r|1:\n|0:|")
    split(bad, "\\b(\\w+)\\s+x\\b", "Привет Мир", 2, "19:Привет Мир|")
    case(bad, "a{0,1}", "Привет Мир", "0-0;2-2;4-4;6-6;8-8;10-10;12-12;13-13;15-15;17-17;19-19")
    case(bad, "a{0,}", "aaa", "0-3")
}

fn groupe_1(bad: &mut i64) {
    sub(bad, "(a)?(b)?(c)?", "aaa", "a${b", 0, "a${ba${ba${b")
    split(bad, "a*", "abc", 0, "0:|1:b|1:c|0:|")
    case(bad, "(?i)a(?s).b", "tab\tsep\tvalues", "")
    sub(bad, "[[:^alpha:]]+", "abc", "$m/$d/$y", 0, "abc")
    case(bad, "(?u)\\b\\w+\\b", "line1\nline2\r\nline3\n", "0-5;6-11;13-18")
    case(bad, "(?:a+)+b", "tab\tsep\tvalues", "1-3")
    case(bad, "(\\w+\\s?)*$", "tab\tsep\tvalues", "0-14,8-14")
    sub(bad, "(ab)*?c", "The quick brown fox jumps", "$", 2, "The qui$k brown fox jumps")
    case(bad, "a+", "word1 word2  word3", "")
    case(bad, "(a|ab)(c|bcd)(d*)", "aaa", "")
    case(bad, "a(?i:b)c", "emoji 😀 test 😀😀", "")
    sub(bad, "(ab)+", "foo.bar@example.com, baz@qux.org", "é$0😀", 2, "foo.bar@example.com, baz@qux.org")
    case(bad, "[\\w.]+", "mixed 日本 and abc 123", "0-5;13-16;17-20;21-24")
    case(bad, "()", "abc", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3")
    case(bad, "\\w+", "abcabc", "0-6")
    sub(bad, "()", "a\nb\n", "x$y", 0, "xax\nxbx\nx")
    case(bad, "(?x) a | b ", "((a)(b))", "2-3;5-6")
    sub(bad, "[😀]+", "foo.bar@example.com, baz@qux.org", "$", 0, "foo.bar@example.com, baz@qux.org")
    case(bad, "^(a+)+$", "mixed 日本 and abc 123", "")
    sub(bad, "(?:)", "aaa", "x$y", 0, "xaxaxax")
    split(bad, "[\\]]", "\n", 0, "1:\n|")
    sub(bad, "a*?", "\n\n", "${1}x", 0, "x\nx\nx")
    case(bad, "a{2,}?", "abc", "")
    case(bad, "(?s).*", "line1\nline2\r\nline3\n", "0-19")
    case(bad, ".*?", "Mississippi", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11")
    case(bad, "(a+|b+)*c", "_under_score9", "8-9,_")
    case(bad, "x", "x=1, y=22; z=333", "0-1")
    case(bad, "[^\\n]+", "line1\nline2\r\nline3\n", "0-5;6-12;13-18")
    case(bad, "(a?){3}", "a", "0-1,1-1")
    case(bad, "[^[:alpha:]]+", "abc", "")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "Mississippi", "")
    split(bad, "(?i:ab)c", "\n\n", 2, "2:\n\n|")
    case(bad, ".", "tab\tsep\tvalues", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13;13-14")
    case(bad, "\\w+@\\w+\\.\\w+", "aXbxAB", "")
    case(bad, "(.*)(\\d+)", "2024-05-17 and 1999-12-31", "0-25,0-24,24-25")
    case(bad, "(?x) a | b ", "\n", "")
    sub(bad, "[+-]?\\d+(?:\\.\\d+)?", "<a><b></b></a>", "${n}${m}", 2, "<a><b></b></a>")
    sub(bad, "(?s).", "abc", "<$0>", 2, "<a><b>c")
    case(bad, "a\\+b", "banana", "")
    split(bad, "[]a]", "foo.bar@example.com, baz@qux.org", 3, "5:foo.b|4:r@ex|21:mple.com, baz@qux.org|")
    sub(bad, "(a|b)*c", "line1\nline2\r\nline3\n", "$0$0", 2, "line1\nline2\r\nline3\n")
    sub(bad, "[[:alnum:]_]+", "  padded  ", "<$0>", 0, "  <padded>  ")
    split(bad, "(?u)\\d+", "mixed 日本 and abc 123", 0, "21:mixed 日本 and abc |0:|")
    sub(bad, "[ab]{2,4}", "aaa", "[$1]", 0, "[]")
    case(bad, ".{0,3}x", "a\nb\n", "")
    split(bad, "(<\\w+>)(.*?)(</\\w+>)", "2024-05-17 and 1999-12-31", 2, "25:2024-05-17 and 1999-12-31|")
    case(bad, "a|ab|abc", "abab", "0-1;2-3")
    split(bad, "(?u)\\B", "Привет Мир", 0, "2:П|2:р|2:и|2:в|2:е|5:т М|2:и|2:р|")
    case(bad, "^.*$", "x=1, y=22; z=333", "0-16")
    sub(bad, "(a|b)+?", "aaa", "[$1]", 0, "[a][a][a]")
    case(bad, "(a|b)*", "abababababababababababab", "0-24,23-24")
    case(bad, "[é-ü]+", "aaaaaaaaaaaab", "")
    sub(bad, "(ab){1,2}", "banana", "a${b", 0, "banana")
    case(bad, "a.*?c", "abababababababababababab", "")
    sub(bad, "(a|b|ab)*c", "hello,world,,end", "$0$0", 0, "hello,world,,end")
    case(bad, "(?m)$", "2024-05-17 and 1999-12-31", "25-25")
    case(bad, "[\\w.]+@[\\w.]+", "aaaaaaaaaaaab", "")
    case(bad, "(?i)[^a]", "  padded  ", "0-1;1-2;2-3;4-5;5-6;6-7;7-8;8-9;9-10")
    case(bad, "[a-zA-Z]+", "a1b22c333", "0-1;2-3;5-6")
    case(bad, "(?x)\\ a", "abcabc", "")
}

fn groupe_2(bad: &mut i64) {
    case(bad, "[[:alnum:]_]+", "aaaaaaaaaaaab", "0-13")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "été café", "")
    sub(bad, "\\b\\w+\\b", "0123456789", "${n}${m}", 1, "")
    case(bad, "a{0,1}", "ab\r\ncd\r\n", "0-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "aaa", "")
    case(bad, "(?m)^$", "\n", "0-0;1-1")
    case(bad, "[日本語]+", "aaa", "")
    case(bad, "\\$\\{(\\w+)\\}", "αβγ ΑΒΓ", "")
    sub(bad, "[[:alnum:]_]+", "abc", "$1a", 2, "")
    case(bad, "[日本語]+", "x=1, y=22; z=333", "")
    case(bad, "(ab)*", "foo.bar@example.com, baz@qux.org", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_;11-11,_;12-12,_;13-13,_;14-14,_;15-15,_;16-16,_;17-17,_;18-18,_;19-19,_;20-20,_;21-21,_;22-22,_;23-23,_;24-24,_;25-25,_;26-26,_;27-27,_;28-28,_;29-29,_;30-30,_;31-31,_;32-32,_")
    sub(bad, "\\w+", "abcabc", "$1-$2", 2, "-")
    split(bad, "(ab)*", "foo.bar@example.com, baz@qux.org", 2, "0:|32:foo.bar@example.com, baz@qux.org|")
    case(bad, "(a)|b", "\n\n", "")
    case(bad, "((a+)+)+x", "word1 word2  word3", "")
    case(bad, "[-a]", "((a)(b))", "2-3")
    sub(bad, "..", "aXbxAB", "${0}!", 0, "aX!bx!AB!")
    case(bad, "(ab){2}", "abc", "")
    case(bad, "(?i)ж+", "ab\r\ncd\r\n", "")
    case(bad, "(?x) a | b ", "abc", "0-1;1-2")
    split(bad, "(?i:a)(?-i:b)", "foo bar baz", 0, "11:foo bar baz|")
    split(bad, "\\u00e9", "\n\n", 0, "2:\n\n|")
    case(bad, ".*", "Mississippi", "0-11")
    case(bad, "\\*", "a-b_c.d", "")
    split(bad, "(?m:^)a", "a-b_c.d", 3, "0:|6:-b_c.d|")
    case(bad, "a", "aaa", "0-1;1-2;2-3")
    case(bad, "(?:a?){5}a{5}", "a,b;c d", "")
    case(bad, "(?u)\\w+", "The quick brown fox jumps", "0-3;4-9;10-15;16-19;20-25")
    case(bad, "(.*)(\\d+)", "a-b_c.d", "")
    case(bad, "x*", "abc", "0-0;1-1;2-2;3-3")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "tab\tsep\tvalues", "0-7,0-3,4-7")
    case(bad, "(?:a?){5}a{5}", "\n\n", "")
    case(bad, "(?i)x+", "  padded  ", "")
    sub(bad, "\\d+", "abcabc", "${1}x", 2, "abcabc")
    case(bad, "((a)b)", "abc", "0-2,0-2,0-1")
    split(bad, "(a+)*$", "aXbXc", 0, "5:aXbXc|0:|")
    case(bad, "b", "a\nb\n", "2-3")
    case(bad, "(?:(a)|(b))+", "aaa", "0-3,2-3,_")
    sub(bad, "(?i)\\w+", "The quick brown fox jumps", "<$0>", 1, "<The> quick brown fox jumps")
    case(bad, "(?:)", "a-b_c.d", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7")
    case(bad, "[ab]{2,4}", "abababababababababababab", "0-4;4-8;8-12;12-16;16-20;20-24")
    case(bad, "\\d+", "The quick brown fox jumps", "")
    sub(bad, "(?i:ab)c", "abababababababababababab", "x$y", 0, "abababababababababababab")
    split(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abcabc", 2, "6:abcabc|")
    case(bad, "(x+x+)+y", "日本語のテキスト", "")
    case(bad, "(?u)\\B", "Привет Мир", "2-2;4-4;6-6;8-8;10-10;15-15;17-17")
    case(bad, "\\bfoo\\b", "abab", "")
    sub(bad, "(?i)ж+", "((a)(b))", "${n}${m}", 1, "((a)(b))")
    case(bad, "\\W+", "((a)(b))", "0-2;3-5;6-8")
    sub(bad, "(?i)[é]+", "abababababababababababab", "${n}${m}", 1, "abababababababababababab")
    case(bad, "(a+?)(a*)", "aaaaaaaaaaaab", "0-12,0-1,1-12")
    case(bad, "(ab)?", "hello,world,,end", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_;11-11,_;12-12,_;13-13,_;14-14,_;15-15,_;16-16,_")
    case(bad, "(f)(o)(o)", "aXbXc", "")
    case(bad, "<(\\w+)>", "hello,world,,end", "")
    case(bad, "(a|(b))*", "Привет Мир", "0-0,_,_;2-2,_,_;4-4,_,_;6-6,_,_;8-8,_,_;10-10,_,_;12-12,_,_;13-13,_,_;15-15,_,_;17-17,_,_;19-19,_,_")
    split(bad, "an", "aaa", 0, "3:aaa|")
    case(bad, "(?x) a  # commentaire\n b", "emoji 😀 test 😀😀", "")
    case(bad, "(a)|(b)", "aXbxAB", "0-1,0-1,_;2-3,_,2-3")
    case(bad, "[\\w.]+", "ab\r\ncd\r\n", "0-2;4-6")
    case(bad, "\\bfoo\\b", "abababababababababababab", "")
}

fn groupe_3(bad: &mut i64) {
    case(bad, "(?m)^\\s*#.*$", "aXbXc", "")
    case(bad, "(x+x+)+y", "été café", "")
    case(bad, "a|ab|abc", "foo bar baz", "5-6;9-10")
    case(bad, "(\\w)(\\w)?", "été café", "2-3,2-3,_;6-8,6-7,7-8;8-9,8-9,_")
    case(bad, "(?x) a  # commentaire\n b", "aaa", "")
    case(bad, "[A-Z]{2,}", "abababababababababababab", "")
    case(bad, ".{0,3}x", "αβγ ΑΒΓ", "")
    split(bad, "(?x) a | b ", "((a)(b))", 2, "2:((|5:)(b))|")
    sub(bad, "x*", "foo.bar@example.com, baz@qux.org", "${}", 2, "${}f${}oo.bar@example.com, baz@qux.org")
    sub(bad, "\\(a\\)", "foo bar baz", "${n}${m}", 0, "foo bar baz")
    case(bad, "^abc$", "x=1, y=22; z=333", "")
    sub(bad, "(?u)\\w+", "", "${n}${m}", 0, "")
    split(bad, "(?m)^", "aaa", 0, "0:|3:aaa|")
    split(bad, "a\\z", "foo.bar@example.com, baz@qux.org", 2, "32:foo.bar@example.com, baz@qux.org|")
    sub(bad, "(a|(b))*", "Привет Мир", "$0$0", 0, "Привет Мир")
    split(bad, "(?s)a.c", "", 0, "0:|")
    split(bad, "[^[:alpha:]]+", "abc", 3, "3:abc|")
    case(bad, "\\d+", "abcabc", "")
    case(bad, "\\d{1,3}", "\n\n", "")
    split(bad, ".{3}", "ab\r\ncd\r\n", 2, "0:|5:\ncd\r\n|")
    sub(bad, "(?ms)^.*$", "aaa", "é$0😀", 0, "éaaa😀")
    split(bad, "\\u00e9", "  padded  ", 3, "10:  padded  |")
    case(bad, "(?m)^(\\w+)$", "a\nb\n", "0-1,0-1;2-3,2-3")
    case(bad, "日本", "aXbxAB", "")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "The quick brown fox jumps", "")
    split(bad, "(a|b)(c|d)?e?", "", 0, "0:|")
    split(bad, "\\(a\\)", "ab\r\ncd\r\n", 2, "8:ab\r\ncd\r\n|")
    split(bad, "\\w+@\\w+\\.\\w+", "abc", 2, "3:abc|")
    sub(bad, "\\B", "aaa", "a${b", 0, "aa${baa${ba")
    split(bad, "(a*)+", "a-b_c.d", 3, "0:|1:-|5:b_c.d|")
    case(bad, "", "a,b;c d", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7")
    split(bad, "\\x{1F600}", "  padded  ", 0, "10:  padded  |")
    split(bad, "😀", "The quick brown fox jumps", 2, "25:The quick brown fox jumps|")
    case(bad, "a{0,}", "abababababababababababab", "0-1;2-3;4-5;6-7;8-9;10-11;12-13;14-15;16-17;18-19;20-21;22-23;24-24")
    case(bad, "()", "tab\tsep\tvalues", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14")
    case(bad, "(?im)^a$", "The quick brown fox jumps", "")
    case(bad, "[^\\s]+", "hello,world,,end", "0-16")
    sub(bad, "(ab){0,2}c", "été café", "é$0😀", 1, "été éc😀afé")
    split(bad, "((a)|(b))+", "abcabc", 0, "0:|1:c|1:c|")
    case(bad, "[[:^alpha:]]+", "mixed 日本 and abc 123", "5-13;16-17;20-24")
    case(bad, "\\x41", "a", "")
    case(bad, "[a-z0-9_]+", "abcabc", "0-6")
    sub(bad, "é", "αβγ ΑΒΓ", "$1a", 1, "αβγ ΑΒΓ")
    split(bad, "a\\z", "mixed 日本 and abc 123", 2, "24:mixed 日本 and abc 123|")
    sub(bad, "[]a]", "a,b;c d", "é$0😀", 0, "éa😀,b;c d")
    case(bad, "a?", "abc", "0-1;2-2;3-3")
    case(bad, "\\w+\\s*=\\s*\\w+", "abab", "")
    case(bad, "\\\\", "abc", "")
    case(bad, "|", "a\nb\n", "0-0;1-1;2-2;3-3;4-4")
    case(bad, "[\\d]+", "0123456789", "0-10")
    case(bad, "an", "\n", "")
    case(bad, "x", "aaa", "")
    case(bad, "(ab){2}", "aXbxAB", "")
    split(bad, "a{0}", "abcabc", 3, "0:|1:a|5:bcabc|")
    case(bad, "(?:(a)|(b))+", "tab\tsep\tvalues", "1-3,1-2,2-3;9-10,9-10,_")
    case(bad, "foo", "\n\n", "")
    case(bad, ".{0,3}x", "aaa", "")
    case(bad, "[ab]{2,4}", "foo bar baz", "4-6;8-10")
    case(bad, "[-a]", "aaa", "0-1;1-2;2-3")
    sub(bad, "\\w+\\s*=\\s*\\w+", "((a)(b))", "é$0😀", 1, "((a)(b))")
}

fn groupe_4(bad: &mut i64) {
    split(bad, "😀", "foo.bar@example.com, baz@qux.org", 3, "32:foo.bar@example.com, baz@qux.org|")
    case(bad, "(?u)\\s+", "\n", "0-1")
    sub(bad, "\\b", "<a><b></b></a>", "$$", 0, "<$a$><$b$></$b$></$a$>")
    sub(bad, ".", "The quick brown fox jumps", "$m/$d/$y", 0, "//////////////////////////////////////////////////")
    case(bad, "a", "abc", "0-1")
    case(bad, "(?i)É", "xyzzy", "")
    sub(bad, "(?u)[^\\w]+", "Привет Мир", "$0$0", 2, "Привет  Мир")
    case(bad, "a{0,1}", "a1b22c333", "0-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9")
    case(bad, "(a)|(b)", "2024-05-17 and 1999-12-31", "11-12,11-12,_")
    case(bad, "\\Aa", "aaa", "0-1")
    case(bad, "(?i)A", "a1b22c333", "0-1")
    case(bad, ".+", "a\nb\n", "0-1;2-3")
    sub(bad, "\\b\\w+\\b", "αβγ ΑΒΓ", "<$0>", 2, "αβγ ΑΒΓ")
    case(bad, "b", "emoji 😀 test 😀😀", "")
    case(bad, "a$", "\n", "")
    case(bad, "(?s)/\\*.*?\\*/", "Привет Мир", "")
    case(bad, "(?u)\\B", "\n", "0-0;1-1")
    case(bad, "^", "  padded  ", "0-0")
    case(bad, "[\\d]+", "banana", "")
    case(bad, "(ab)?", "aaaaaaaaaaaab", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_;11-13,11-13")
    case(bad, "(a+)+", "  padded  ", "3-4,3-4")
    case(bad, "(?i)(?-i)a", "\n\n", "")
    case(bad, "a{1,2}?", "aXbxAB", "0-1")
    case(bad, "\\u00e9", "Mississippi", "")
    sub(bad, "(?x)\\ a", "", "$9", 1, "")
    case(bad, ".{0,3}x", "xyzzy", "0-1")
    case(bad, "[abc]", "hello,world,,end", "")
    case(bad, "\\b", "banana", "0-0;6-6")
    sub(bad, "^", "abababababababababababab", "$9", 0, "abababababababababababab")
    sub(bad, "(?:)", "abc", "[$1]", 0, "[]a[]b[]c[]")
    sub(bad, "(?u)\\W+", "abab", "${}", 2, "abab")
    sub(bad, "\\*", "été café", "$1a", 2, "été café")
    case(bad, "(ab){1,2}", "ab\r\ncd\r\n", "0-2,0-2")
    case(bad, "[[:space:]]+", "abcabc", "")
    split(bad, "abc|abd|ab", "hello,world,,end", 3, "16:hello,world,,end|")
    split(bad, "a\\z", "aaaaaaaaaaaab", 2, "13:aaaaaaaaaaaab|")
    sub(bad, "(ab){1,2}", "<a><b></b></a>", "$$", 0, "<a><b></b></a>")
    case(bad, "|a", "xyzzy", "0-0;1-1;2-2;3-3;4-4;5-5")
    case0(bad, "(a*)*b", "\n\n", "")
    case(bad, "[-a]", "\n\n", "")
    sub(bad, "[a\\-z]", "word1 word2  word3", "é$0😀", 1, "word1 word2  word3")
    case(bad, "^(a+)+$", "xyzzy", "")
    case(bad, "\\b\\w+\\b", "αβγ ΑΒΓ", "")
    case(bad, "a.*c", "a1b22c333", "0-6")
    split(bad, "(a?){6}a{6}", "aXbXc", 0, "5:aXbXc|")
    sub(bad, "(<\\w+>)(.*?)(</\\w+>)", "ab\r\ncd\r\n", "${}", 1, "ab\r\ncd\r\n")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "_under_score9", "")
    sub(bad, "\\w+", "aaaaaaaaaaaab", "$9", 2, "")
    sub(bad, "\\.", "aXbXc", "x$y", 0, "aXbXc")
    case(bad, "^(.*)\\n", "foo bar baz", "")
    case(bad, "(a|b)*", "_under_score9", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_;11-11,_;12-12,_;13-13,_")
    case(bad, "(?i)A", "  padded  ", "3-4")
    case(bad, "a(?i:b)c", "foo.bar@example.com, baz@qux.org", "")
    split(bad, "(.)(.)(.)", "aXbXc", 3, "0:|2:Xc|")
    split(bad, ".*", "\n", 3, "0:|1:\n|0:|")
    case(bad, "(a)|b", "été café", "7-8,7-8")
    case(bad, "(a|b)(c|d)?e?", "", "")
    sub(bad, "[A-Z][a-z]*", "a", "[$1]", 2, "a")
    case(bad, "()", "The quick brown fox jumps", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16;17-17,17-17;18-18,18-18;19-19,19-19;20-20,20-20;21-21,21-21;22-22,22-22;23-23,23-23;24-24,24-24;25-25,25-25")
    sub(bad, "(|a)", "Mississippi", "${n}${m}", 0, "Mississippi")
}

fn groupe_5(bad: &mut i64) {
    sub(bad, "\\n", "2024-05-17 and 1999-12-31", "${1}x", 1, "2024-05-17 and 1999-12-31")
    case0(bad, "(a*)+", "aaa", "0-3")
    case(bad, "(?i)abc", "xyzzy", "")
    case(bad, "(?u)\\w", "\n\n", "")
    case(bad, "a\\+b", "abc", "")
    case(bad, "(?s).", "abc", "0-1;1-2;2-3")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "_under_score9", "")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "abab", "")
    case(bad, "[[:alpha:]]+", "Mississippi", "0-11")
    case(bad, "(?s).", "aXbXc", "0-1;1-2;2-3;3-4;4-5")
    case(bad, "[^abc]", "a", "")
    case(bad, "(?i:a)(?-i:b)", "banana", "")
    sub(bad, "foobar|foo", "_under_score9", "$9", 0, "_under_score9")
    sub(bad, "foo", "line1\nline2\r\nline3\n", "$9", 0, "line1\nline2\r\nline3\n")
    case(bad, "a??", "((a)(b))", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    sub(bad, "\\s*\\d+\\s*", "αβγ ΑΒΓ", "$$", 0, "αβγ ΑΒΓ")
    case(bad, "[abc]", "été café", "6-7;7-8")
    sub(bad, "(?u)(\\w+)\\s+(\\w+)", "a1b22c333", "[$k=$v]", 2, "a1b22c333")
    split(bad, "a{3}", "abc", 0, "3:abc|")
    case(bad, "a|b|c", "a", "0-1")
    case(bad, "[[:space:]]+", "abab", "")
    sub(bad, "an", "aaa", "x$y", 0, "aaa")
    case(bad, "(a|(b))*", "  padded  ", "0-0,_,_;1-1,_,_;2-2,_,_;3-4,3-4,_;5-5,_,_;6-6,_,_;7-7,_,_;8-8,_,_;9-9,_,_;10-10,_,_")
    case(bad, "\\bfoo\\b", "ab\r\ncd\r\n", "")
    case(bad, "[\\]]", "banana", "")
    case(bad, "(?s:.)(.)", "aaa", "0-2,1-2")
    case(bad, "^$", "x=1, y=22; z=333", "")
    case(bad, "\\b\\d+\\b", "a\nb\n", "")
    case(bad, "[A-Z][a-z]*", "word1 word2  word3", "")
    sub(bad, "(ab)?", "abc", "[$k=$v]", 1, "[=]c")
    case(bad, "\\D+", "\n", "0-1")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "a1b22c333", "")
    sub(bad, "[\\w.]+", "mixed 日本 and abc 123", "[$k=$v]", 0, "[=] 日本 [=] [=] [=]")
    split(bad, "(a|b)(c|d)?e?", "<a><b></b></a>", 3, "1:<|2:><|9:></b></a>|")
    sub(bad, "a(?i:b)c", "0123456789", "[$k=$v]", 1, "0123456789")
    case(bad, "\\B", "", "0-0")
    case(bad, "\\D+", "aXbXc", "0-5")
    sub(bad, "(a)(?:b)(c)", "aXbXc", "<$0>", 0, "aXbXc")
    sub(bad, "(?P<n>a)|(?P<m>b)", "abab", "${}", 1, "${}bab")
    case(bad, "(?i)[^a]", "a1b22c333", "1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9")
    split(bad, "(a+)+", "word1 word2  word3", 2, "18:word1 word2  word3|")
    split(bad, "(?u)\\b\\w+\\b", "a", 2, "0:|0:|")
    case(bad, "a{2,}?", "a\nb\n", "")
    sub(bad, "(?m)^.*$", "aaa", "$$", 2, "$")
    case(bad, "a|b|c", "<a><b></b></a>", "1-2;4-5;8-9;12-13")
    split(bad, "[[:^alpha:]]+", "aXbxAB", 0, "6:aXbxAB|")
    case(bad, "(?:a+)+b", "ab\r\ncd\r\n", "0-2")
    case(bad, "\\x{1F600}", "line1\nline2\r\nline3\n", "")
    split(bad, "[[:space:]]+", "hello,world,,end", 0, "16:hello,world,,end|")
    case(bad, "(a*)(a+)", "a", "0-1,0-0,0-1")
    split(bad, "(((a)))", "aaa", 2, "0:|2:aa|")
    case(bad, "a{0,1}", "tab\tsep\tvalues", "0-0;1-2;3-3;4-4;5-5;6-6;7-7;8-8;9-10;11-11;12-12;13-13;14-14")
    sub(bad, "^$", "The quick brown fox jumps", "${n}${m}", 0, "The quick brown fox jumps")
    sub(bad, "(ab)+", "a1b22c333", "[$1]", 0, "a1b22c333")
    case(bad, "(?i)(a)(b)", "a-b_c.d", "")
    split(bad, "(ab)+", "foo.bar@example.com, baz@qux.org", 0, "32:foo.bar@example.com, baz@qux.org|")
    split(bad, "(?:a?){3}", "aaa", 0, "0:|0:|")
    case(bad, "(a|a)*b", "a,b;c d", "2-3,_")
    case(bad, "[[:space:]]+", "hello,world,,end", "")
    case(bad, "\\w+@\\w+\\.\\w+", "a\nb\n", "")
}

fn groupe_6(bad: &mut i64) {
    split(bad, "ab\\b", "aaa", 0, "3:aaa|")
    case(bad, "[[:alnum:]_]+", "line1\nline2\r\nline3\n", "0-5;6-11;13-18")
    sub(bad, ".+", "aaa", "[$k=$v]", 1, "[=]")
    case(bad, "\\w{2,}?", "foo.bar@example.com, baz@qux.org", "0-2;4-6;8-10;10-12;12-14;16-18;21-23;25-27;29-31")
    sub(bad, "(\\d+)(?:px|em|%)", "xyzzy", "${1}x", 0, "xyzzy")
    sub(bad, "foo", "\n\n", "$m/$d/$y", 1, "\n\n")
    split(bad, "[A-Z]{2,}", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
    case(bad, "(?s)a.c", "emoji 😀 test 😀😀", "")
    case(bad, "a|", "line1\nline2\r\nline3\n", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19")
    sub(bad, "\\d", "abc", "[$1]", 2, "abc")
    sub(bad, "[[:upper:]][[:lower:]]*", "aaa", "x$y", 0, "aaa")
    sub(bad, "\\\\", "hello,world,,end", "${}", 1, "hello,world,,end")
    sub(bad, "a|", "((a)(b))", "$1a", 0, "(()(b))")
    case(bad, "a{0}", "abc", "0-0;1-1;2-2;3-3")
    sub(bad, "(?m)^$", "foo.bar@example.com, baz@qux.org", "${0}!", 2, "foo.bar@example.com, baz@qux.org")
    sub(bad, "a+?", "a\nb\n", "[$1]", 0, "[]\nb\n")
    case(bad, "\\b(\\w+)\\s+x\\b", "banana", "")
    case(bad, "(?x) a b c ", "abab", "")
    case(bad, "(?ms)^.*$", "Привет Мир", "0-19")
    case(bad, "é", "a\nb\n", "")
    case(bad, "ss", "abab", "")
    sub(bad, "\\z", "abc", "[$1]", 0, "abc[]")
    sub(bad, "'(?:[^'\\\\]|\\\\.)*'", "  padded  ", "$$", 2, "  padded  ")
    split(bad, "x", "x=1, y=22; z=333", 3, "0:|15:=1, y=22; z=333|")
    split(bad, "(?is)A.C", "aaa", 0, "3:aaa|")
    split(bad, "(?:a|b)*?c", "aaaaaaaaaaaab", 2, "13:aaaaaaaaaaaab|")
    split(bad, "\\w+", "aaa", 0, "0:|0:|")
    case(bad, "[[:space:]]+", "  padded  ", "0-2;8-10")
    case(bad, "(((a)))", "word1 word2  word3", "")
    split(bad, "[[:alpha:]]+", "été café", 0, "2:é|3:é |2:é|")
    case(bad, "(a|b)*c", "line1\nline2\r\nline3\n", "")
    case(bad, ".{3}", "a1b22c333", "0-3;3-6;6-9")
    sub(bad, "x*", "aaa", "$", 1, "$aaa")
    case(bad, "(?m)^", "a1b22c333", "0-0")
    case(bad, "(?u)\\w", "banana", "0-1;1-2;2-3;3-4;4-5;5-6")
    case(bad, "(?s).", "((a)(b))", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8")
    sub(bad, "[a-zA-Z]+", "αβγ ΑΒΓ", "${0}!", 1, "αβγ ΑΒΓ")
    case(bad, "\\\\", "a\nb\n", "")
    case(bad, "a{0,}", "a1b22c333", "0-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9")
    case(bad, "(?x) a  # commentaire\n b", "0123456789", "")
    sub(bad, "a|b|c", "a,b;c d", "${}", 0, "${},${};${} d")
    case(bad, "(?i)(a)(b)", "0123456789", "")
    case(bad, "(a(b)?)+", "2024-05-17 and 1999-12-31", "11-12,11-12,_")
    split(bad, "[a-c]+", "a,b;c d", 0, "0:|1:,|1:;|2: d|")
    case(bad, "\\x{1F600}", "foo bar baz", "")
    case(bad, "(?m)a$", "aaa", "2-3")
    case(bad, "[^abc]", "0123456789", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10")
    sub(bad, "(?u)\\w", "aXbxAB", "$m/$d/$y", 1, "//XbxAB")
    case(bad, "[\\x41-\\x43]", "  padded  ", "")
    case(bad, "(?m)^a", "tab\tsep\tvalues", "")
    case(bad, "\\A", "banana", "0-0")
    case(bad, "(?i)(?-i)a", "0123456789", "")
    case(bad, "a.*c", "a-b_c.d", "0-5")
    split(bad, "(?:a|b)*?c", "abcabc", 3, "0:|0:|0:|")
    case(bad, "^abc$", "((a)(b))", "")
    sub(bad, "(?is)A.C", "line1\nline2\r\nline3\n", "é$0😀", 0, "line1\nline2\r\nline3\n")
    case(bad, "(?:a|b)*?c", "2024-05-17 and 1999-12-31", "")
    case(bad, "(?m)^(\\w+)$", "x=1, y=22; z=333", "")
    sub(bad, "[ab]{2,4}", "Привет Мир", "${}", 0, "Привет Мир")
    case(bad, "(?:a?){5}a{5}", "a\nb\n", "")
}

fn groupe_7(bad: &mut i64) {
    case(bad, "(?i)[^a]", "été café", "0-2;2-3;3-5;5-6;6-7;8-9;9-11")
    case(bad, "\\b(\\w+)\\s+x\\b", "Mississippi", "")
    case(bad, "^a", "abc", "0-1")
    case(bad, "[]a]", "foo.bar@example.com, baz@qux.org", "5-6;10-11;22-23")
    case(bad, "[\\s,;]+", "αβγ ΑΒΓ", "6-7")
    sub(bad, "[+-]?\\d+(?:\\.\\d+)?", "((a)(b))", "[$1]", 1, "((a)(b))")
    split(bad, "(?:(a)|(b))+", "tab\tsep\tvalues", 3, "1:t|6:\tsep\tv|4:lues|")
    split(bad, "(a|b)*c", "  padded  ", 0, "10:  padded  |")
    split(bad, "(?i)[^a]", "été café", 3, "0:|0:|8:é café|")
    case(bad, "..", "((a)(b))", "0-2;2-4;4-6;6-8")
    case(bad, "^a", "abab", "0-1")
    case(bad, "\\W+", "aaa", "")
    sub(bad, "(?s:.)(.)", "tab\tsep\tvalues", "${n}${m}", 0, "")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "hello,world,,end", "0-5,0-5;5-11,6-11;11-12,12-12;12-16,13-16")
    case(bad, "a{2,3}", "abc", "")
    split(bad, "[a-c]+", "foo.bar@example.com, baz@qux.org", 2, "4:foo.|26:r@example.com, baz@qux.org|")
    case(bad, "(?is)A.C", "aaa", "")
    case(bad, "(?i)abc", "aaaaaaaaaaaab", "")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "aaa", "")
    sub(bad, "a.*?c", "abababababababababababab", "a${b", 0, "abababababababababababab")
    sub(bad, "(?u)\\B", "0123456789", "$", 2, "0$1$23456789")
    sub(bad, "(a)(?:b)(c)", "a,b;c d", "é$0😀", 1, "a,b;c d")
    case(bad, "a{3}", "aaa", "0-3")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "aXbXc", "")
    case(bad, "$", "aXbXc", "5-5")
    case(bad, "(?s).*", "Mississippi", "0-11")
    sub(bad, "(?im)^a$", "aXbXc", "$0$0", 1, "aXbXc")
    split(bad, "[^[:alpha:]]+", "tab\tsep\tvalues", 2, "3:tab|10:sep\tvalues|")
    sub(bad, "(a|ab)(c|bcd)(d*)", "0123456789", "x$y", 0, "0123456789")
    case(bad, "[]a]", "((a)(b))", "2-3")
    sub(bad, ".{3}", "abc", "$9", 2, "")
    split(bad, "..", "aXbxAB", 0, "0:|0:|0:|0:|")
    case(bad, "(?:a?){3}", "aaa", "0-3")
    case(bad, "(ab)*", "0123456789", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_")
    case(bad, "[[:alnum:]_]+", "aaa", "0-3")
    case(bad, "a{2,}?", "\n\n", "")
    case(bad, "a{3}", "abcabc", "")
    case(bad, "[[:punct:]]", "Mississippi", "")
    split(bad, "(?i)[а-я]+", "((a)(b))", 0, "8:((a)(b))|")
    case(bad, "(?i)é", "日本語のテキスト", "")
    split(bad, "(ab){2}", "word1 word2  word3", 2, "18:word1 word2  word3|")
    case(bad, "[]a]", "", "")
    case(bad, "(a)?(b)?(c)?", "word1 word2  word3", "0-0,_,_,_;1-1,_,_,_;2-2,_,_,_;3-3,_,_,_;4-4,_,_,_;5-5,_,_,_;6-6,_,_,_;7-7,_,_,_;8-8,_,_,_;9-9,_,_,_;10-10,_,_,_;11-11,_,_,_;12-12,_,_,_;13-13,_,_,_;14-14,_,_,_;15-15,_,_,_;16-16,_,_,_;17-17,_,_,_;18-18,_,_,_")
    sub(bad, "|a", "mixed 日本 and abc 123", "$", 0, "$m$i$x$e$d$ $日$本$ $a$n$d$ $a$b$c$ $1$2$3$")
    split(bad, "(?i)(?-i)a", "0123456789", 2, "10:0123456789|")
    case(bad, "(?x)[ab] c", "abc", "1-3")
    case(bad, "(a*)b", "Mississippi", "")
    split(bad, "(?:\\w+\\s){2}", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "(\\d+)(?:px|em|%)", "xyzzy", "")
    case(bad, "a\\+b", "mixed 日本 and abc 123", "")
    sub(bad, "((a)|(b))+", "  padded  ", "${n}${m}", 2, "  pdded  ")
    split(bad, "[a-zA-Z]+", "a-b_c.d", 0, "0:|1:-|1:_|1:.|0:|")
    case0(bad, "(a*)*c", "mixed 日本 and abc 123", "19-20")
    case(bad, "(a|a)*b", "\n", "")
    case(bad, "a{2,}?", "a1b22c333", "")
    split(bad, "\\B", "abc", 2, "1:a|2:bc|")
    split(bad, "(?m)a\\z", "aXbxAB", 0, "6:aXbxAB|")
    sub(bad, "[A-Z]{2,}", "a1b22c333", "$", 1, "a1b22c333")
    case(bad, "^abc$", "tab\tsep\tvalues", "")
    case(bad, "[^\\s]+", "line1\nline2\r\nline3\n", "0-5;6-11;13-18")
}

fn groupe_8(bad: &mut i64) {
    case(bad, "[\\x41-\\x43]", "abababababababababababab", "")
    sub(bad, "bar", "x=1, y=22; z=333", "<$0>", 0, "x=1, y=22; z=333")
    case(bad, "(a)|(b)", "abc", "0-1,0-1,_;1-2,_,1-2")
    case(bad, "\\Aa", "abc", "0-1")
    sub(bad, "b", "emoji 😀 test 😀😀", "$", 0, "emoji 😀 test 😀😀")
    case(bad, "an", "aaaaaaaaaaaab", "")
    case(bad, "(a+?)(a*)", "emoji 😀 test 😀😀", "")
    split(bad, "(?i)a(?s).b", "abc", 0, "3:abc|")
    case(bad, "(?i)é", "abcabc", "")
    split(bad, "\\D+", "\n", 3, "0:|0:|")
    sub(bad, "(a*)b", "abc", "x$y", 0, "xc")
    case(bad, "(?u)\\b\\w+\\b", "abababababababababababab", "0-24")
    sub(bad, "[[:alpha:]]+", "\n\n", "[$k=$v]", 1, "\n\n")
    case(bad, "a*?", "a1b22c333", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9")
    sub(bad, "(((a)))", "aaa", "$m/$d/$y", 0, "//////")
    case(bad, "[a\\-z]", "Mississippi", "")
    split(bad, "(a+)+", "Привет Мир", 0, "19:Привет Мир|")
    case(bad, "[^]a]", "  padded  ", "0-1;1-2;2-3;4-5;5-6;6-7;7-8;8-9;9-10")
    case(bad, "[\\x41-\\x43]", "", "")
    case(bad, "(((a)))", "hello,world,,end", "")
    case0(bad, "(a*)*b", "", "")
    case(bad, "(?i)[é]+", "  padded  ", "")
    case(bad, "(a)(b)?(c)?", "a,b;c d", "0-1,0-1,_,_")
    case(bad, "(a|)", "Mississippi", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11")
    case(bad, "(a|b)*c", "αβγ ΑΒΓ", "")
    case(bad, "\\B", "foo bar baz", "1-1;2-2;5-5;6-6;9-9;10-10")
    split(bad, "(\\w+\\s?)*$", "<a><b></b></a>", 0, "14:<a><b></b></a>|0:|")
    case(bad, "((a+)+)+x", "Привет Мир", "")
    split(bad, "(?s).*", "line1\nline2\r\nline3\n", 2, "0:|0:|")
    split(bad, "\\W+", "tab\tsep\tvalues", 0, "3:tab|3:sep|6:values|")
    split(bad, "a{2,3}", "The quick brown fox jumps", 0, "25:The quick brown fox jumps|")
    case(bad, "a(?i:b)c", "abc", "0-3")
    sub(bad, "(?i)\\w+", "tab\tsep\tvalues", "<$0>", 2, "<tab>\t<sep>\tvalues")
    case(bad, "(a*)b", "xyzzy", "")
    case(bad, "\\n", "a,b;c d", "")
    case(bad, "(ab){0,2}c", "a,b;c d", "4-5,_")
    sub(bad, "(?i)ΑΒΓ", "foo bar baz", "x$y", 0, "foo bar baz")
    case(bad, "a*", "((a)(b))", "0-0;1-1;2-3;4-4;5-5;6-6;7-7;8-8")
    case(bad, "\\D+", "abc", "0-3")
    sub(bad, "(?i:ab)c", "aaa", "$$", 0, "aaa")
    case(bad, "(|a)", "aXbxAB", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6")
    case(bad, "😀", "foo.bar@example.com, baz@qux.org", "")
    sub(bad, "\\s+", "emoji 😀 test 😀😀", "<$0>", 0, "emoji< >😀< >test< >😀😀")
    split(bad, "(?ms)^.*$", "line1\nline2\r\nline3\n", 0, "0:|0:|")
    split(bad, "(?-i)a", "aaa", 0, "0:|0:|0:|0:|")
    sub(bad, "(?s).", "aaa", "$", 0, "$$$")
    sub(bad, "(?i)é", "2024-05-17 and 1999-12-31", "$", 2, "2024-05-17 and 1999-12-31")
    case0(bad, "(a*)*b", "2024-05-17 and 1999-12-31", "")
    case(bad, "(?x)\\ a", "αβγ ΑΒΓ", "")
    split(bad, "(a*?)*?b", "日本語のテキスト", 0, "24:日本語のテキスト|")
    sub(bad, "(?s)a.c", "", "x$y", 1, "")
    case(bad, "(?m:^)a", "hello,world,,end", "")
    sub(bad, "(?u)\\b\\w+\\b", "a\nb\n", "é$0😀", 2, "éa😀\néb😀\n")
    case(bad, "(?:a+)+b", "hello,world,,end", "")
    case(bad, "(a|b)*c", "abcabc", "0-3,1-2;3-6,4-5")
    split(bad, "a{0,1}", "tab\tsep\tvalues", 3, "0:|1:t|12:b\tsep\tvalues|")
    case(bad, "(?u)\\B", "\n\n", "0-0;1-1;2-2")
    split(bad, "[^\\s]+", "abc", 2, "0:|0:|")
    sub(bad, ".", "abc", "$1-$2", 1, "-bc")
    case(bad, "(?:ab)*", "tab\tsep\tvalues", "0-0;1-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14")
}

fn groupe_9(bad: &mut i64) {
    case(bad, "(?:ab)*", "_under_score9", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13")
    case(bad, "a{2,}", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "(?m)^", "a", "0-0")
    sub(bad, "a\\z", "aaaaaaaaaaaab", "$9", 2, "aaaaaaaaaaaab")
    case(bad, "^$", "The quick brown fox jumps", "")
    sub(bad, "\\$\\{(\\w+)\\}", "日本語のテキスト", "<$0>", 1, "日本語のテキスト")
    case(bad, "\\b", "abc", "0-0;3-3")
    sub(bad, "a.c", "a-b_c.d", "$$", 0, "a-b_c.d")
    case(bad, "\\w+\\s*=\\s*\\w+", "aaa", "")
    case(bad, "[a-c]+", "0123456789", "")
    case(bad, "(ab)+", "word1 word2  word3", "")
    case(bad, "(?m)^.*$", "abc", "0-3")
    split(bad, "(?i:a)(?-i:b)", "Привет Мир", 2, "19:Привет Мир|")
    case(bad, "(?i)ΑΒΓ", "tab\tsep\tvalues", "")
    case(bad, "(foo|bar)+", "word1 word2  word3", "")
    case(bad, ".{3}", "aaa", "0-3")
    case(bad, "()", "line1\nline2\r\nline3\n", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16;17-17,17-17;18-18,18-18;19-19,19-19")
    sub(bad, "a|b|c", "xyzzy", "[$1]", 1, "xyzzy")
    case(bad, "foo|foobar", "tab\tsep\tvalues", "")
    case(bad, "a*?", "The quick brown fox jumps", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25")
    case(bad, "(?i)[a-c]+", "0123456789", "")
    case(bad, "\\d", "été café", "")
    case(bad, "[[:upper:]][[:lower:]]*", "_under_score9", "")
    sub(bad, "\\d+", "The quick brown fox jumps", "$1-$2", 0, "The quick brown fox jumps")
    case(bad, "\\\\", "aaa", "")
    sub(bad, "(a+)+", "abcabc", "$$", 0, "$bc$bc")
    case(bad, "[[:alnum:]_]+", "<a><b></b></a>", "1-2;4-5;8-9;12-13")
    case(bad, "(a)|(b)", "\n\n", "")
    sub(bad, "[^abc]", "a", "a${b", 1, "a")
    case(bad, "(?m)^a", "banana", "")
    case(bad, "a{3}", "a,b;c d", "")
    case(bad, "\\D+", "a1b22c333", "0-1;2-3;5-6")
    case(bad, "x*", "0123456789", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "(?:(a)|(b))+", "The quick brown fox jumps", "10-11,_,10-11")
    split(bad, "\\bfoo\\b", "a1b22c333", 0, "9:a1b22c333|")
    case(bad, "a?", "a,b;c d", "0-1;2-2;3-3;4-4;5-5;6-6;7-7")
    split(bad, "(a+)+b", "αβγ ΑΒΓ", 3, "13:αβγ ΑΒΓ|")
    case(bad, "\\b", "a-b_c.d", "0-0;1-1;2-2;5-5;6-6;7-7")
    case(bad, "x*", "abab", "0-0;1-1;2-2;3-3;4-4")
    case(bad, "(a|b)+?", "aaaaaaaaaaaab", "0-1,0-1;1-2,1-2;2-3,2-3;3-4,3-4;4-5,4-5;5-6,5-6;6-7,6-7;7-8,7-8;8-9,8-9;9-10,9-10;10-11,10-11;11-12,11-12;12-13,12-13")
    case(bad, "a*?", "aaa", "0-0;1-1;2-2;3-3")
    case(bad, "\\$\\{(\\w+)\\}", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "(?:a{2}){2}", "aaa", "")
    split(bad, "(?i)straße", "((a)(b))", 0, "8:((a)(b))|")
    split(bad, "[^a-c]+", "abc", 3, "3:abc|")
    case(bad, "(?:ab)*", "a", "0-0;1-1")
    case(bad, "[abc]", "a,b;c d", "0-1;2-3;4-5")
    case(bad, "\\$\\{(\\w+)\\}", "日本語のテキスト", "")
    case(bad, "(a*)(b*)", "<a><b></b></a>", "0-0,0-0,0-0;1-2,1-2,2-2;3-3,3-3,3-3;4-5,4-4,4-5;6-6,6-6,6-6;7-7,7-7,7-7;8-9,8-8,8-9;10-10,10-10,10-10;11-11,11-11,11-11;12-13,12-13,13-13;14-14,14-14,14-14")
    case(bad, "(a+)+", "Привет Мир", "")
    case(bad, "\\w+@\\w+\\.\\w+", "\n", "")
    case(bad, "a?", "mixed 日本 and abc 123", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;9-9;12-12;13-14;15-15;16-16;17-18;19-19;20-20;21-21;22-22;23-23;24-24")
    case(bad, "\\b\\d+\\b", "abab", "")
    split(bad, "(?im)^a$", "aaa", 0, "3:aaa|")
    case(bad, "(a(b)?)+", "aaaaaaaaaaaab", "0-13,11-13,12-13")
    sub(bad, "(?i)[é]+", "aaa", "$", 0, "aaa")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "a", "")
    sub(bad, "(?m)^.*$", "((a)(b))", "é$0😀", 2, "é((a)(b))😀")
    case(bad, "a.*c", "foo bar baz", "")
    split(bad, "|a", "((a)(b))", 0, "0:|1:(|1:(|1:a|1:)|1:(|1:b|1:)|1:)|0:|")
}

fn groupe_10(bad: &mut i64) {
    case(bad, "a||b", "aaa", "0-1;1-2;2-3")
    case(bad, "(?m)a\\z", "a,b;c d", "")
    case(bad, "(?:(a)|(b))+", "\n", "")
    sub(bad, "(ab)*?c", "line1\nline2\r\nline3\n", "${1}x", 0, "line1\nline2\r\nline3\n")
    split(bad, "\\Aa", "abc", 0, "0:|2:bc|")
    sub(bad, "[[:^alpha:]]+", "Mississippi", "$1-$2", 1, "Mississippi")
    case(bad, "\\bab", "été café", "")
    case(bad, "(?i)a(?s).b", "abc", "")
    case(bad, ".", "aaa", "0-1;1-2;2-3")
    case(bad, "a+", "abc", "0-1")
    sub(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "aaa", "${1}x", 1, "aaa")
    case(bad, "[[:punct:]]", "été café", "")
    split(bad, "(?i)x+", "  padded  ", 3, "10:  padded  |")
    split(bad, "a+", "aaa", 2, "0:|0:|")
    split(bad, "\\d{1,3}", "\n\n", 2, "2:\n\n|")
    case(bad, "\\d", "tab\tsep\tvalues", "")
    case(bad, "(?i)\\w+", "banana", "0-6")
    case(bad, "(?:(a)|(b))+", "foo bar baz", "4-6,5-6,4-5;8-10,9-10,8-9")
    split(bad, "^(.*)\\n", "a-b_c.d", 0, "7:a-b_c.d|")
    sub(bad, "a{2}", "\n\n", "$$", 0, "\n\n")
    split(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "abc", 3, "3:abc|")
    case(bad, ".*", "Привет Мир", "0-19")
    case(bad, "(?i)\\bfoo\\b", "hello,world,,end", "")
    sub(bad, "^$", "<a><b></b></a>", "${}", 0, "<a><b></b></a>")
    case(bad, "(?i)[^a]", "banana", "0-1;2-3;4-5")
    sub(bad, "a+", "", "[$k=$v]", 2, "")
    sub(bad, "(a)?(b)?(c)?", "abababababababababababab", "$1-$2", 0, "a-ba-ba-ba-ba-ba-ba-ba-ba-ba-ba-ba-b")
    case(bad, "(.*?)(\\d+)", "aaa", "")
    case0(bad, "(a*)*b", "xyzzy", "")
    split(bad, "(?x)\\ a", "foo bar baz", 0, "11:foo bar baz|")
    case(bad, "()", "aXbXc", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5")
    case(bad, "(ab)+", "abc", "0-2,0-2")
    case(bad, "(a|b|ab)*c", "hello,world,,end", "")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "x=1, y=22; z=333", "2-3;7-9;13-16")
    case(bad, "\\w+\\s*=\\s*\\w+", "abc", "")
    case(bad, "\\n", "ab\r\ncd\r\n", "3-4;7-8")
    case(bad, "\\x41", "日本語のテキスト", "")
    split(bad, "[\\x{1F600}-\\x{1F64F}]", "aaaaaaaaaaaab", 3, "13:aaaaaaaaaaaab|")
    split(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "a,b;c d", 0, "7:a,b;c d|")
    case(bad, "()", "aaa", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3")
    sub(bad, "\\s+", "abab", "$9", 0, "abab")
    case(bad, "\\A", "The quick brown fox jumps", "0-0")
    case(bad, ".", "The quick brown fox jumps", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13;13-14;14-15;15-16;16-17;17-18;18-19;19-20;20-21;21-22;22-23;23-24;24-25")
    case(bad, "(?x)\\ a", "été café", "")
    case(bad, "\\(a\\)", "ab\r\ncd\r\n", "")
    split(bad, "[ab]{2,4}", "a", 3, "1:a|")
    case(bad, "(?i)\\bfoo\\b", "mixed 日本 and abc 123", "")
    case(bad, "(.*a){5}", "abc", "")
    case(bad, "(\\w+\\s?)*$", "  padded  ", "10-10,_")
    sub(bad, "b", "a\nb\n", "é$0😀", 2, "a\néb😀\n")
    case(bad, "(a*)b", "\n", "")
    case(bad, ".+", "aaa", "0-3")
    case(bad, "a\\z", "abababababababababababab", "")
    case(bad, "(ab)*?c", "foo.bar@example.com, baz@qux.org", "16-17,_")
    sub(bad, "\\W+", "((a)(b))", "$1a", 0, "ab")
    case(bad, "ab|cd|ef", "aXbxAB", "")
    case(bad, "\\.", "xyzzy", "")
    sub(bad, "[\\x41-\\x43]", "aaa", "a${b", 2, "aaa")
    sub(bad, "(?m)^\\s*#.*$", "\n", "$1-$2", 1, "\n")
    case(bad, "[^a-c]+", "a1b22c333", "1-2;3-5;6-9")
}

fn groupe_11(bad: &mut i64) {
    split(bad, "(?i)(?-i)a", "abc", 0, "0:|2:bc|")
    sub(bad, "(a|a)*b", "aaa", "é$0😀", 0, "aaa")
    sub(bad, "\"[^\"]*\"", "aXbxAB", "$1a", 2, "aXbxAB")
    sub(bad, "\\S+", "\n", "a${b", 0, "\n")
    split(bad, "(a*)+", "a,b;c d", 3, "0:|1:,|5:b;c d|")
    case(bad, "\\\\", "foo.bar@example.com, baz@qux.org", "")
    split(bad, "()", "abababababababababababab", 3, "0:|1:a|23:bababababababababababab|")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "aaa", "")
    case(bad, "(?i)x+", "aaa", "")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "aXbxAB", "")
    split(bad, "\\w+\\s*=\\s*\\w+", "  padded  ", 0, "10:  padded  |")
    case(bad, "(ab){2}", "\n", "")
    sub(bad, "(?i)\\w+", "foo.bar@example.com, baz@qux.org", "$0$0", 1, "foofoo.bar@example.com, baz@qux.org")
    case(bad, "$", "\n", "1-1")
    case(bad, "\\Aa", "Привет Мир", "")
    sub(bad, "(?m)a$", "abcabc", "[$k=$v]", 0, "abcabc")
    case(bad, "a.c", "a-b_c.d", "")
    case(bad, "(|a)", "emoji 😀 test 😀😀", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16;20-20,20-20;24-24,24-24")
    case(bad, "\\w+@\\w+\\.\\w+", "abc", "")
    sub(bad, "(?:\\w+\\s){2}", "a\nb\n", "$$", 0, "$")
    split(bad, "\\s+", "abab", 0, "4:abab|")
    case(bad, "(?m)a$", "0123456789", "")
    sub(bad, "(?x)[ab] c", "aaa", "[$1]", 2, "aaa")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "abababababababababababab", "")
    case(bad, "\\n", "x=1, y=22; z=333", "")
    case(bad, ".*?", "aaa", "0-0;1-1;2-2;3-3")
    case(bad, "\\.", "The quick brown fox jumps", "")
    case(bad, "[abc]", "2024-05-17 and 1999-12-31", "11-12")
    case(bad, "(?P<n>a)|(?P<m>b)", "abab", "0-1,0-1,_;1-2,_,1-2;2-3,2-3,_;3-4,_,3-4")
    case(bad, "(?im)^a$", "abcabc", "")
    case(bad, "[^日本語]+", "Mississippi", "0-11")
    split(bad, "[ab]{2,4}", "abc", 0, "0:|1:c|")
    case(bad, "(?s:.)(.)", "tab\tsep\tvalues", "0-2,1-2;2-4,3-4;4-6,5-6;6-8,7-8;8-10,9-10;10-12,11-12;12-14,13-14")
    case(bad, "a*b*c*", "The quick brown fox jumps", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-8;9-9;10-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25")
    case(bad, "(?u)\\b\\w+\\b", "a\nb\n", "0-1;2-3")
    case(bad, "(?i)É", "a1b22c333", "")
    split(bad, "(a*)(a+)", "_under_score9", 0, "13:_under_score9|")
    sub(bad, "(?i)a(?s).b", "αβγ ΑΒΓ", "$$", 1, "αβγ ΑΒΓ")
    sub(bad, "[]a]", "foo.bar@example.com, baz@qux.org", "${n}${m}", 1, "foo.br@example.com, baz@qux.org")
    sub(bad, "a??", "aaa", "$0$0", 1, "aaa")
    case(bad, "(foo|bar)+", "", "")
    sub(bad, "a\\+b", "mixed 日本 and abc 123", "[$k=$v]", 0, "mixed 日本 and abc 123")
    split(bad, "(?m)a$", "abab", 0, "4:abab|")
    sub(bad, "(a|a)*b", "aXbxAB", "<$0>", 1, "aX<b>xAB")
    case(bad, "(\\d+)(?:px|em|%)", "x=1, y=22; z=333", "")
    case0(bad, "(a*)+", "mixed 日本 and abc 123", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;9-9;12-12;13-14;15-15;16-16;17-18;19-19;20-20;21-21;22-22;23-23;24-24")
    split(bad, "(?i)[а-я]+", "banana", 3, "6:banana|")
    sub(bad, "(a|b|ab)*c", "((a)(b))", "é$0😀", 2, "((a)(b))")
    case(bad, "(a?){6}a{6}", "0123456789", "")
    split(bad, "(((a)))", "abcabc", 0, "0:|2:bc|2:bc|")
    case(bad, "[\\w.]+@[\\w.]+", "  padded  ", "")
    case0(bad, "(a*)+", "abc", "0-1;2-2;3-3")
    sub(bad, "(a|b)+?", "日本語のテキスト", "[$1]", 0, "日本語のテキスト")
    case(bad, "a{2}", "0123456789", "")
    split(bad, "(a*)+", "mixed 日本 and abc 123", 0, "0:|1:m|1:i|1:x|1:e|1:d|1: |3:日|3:本|1: |1:n|1:d|1: |1:b|1:c|1: |1:1|1:2|1:3|0:|")
    sub(bad, "(?s).{2}", "2024-05-17 and 1999-12-31", "$1a", 2, "-05-17 and 1999-12-31")
    case(bad, "(a?){3}", "abc", "0-1,1-1;2-2,2-2;3-3,3-3")
    case(bad, "a+", "  padded  ", "3-4")
    split(bad, "a{0,}", "", 2, "0:|0:|")
    split(bad, "^(.*)\\n", "abcabc", 0, "6:abcabc|")
}

fn groupe_12(bad: &mut i64) {
    case(bad, "\\w{3}", "word1 word2  word3", "0-3;6-9;13-16")
    sub(bad, "(?i)x+", "foo.bar@example.com, baz@qux.org", "$1-$2", 0, "foo.bar@e-ample.com, baz@qu-.org")
    case(bad, "(a|aa)+b", "abc", "0-2,0-1")
    case(bad, "(a)?(b)?(c)?", "abababababababababababab", "0-2,0-1,1-2,_;2-4,2-3,3-4,_;4-6,4-5,5-6,_;6-8,6-7,7-8,_;8-10,8-9,9-10,_;10-12,10-11,11-12,_;12-14,12-13,13-14,_;14-16,14-15,15-16,_;16-18,16-17,17-18,_;18-20,18-19,19-20,_;20-22,20-21,21-22,_;22-24,22-23,23-24,_")
    sub(bad, "[[:digit:]]+", "\n\n", "${}", 0, "\n\n")
    sub(bad, "[[:space:]]+", "  padded  ", "é$0😀", 0, "é  😀paddedé  😀")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "x=1, y=22; z=333", "")
    case(bad, "\\s+", "aaa", "")
    split(bad, "[+-]?\\d+(?:\\.\\d+)?", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "a+?", "Привет Мир", "")
    case(bad, "a{3}", "The quick brown fox jumps", "")
    case(bad, "(.)(.)(.)", "aaa", "0-3,0-1,1-2,2-3")
    split(bad, "a*", "((a)(b))", 0, "0:|1:(|1:(|1:)|1:(|1:b|1:)|1:)|0:|")
    sub(bad, "\\s+", "aXbXc", "$", 0, "aXbXc")
    case(bad, "\\Aa", "abab", "0-1")
    sub(bad, "^(a+)+$", "xyzzy", "$9", 0, "xyzzy")
    case(bad, "(?i)(a)(b)", "abc", "0-2,0-1,1-2")
    sub(bad, "ss", "a,b;c d", "<$0>", 2, "a,b;c d")
    case(bad, "a{0,}", "", "0-0")
    split(bad, "(a*)*b", "abcabc", 3, "0:|1:c|1:c|")
    case(bad, "[^abc]", "\n", "0-1")
    case(bad, "(?m)^.*$", "Mississippi", "0-11")
    case(bad, "a*", "été café", "0-0;2-2;3-3;5-5;6-6;7-8;9-9;11-11")
    sub(bad, "(?s).*", "foo.bar@example.com, baz@qux.org", "${1}x", 1, "x")
    case(bad, "((a)|(b))+", "tab\tsep\tvalues", "1-3,2-3,1-2,2-3;9-10,9-10,9-10,_")
    case(bad, "(?x) a b c ", "tab\tsep\tvalues", "")
    split(bad, "(?u)[\\w]+", "aaa", 0, "0:|0:|")
    case(bad, "[\\x41-\\x43]", "ab\r\ncd\r\n", "")
    case(bad, "(?u)[^\\w]+", "abababababababababababab", "")
    case(bad, "abc|abd|ab", "a1b22c333", "")
    sub(bad, "[A-Z][a-z]*", "word1 word2  word3", "[$k=$v]", 0, "word1 word2  word3")
    case(bad, "[[:punct:]]", "abababababababababababab", "")
    case(bad, "$", "aaa", "3-3")
    case(bad, "(?s).", "aaa", "0-1;1-2;2-3")
    case(bad, "[[:upper:]][[:lower:]]*", "aXbXc", "1-3;3-5")
    sub(bad, "(?:a{2}){2}", "a1b22c333", "[$k=$v]", 0, "a1b22c333")
    case(bad, "(a|b)*", "abc", "0-2,1-2;3-3,_")
    sub(bad, "(?i)\\bfoo\\b", "hello,world,,end", "$9", 2, "hello,world,,end")
    case(bad, "(?m:^)a", "aXbXc", "0-1")
    split(bad, "(?i)straße", "aaa", 2, "3:aaa|")
    split(bad, "(a)(?:b)(c)", "abab", 2, "4:abab|")
    case(bad, "^.*$", "a,b;c d", "0-7")
    case(bad, "(?u)[\\w]+", "mixed 日本 and abc 123", "0-5;6-12;13-16;17-20;21-24")
    case(bad, "(a+|b+)*c", "aaa", "")
    case(bad, "(a|)", "tab\tsep\tvalues", "0-0,0-0;1-2,1-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-10,9-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14")
    case(bad, "(a|(b))*", "", "0-0,_,_")
    case(bad, "a+?", "aaa", "0-1;1-2;2-3")
    case0(bad, "(a*)+", "a,b;c d", "0-1;2-2;3-3;4-4;5-5;6-6;7-7")
    sub(bad, "[\\w.]+", "aXbXc", "$9", 2, "")
    case(bad, "\\w+@\\w+\\.\\w+", "mixed 日本 and abc 123", "")
    case(bad, "\\$\\{(\\w+)\\}", "emoji 😀 test 😀😀", "")
    case(bad, "(?i)\\bfoo\\b", "日本語のテキスト", "")
    split(bad, "(?x)[ab] c", "a", 3, "1:a|")
    sub(bad, "[a-c]+", "0123456789", "<$0>", 0, "0123456789")
    split(bad, "(ab)*?c", "aXbXc", 2, "4:aXbX|0:|")
    case(bad, "(?i)ж+", "((a)(b))", "")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "abc", "")
    split(bad, "^", "  padded  ", 0, "0:|10:  padded  |")
    case(bad, "\\x{1F600}", "xyzzy", "")
    sub(bad, "(?s)a.*?c", "hello,world,,end", "$9", 0, "hello,world,,end")
}

fn groupe_13(bad: &mut i64) {
    sub(bad, "(x+x+)+y", "line1\nline2\r\nline3\n", "$1a", 2, "line1\nline2\r\nline3\n")
    case(bad, "(?i)\\bfoo\\b", "foo bar baz", "0-3")
    case(bad, "(?m)a$", "abab", "")
    case(bad, "\\W+", "ab\r\ncd\r\n", "2-4;6-8")
    sub(bad, "\\W+", "aaa", "a${b", 0, "aaa")
    case(bad, "(a(b)?)+", "abcabc", "0-2,0-2,1-2;3-5,3-5,4-5")
    split(bad, "(a)|b", "abc", 2, "0:|2:bc|")
    case(bad, "x", "<a><b></b></a>", "")
    case(bad, "abc|abd|ab", "x=1, y=22; z=333", "")
    case(bad, "a|", "  padded  ", "0-0;1-1;2-2;3-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "(a|(b))*", "a1b22c333", "0-1,0-1,_;2-3,2-3,2-3;4-4,_,_;5-5,_,_;6-6,_,_;7-7,_,_;8-8,_,_;9-9,_,_")
    split(bad, "a{2,}?", "a1b22c333", 0, "9:a1b22c333|")
    case(bad, "[-a]", "日本語のテキスト", "")
    split(bad, "(.*a){5}", "  padded  ", 0, "10:  padded  |")
    case(bad, "ss", "a-b_c.d", "")
    case(bad, "[A-Z][a-z]*", "((a)(b))", "")
    split(bad, "a{2,3}", "abc", 3, "3:abc|")
    case(bad, "^abc$", "2024-05-17 and 1999-12-31", "")
    sub(bad, "\\x{1F600}", "foo bar baz", "${n}${m}", 2, "foo bar baz")
    case(bad, "a||b", "word1 word2  word3", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18")
    case(bad, "(?:a+)+b", "emoji 😀 test 😀😀", "")
    case(bad, "a|b|c", "a,b;c d", "0-1;2-3;4-5")
    sub(bad, "\\s+", "The quick brown fox jumps", "${n}${m}", 1, "Thequick brown fox jumps")
    split(bad, "\\Aabc\\z", "abcabc", 2, "6:abcabc|")
    case(bad, "(f)(o)(o)", "été café", "")
    split(bad, "[^a]", "a\nb\n", 0, "1:a|0:|0:|0:|")
    case(bad, ".+", "", "")
    case(bad, "(?i)[а-я]+", "aXbXc", "")
    case(bad, "[^\\s]+", "aaa", "0-3")
    case(bad, "a{2,}?", "_under_score9", "")
    case(bad, "(ab)+", "a1b22c333", "")
    case(bad, ".{3}", "été café", "0-5;5-8")
    case(bad, "\\\\", "tab\tsep\tvalues", "")
    case(bad, "a*", "a\nb\n", "0-1;2-2;3-3;4-4")
    sub(bad, "(|a)", "aXbxAB", "<$0>", 1, "<>aXbxAB")
    case(bad, "\\S+", "abababababababababababab", "0-24")
    split(bad, "(ab)*?c", "abc", 0, "0:|0:|")
    case(bad, "\\n", "aaaaaaaaaaaab", "")
    sub(bad, "[^日本語]+", "tab\tsep\tvalues", "${n}${m}", 2, "")
    case(bad, "(?i)A", "word1 word2  word3", "")
    sub(bad, "^$", "a-b_c.d", "[$1]", 0, "a-b_c.d")
    sub(bad, "(?m)^a", "aaa", "é$0😀", 0, "éa😀aa")
    split(bad, "(a)?(b)?(c)?", "abababababababababababab", 2, "0:|22:ababababababababababab|")
    split(bad, "a{2,}?", "abc", 3, "3:abc|")
    sub(bad, "(?i)\\bfoo\\b", "abcabc", "${n}${m}", 2, "abcabc")
    sub(bad, "(\\w)(\\w)?", "_under_score9", "a${b", 0, "a${ba${ba${ba${ba${ba${ba${b")
    case(bad, "(?:\\w+\\s){2}", "The quick brown fox jumps", "0-10;10-20")
    case(bad, "(?m)^(\\w+)$", "banana", "0-6,0-6")
    split(bad, "\\\\", "aXbXc", 0, "5:aXbXc|")
    case(bad, "[^[:alpha:]]+", "tab\tsep\tvalues", "3-4;7-8")
    sub(bad, "(a)(b)?(c)?", "a", "$1a", 1, "")
    case(bad, "a{1,2}?", "\n\n", "")
    case(bad, "(?:\\w+\\s){2}", "abcabc", "")
    case(bad, "(|a)", "foo bar baz", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11")
    case(bad, "\\x41", "a-b_c.d", "")
    sub(bad, ".{0,3}x", "a\nb\n", "${n}${m}", 1, "a\nb\n")
    split(bad, "(?m:^)a", "line1\nline2\r\nline3\n", 2, "19:line1\nline2\r\nline3\n|")
    case(bad, "a{0}", "((a)(b))", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    split(bad, "(?i)abc", "_under_score9", 2, "13:_under_score9|")
    case(bad, "^a", "2024-05-17 and 1999-12-31", "")
}

fn groupe_14(bad: &mut i64) {
    sub(bad, "^", "\n", "$", 1, "$\n")
    split(bad, "\\d{1,3}", "Привет Мир", 2, "19:Привет Мир|")
    case(bad, "(?i)abc", "0123456789", "")
    case(bad, "\\A", "aaaaaaaaaaaab", "0-0")
    sub(bad, "(x+x+)+y", "été café", "[$1]", 0, "été café")
    case(bad, "(?i)[a-c]+", "aXbxAB", "0-1;2-3;4-6")
    case(bad, "[^日本語]+", "a\nb\n", "0-4")
    split(bad, "[[:punct:]]", "((a)(b))", 3, "0:|0:|6:a)(b))|")
    case(bad, "(f)(o)(o)", "日本語のテキスト", "")
    case(bad, "foobar|foo", "日本語のテキスト", "")
    case(bad, "^(.*)\\n", "abcabc", "")
    case(bad, "[[:digit:]]+", "aXbXc", "")
    split(bad, "\\t", "abc", 0, "3:abc|")
    sub(bad, "ab\\b", "banana", "$", 2, "banana")
    sub(bad, "[abc]", "abc", "${}", 0, "${}${}${}")
    case(bad, ".*?", "abababababababababababab", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24")
    sub(bad, "[^]a]", "aXbxAB", "${}", 2, "a${}${}xAB")
    case(bad, "(?is)A.C", "Mississippi", "")
    split(bad, "[^日本語]+", "a\nb\n", 0, "0:|0:|")
    case(bad, "(?P<n>a)|(?P<m>b)", "tab\tsep\tvalues", "1-2,1-2,_;2-3,_,2-3;9-10,9-10,_")
    case(bad, "[[:space:]]+", "\n", "0-1")
    case(bad, "\\w+", "tab\tsep\tvalues", "0-3;4-7;8-14")
    split(bad, "a.*?c", "foo.bar@example.com, baz@qux.org", 0, "5:foo.b|15:om, baz@qux.org|")
    case(bad, "[ab]{2,4}", "abc", "0-2")
    case(bad, "a\\z", "word1 word2  word3", "")
    split(bad, "(ab){1,2}", "aaa", 0, "3:aaa|")
    case(bad, "(?i:ab)c", "hello,world,,end", "")
    case(bad, "|", "emoji 😀 test 😀😀", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;10-10;11-11;12-12;13-13;14-14;15-15;16-16;20-20;24-24")
    case0(bad, "(a*?)*?b", "日本語のテキスト", "")
    split(bad, "(?i)[^a]", "x=1, y=22; z=333", 3, "0:|0:|14:1, y=22; z=333|")
    case(bad, "(?i)A", "abab", "0-1;2-3")
    split(bad, "[ab]{2,4}", "aaa", 2, "0:|0:|")
    case(bad, "[[:digit:]]+", "((a)(b))", "")
    case(bad, "(a|b|ab)*c", "ab\r\ncd\r\n", "4-5,_")
    case(bad, "\\$\\{(\\w+)\\}", "a", "")
    case(bad, "a*?", "\n\n", "0-0;1-1;2-2")
    case(bad, "bar", "aXbXc", "")
    case(bad, "(?u)\\b\\w+\\b", "foo.bar@example.com, baz@qux.org", "0-3;4-7;8-15;16-19;21-24;25-28;29-32")
    case0(bad, "(a*?)*?b", "line1\nline2\r\nline3\n", "")
    split(bad, "\\B", "a\nb\n", 2, "4:a\nb\n|0:|")
    case(bad, "ss", "emoji 😀 test 😀😀", "")
    split(bad, "é", "mixed 日本 and abc 123", 2, "24:mixed 日本 and abc 123|")
    sub(bad, "[^[:alpha:]]+", "hello,world,,end", "x$y", 1, "helloxworld,,end")
    sub(bad, "\\b\\w+\\b", "banana", "é$0😀", 0, "ébanana😀")
    case(bad, "a*b*c*", "word1 word2  word3", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18")
    split(bad, "a{0,}", "((a)(b))", 0, "0:|1:(|1:(|1:)|1:(|1:b|1:)|1:)|0:|")
    case(bad, "[[:^alpha:]]+", "aaa", "")
    sub(bad, "(?:ab)*", "_under_score9", "a${b", 2, "a${b_a${bunder_score9")
    split(bad, "[ab]{2,4}", "αβγ ΑΒΓ", 3, "13:αβγ ΑΒΓ|")
    sub(bad, "(a)?(b)?(c)?", "word1 word2  word3", "$1-$2", 2, "-w-ord1 word2  word3")
    case(bad, "(?x) a  # commentaire\n b", "ab\r\ncd\r\n", "0-2")
    split(bad, "(a*)*b", "((a)(b))", 0, "5:((a)(|2:))|")
    split(bad, "[[:upper:]][[:lower:]]*", "<a><b></b></a>", 3, "14:<a><b></b></a>|")
    case(bad, "a$", "word1 word2  word3", "")
    split(bad, "(?s:.)(.)", "0123456789", 0, "0:|0:|0:|0:|0:|0:|")
    case(bad, "an", "hello,world,,end", "")
    case(bad, "😀", "The quick brown fox jumps", "")
    case(bad, "(?m)a$", "αβγ ΑΒΓ", "")
    split(bad, "#[0-9a-fA-F]{3,6}\\b", "aaa", 2, "3:aaa|")
    case(bad, "(.*a){5}", "ab\r\ncd\r\n", "")
}

fn groupe_15(bad: &mut i64) {
    sub(bad, "[\\]]", "αβγ ΑΒΓ", "${}", 1, "αβγ ΑΒΓ")
    sub(bad, "(?i)a(?s).b", "aaaaaaaaaaaab", "é$0😀", 2, "aaaaaaaaaaéaab😀")
    split(bad, "(?x) a  # commentaire\n b", "tab\tsep\tvalues", 3, "1:t|11:\tsep\tvalues|")
    sub(bad, "(?-i)a", "_under_score9", "$1-$2", 1, "_under_score9")
    case(bad, "\\b\\d+\\b", "aaaaaaaaaaaab", "")
    split(bad, "(?i)ж+", "0123456789", 3, "10:0123456789|")
    split(bad, "(?i)abc", "xyzzy", 0, "5:xyzzy|")
    split(bad, "a*?", "a1b22c333", 3, "0:|1:a|8:1b22c333|")
    split(bad, "(?i)ΑΒΓ", "foo bar baz", 0, "11:foo bar baz|")
    sub(bad, "(a|b|ab)*c", "_under_score9", "$1-$2", 0, "_under_s-ore9")
    split(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "a-b_c.d", 0, "0:|0:|")
    sub(bad, "\\u00e9", "\n\n", "${0}!", 2, "\n\n")
    sub(bad, "(((a)))", "a1b22c333", "[$1]", 2, "[a]1b22c333")
    case(bad, "(a+)*$", "_under_score9", "13-13,_")
    split(bad, "[[:upper:]][[:lower:]]*", "tab\tsep\tvalues", 2, "14:tab\tsep\tvalues|")
    case(bad, "(?m)^a", "abababababababababababab", "0-1")
    case(bad, "foobar|foo", "\n\n", "")
    sub(bad, "((a)b)", "abc", "$", 1, "$c")
    case(bad, "[\\\\]", "aaa", "")
    case(bad, "(?i)\\bfoo\\b", "abc", "")
    case(bad, "(?i)[а-я]+", "0123456789", "")
    split(bad, "[[:upper:]][[:lower:]]*", "_under_score9", 0, "13:_under_score9|")
    split(bad, "[\\w.]+", "mixed 日本 and abc 123", 2, "0:|19: 日本 and abc 123|")
    sub(bad, "😀", "_under_score9", "[$k=$v]", 2, "_under_score9")
    case(bad, "(a)(?:b)(c)", "Mississippi", "")
    case(bad, "(?x)[ab] c", "a", "")
    sub(bad, "foo", "_under_score9", "$1-$2", 1, "_under_score9")
    split(bad, "[\\x{1F600}-\\x{1F64F}]", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    split(bad, "(?s)/\\*.*?\\*/", "tab\tsep\tvalues", 2, "14:tab\tsep\tvalues|")
    case(bad, "[[:digit:]]+", "The quick brown fox jumps", "")
    case(bad, "[^[:alpha:]]+", "aaa", "")
    case(bad, "(?x)\\ a", "foo bar baz", "")
    case(bad, "(?m)^", "emoji 😀 test 😀😀", "0-0")
    sub(bad, "a|", "aXbXc", "${n}${m}", 1, "XbXc")
    sub(bad, "(?m)^", "word1 word2  word3", "[$1]", 0, "[]word1 word2  word3")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "été café", "")
    case(bad, "\\d{1,3}", "Привет Мир", "")
    case(bad, "[[:^alpha:]]+", "abc", "")
    case(bad, "(a*)(a+)", "abcabc", "0-1,0-0,0-1;3-4,3-3,3-4")
    case(bad, "(?u)[\\w]+", "a", "0-1")
    case(bad, "[A-Z][a-z]*", "Mississippi", "0-11")
    sub(bad, "(?m)^.*$", "foo.bar@example.com, baz@qux.org", "a${b", 2, "a${b")
    case(bad, "a*?", "日本語のテキスト", "0-0;3-3;6-6;9-9;12-12;15-15;18-18;21-21;24-24")
    case(bad, "(?m)a\\z", "\n\n", "")
    sub(bad, "(?:(a)|(b))+", "foo bar baz", "a${b", 0, "foo a${br a${bz")
    split(bad, "(\\w)(\\w)?", "abababababababababababab", 2, "0:|22:ababababababababababab|")
    case(bad, "(.*a){5}", "0123456789", "")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "ab\r\ncd\r\n", "")
    split(bad, "(?P<n>a)|(?P<m>b)", "abab", 2, "0:|3:bab|")
    split(bad, "\\Aa", "((a)(b))", 2, "8:((a)(b))|")
    case(bad, "^(a+)+$", "line1\nline2\r\nline3\n", "")
    sub(bad, ".*", "((a)(b))", "${n}${m}", 2, "")
    split(bad, "(?:a+)+b", "tab\tsep\tvalues", 3, "1:t|11:\tsep\tvalues|")
    split(bad, "(?i)(?-i)a", "\n\n", 3, "2:\n\n|")
    split(bad, "^$", "x=1, y=22; z=333", 2, "16:x=1, y=22; z=333|")
    case(bad, "(?ms)^.*$", "  padded  ", "0-10")
    case(bad, "(?:a?){3}", "a,b;c d", "0-1;2-2;3-3;4-4;5-5;6-6;7-7")
    case(bad, "a{1,2}?", "0123456789", "")
    sub(bad, "a|b|c", "a", "$$", 0, "$")
    case(bad, "(\\d+)-(\\d+)", "a,b;c d", "")
}

fn groupe_16(bad: &mut i64) {
    split(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "emoji 😀 test 😀😀", 0, "24:emoji 😀 test 😀😀|")
    sub(bad, "a*", "a\nb\n", "$m/$d/$y", 0, "//\n//b//\n//")
    case(bad, "(ab){2}", "日本語のテキスト", "")
    case(bad, "(a?){6}a{6}", "The quick brown fox jumps", "")
    case(bad, "(?m)a$", "((a)(b))", "")
    case(bad, "(?x) a b c ", "foo bar baz", "")
    sub(bad, "|", "été café", "${0}!", 0, "!é!t!é! !c!a!f!é!")
    split(bad, ".{0,3}x", "abc", 0, "3:abc|")
    case(bad, "a\\+b", "x=1, y=22; z=333", "")
    case(bad, "a+", "", "")
    split(bad, "[a-z0-9_]+", "\n", 3, "1:\n|")
    case(bad, "(?:a?){5}a{5}", "aXbXc", "")
    case(bad, "(?m)a$", "Mississippi", "")
    case(bad, "(foo|bar)+", "abcabc", "")
    case(bad, "a|", "abc", "0-1;2-2;3-3")
    sub(bad, "(a+)*$", "abababababababababababab", "[$1]", 1, "abababababababababababab[]")
    case(bad, "(a*)(b*)", "Mississippi", "0-0,0-0,0-0;1-1,1-1,1-1;2-2,2-2,2-2;3-3,3-3,3-3;4-4,4-4,4-4;5-5,5-5,5-5;6-6,6-6,6-6;7-7,7-7,7-7;8-8,8-8,8-8;9-9,9-9,9-9;10-10,10-10,10-10;11-11,11-11,11-11")
    case(bad, "(ab)*?c", "aXbXc", "4-5,_")
    split(bad, "(?u)\\s+", "emoji 😀 test 😀😀", 3, "5:emoji|4:😀|13:test 😀😀|")
    sub(bad, "(|a)", "aaa", "$m/$d/$y", 2, "//a//aa")
    case(bad, "[^\\n]+", "_under_score9", "0-13")
    case(bad, "^(.*)\\n", "\n\n", "0-1,0-0")
    case(bad, "(.)(.)(.)", "tab\tsep\tvalues", "0-3,0-1,1-2,2-3;3-6,3-4,4-5,5-6;6-9,6-7,7-8,8-9;9-12,9-10,10-11,11-12")
    case(bad, "[😀]+", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "a??", "Mississippi", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11")
    split(bad, "[[:alpha:]]+", "abcabc", 0, "0:|0:|")
    case(bad, "a||b", "aXbxAB", "0-1;2-2;3-3;4-4;5-5;6-6")
    sub(bad, "(?:)", "a-b_c.d", "[$1]", 0, "[]a[]-[]b[]_[]c[].[]d[]")
    case(bad, "(?m)^.*$", "((a)(b))", "0-8")
    split(bad, "(a|b)*", "mixed 日本 and abc 123", 3, "0:|1:m|23:ixed 日本 and abc 123|")
    case(bad, "(a|aa)+b", "aaa", "")
    sub(bad, "ab", "tab\tsep\tvalues", "$9", 0, "t\tsep\tvalues")
    split(bad, "(?:ab)*", "a", 0, "0:|1:a|0:|")
    case(bad, "[^a]", "_under_score9", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13")
    case(bad, "(a+?)(a*)", "aaa", "0-3,0-1,1-3")
    case(bad, "^(a+)+$", "tab\tsep\tvalues", "")
    split(bad, "(?P<n>a)|(?P<m>b)", "\n", 3, "1:\n|")
    sub(bad, "\\x41", "αβγ ΑΒΓ", "$$", 0, "αβγ ΑΒΓ")
    split(bad, "a\\+b", "abc", 0, "3:abc|")
    case(bad, "a", "((a)(b))", "2-3")
    case(bad, "(x+x+)+y", "foo.bar@example.com, baz@qux.org", "")
    sub(bad, "(?i)\\bfoo\\b", "aXbxAB", "$1a", 0, "aXbxAB")
    case(bad, "(?u)\\b\\w+\\b", "a", "0-1")
    case(bad, "<(\\w+)>", "((a)(b))", "")
    split(bad, "x", "", 0, "0:|")
    case(bad, "(foo|bar)+", "aaa", "")
    sub(bad, "foobar|foo", "foo.bar@example.com, baz@qux.org", "$0$0", 1, "foofoo.bar@example.com, baz@qux.org")
    sub(bad, "(?x) a | b ", "foo.bar@example.com, baz@qux.org", "$$", 0, "foo.$$r@ex$mple.com, $$z@qux.org")
    case(bad, "[A-Z]{2,}", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "(?u)\\w+", "a1b22c333", "0-9")
    sub(bad, "\\(a\\)", "Mississippi", "$", 2, "Mississippi")
    case(bad, "a*b*c*", "xyzzy", "0-0;1-1;2-2;3-3;4-4;5-5")
    split(bad, "\\Bo", "The quick brown fox jumps", 2, "12:The quick br|12:wn fox jumps|")
    case(bad, ".{3}", "ab\r\ncd\r\n", "0-3;4-7")
    split(bad, "[\\d]+", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    case(bad, "(a*)b", "hello,world,,end", "")
    case(bad, "\\d{1,3}", "tab\tsep\tvalues", "")
    case(bad, "[😀]+", "a,b;c d", "")
    split(bad, "\\w+@\\w+\\.\\w+", "aaa", 0, "3:aaa|")
    case(bad, "(?x) a  # commentaire\n b", "x=1, y=22; z=333", "")
}

fn groupe_17(bad: &mut i64) {
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "The quick brown fox jumps", "")
    case(bad, "(a)(b)?(c)?", "((a)(b))", "2-3,2-3,_,_")
    sub(bad, "(?:\\w+\\s){2}", "0123456789", "${0}!", 1, "0123456789")
    case(bad, "(?m)^.*$", "foo.bar@example.com, baz@qux.org", "0-32")
    split(bad, "(?u)[^\\w]+", "Mississippi", 2, "11:Mississippi|")
    case(bad, "(?-i)a", "banana", "1-2;3-4;5-6")
    split(bad, "a??", "abc", 3, "0:|1:a|2:bc|")
    case(bad, "\\\\", "aaaaaaaaaaaab", "")
    split(bad, "((a+)+)+x", "Привет Мир", 2, "19:Привет Мир|")
    split(bad, "[^[:alpha:]]+", "a-b_c.d", 0, "1:a|1:b|1:c|1:d|")
    case(bad, "\\(a\\)", "Mississippi", "")
    case(bad, "a|ab|abc", "abc", "0-1")
    sub(bad, "(?x) a | b ", "hello,world,,end", "${1}x", 1, "hello,world,,end")
    case(bad, "(?:ab)*", "0123456789", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "(ab)?", "abc", "0-2,0-2;3-3,_")
    split(bad, "(?i)(a)(b)", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    case(bad, "(?:)", "ab\r\ncd\r\n", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    case(bad, "(?x) a b c ", "été café", "")
    case(bad, "(\\w+\\s?)*$", "abc", "0-3,0-3")
    case(bad, "(.)(.)(.)", "abc", "0-3,0-1,1-2,2-3")
    sub(bad, "(?u)\\d+", "mixed 日本 and abc 123", "$9", 0, "mixed 日本 and abc ")
    split(bad, "[\\\\]", "((a)(b))", 2, "8:((a)(b))|")
    case0(bad, "(a*)+", "xyzzy", "0-0;1-1;2-2;3-3;4-4;5-5")
    case(bad, "(?m)a$", "xyzzy", "")
    split(bad, "\\A", "aaaaaaaaaaaab", 0, "0:|13:aaaaaaaaaaaab|")
    sub(bad, "[a-zA-Z]+", "x=1, y=22; z=333", "é$0😀", 2, "éx😀=1, éy😀=22; z=333")
    case0(bad, "(a*)*b", "((a)(b))", "5-6")
    case(bad, "(?:a|b)*?c", "Привет Мир", "")
    sub(bad, "(\\w+) (\\w+)", "mixed 日本 and abc 123", "${n}${m}", 0, "mixed 日本  123")
    case(bad, "(a)|b", "aXbxAB", "0-1,0-1;2-3,_")
    case(bad, "😀", "_under_score9", "")
    case(bad, "(?u)\\d+", "abc", "")
    case(bad, "\\s+", "The quick brown fox jumps", "3-4;9-10;15-16;19-20")
    case(bad, "(?i)(a)(b)", "été café", "")
    case(bad, "(\\d+)-(\\d+)", "banana", "")
    split(bad, "(?x) a  # commentaire\n b", "0123456789", 3, "10:0123456789|")
    case(bad, "[\\s,;]+", "aaaaaaaaaaaab", "")
    case(bad, "(?m:^)a", "line1\nline2\r\nline3\n", "")
    case(bad, "(ab)?", "ab\r\ncd\r\n", "0-2,0-2;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_")
    case(bad, "[a-z0-9_]+", "\n", "")
    split(bad, "[abc]", "a,b;c d", 0, "0:|1:,|1:;|2: d|")
    sub(bad, "\\d+", "aaa", "$m/$d/$y", 0, "aaa")
    split(bad, "(?i)É", "a1b22c333", 2, "9:a1b22c333|")
    case(bad, "\\u00e9", "aaaaaaaaaaaab", "")
    case(bad, "(?i)\\bfoo\\b", "abcabc", "")
    case(bad, "[\\d]+", "abc", "")
    case(bad, "[😀]+", "Mississippi", "")
    case(bad, "(?m)^.*$", "aXbXc", "0-5")
    case(bad, "\\s+", "abab", "")
    case(bad, "(?x)[ab] c", "banana", "")
    case(bad, "(?s)/\\*.*?\\*/", "tab\tsep\tvalues", "")
    case(bad, "((a)b)", "((a)(b))", "")
    sub(bad, "(?m)^$", "xyzzy", "$", 2, "xyzzy")
    case(bad, "[a-z0-9_]+", "emoji 😀 test 😀😀", "0-5;11-15")
    case(bad, "ab|cd|ef", "The quick brown fox jumps", "")
    split(bad, "(a?){3}", "aXbXc", 2, "0:|4:XbXc|")
    case(bad, "[[:punct:]]", "abab", "")
    split(bad, "(?m)^", "a1b22c333", 0, "0:|9:a1b22c333|")
    sub(bad, "a{3}", "a,b;c d", "x$y", 0, "a,b;c d")
    case(bad, "(a+|b+)*c", "Привет Мир", "")
}

fn groupe_18(bad: &mut i64) {
    case(bad, "\\\\", "été café", "")
    case(bad, "(?m)^", "\n", "0-0;1-1")
    case(bad, "\\w+\\s*=\\s*\\w+", "  padded  ", "")
    sub(bad, "[^a-c]+", "abc", "[$k=$v]", 0, "abc")
    split(bad, "(a)(?:b)(c)", "a,b;c d", 2, "7:a,b;c d|")
    split(bad, "bar", "abcabc", 3, "6:abcabc|")
    split(bad, "(a|)", "word1 word2  word3", 0, "0:|1:w|1:o|1:r|1:d|1:1|1: |1:w|1:o|1:r|1:d|1:2|1: |1: |1:w|1:o|1:r|1:d|1:3|0:|")
    sub(bad, "(?s).{2}", "aaa", "$m/$d/$y", 0, "//a")
    case(bad, "(a)|b", "a\nb\n", "0-1,0-1;2-3,_")
    case(bad, "^", "abc", "0-0")
    case(bad, "(?:)", "  padded  ", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "\\s*\\d+\\s*", "banana", "")
    case(bad, "(?m)^\\s*#.*$", "a-b_c.d", "")
    split(bad, "(a)|(b)", "aaa", 0, "0:|0:|0:|0:|")
    sub(bad, "(a+|b+)*c", "_under_score9", "${n}${m}", 1, "_under_sore9")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "_under_score9", "")
    split(bad, "(?:ab)*", "_under_score9", 3, "0:|1:_|12:under_score9|")
    sub(bad, "(a)?(b)?(c)?", "((a)(b))", "$", 0, "$($($)$($)$)$")
    split(bad, "[\\]]", "mixed 日本 and abc 123", 2, "24:mixed 日本 and abc 123|")
    case(bad, "(?i)x+", "abab", "")
    split(bad, "<(\\w+)>", "banana", 2, "6:banana|")
    case(bad, "a{0,}", "abcabc", "0-1;2-2;3-4;5-5;6-6")
    case(bad, "(?m)^", "2024-05-17 and 1999-12-31", "0-0")
    case(bad, "[日本語]+", "αβγ ΑΒΓ", "")
    case(bad, "ab\\b", "\n\n", "")
    case(bad, "(?:a?){3}", "0123456789", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "abc|abd|ab", "tab\tsep\tvalues", "1-3")
    case(bad, "(?i:ab)c", "a,b;c d", "")
    split(bad, "\\(a\\)", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "[]a]", "  padded  ", "3-4")
    case(bad, "(?i)straße", "abcabc", "")
    case(bad, "(?u)\\B", "0123456789", "1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9")
    case(bad, "\\b\\w+\\b", "banana", "0-6")
    case(bad, "\\Bo", "a1b22c333", "")
    split(bad, "(?s).*", "ab\r\ncd\r\n", 2, "0:|0:|")
    split(bad, "(?u)\\b\\w+\\b", "abababababababababababab", 0, "0:|0:|")
    case(bad, "(?i)straße", "", "")
    split(bad, "(?u)\\B", "\n", 0, "0:|1:\n|0:|")
    case(bad, "\\d+", "abc", "")
    case(bad, "(?u)\\s+", "a", "")
    case(bad, "a||b", "_under_score9", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13")
    case(bad, "a{2,3}", "foo.bar@example.com, baz@qux.org", "")
    split(bad, "(?x) a b c ", "aXbxAB", 0, "6:aXbxAB|")
    split(bad, "(a*)b", "hello,world,,end", 2, "16:hello,world,,end|")
    case(bad, "(?im)^a$", "Mississippi", "")
    split(bad, "\\bfoo\\b", "abab", 3, "4:abab|")
    case(bad, "(?m)^\\s*#.*$", "日本語のテキスト", "")
    sub(bad, "\\d{4}-\\d{2}-\\d{2}", "aaa", "$1a", 2, "aaa")
    sub(bad, "..", "abababababababababababab", "$$", 0, "$$$$$$$$$$$$")
    case(bad, "(?i)ΑΒΓ", "foo bar baz", "")
    case(bad, "\\w+@\\w+\\.\\w+", "a", "")
    case(bad, "[a-zA-Z]+", "a-b_c.d", "0-1;2-3;4-5;6-7")
    case(bad, "a$", "foo bar baz", "")
    sub(bad, "\\bab", "été café", "${n}${m}", 0, "été café")
    case(bad, "[a-zA-Z]+", "abc", "0-3")
    case(bad, "\\t", "xyzzy", "")
    split(bad, "(?im)^a$", "  padded  ", 0, "10:  padded  |")
    case(bad, "\\D+", "\n\n", "0-2")
    split(bad, "(a*)(b*)", "Mississippi", 3, "0:|1:M|10:ississippi|")
    case(bad, "\\d", "a1b22c333", "1-2;3-4;4-5;6-7;7-8;8-9")
}

fn groupe_19(bad: &mut i64) {
    sub(bad, "[日本語]+", "abab", "$0$0", 0, "abab")
    case(bad, "(?ms)^.*$", "xyzzy", "0-5")
    split(bad, "[-a]", "((a)(b))", 0, "2:((|5:)(b))|")
    case(bad, "(\\w+) (\\w+)", "aaa", "")
    case0(bad, "(a*?)*?b", "aaaaaaaaaaaab", "0-13")
    sub(bad, "^(.*)\\n", "a-b_c.d", "${n}${m}", 1, "a-b_c.d")
    sub(bad, "(f)(o)(o)", "word1 word2  word3", "a${b", 0, "word1 word2  word3")
    case(bad, "a{2,}?", "日本語のテキスト", "")
    case(bad, "(?u)\\w+", "_under_score9", "0-13")
    sub(bad, "a{0}", "aaa", "$1-$2", 1, "-aaa")
    case(bad, "(?m)^\\s*#.*$", "emoji 😀 test 😀😀", "")
    case(bad, "(a?){6}a{6}", "abababababababababababab", "")
    case(bad, "\\Bo", "_under_score9", "9-10")
    case(bad, "\\x{1F600}", "αβγ ΑΒΓ", "")
    case(bad, "[^a]", "a1b22c333", "1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9")
    case(bad, "\\S+", "Привет Мир", "0-12;13-19")
    case(bad, "[a-z0-9_]+", "aaa", "0-3")
    sub(bad, "(a)(?:b)(c)", "<a><b></b></a>", "$0$0", 2, "<a><b></b></a>")
    case(bad, "(a)|b", "a-b_c.d", "0-1,0-1;2-3,_")
    case(bad, "^(.*)\\n", "été café", "")
    case(bad, "\\w{3}", "a\nb\n", "")
    split(bad, "(?u)\\d+", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
    sub(bad, "^.*$", "Привет Мир", "${}", 0, "${}")
    case(bad, "(ab){2}", "a-b_c.d", "")
    sub(bad, "(?i)(a)(b)", "0123456789", "${n}${m}", 0, "0123456789")
    case(bad, "a||b", "  padded  ", "0-0;1-1;2-2;3-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "2024-05-17 and 1999-12-31", "0-25,0-25")
    case(bad, "a?", "xyzzy", "0-0;1-1;2-2;3-3;4-4;5-5")
    case(bad, "((a+)+)+x", "2024-05-17 and 1999-12-31", "")
    sub(bad, "(foo|bar)+", "", "$9", 2, "")
    case(bad, "ab", "aXbxAB", "")
    split(bad, "(a)(?:b)(c)", "aaa", 2, "3:aaa|")
    case(bad, "(a*)(a+)", "ab\r\ncd\r\n", "0-1,0-0,0-1")
    sub(bad, "[^日本語]+", "a-b_c.d", "$", 2, "$")
    split(bad, "(\\w)(\\w)?", "aaa", 0, "0:|0:|0:|")
    case(bad, "\\t", "emoji 😀 test 😀😀", "")
    split(bad, "(a?){3}", "_under_score9", 0, "0:|1:_|1:u|1:n|1:d|1:e|1:r|1:_|1:s|1:c|1:o|1:r|1:e|1:9|0:|")
    case(bad, "\\Bo", "a", "")
    sub(bad, "[^日本語]+", "line1\nline2\r\nline3\n", "<$0>", 0, "<line1\nline2\r\nline3\n>")
    split(bad, "[\\]]", "<a><b></b></a>", 3, "14:<a><b></b></a>|")
    split(bad, "(ab)*?c", "foo.bar@example.com, baz@qux.org", 0, "16:foo.bar@example.|15:om, baz@qux.org|")
    split(bad, "(?s)a.*?c", "<a><b></b></a>", 2, "14:<a><b></b></a>|")
    sub(bad, "(?s)a.*?c", "banana", "$0$0", 0, "banana")
    split(bad, "a\\+b", "x=1, y=22; z=333", 3, "16:x=1, y=22; z=333|")
    case(bad, "[^日本語]+", "tab\tsep\tvalues", "0-14")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let mut bad_0: i64 = 0
    groupe_0(&mut bad_0)
    check(&mut failures, bad_0 == 0, "comparaison avec Python, groupe 0 du fichier 1")
    let mut bad_1: i64 = 0
    groupe_1(&mut bad_1)
    check(&mut failures, bad_1 == 0, "comparaison avec Python, groupe 1 du fichier 1")
    let mut bad_2: i64 = 0
    groupe_2(&mut bad_2)
    check(&mut failures, bad_2 == 0, "comparaison avec Python, groupe 2 du fichier 1")
    let mut bad_3: i64 = 0
    groupe_3(&mut bad_3)
    check(&mut failures, bad_3 == 0, "comparaison avec Python, groupe 3 du fichier 1")
    let mut bad_4: i64 = 0
    groupe_4(&mut bad_4)
    check(&mut failures, bad_4 == 0, "comparaison avec Python, groupe 4 du fichier 1")
    let mut bad_5: i64 = 0
    groupe_5(&mut bad_5)
    check(&mut failures, bad_5 == 0, "comparaison avec Python, groupe 5 du fichier 1")
    let mut bad_6: i64 = 0
    groupe_6(&mut bad_6)
    check(&mut failures, bad_6 == 0, "comparaison avec Python, groupe 6 du fichier 1")
    let mut bad_7: i64 = 0
    groupe_7(&mut bad_7)
    check(&mut failures, bad_7 == 0, "comparaison avec Python, groupe 7 du fichier 1")
    let mut bad_8: i64 = 0
    groupe_8(&mut bad_8)
    check(&mut failures, bad_8 == 0, "comparaison avec Python, groupe 8 du fichier 1")
    let mut bad_9: i64 = 0
    groupe_9(&mut bad_9)
    check(&mut failures, bad_9 == 0, "comparaison avec Python, groupe 9 du fichier 1")
    let mut bad_10: i64 = 0
    groupe_10(&mut bad_10)
    check(&mut failures, bad_10 == 0, "comparaison avec Python, groupe 10 du fichier 1")
    let mut bad_11: i64 = 0
    groupe_11(&mut bad_11)
    check(&mut failures, bad_11 == 0, "comparaison avec Python, groupe 11 du fichier 1")
    let mut bad_12: i64 = 0
    groupe_12(&mut bad_12)
    check(&mut failures, bad_12 == 0, "comparaison avec Python, groupe 12 du fichier 1")
    let mut bad_13: i64 = 0
    groupe_13(&mut bad_13)
    check(&mut failures, bad_13 == 0, "comparaison avec Python, groupe 13 du fichier 1")
    let mut bad_14: i64 = 0
    groupe_14(&mut bad_14)
    check(&mut failures, bad_14 == 0, "comparaison avec Python, groupe 14 du fichier 1")
    let mut bad_15: i64 = 0
    groupe_15(&mut bad_15)
    check(&mut failures, bad_15 == 0, "comparaison avec Python, groupe 15 du fichier 1")
    let mut bad_16: i64 = 0
    groupe_16(&mut bad_16)
    check(&mut failures, bad_16 == 0, "comparaison avec Python, groupe 16 du fichier 1")
    let mut bad_17: i64 = 0
    groupe_17(&mut bad_17)
    check(&mut failures, bad_17 == 0, "comparaison avec Python, groupe 17 du fichier 1")
    let mut bad_18: i64 = 0
    groupe_18(&mut bad_18)
    check(&mut failures, bad_18 == 0, "comparaison avec Python, groupe 18 du fichier 1")
    let mut bad_19: i64 = 0
    groupe_19(&mut bad_19)
    check(&mut failures, bad_19 == 0, "comparaison avec Python, groupe 19 du fichier 1")
    return finish(failures)
}
"####;

const PYTHON_2: &str = r####"
use std::regex::Regex;
use std::regex::Captures;
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;

// Sérialise toutes les correspondances : `debut-fin,debut-fin,_;…` (`_` = groupe absent).
fn ser_all(re: &Regex, source: &str, only0: bool) -> string {
    let all: Vec<Captures> = re.captures_all(source)
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < all.len() {
        if i > 0 {
            out.push_byte(59)
        }
        let caps: &Captures = all.get(i)
        let mut g: usize = 0
        let mut width: usize = caps.len()
        if only0 {
            width = 1
        }
        while g < width {
            if g > 0 {
                out.push_byte(44)
            }
            match caps.get(g) {
                Some(m) => {
                    let a: string = text::from_i64(try_as<i64>(m.start).unwrap())
                    let b: string = text::from_i64(try_as<i64>(m.end).unwrap())
                    out.push_str(&a)
                    out.push_byte(45)
                    out.push_str(&b)
                },
                None => { out.push_byte(95) },
            }
            g += 1
        }
        i += 1
    }
    return out.to_string()
}

fn ser_pieces(pieces: &Vec<string>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < pieces.len() {
        let piece: &string = pieces.get(i)
        let count: string = text::from_i64(try_as<i64>(mem.str_len(piece)).unwrap())
        out.push_str(&count)
        out.push_byte(58)
        out.push_str(piece)
        out.push_byte(124)
        i += 1
    }
    return out.to_string()
}

fn ratee(bad: &mut i64, what: &str, pat: &str, source: &str, expected: &str, got: &str) {
    print("ECHEC", what, "motif", pat, "texte", source)
    print("   attendu", expected)
    print("   obtenu ", got)
    *bad += 1
}

// Toutes les correspondances (avec groupes), `find` et `is_match` cohérents.
fn case_with(bad: &mut i64, pat: &str, source: &str, expected: &str, only0: bool) {
    match Regex::new(pat) {
        Ok(re) => {
            let got: string = ser_all(&re, source, only0)
            if got != expected {
                ratee(bad, "captures_all", pat, source, expected, &got)
            }
            if re.is_match(source) != (mem.str_len(expected) > 0) {
                ratee(bad, "is_match", pat, source, expected, "?")
            }
            match re.find(source) {
                Some(m) => {
                    if mem.str_len(expected) == 0 {
                        ratee(bad, "find (attendu: aucun)", pat, source, expected, "une correspondance")
                    } else {
                        let first: string = text::from_i64(try_as<i64>(m.start).unwrap())
                        if !text::starts_with(expected, &first) {
                            ratee(bad, "find", pat, source, expected, &first)
                        }
                    }
                },
                None => {
                    if mem.str_len(expected) > 0 {
                        ratee(bad, "find (attendu: une correspondance)", pat, source, expected, "aucune")
                    }
                },
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn case(bad: &mut i64, pat: &str, source: &str, expected: &str) {
    case_with(bad, pat, source, expected, false)
}

fn case0(bad: &mut i64, pat: &str, source: &str, expected: &str) {
    case_with(bad, pat, source, expected, true)
}

fn sub(bad: &mut i64, pat: &str, source: &str, template: &str, limit: usize, expected: &str) {
    match Regex::new(pat) {
        Ok(re) => {
            let got: string = re.replacen(source, limit, template)
            if got != expected {
                ratee(bad, "replacen", pat, source, expected, &got)
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn split(bad: &mut i64, pat: &str, source: &str, limit: usize, expected: &str) {
    match Regex::new(pat) {
        Ok(re) => {
            let pieces: Vec<string> = re.splitn(source, limit)
            let got: string = ser_pieces(&pieces)
            if got != expected {
                ratee(bad, "splitn", pat, source, expected, &got)
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn groupe_0(bad: &mut i64) {
    case(bad, "[ab]{2,4}", "Привет Мир", "")
    case(bad, "((a)|(b))+", "abcabc", "0-2,1-2,0-1,1-2;3-5,4-5,3-4,4-5")
    sub(bad, "(?u)\\w", "abc", "${}", 0, "${}${}${}")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "aaa", "0-3,0-3")
    split(bad, "(?i)[^a]", "a\nb\n", 0, "1:a|0:|0:|0:|")
    case(bad, "(?is)A.C", "a-b_c.d", "")
    case(bad, "[a-]", "abc", "0-1")
    split(bad, "(\\w)(\\w)?", "abc", 0, "0:|0:|0:|")
    split(bad, "(a)|b", "a-b_c.d", 0, "0:|1:-|4:_c.d|")
    case(bad, "a{2,3}", "", "")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "a", "0-1,0-1")
    case(bad, "(a|(b))*", "x=1, y=22; z=333", "0-0,_,_;1-1,_,_;2-2,_,_;3-3,_,_;4-4,_,_;5-5,_,_;6-6,_,_;7-7,_,_;8-8,_,_;9-9,_,_;10-10,_,_;11-11,_,_;12-12,_,_;13-13,_,_;14-14,_,_;15-15,_,_;16-16,_,_")
    case(bad, "(\\d+)-(\\d+)", "abc", "")
    case(bad, "[[:upper:]][[:lower:]]*", "banana", "")
    case(bad, "ss", "<a><b></b></a>", "")
    case(bad, "\\t", "foo bar baz", "")
    sub(bad, "(?u)[^\\w]+", "_under_score9", "[$1]", 2, "_under_score9")
    case(bad, "(?:)", "aaa", "0-0;1-1;2-2;3-3")
    case(bad, "(x+x+)+y", "aaaaaaaaaaaab", "")
    split(bad, "[^a]", "_under_score9", 0, "0:|0:|0:|0:|0:|0:|0:|0:|0:|0:|0:|0:|0:|0:|")
    case(bad, ".", "abc", "0-1;1-2;2-3")
    case(bad, "foo|foobar", "x=1, y=22; z=333", "")
    case(bad, "(?i)(?-i)a", "2024-05-17 and 1999-12-31", "11-12")
    case(bad, "(?m)^.*$", "aaa", "0-3")
    case(bad, "(((a)))", "a1b22c333", "0-1,0-1,0-1,0-1")
    case(bad, "an", "aaa", "")
    case(bad, "[^[:alpha:]]+", "hello,world,,end", "5-6;11-13")
    sub(bad, "(a|b)*", "\n", "$m/$d/$y", 0, "//\n//")
    case(bad, "(ab)?", "aaa", "0-0,_;1-1,_;2-2,_;3-3,_")
    sub(bad, "(?u)(\\w+)\\s+(\\w+)", "tab\tsep\tvalues", "$$", 2, "$\tvalues")
    case(bad, "[^[:alpha:]]+", "xyzzy", "")
    case(bad, "(\\w)(\\w)?", "0123456789", "0-2,0-1,1-2;2-4,2-3,3-4;4-6,4-5,5-6;6-8,6-7,7-8;8-10,8-9,9-10")
    sub(bad, "(?m)a$", "aaa", "[$1]", 1, "aa[]")
    case(bad, "(?i:a)(?-i:b)", "été café", "")
    case(bad, "\\$\\{(\\w+)\\}", "abcabc", "")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "日本語のテキスト", "")
    case(bad, "\\$\\{(\\w+)\\}", "abc", "")
    split(bad, "(?m)\\Aa", "<a><b></b></a>", 2, "14:<a><b></b></a>|")
    case(bad, "$", "hello,world,,end", "16-16")
    split(bad, "(<\\w+>)(.*?)(</\\w+>)", "Mississippi", 0, "11:Mississippi|")
    split(bad, "(a)(?:b)(c)", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    case(bad, "\"[^\"]*\"", "aXbxAB", "")
    split(bad, "(ab)*?c", "line1\nline2\r\nline3\n", 2, "19:line1\nline2\r\nline3\n|")
    case(bad, "^(.*)\\n", "2024-05-17 and 1999-12-31", "")
    case(bad, "\\(a\\)", "abc", "")
    split(bad, "an", "tab\tsep\tvalues", 2, "14:tab\tsep\tvalues|")
    case(bad, "\\b\\w+\\b", "a", "0-1")
    split(bad, "(?:a?){5}a{5}", "\n\n", 0, "2:\n\n|")
    case(bad, "\\s+", "aXbXc", "")
    sub(bad, "(?u)[^\\w]+", "Mississippi", "é$0😀", 0, "Mississippi")
    sub(bad, "[[:alnum:]_]+", "line1\nline2\r\nline3\n", "${0}!", 0, "line1!\nline2!\r\nline3!\n")
    case(bad, "(a|(b))*", "aaa", "0-3,2-3,_")
    sub(bad, "(a|b)*c", "été café", "${}", 2, "été ${}afé")
    case(bad, "(\\w+\\s?)*$", "2024-05-17 and 1999-12-31", "23-25,23-25")
    sub(bad, "(\\d+)(?:px|em|%)", "tab\tsep\tvalues", "$$", 0, "tab\tsep\tvalues")
    sub(bad, "", "a1b22c333", "${}", 2, "${}a${}1b22c333")
    case(bad, "(\\w+) (\\w+)", "日本語のテキスト", "")
    case(bad, "ab|cd|ef", "mixed 日本 and abc 123", "17-19")
    sub(bad, "(?u)(\\w+)\\s+(\\w+)", "aaa", "<$0>", 2, "aaa")
    split(bad, "a{1,2}?", "\n\n", 2, "2:\n\n|")
}

fn groupe_1(bad: &mut i64) {
    case(bad, "[^[:alpha:]]+", "a-b_c.d", "1-2;3-4;5-6")
    case(bad, "(\\w+\\s?)*$", "aaa", "0-3,0-3")
    case(bad, "\\b", "<a><b></b></a>", "1-1;2-2;4-4;5-5;8-8;9-9;12-12;13-13")
    split(bad, "(?u)\\W+", "abab", 3, "4:abab|")
    sub(bad, "^a", "foo bar baz", "$0$0", 2, "foo bar baz")
    sub(bad, "(?x) a  # commentaire\n b", "0123456789", "$m/$d/$y", 0, "0123456789")
    case(bad, "[😀]+", "line1\nline2\r\nline3\n", "")
    case(bad, "\\*", "αβγ ΑΒΓ", "")
    case(bad, "b", "abcabc", "1-2;4-5")
    sub(bad, "'(?:[^'\\\\]|\\\\.)*'", "日本語のテキスト", "$", 0, "日本語のテキスト")
    sub(bad, "(a)|(b)", "2024-05-17 and 1999-12-31", "é$0😀", 0, "2024-05-17 éa😀nd 1999-12-31")
    split(bad, "(a)(?:b)(c)", "aXbxAB", 0, "6:aXbxAB|")
    case(bad, "[^\\s]+", "été café", "0-5;6-11")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "abc", "")
    case(bad, "[-a]", "abababababababababababab", "0-1;2-3;4-5;6-7;8-9;10-11;12-13;14-15;16-17;18-19;20-21;22-23")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "2024-05-17 and 1999-12-31", "")
    case(bad, "a{1,2}?", "foo bar baz", "5-6;9-10")
    case(bad, "(?u)\\b\\w+\\b", "hello,world,,end", "0-5;6-11;13-16")
    sub(bad, "<(\\w+)>", "hello,world,,end", "$1-$2", 0, "hello,world,,end")
    split(bad, "\\u00e9", "Mississippi", 0, "11:Mississippi|")
    case(bad, "(a|b)*", "0123456789", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_")
    split(bad, "(a+?)(a*)", "a", 3, "0:|0:|")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "The quick brown fox jumps", "")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "xyzzy", "")
    case(bad, "[^a]", "a,b;c d", "1-2;2-3;3-4;4-5;5-6;6-7")
    sub(bad, "[-a]", "a,b;c d", "[$k=$v]", 2, "[=],b;c d")
    case(bad, "b", "foo bar baz", "4-5;8-9")
    sub(bad, "(?x)\\ a", "été café", "$0$0", 0, "été café")
    case(bad, "[😀]+", "<a><b></b></a>", "")
    sub(bad, "abc|abd|ab", "tab\tsep\tvalues", "${}", 1, "t${}\tsep\tvalues")
    case(bad, "(a)?(b)?(c)?", "The quick brown fox jumps", "0-0,_,_,_;1-1,_,_,_;2-2,_,_,_;3-3,_,_,_;4-4,_,_,_;5-5,_,_,_;6-6,_,_,_;7-8,_,_,7-8;9-9,_,_,_;10-11,_,10-11,_;12-12,_,_,_;13-13,_,_,_;14-14,_,_,_;15-15,_,_,_;16-16,_,_,_;17-17,_,_,_;18-18,_,_,_;19-19,_,_,_;20-20,_,_,_;21-21,_,_,_;22-22,_,_,_;23-23,_,_,_;24-24,_,_,_;25-25,_,_,_")
    case(bad, "(\\w+) (\\w+)", "abab", "")
    case(bad, "(?i)\\w+", "foo.bar@example.com, baz@qux.org", "0-3;4-7;8-15;16-19;21-24;25-28;29-32")
    case(bad, "(\\w+\\s?)*$", "<a><b></b></a>", "14-14,_")
    case(bad, "[]a]", "aaa", "0-1;1-2;2-3")
    sub(bad, "(?:a?){5}a{5}", "abc", "${}", 1, "abc")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "aaa", "")
    case(bad, "(a)(?:b)(c)", "_under_score9", "")
    case(bad, "(a+)*$", "a\nb\n", "4-4,_")
    case(bad, ".{3}", "\n\n", "")
    case(bad, "(?-i)a", "aaa", "0-1;1-2;2-3")
    case(bad, "\\bfoo\\b", "\n", "")
    case(bad, "\\(a\\)", "été café", "")
    case(bad, "..", "0123456789", "0-2;2-4;4-6;6-8;8-10")
    case(bad, "(?u)\\w+", "abc", "0-3")
    case(bad, "[\\w.]+@[\\w.]+", "aaa", "")
    sub(bad, "a{1,2}?", "\n\n", "${}", 0, "\n\n")
    case(bad, "\\b(\\w+)\\s+x\\b", "Привет Мир", "")
    case(bad, "\\.", "mixed 日本 and abc 123", "")
    case(bad, "(a)(?:b)(c)", "aXbXc", "")
    case(bad, "\\Aabc\\z", "x=1, y=22; z=333", "")
    sub(bad, "\\w+@\\w+\\.\\w+", "a\nb\n", "$1a", 0, "a\nb\n")
    case(bad, "(a+|b+)*c", "abcabc", "0-3,1-2;3-6,4-5")
    case(bad, ".*?", "\n", "0-0;1-1")
    case(bad, "(a+?)(a*)", "abc", "0-1,0-1,1-1")
    case(bad, "^$", "banana", "")
    sub(bad, "[^abc]", "abab", "a${b", 0, "abab")
    case(bad, "(a)|(b)", "aaa", "0-1,0-1,_;1-2,1-2,_;2-3,2-3,_")
    case(bad, "(?:\\w+\\s){2}", "0123456789", "")
    sub(bad, "a+?", "The quick brown fox jumps", "${0}!", 2, "The quick brown fox jumps")
}

fn groupe_2(bad: &mut i64) {
    case(bad, "foobar|foo", "\n", "")
    split(bad, "\\bab", "aaa", 3, "3:aaa|")
    case(bad, "[\\]]", "word1 word2  word3", "")
    case(bad, "(?x)[ab] c", "abcabc", "1-3;4-6")
    split(bad, "(?i)ΑΒΓ", "_under_score9", 0, "13:_under_score9|")
    case(bad, "a.c", "a\nb\n", "")
    case(bad, "(a(b)?)+", "((a)(b))", "2-3,2-3,_")
    case(bad, "(.*)(\\d+)", "abc", "")
    case(bad, "((a)b)", "line1\nline2\r\nline3\n", "")
    sub(bad, "..", "ab\r\ncd\r\n", "$$", 0, "$\r\n$\r\n")
    sub(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "a,b;c d", "$1-$2", 1, "a,b;c d")
    case(bad, "😀", "foo bar baz", "")
    sub(bad, "a.*c", "a1b22c333", "$9", 1, "333")
    case(bad, "(?s)/\\*.*?\\*/", "xyzzy", "")
    case(bad, "^", "a,b;c d", "0-0")
    case(bad, "ab", "a\nb\n", "")
    split(bad, "(a+)+", "a1b22c333", 0, "0:|8:1b22c333|")
    case(bad, "((a)|(b))+", "2024-05-17 and 1999-12-31", "11-12,11-12,11-12,_")
    case(bad, "(|a)", "aaa", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3")
    split(bad, "abc|abd|ab", "a1b22c333", 0, "9:a1b22c333|")
    sub(bad, "$", "aaa", "<$0>", 0, "aaa<>")
    case(bad, "(?m)^\\s*#.*$", "The quick brown fox jumps", "")
    case(bad, "[\\\\]", "日本語のテキスト", "")
    case(bad, "a|b|c", "xyzzy", "")
    case(bad, "[^a]", "a-b_c.d", "1-2;2-3;3-4;4-5;5-6;6-7")
    case(bad, "(?i)É", "tab\tsep\tvalues", "")
    case(bad, "a+?", "The quick brown fox jumps", "")
    sub(bad, "\\Aabc\\z", "<a><b></b></a>", "[$1]", 1, "<a><b></b></a>")
    sub(bad, "a*?", "日本語のテキスト", "x$y", 0, "x日x本x語xのxテxキxスxトx")
    split(bad, "(?m)^(\\w+)$", "a\nb\n", 0, "0:|1:\n|1:\n|")
    case(bad, ".{3}", "abababababababababababab", "0-3;3-6;6-9;9-12;12-15;15-18;18-21;21-24")
    sub(bad, "(?i)\\bfoo\\b", "日本語のテキスト", "<$0>", 2, "日本語のテキスト")
    sub(bad, "x*", "abab", "$", 2, "$a$bab")
    case(bad, "(\\w)(\\w)?", "_under_score9", "0-2,0-1,1-2;2-4,2-3,3-4;4-6,4-5,5-6;6-8,6-7,7-8;8-10,8-9,9-10;10-12,10-11,11-12;12-13,12-13,_")
    case(bad, "(?:a?){3}", "日本語のテキスト", "0-0;3-3;6-6;9-9;12-12;15-15;18-18;21-21;24-24")
    split(bad, "[^]a]", "a\nb\n", 2, "1:a|2:b\n|")
    case(bad, "\\d{1,3}", "0123456789", "0-3;3-6;6-9;9-10")
    case(bad, ".", "\n", "")
    case(bad, "[a-]", "a-b_c.d", "0-1;1-2")
    case(bad, "\\bfoo\\b", "", "")
    case(bad, "(?:a+)+b", "abc", "0-2")
    case(bad, "😀", "abc", "")
    case(bad, "[^a]", "  padded  ", "0-1;1-2;2-3;4-5;5-6;6-7;7-8;8-9;9-10")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "((a)(b))", "")
    case(bad, "[\\\\]", "line1\nline2\r\nline3\n", "")
    case(bad, "bar", "x=1, y=22; z=333", "")
    sub(bad, "a(?i:b)c", "abababababababababababab", "a${b", 0, "abababababababababababab")
    sub(bad, "((a)b)", "日本語のテキスト", "$1a", 1, "日本語のテキスト")
    case(bad, "(a+)+", "abab", "0-1,0-1;2-3,2-3")
    case(bad, "\\d", "aXbXc", "")
    case(bad, "(?u)[^\\w]+", "_under_score9", "")
    split(bad, "(?m)a\\z", "word1 word2  word3", 3, "18:word1 word2  word3|")
    case(bad, "(?:a?){3}", "ab\r\ncd\r\n", "0-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    sub(bad, "\\u00e9", "", "${0}!", 1, "")
    sub(bad, "a{1,2}?", "abababababababababababab", "$m/$d/$y", 2, "//b//babababababababababab")
    case(bad, "a*?", "0123456789", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    split(bad, "\\Aabc\\z", "aaa", 3, "3:aaa|")
    split(bad, "\\x41", "line1\nline2\r\nline3\n", 3, "19:line1\nline2\r\nline3\n|")
    case(bad, "^(.*)\\n", "emoji 😀 test 😀😀", "")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "0123456789", "0-10")
}

fn groupe_3(bad: &mut i64) {
    case(bad, "(ab)*", "Привет Мир", "0-0,_;2-2,_;4-4,_;6-6,_;8-8,_;10-10,_;12-12,_;13-13,_;15-15,_;17-17,_;19-19,_")
    case(bad, "(?i)é", "\n\n", "")
    case(bad, "é", "aaa", "")
    case(bad, "(|a)", "  padded  ", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10")
    case(bad, "(a(b)?)+", "foo.bar@example.com, baz@qux.org", "5-6,5-6,_;10-11,10-11,_;22-23,22-23,_")
    split(bad, "\\\\", "a\nb\n", 0, "4:a\nb\n|")
    case(bad, "(?m)\\Aa", "\n", "")
    case(bad, "(?u)[\\w]+", "\n", "")
    case(bad, "(?:a?){3}", "mixed 日本 and abc 123", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;9-9;12-12;13-14;15-15;16-16;17-18;19-19;20-20;21-21;22-22;23-23;24-24")
    case(bad, ".*", "\n", "0-0;1-1")
    split(bad, "(a)|b", "été café", 3, "7:été c|3:fé|")
    case(bad, "[A-Z]{2,}", "aaaaaaaaaaaab", "")
    case(bad, "(ab)*", "2024-05-17 and 1999-12-31", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_;11-11,_;12-12,_;13-13,_;14-14,_;15-15,_;16-16,_;17-17,_;18-18,_;19-19,_;20-20,_;21-21,_;22-22,_;23-23,_;24-24,_;25-25,_")
    case(bad, "\\(a\\)", "日本語のテキスト", "")
    case(bad, "a.*?c", "\n", "")
    case(bad, "a??", "abc", "0-0;1-1;2-2;3-3")
    case(bad, "(f)(o)(o)", "a\nb\n", "")
    case(bad, "^(a+)+$", "\n", "")
    sub(bad, "[\\\\]", "aaaaaaaaaaaab", "${0}!", 0, "aaaaaaaaaaaab")
    case(bad, "(?s:.)(.)", "0123456789", "0-2,1-2;2-4,3-4;4-6,5-6;6-8,7-8;8-10,9-10")
    split(bad, "a\\z", "_under_score9", 0, "13:_under_score9|")
    sub(bad, ".{3}", "a1b22c333", "é$0😀", 0, "éa1b😀é22c😀é333😀")
    case(bad, "(?:a?){3}", "Mississippi", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11")
    case(bad, "foo", "_under_score9", "")
    case(bad, "\\w{2,}?", "日本語のテキスト", "")
    split(bad, "[[:punct:]]", "Mississippi", 0, "11:Mississippi|")
    case(bad, "(?m:^)a", "abc", "0-1")
    split(bad, "(?i)ж+", "ab\r\ncd\r\n", 2, "8:ab\r\ncd\r\n|")
    sub(bad, "x*", "word1 word2  word3", "[$1]", 0, "[]w[]o[]r[]d[]1[] []w[]o[]r[]d[]2[] [] []w[]o[]r[]d[]3[]")
    sub(bad, "[a-c]+", "mixed 日本 and abc 123", "${}", 0, "mixed 日本 ${}nd ${} 123")
    case(bad, "(.*?)(\\d+)", "a1b22c333", "0-2,0-1,1-2;2-5,2-3,3-5;5-9,5-6,6-9")
    sub(bad, "(?:(a)|(b))+", "The quick brown fox jumps", "x$y", 0, "The quick xrown fox jumps")
    case(bad, "a*", "foo.bar@example.com, baz@qux.org", "0-0;1-1;2-2;3-3;4-4;5-6;7-7;8-8;9-9;10-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-23;24-24;25-25;26-26;27-27;28-28;29-29;30-30;31-31;32-32")
    split(bad, "\\s*\\d+\\s*", "hello,world,,end", 0, "16:hello,world,,end|")
    case(bad, "[[:punct:]]", "tab\tsep\tvalues", "")
    case(bad, "^.*$", "Привет Мир", "0-19")
    case(bad, "(a)(b)?(c)?", "aXbXc", "0-1,0-1,_,_")
    sub(bad, "(<\\w+>)(.*?)(</\\w+>)", "abc", "$9", 2, "abc")
    case(bad, "()", "0123456789", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10")
    case(bad, "(?x) a  # commentaire\n b", "a1b22c333", "")
    case(bad, "(\\w)(\\w)?", "aaa", "0-2,0-1,1-2;2-3,2-3,_")
    case(bad, "[\\]]", "aaa", "")
    split(bad, "(\\w+) (\\w+)", "a", 3, "1:a|")
    split(bad, "(a|aa)+b", "abc", 0, "0:|1:c|")
    split(bad, "^(a+)+$", "xyzzy", 3, "5:xyzzy|")
    sub(bad, ".*", "aaaaaaaaaaaab", "${1}x", 0, "x")
    split(bad, "(?m)^$", "\n", 0, "0:|1:\n|0:|")
    split(bad, "\\t", "line1\nline2\r\nline3\n", 2, "19:line1\nline2\r\nline3\n|")
    case(bad, "\\B", "Mississippi", "1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    split(bad, "[[:punct:]]", "word1 word2  word3", 0, "18:word1 word2  word3|")
    split(bad, "(?i)\\w+", "foo.bar@example.com, baz@qux.org", 2, "0:|29:.bar@example.com, baz@qux.org|")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "a,b;c d", "")
    case(bad, "a+?", "_under_score9", "")
    sub(bad, "(?u)\\w+", "a-b_c.d", "$9", 0, "-.")
    case(bad, "\\w{2,}?", "αβγ ΑΒΓ", "")
    sub(bad, "x", "x=1, y=22; z=333", "$0$0", 0, "xx=1, y=22; z=333")
    case(bad, "(a+?)(a*)", "a1b22c333", "0-1,0-1,1-1")
    split(bad, "a|ab|abc", "abab", 3, "0:|1:b|1:b|")
    sub(bad, "a*", "((a)(b))", "[$k=$v]", 0, "[=]([=]([=])[=]([=]b[=])[=])[=]")
    case(bad, "(?i)A", "banana", "1-2;3-4;5-6")
}

fn groupe_4(bad: &mut i64) {
    split(bad, "[^\\s]+", "aXbxAB", 3, "0:|0:|")
    case(bad, "[\\\\]", "xyzzy", "")
    case(bad, "x", "\n\n", "")
    case(bad, "(a)?(b)?(c)?", "abab", "0-2,0-1,1-2,_;2-4,2-3,3-4,_")
    split(bad, "(?i)(a)(b)", "", 0, "0:|")
    case(bad, "(a(b)?)+", "aaa", "0-3,2-3,_")
    sub(bad, "(?x) a  # commentaire\n b", "ab\r\ncd\r\n", "${1}x", 0, "x\r\ncd\r\n")
    case(bad, "[\\]]", "", "")
    split(bad, "a{0}", "abc", 2, "0:|3:abc|")
    case(bad, "(ab)*?c", "line1\nline2\r\nline3\n", "")
    sub(bad, "\\w+\\s*=\\s*\\w+", "", "${n}${m}", 0, "")
    sub(bad, "(\\w)(\\w)?", "abababababababababababab", "${}", 2, "${}${}abababababababababab")
    sub(bad, "(?u)\\w+", "abc", "<$0>", 2, "<abc>")
    sub(bad, "(a|b)(c|d)?e?", "word1 word2  word3", "${0}!", 1, "word1 word2  word3")
    split(bad, "^$", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    sub(bad, "(a|a)*b", "a,b;c d", "${0}!", 0, "a,b!;c d")
    split(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "a1b22c333", 0, "9:a1b22c333|")
    sub(bad, "^(a+)+$", "a,b;c d", "a${b", 0, "a,b;c d")
    case(bad, "(?i)[а-я]+", "hello,world,,end", "")
    case(bad, "\\u00e9", "", "")
    sub(bad, "x", "The quick brown fox jumps", "$9", 0, "The quick brown fo jumps")
    sub(bad, "[[:alnum:]_]+", "aaa", "${1}x", 0, "x")
    sub(bad, "(?u)\\w", "a-b_c.d", "$9", 1, "-b_c.d")
    case(bad, "(?i)a(?s).b", "hello,world,,end", "")
    case(bad, "\\Bo", "The quick brown fox jumps", "12-13;17-18")
    case(bad, "(?i:a)(?-i:b)", "x=1, y=22; z=333", "")
    sub(bad, "[\\x41-\\x43]", "ab\r\ncd\r\n", "[$k=$v]", 1, "ab\r\ncd\r\n")
    split(bad, "\\*", "Mississippi", 0, "11:Mississippi|")
    split(bad, "[\\w.]+", "ab\r\ncd\r\n", 3, "0:|2:\r\n|2:\r\n|")
    sub(bad, "\\w+@\\w+\\.\\w+", "x=1, y=22; z=333", "é$0😀", 0, "x=1, y=22; z=333")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "a1b22c333", "")
    case(bad, "[a-z0-9_]+", "word1 word2  word3", "0-5;6-11;13-18")
    case(bad, "(.)(.)(.)", "a,b;c d", "0-3,0-1,1-2,2-3;3-6,3-4,4-5,5-6")
    case(bad, ".{0,3}x", "été café", "")
    case(bad, "(?u)\\w", "mixed 日本 and abc 123", "0-1;1-2;2-3;3-4;4-5;6-9;9-12;13-14;14-15;15-16;17-18;18-19;19-20;21-22;22-23;23-24")
    split(bad, "foobar|foo", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "(ab){2}", "emoji 😀 test 😀😀", "")
    case(bad, "(ab){1,2}", "banana", "")
    sub(bad, "<(\\w+)>", "a\nb\n", "a${b", 2, "a\nb\n")
    case(bad, "(?P<n>a)|(?P<m>b)", "Привет Мир", "")
    sub(bad, "\\w{3}", "foo.bar@example.com, baz@qux.org", "x$y", 0, "x.x@xxe.x, x@x.x")
    case(bad, "(a|ab)(c|bcd)(d*)", "foo.bar@example.com, baz@qux.org", "")
    split(bad, "(a|)", "a,b;c d", 0, "0:|1:,|1:b|1:;|1:c|1: |1:d|0:|")
    split(bad, "[[:digit:]]+", "((a)(b))", 2, "8:((a)(b))|")
    case(bad, "a+?", "foo bar baz", "5-6;9-10")
    case(bad, "[a-zA-Z]+", "日本語のテキスト", "")
    sub(bad, "", "a,b;c d", "a${b", 2, "a${baa${b,b;c d")
    case(bad, "a?", "_under_score9", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13")
    case(bad, "(a+)*$", "((a)(b))", "8-8,_")
    case(bad, "\\b\\d+\\b", "aaa", "")
    sub(bad, "(a|aa)+b", "aaa", "$1a", 0, "aaa")
    sub(bad, "(a|a)*b", "foo.bar@example.com, baz@qux.org", "<$0>", 1, "foo.<b>ar@example.com, baz@qux.org")
    case(bad, "foo", "Mississippi", "")
    case(bad, "[a-]", "0123456789", "")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "aaa", "")
    case(bad, "\\S+", "\n", "")
    case(bad, "a|ab|abc", "<a><b></b></a>", "1-2;12-13")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "abc", "")
    case(bad, "(ab)*", "banana", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_")
    case(bad, "[\\s,;]+", "The quick brown fox jumps", "3-4;9-10;15-16;19-20")
}

fn groupe_5(bad: &mut i64) {
    sub(bad, "<(\\w+)>", "été café", "$1-$2", 0, "été café")
    case(bad, "(?m)^", "αβγ ΑΒΓ", "0-0")
    case(bad, "\\d+", "aXbXc", "")
    split(bad, "(f)(o)(o)", "aXbXc", 0, "5:aXbXc|")
    case(bad, "(?im)^a$", "aXbXc", "")
    case(bad, "a\\+b", "aaa", "")
    split(bad, "\\Aa", "a1b22c333", 0, "0:|8:1b22c333|")
    split(bad, "((a+)+)+x", "aXbxAB", 0, "6:aXbxAB|")
    case(bad, "(?s)/\\*.*?\\*/", "a", "")
    case(bad, "(?s).*", "foo.bar@example.com, baz@qux.org", "0-32")
    split(bad, "[a\\-z]", "xyzzy", 0, "2:xy|0:|1:y|")
    case(bad, "(?u)\\W+", "abab", "")
    split(bad, ".{3}", "aaa", 3, "0:|0:|")
    case(bad, "(a*)(a+)", "_under_score9", "")
    sub(bad, "😀", "aXbxAB", "${0}!", 2, "aXbxAB")
    split(bad, "(?x) a | b ", "0123456789", 2, "10:0123456789|")
    split(bad, "ss", "αβγ ΑΒΓ", 2, "13:αβγ ΑΒΓ|")
    case(bad, "(a|b)*", "mixed 日本 and abc 123", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;9-9,_;12-12,_;13-14,13-14;15-15,_;16-16,_;17-19,18-19;20-20,_;21-21,_;22-22,_;23-23,_;24-24,_")
    case0(bad, "(a*?)*?b", "hello,world,,end", "")
    sub(bad, "(?u)\\s+", "été café", "${1}x", 2, "étéxcafé")
    case(bad, "(?P<n>a)|(?P<m>b)", "word1 word2  word3", "")
    split(bad, "(?m)^", "αβγ ΑΒΓ", 2, "0:|13:αβγ ΑΒΓ|")
    split(bad, "(a+|b+)*c", "aXbXc", 0, "4:aXbX|0:|")
    sub(bad, "(?i)ж+", "  padded  ", "${n}${m}", 0, "  padded  ")
    sub(bad, "\"[^\"]*\"", "2024-05-17 and 1999-12-31", "$m/$d/$y", 0, "2024-05-17 and 1999-12-31")
    case(bad, "日本", "foo bar baz", "")
    split(bad, "[+-]?\\d+(?:\\.\\d+)?", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    sub(bad, "(f)(o)(o)", "mixed 日本 and abc 123", "$9", 0, "mixed 日本 and abc 123")
    sub(bad, "(\\d+)(?:px|em|%)", "word1 word2  word3", "${0}!", 1, "word1 word2  word3")
    case(bad, "(?m)^\\s*#.*$", "0123456789", "")
    case(bad, "(?u)\\w", "abc", "0-1;1-2;2-3")
    case(bad, "\\d", "abc", "")
    split(bad, "[^a-c]+", "tab\tsep\tvalues", 2, "0:|13:ab\tsep\tvalues|")
    sub(bad, "(?u)\\s+", "emoji 😀 test 😀😀", "$1a", 1, "emoji😀 test 😀😀")
    case(bad, "(ab){1,2}", "a\nb\n", "")
    split(bad, "a\\+b", "", 2, "0:|")
    case(bad, "(a?){3}", "mixed 日本 and abc 123", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;9-9,9-9;12-12,12-12;13-14,14-14;15-15,15-15;16-16,16-16;17-18,18-18;19-19,19-19;20-20,20-20;21-21,21-21;22-22,22-22;23-23,23-23;24-24,24-24")
    split(bad, "(a)(b)?(c)?", "a,b;c d", 0, "0:|6:,b;c d|")
    case(bad, "(\\w+\\s?)*$", "hello,world,,end", "13-16,13-16")
    split(bad, "<(\\w+)>", "a\nb\n", 0, "4:a\nb\n|")
    case(bad, "(?s)a.c", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "ab\\b", "banana", "")
    sub(bad, "(?m)^.*$", "aXbXc", "${}", 0, "${}")
    case(bad, "\\Aabc\\z", "a1b22c333", "")
    sub(bad, "$", "_under_score9", "a${b", 2, "_under_score9a${b")
    case(bad, "[A-Z][a-z]*", "a", "")
    sub(bad, "(?:a?){5}a{5}", "Привет Мир", "$$", 0, "Привет Мир")
    case(bad, "(ab)*?c", "abcabc", "0-3,0-2;3-6,3-5")
    sub(bad, "\\bfoo\\b", "ab\r\ncd\r\n", "$0$0", 2, "ab\r\ncd\r\n")
    case(bad, "(?u)\\W+", "Привет Мир", "12-13")
    case(bad, "(?-i)a", "abab", "0-1;2-3")
    case(bad, "[A-Z]{2,}", "a,b;c d", "")
    case(bad, "(?u)\\d+", "αβγ ΑΒΓ", "")
    sub(bad, "(?u)[\\w]+", "\n\n", "a${b", 0, "\n\n")
    case(bad, "<(\\w+)>", "banana", "")
    sub(bad, "(a|ab)(c|bcd)(d*)", "((a)(b))", "$m/$d/$y", 2, "((a)(b))")
    split(bad, "(?s)a.c", "Привет Мир", 3, "19:Привет Мир|")
    case(bad, "(\\d+)(?:px|em|%)", "\n\n", "")
    case(bad, "a|ab|abc", "ab\r\ncd\r\n", "0-1")
    case(bad, "(?s:.)(.)", "αβγ ΑΒΓ", "0-4,2-4;4-7,6-7;7-11,9-11")
}

fn groupe_6(bad: &mut i64) {
    sub(bad, "a{0,1}", "  padded  ", "$9", 0, "  pdded  ")
    sub(bad, "\\w+\\s*=\\s*\\w+", "aaa", "[$k=$v]", 1, "aaa")
    case(bad, "\\x41", "abc", "")
    case(bad, "\\*", "emoji 😀 test 😀😀", "")
    case(bad, "^", "\n", "0-0")
    sub(bad, "a.*c", "a-b_c.d", "${n}${m}", 0, ".d")
    case(bad, ".*", "abc", "0-3")
    case(bad, "[[:upper:]][[:lower:]]*", "abc", "")
    case(bad, "(?:a+)+b", "x=1, y=22; z=333", "")
    case(bad, "\\t", "abc", "")
    case(bad, "\\bab", "abc", "0-2")
    case(bad, "a{0}", "x=1, y=22; z=333", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16")
    case(bad, "\\x{1F600}", "abc", "")
    case(bad, "(?u)\\w", "foo bar baz", "0-1;1-2;2-3;4-5;5-6;6-7;8-9;9-10;10-11")
    case(bad, "[^a-c]+", "\n", "0-1")
    sub(bad, "(?:)", "abcabc", "${n}${m}", 0, "abcabc")
    case(bad, "foo", "abababababababababababab", "")
    split(bad, "[[:digit:]]+", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "(?x) a | b ", "0123456789", "")
    split(bad, "'(?:[^'\\\\]|\\\\.)*'", "\n\n", 0, "2:\n\n|")
    case(bad, "[^a]", "<a><b></b></a>", "0-1;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;13-14")
    case(bad, "[\\s,;]+", "x=1, y=22; z=333", "3-5;9-11")
    case(bad, "a\\z", "mixed 日本 and abc 123", "")
    case(bad, "(?i)[é]+", "2024-05-17 and 1999-12-31", "")
    case(bad, "😀", "2024-05-17 and 1999-12-31", "")
    case(bad, "[a-zA-Z]+", "mixed 日本 and abc 123", "0-5;13-16;17-20")
    sub(bad, "[[:alnum:]_]+", "aaaaaaaaaaaab", "$1-$2", 0, "-")
    case(bad, "[^a-c]+", "été café", "0-6;8-11")
    case(bad, "(a(b)?)+", "Mississippi", "")
    sub(bad, "\\A", "banana", "$m/$d/$y", 2, "//banana")
    case(bad, "\\w+\\s*=\\s*\\w+", "a,b;c d", "")
    sub(bad, "a?", "mixed 日本 and abc 123", "${n}${m}", 0, "mixed 日本 nd bc 123")
    sub(bad, "a*b*c*", "abc", "$", 0, "$")
    case(bad, "(?s).{2}", "2024-05-17 and 1999-12-31", "0-2;2-4;4-6;6-8;8-10;10-12;12-14;14-16;16-18;18-20;20-22;22-24")
    split(bad, "(?u)\\d+", "abababababababababababab", 0, "24:abababababababababababab|")
    split(bad, "日本", "aXbXc", 3, "5:aXbXc|")
    case(bad, "(?i)[a-c]+", "word1 word2  word3", "")
    case(bad, "a.*?c", "foo.bar@example.com, baz@qux.org", "5-17")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "a\nb\n", "")
    case(bad, "ab", "foo bar baz", "")
    case(bad, "(?i:ab)c", "ab\r\ncd\r\n", "")
    case(bad, "ab", "abab", "0-2;2-4")
    split(bad, "(?i)\\bfoo\\b", "aXbxAB", 2, "6:aXbxAB|")
    sub(bad, "[é-ü]+", "((a)(b))", "$9", 2, "((a)(b))")
    sub(bad, "(?x)\\ a", "foo bar baz", "$1a", 0, "foo bar baz")
    case(bad, "^(.*)\\n", "a-b_c.d", "")
    sub(bad, "(a*)b", "Mississippi", "a${b", 1, "Mississippi")
    case(bad, "(?i)\\w+", "tab\tsep\tvalues", "0-3;4-7;8-14")
    case(bad, "(?:(a)|(b))+", "a\nb\n", "0-1,0-1,_;2-3,_,2-3")
    split(bad, "\\d{4}-\\d{2}-\\d{2}", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    case(bad, "\\w{3}", "aaa", "0-3")
    case(bad, "\\b", "日本語のテキスト", "")
    case(bad, "\\$\\{(\\w+)\\}", "word1 word2  word3", "")
    sub(bad, "(a)(?:b)(c)", "_under_score9", "$9", 0, "_under_score9")
    case(bad, "(?m)^a", "aaa", "0-1")
    case(bad, "[ab]{2,4}", "hello,world,,end", "")
    sub(bad, "(?P<n>a)|(?P<m>b)", "word1 word2  word3", "x$y", 0, "word1 word2  word3")
    case(bad, "(?m)$", "a,b;c d", "7-7")
    split(bad, "(((a)))", "word1 word2  word3", 3, "18:word1 word2  word3|")
    case(bad, ".", "emoji 😀 test 😀😀", "0-1;1-2;2-3;3-4;4-5;5-6;6-10;10-11;11-12;12-13;13-14;14-15;15-16;16-20;20-24")
}

fn groupe_7(bad: &mut i64) {
    case(bad, "a*b*c*", "a1b22c333", "0-1;2-3;4-4;5-6;7-7;8-8;9-9")
    case(bad, "(a|b|ab)*c", "((a)(b))", "")
    split(bad, "(?s:.)(.)", "a", 3, "1:a|")
    split(bad, "(?i)\\bfoo\\b", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "é", "0123456789", "")
    sub(bad, "(?i)é", "\n\n", "${n}${m}", 2, "\n\n")
    case(bad, "\\u00e9", "aXbXc", "")
    case(bad, "\\w+\\s*=\\s*\\w+", "line1\nline2\r\nline3\n", "")
    case(bad, "(?im)^a$", "  padded  ", "")
    split(bad, "(?i:ab)c", "aXbxAB", 0, "6:aXbxAB|")
    case(bad, "(a|ab)(c|bcd)(d*)", "aXbxAB", "")
    case(bad, "(?:a{2}){2}", "hello,world,,end", "")
    case(bad, "(a|b)(c|d)?e?", "abc", "0-1,0-1,_;1-3,1-2,2-3")
    case(bad, "[日本語]+", "((a)(b))", "")
    split(bad, "[[:punct:]]", "abab", 3, "4:abab|")
    case(bad, "a{1,2}?", "abababababababababababab", "0-1;2-3;4-5;6-7;8-9;10-11;12-13;14-15;16-17;18-19;20-21;22-23")
    split(bad, "(\\w+) (\\w+)", "abab", 0, "4:abab|")
    case(bad, "(.)(.)(.)", "a1b22c333", "0-3,0-1,1-2,2-3;3-6,3-4,4-5,5-6;6-9,6-7,7-8,8-9")
    sub(bad, "日本", "<a><b></b></a>", "a${b", 0, "<a><b></b></a>")
    split(bad, "(?m)\\Aa", "emoji 😀 test 😀😀", 0, "24:emoji 😀 test 😀😀|")
    case(bad, "(?i:ab)c", "\n\n", "")
    case(bad, "x", "The quick brown fox jumps", "18-19")
    case(bad, "(a+)+b", "a-b_c.d", "")
    case(bad, "[[:space:]]+", "emoji 😀 test 😀😀", "5-6;10-11;15-16")
    sub(bad, "(?i)(a)(b)", "<a><b></b></a>", "<$0>", 0, "<a><b></b></a>")
    case(bad, "(?u)[^\\w]+", "Mississippi", "")
    case(bad, "(?:a{2}){2}", "abcabc", "")
    sub(bad, "(a?){6}a{6}", "", "$", 0, "")
    split(bad, "ss", "<a><b></b></a>", 2, "14:<a><b></b></a>|")
    case(bad, "\\Bo", "<a><b></b></a>", "")
    case(bad, "^a", "a\nb\n", "0-1")
    case(bad, "(?i)ΑΒΓ", "a", "")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "a,b;c d", "")
    case(bad, "ab", "aaa", "")
    split(bad, "\\b", "日本語のテキスト", 2, "24:日本語のテキスト|")
    split(bad, "a|b|c", "<a><b></b></a>", 0, "1:<|2:><|3:></|3:></|1:>|")
    case(bad, "[A-Z]{2,}", "\n\n", "")
    case(bad, "[[:^alpha:]]+", "Mississippi", "")
    case(bad, "(a*)(a+)", "tab\tsep\tvalues", "1-2,1-1,1-2;9-10,9-9,9-10")
    case(bad, "(?i)straße", "aaa", "")
    split(bad, ".*?", "ab\r\ncd\r\n", 3, "0:|1:a|7:b\r\ncd\r\n|")
    split(bad, "\\S+", "abababababababababababab", 0, "0:|0:|")
    case(bad, "é", "emoji 😀 test 😀😀", "")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "mixed 日本 and abc 123", "")
    case(bad, "(?x)[ab] c", "((a)(b))", "")
    case(bad, "(?m:^)a", "a-b_c.d", "0-1")
    sub(bad, "[a-zA-Z]+", "日本語のテキスト", "$1-$2", 1, "日本語のテキスト")
    case(bad, "(?i:a)(?-i:b)", "foo bar baz", "")
    case(bad, "[a-c]+", "foo.bar@example.com, baz@qux.org", "4-6;10-11;16-17;21-23")
    sub(bad, "\\w{3}", "日本語のテキスト", "a${b", 2, "日本語のテキスト")
    sub(bad, "[\\x41-\\x43]", "_under_score9", "<$0>", 2, "_under_score9")
    case(bad, "a(?i:b)c", "0123456789", "")
    split(bad, "(?i)é", "abc", 0, "3:abc|")
    sub(bad, "(?s:.)(.)", "aaa", "a${b", 0, "a${ba")
    split(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "0123456789", 0, "10:0123456789|")
    case(bad, ".{3}", "abc", "0-3")
    sub(bad, "\\b\\d+\\b", "aaa", "${0}!", 0, "aaa")
    case(bad, "(a|b)+?", "aaa", "0-1,0-1;1-2,1-2;2-3,2-3")
    split(bad, "(?s)/\\*.*?\\*/", "a", 2, "1:a|")
    split(bad, "[a-]", "aaa", 0, "0:|0:|0:|0:|")
}

fn groupe_8(bad: &mut i64) {
    case(bad, "(?i)x+", "abc", "")
    sub(bad, "#[0-9a-fA-F]{3,6}\\b", "mixed 日本 and abc 123", "a${b", 1, "mixed 日本 and abc 123")
    split(bad, "(a|b)+?", "aaa", 0, "0:|0:|0:|0:|")
    split(bad, "foo|foobar", "abc", 2, "3:abc|")
    sub(bad, "(a?){6}a{6}", "abababababababababababab", "${0}!", 0, "abababababababababababab")
    split(bad, "(?ms)^.*$", "The quick brown fox jumps", 3, "0:|0:|")
    case(bad, "[\\w.]+", "a-b_c.d", "0-1;2-7")
    sub(bad, "\\b", "abc", "$", 2, "$abc$")
    sub(bad, "((a)|(b))+", "aaa", "$1a", 0, "")
    case(bad, ".*?", "emoji 😀 test 😀😀", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;10-10;11-11;12-12;13-13;14-14;15-15;16-16;20-20;24-24")
    split(bad, "(?s).", "a1b22c333", 2, "0:|8:1b22c333|")
    split(bad, "(\\d+)-(\\d+)", "banana", 3, "6:banana|")
    sub(bad, "(?u)\\s+", "\n", "é$0😀", 0, "é\n😀")
    split(bad, "(?:ab)*", "0123456789", 0, "0:|1:0|1:1|1:2|1:3|1:4|1:5|1:6|1:7|1:8|1:9|0:|")
    case(bad, "\\z", "\n\n", "2-2")
    split(bad, "(a|b)*", "abababababababababababab", 0, "0:|0:|")
    case(bad, "(?u)[^\\w]+", "tab\tsep\tvalues", "3-4;7-8")
    split(bad, "[abc]", "2024-05-17 and 1999-12-31", 2, "11:2024-05-17 |13:nd 1999-12-31|")
    split(bad, "(?i)[é]+", "aaa", 2, "3:aaa|")
    case(bad, "[^]a]", "((a)(b))", "0-1;1-2;3-4;4-5;5-6;6-7;7-8")
    case(bad, "(foo|bar)+", "a", "")
    case(bad, "[[:^alpha:]]+", "abcabc", "")
    case(bad, "(?u)\\d+", "_under_score9", "12-13")
    case(bad, "a{2,3}", "line1\nline2\r\nline3\n", "")
    sub(bad, "[[:upper:]][[:lower:]]*", "<a><b></b></a>", "<$0>", 2, "<a><b></b></a>")
    case(bad, "a?", "aaaaaaaaaaaab", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;13-13")
    sub(bad, "(?x) a b c ", "tab\tsep\tvalues", "${}", 0, "tab\tsep\tvalues")
    split(bad, "\\\\", "été café", 0, "11:été café|")
    sub(bad, "(?ms)^.*$", "xyzzy", "<$0>", 0, "<xyzzy>")
    case(bad, "(?i)[a-c]+", "aaa", "0-3")
    case(bad, "\"[^\"]*\"", "", "")
    case(bad, "[日本語]+", "mixed 日本 and abc 123", "6-12")
    split(bad, "ab\\b", "abab", 2, "2:ab|0:|")
    case(bad, "\\n", "2024-05-17 and 1999-12-31", "")
    case(bad, "(.*a){5}", "αβγ ΑΒΓ", "")
    case(bad, "\\z", "abc", "3-3")
    case(bad, "[a-zA-Z]+", "x=1, y=22; z=333", "0-1;5-6;11-12")
    case(bad, "日本", "", "")
    split(bad, "\\b\\d+\\b", "a\nb\n", 0, "4:a\nb\n|")
    split(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "0123456789", 0, "10:0123456789|")
    case(bad, "a{2}", "\n\n", "")
    sub(bad, "(?:a{2}){2}", "xyzzy", "${}", 0, "xyzzy")
    case(bad, "(?m)^a", "a1b22c333", "0-1")
    split(bad, "a(?i:b)c", "abababababababababababab", 3, "24:abababababababababababab|")
    sub(bad, "(?u)\\B", "foo bar baz", "[$k=$v]", 1, "f[=]oo bar baz")
    split(bad, "^(a+)+$", "mixed 日本 and abc 123", 0, "24:mixed 日本 and abc 123|")
    split(bad, "(?im)^a$", "abcabc", 0, "6:abcabc|")
    case(bad, "ab\\b", "tab\tsep\tvalues", "1-3")
    split(bad, "\\D+", "aaa", 3, "0:|0:|")
    case0(bad, "(a*)*b", "abcabc", "0-2;3-5")
    case(bad, "(?ms)^.*$", "The quick brown fox jumps", "0-25")
    split(bad, "|a", "été café", 0, "0:|2:é|1:t|2:é|1: |1:c|1:a|1:f|2:é|0:|")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "foo bar baz", "")
    case(bad, "\\x{1F600}", "  padded  ", "")
    split(bad, "^(.*)\\n", "foo bar baz", 3, "11:foo bar baz|")
    case(bad, "(?i)[^a]", "x=1, y=22; z=333", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13;13-14;14-15;15-16")
    case(bad, "(?i)abc", "αβγ ΑΒΓ", "")
    split(bad, "\"[^\"]*\"", "2024-05-17 and 1999-12-31", 0, "25:2024-05-17 and 1999-12-31|")
    split(bad, "(a)|(b)", "aXbxAB", 3, "0:|1:X|3:xAB|")
    case(bad, "\\s+", "_under_score9", "")
}

fn groupe_9(bad: &mut i64) {
    case(bad, "\\w+", "abc", "0-3")
    split(bad, "(a*)*c", "abababababababababababab", 2, "24:abababababababababababab|")
    case(bad, "(.*a){5}", "aaa", "")
    split(bad, "\\b\\d+\\b", "banana", 0, "6:banana|")
    case(bad, "a{3}", "tab\tsep\tvalues", "")
    split(bad, "[\\x41-\\x43]", "  padded  ", 0, "10:  padded  |")
    sub(bad, "(?i)É", "line1\nline2\r\nline3\n", "$1a", 0, "line1\nline2\r\nline3\n")
    case(bad, "\\bab", "x=1, y=22; z=333", "")
    case(bad, "(\\w)(\\w)?", "abc", "0-2,0-1,1-2;2-3,2-3,_")
    sub(bad, "(?x) a | b ", "0123456789", "x$y", 0, "0123456789")
    split(bad, "(a*?)*?b", "aaa", 2, "3:aaa|")
    split(bad, "(a?){6}a{6}", "The quick brown fox jumps", 2, "25:The quick brown fox jumps|")
    case(bad, "\\w{3}", "abc", "0-3")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "\n", "")
    case(bad, "x*", "emoji 😀 test 😀😀", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;10-10;11-11;12-12;13-13;14-14;15-15;16-16;20-20;24-24")
    case(bad, "\\W+", "emoji 😀 test 😀😀", "5-11;15-24")
    case(bad, "a$", "2024-05-17 and 1999-12-31", "")
    split(bad, "$", "hello,world,,end", 3, "16:hello,world,,end|0:|")
    case(bad, "(?s)a.*?c", "((a)(b))", "")
    sub(bad, "日本", "The quick brown fox jumps", "${0}!", 0, "The quick brown fox jumps")
    split(bad, "(?m)^a", "\n\n", 2, "2:\n\n|")
    split(bad, "..", "aaa", 0, "0:|1:a|")
    split(bad, "(?u)[\\w]+", "a,b;c d", 0, "0:|1:,|1:;|1: |0:|")
    split(bad, "\\$\\{(\\w+)\\}", "word1 word2  word3", 0, "18:word1 word2  word3|")
    split(bad, "(?u)\\W+", "aXbXc", 2, "5:aXbXc|")
    case0(bad, "(a*)*b", "foo.bar@example.com, baz@qux.org", "4-5;21-22")
    case(bad, "ss", "aaa", "")
    case(bad, "a.*c", "abc", "0-3")
    case(bad, "\\w+@\\w+\\.\\w+", "The quick brown fox jumps", "")
    case(bad, "(?m)a\\z", "x=1, y=22; z=333", "")
    split(bad, "(?:ab)*", "abc", 0, "0:|1:c|0:|")
    sub(bad, "(foo|bar)+", "word1 word2  word3", "$$", 0, "word1 word2  word3")
    case(bad, "..", "aXbxAB", "0-2;2-4;4-6")
    split(bad, ".+", "", 3, "0:|")
    split(bad, "(?m)$", "xyzzy", 3, "5:xyzzy|0:|")
    case(bad, "(?i)[a-c]+", "mixed 日本 and abc 123", "13-14;17-20")
    case(bad, "(a)|(b)", "0123456789", "")
    split(bad, "\\$\\{(\\w+)\\}", "foo.bar@example.com, baz@qux.org", 0, "32:foo.bar@example.com, baz@qux.org|")
    sub(bad, "(?x)\\ a", "\n\n", "a${b", 0, "\n\n")
    case(bad, "foobar|foo", "_under_score9", "")
    case(bad, "(\\d+)-(\\d+)", "((a)(b))", "")
    sub(bad, "[^abc]", "0123456789", "é$0😀", 0, "é0😀é1😀é2😀é3😀é4😀é5😀é6😀é7😀é8😀é9😀")
    case(bad, "(?m)\\Aa", "abababababababababababab", "0-1")
    sub(bad, "ss", "<a><b></b></a>", "$0$0", 0, "<a><b></b></a>")
    case(bad, "ab|cd|ef", "Привет Мир", "")
    sub(bad, "\\B", "αβγ ΑΒΓ", "$1-$2", 1, "-αβγ ΑΒΓ")
    case(bad, "a.c", "aaa", "")
    sub(bad, "a|ab|abc", "ab\r\ncd\r\n", "${}", 2, "${}b\r\ncd\r\n")
    case(bad, "a{0,}", "\n\n", "0-0;1-1;2-2")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "emoji 😀 test 😀😀", "")
    split(bad, "[[:space:]]+", "  padded  ", 2, "0:|8:padded  |")
    case(bad, "(a)?(b)?(c)?", "_under_score9", "0-0,_,_,_;1-1,_,_,_;2-2,_,_,_;3-3,_,_,_;4-4,_,_,_;5-5,_,_,_;6-6,_,_,_;7-7,_,_,_;8-9,_,_,8-9;10-10,_,_,_;11-11,_,_,_;12-12,_,_,_;13-13,_,_,_")
    case(bad, "a.*?c", "a-b_c.d", "0-5")
    case(bad, "(?:a+)+b", "  padded  ", "")
    case(bad, "(a+?)(a*)", "Mississippi", "")
    case(bad, "bar", "abcabc", "")
    split(bad, "(a|b|ab)*c", "hello,world,,end", 2, "16:hello,world,,end|")
    case(bad, "a.*c", "hello,world,,end", "")
    split(bad, "[😀]+", "line1\nline2\r\nline3\n", 0, "19:line1\nline2\r\nline3\n|")
    case(bad, "()", "abababababababababababab", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16;17-17,17-17;18-18,18-18;19-19,19-19;20-20,20-20;21-21,21-21;22-22,22-22;23-23,23-23;24-24,24-24")
}

fn groupe_10(bad: &mut i64) {
    case(bad, "[é-ü]+", "line1\nline2\r\nline3\n", "")
    case(bad, "a.*c", "abab", "")
    case(bad, "\\w{2,}?", "abc", "0-2")
    case(bad, "(?i)[a-c]+", "foo bar baz", "4-6;8-10")
    case(bad, "(\\w+\\s?)*$", "", "0-0,_")
    case(bad, "(?x) a | b ", "line1\nline2\r\nline3\n", "")
    case(bad, "(.*a){5}", "", "")
    sub(bad, "(?:ab)*", "abc", "${0}!", 1, "ab!c")
    case(bad, "[^日本語]+", "abc", "0-3")
    split(bad, "日本", "aXbxAB", 0, "6:aXbxAB|")
    case(bad, "(ab)*", "aaa", "0-0,_;1-1,_;2-2,_;3-3,_")
    sub(bad, "(?:a?){3}", "a,b;c d", "$", 0, "$,$b$;$c$ $d$")
    case(bad, "a*?", "emoji 😀 test 😀😀", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;10-10;11-11;12-12;13-13;14-14;15-15;16-16;20-20;24-24")
    split(bad, "x", "aaa", 0, "3:aaa|")
    sub(bad, "(?u)\\W+", "Привет Мир", "$1-$2", 2, "Привет-Мир")
    split(bad, "$", "\n", 2, "1:\n|0:|")
    case(bad, "😀", "x=1, y=22; z=333", "")
    split(bad, "((a+)+)+x", "  padded  ", 0, "10:  padded  |")
    split(bad, "\\w+\\s*=\\s*\\w+", "", 0, "0:|")
    sub(bad, "\\x41", "abc", "$0$0", 1, "abc")
    sub(bad, "(?i)(?-i)a", "0123456789", "[$k=$v]", 0, "0123456789")
    sub(bad, "(ab)*?c", "foo.bar@example.com, baz@qux.org", "<$0>", 0, "foo.bar@example.<c>om, baz@qux.org")
    case(bad, "^", "abababababababababababab", "0-0")
    sub(bad, "(?s)/\\*.*?\\*/", "\n\n", "$m/$d/$y", 0, "\n\n")
    case(bad, "(?u)\\s+", "Привет Мир", "12-13")
    case(bad, "|a", "emoji 😀 test 😀😀", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;10-10;11-11;12-12;13-13;14-14;15-15;16-16;20-20;24-24")
    split(bad, "(?x) a | b ", "foo.bar@example.com, baz@qux.org", 0, "4:foo.|0:|4:r@ex|10:mple.com, |0:|9:z@qux.org|")
    case(bad, "\\Aa", "aXbxAB", "0-1")
    split(bad, ".", "The quick brown fox jumps", 2, "0:|24:he quick brown fox jumps|")
    sub(bad, "(?i)[a-c]+", "aXbxAB", "a${b", 2, "a${bXa${bxAB")
    sub(bad, "\\Aa", "abc", "$9", 1, "bc")
    split(bad, "(a)|b", "mixed 日本 and abc 123", 0, "13:mixed 日本 |3:nd |0:|5:c 123|")
    sub(bad, "(?u)\\b\\w+\\b", "line1\nline2\r\nline3\n", "$0$0", 1, "line1line1\nline2\r\nline3\n")
    case(bad, "\\b(\\w+)\\s+x\\b", "foo bar baz", "")
    sub(bad, "a{2}", "banana", "${0}!", 1, "banana")
    sub(bad, "(a(b)?)+", "aaa", "$1a", 0, "")
    sub(bad, ".{0,3}x", "日本語のテキスト", "$9", 0, "日本語のテキスト")
    case(bad, "(a|b)+?", "2024-05-17 and 1999-12-31", "11-12,11-12")
    case(bad, "$", "_under_score9", "13-13")
    sub(bad, "(a|aa)+b", "abc", "$$", 0, "$c")
    split(bad, "[^\\s]+", "line1\nline2\r\nline3\n", 0, "0:|1:\n|2:\r\n|1:\n|")
    case(bad, "(foo|bar)+", "\n", "")
    case(bad, "[😀]+", "aaa", "")
    case(bad, "|", "hello,world,,end", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16")
    case(bad, "(?i:a)(?-i:b)", "aaa", "")
    case(bad, "(?is)A.C", "line1\nline2\r\nline3\n", "")
    case(bad, "(?i)(?-i)a", "abc", "0-1")
    sub(bad, "(?u)\\w", "line1\nline2\r\nline3\n", "$1-$2", 0, "-----\n-----\r\n-----\n")
    sub(bad, "[😀]+", "abc", "${}", 0, "abc")
    sub(bad, "^(a+)+$", "mixed 日本 and abc 123", "a${b", 2, "mixed 日本 and abc 123")
    case(bad, "a", "", "")
    sub(bad, "a+", "  padded  ", "$1a", 0, "  pdded  ")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "aaa", "")
    case(bad, "a\\z", "_under_score9", "")
    case(bad, "(ab){0,2}c", "abab", "")
    sub(bad, "\\A", "αβγ ΑΒΓ", "é$0😀", 2, "é😀αβγ ΑΒΓ")
    case(bad, "\\w+", "aaaaaaaaaaaab", "0-13")
    split(bad, "[\\x41-\\x43]", "abababababababababababab", 0, "24:abababababababababababab|")
    case(bad, "[[:space:]]+", "aaa", "")
    sub(bad, "(a|b)(c|d)?e?", "a", "$0$0", 2, "aa")
}

fn groupe_11(bad: &mut i64) {
    sub(bad, "(?s)a.*?c", "0123456789", "$0$0", 2, "0123456789")
    case(bad, "(?x) a  # commentaire\n b", "tab\tsep\tvalues", "1-3")
    case0(bad, "(a*)*c", "_under_score9", "8-9")
    case(bad, "(?i)[é]+", "<a><b></b></a>", "")
    case(bad, "^abc$", "line1\nline2\r\nline3\n", "")
    case(bad, "(?u)\\w+", "aXbXc", "0-5")
    case(bad, "(?m)^$", "_under_score9", "")
    case(bad, "(a)(b)?(c)?", "\n\n", "")
    case(bad, "(?m)^$", "xyzzy", "")
    case(bad, "\\x41", "αβγ ΑΒΓ", "")
    split(bad, "(?u)\\w+", "The quick brown fox jumps", 3, "0:|1: |16: brown fox jumps|")
    case(bad, "a{0,1}", "abc", "0-1;2-2;3-3")
    case(bad, "(\\d+)-(\\d+)", "mixed 日本 and abc 123", "")
    sub(bad, "|a", "xyzzy", "$1-$2", 2, "-x-yzzy")
    sub(bad, "a{2,}?", "abc", "a${b", 2, "abc")
    case(bad, "a(?i:b)c", "日本語のテキスト", "")
    case(bad, "(|a)", "_under_score9", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13")
    split(bad, "(?m:^)a", "ab\r\ncd\r\n", 3, "0:|7:b\r\ncd\r\n|")
    case(bad, "..", "hello,world,,end", "0-2;2-4;4-6;6-8;8-10;10-12;12-14;14-16")
    case(bad, "(ab){0,2}c", "<a><b></b></a>", "")
    split(bad, "(?x) a  # commentaire\n b", "ab\r\ncd\r\n", 3, "0:|6:\r\ncd\r\n|")
    case(bad, "(x+x+)+y", "a-b_c.d", "")
    split(bad, "(?ms)^.*$", "aXbXc", 3, "0:|0:|")
    split(bad, "[日本語]+", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    case(bad, "[\\]]", "\n", "")
    case(bad, "(?:a|b)*?c", "_under_score9", "8-9")
    case(bad, "(a)(b)?(c)?", "a", "0-1,0-1,_,_")
    split(bad, "(?is)A.C", "a-b_c.d", 2, "7:a-b_c.d|")
    sub(bad, "\\bab", "x=1, y=22; z=333", "$", 0, "x=1, y=22; z=333")
    sub(bad, "a.c", "été café", "$$", 0, "été café")
    case(bad, "\\bab", "a-b_c.d", "")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abcabc", "")
    case(bad, "foo", "abc", "")
    case(bad, "(?x)\\ a", "a", "")
    split(bad, "[日本語]+", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
    case(bad, "日本", "aXbXc", "")
    case(bad, "a.c", "emoji 😀 test 😀😀", "")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "a1b22c333", "")
    case(bad, "[[:alnum:]_]+", "foo.bar@example.com, baz@qux.org", "0-3;4-7;8-15;16-19;21-24;25-28;29-32")
    case(bad, "(?s).", "xyzzy", "0-1;1-2;2-3;3-4;4-5")
    case(bad, "^$", "a-b_c.d", "")
    case(bad, "\\w+", "aaa", "0-3")
    case(bad, "(foo|bar)+", "abc", "")
    sub(bad, "a.*c", "ab\r\ncd\r\n", "$", 0, "ab\r\ncd\r\n")
    case(bad, "foo|foobar", "abc", "")
    sub(bad, "\\bab", "foo bar baz", "$", 1, "foo bar baz")
    split(bad, "x", "The quick brown fox jumps", 0, "18:The quick brown fo|6: jumps|")
    sub(bad, "(?i:ab)c", "((a)(b))", "x$y", 0, "((a)(b))")
    case(bad, "[[:digit:]]+", "a", "")
    case(bad, "a{2,}?", "été café", "")
    case(bad, "(a?){3}", "aaa", "0-3,2-3")
    split(bad, "(a)|(b)", "\n\n", 0, "2:\n\n|")
    sub(bad, "\\b(\\w+)\\s+x\\b", "banana", "<$0>", 2, "banana")
    sub(bad, "(?i)[а-я]+", "日本語のテキスト", "${0}!", 2, "日本語のテキスト")
    case(bad, "((a)|(b))+", "\n", "")
    case(bad, "|", "xyzzy", "0-0;1-1;2-2;3-3;4-4;5-5")
    sub(bad, "(?i:ab)c", "aXbxAB", "<$0>", 0, "aXbxAB")
    split(bad, "\\w{2,}?", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "été café", "0-11,0-5,6-11")
    case(bad, "(?s)a.*?c", "<a><b></b></a>", "")
}

fn groupe_12(bad: &mut i64) {
    case(bad, ".*?", "ab\r\ncd\r\n", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    split(bad, "(?-i)a", "banana", 0, "1:b|1:n|1:n|0:|")
    case(bad, "(ab)+", "emoji 😀 test 😀😀", "")
    case(bad, "$", "Привет Мир", "19-19")
    split(bad, "(ab)*", "0123456789", 0, "0:|1:0|1:1|1:2|1:3|1:4|1:5|1:6|1:7|1:8|1:9|0:|")
    sub(bad, "\\w{2,}?", "a", "a${b", 0, "a")
    sub(bad, "(?x)\\ a", "αβγ ΑΒΓ", "${1}x", 0, "αβγ ΑΒΓ")
    split(bad, "[\\s,;]+", "The quick brown fox jumps", 0, "3:The|5:quick|5:brown|3:fox|5:jumps|")
    case(bad, "((a)|(b))+", "aXbxAB", "0-1,0-1,0-1,_;2-3,2-3,_,2-3")
    case(bad, ".", "_under_score9", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13")
    split(bad, "a+?", "\n", 0, "1:\n|")
    case(bad, "[[:digit:]]+", "2024-05-17 and 1999-12-31", "0-4;5-7;8-10;15-19;20-22;23-25")
    case(bad, "abc", "aaa", "")
    case(bad, "[\\w.]+", "aXbXc", "0-5")
    sub(bad, "(?m)^.*$", "abc", "${0}!", 0, "abc!")
    case(bad, "a*b*c*", "aXbXc", "0-1;2-3;4-5")
    case(bad, "(?m)\\Aa", "a", "0-1")
    sub(bad, "(a+?)(a*)", "emoji 😀 test 😀😀", "$0$0", 0, "emoji 😀 test 😀😀")
    split(bad, "\\w{3}", "aaa", 2, "0:|0:|")
    case(bad, "(?ms)^.*$", "été café", "0-11")
    case(bad, "(?:\\w+\\s){2}", "αβγ ΑΒΓ", "")
    case(bad, "a", "<a><b></b></a>", "1-2;12-13")
    sub(bad, "(?i)x+", "emoji 😀 test 😀😀", "é$0😀", 2, "emoji 😀 test 😀😀")
    case(bad, "<(\\w+)>", "tab\tsep\tvalues", "")
    case(bad, "(?x) a | b ", "foo.bar@example.com, baz@qux.org", "4-5;5-6;10-11;21-22;22-23")
    case(bad, "(a*)(b*)", "aaaaaaaaaaaab", "0-13,0-12,12-13")
    sub(bad, "\\u00e9", "x=1, y=22; z=333", "${0}!", 0, "x=1, y=22; z=333")
    split(bad, "[\\w.]+@[\\w.]+", "abc", 0, "3:abc|")
    split(bad, "[^[:alpha:]]+", "aaa", 0, "3:aaa|")
    sub(bad, "^", "aXbxAB", "$m/$d/$y", 1, "//aXbxAB")
    case(bad, "(.*?)(\\d+)", "a-b_c.d", "")
    split(bad, "a|", "aaa", 0, "0:|0:|0:|0:|")
    case(bad, "^.*$", "abab", "0-4")
    sub(bad, "(foo|bar)+", "abc", "é$0😀", 1, "abc")
    sub(bad, "\\b\\w+\\b", "\n\n", "${0}!", 2, "\n\n")
    split(bad, "[A-Z]{2,}", "a,b;c d", 0, "7:a,b;c d|")
    case(bad, "(a)(?:b)(c)", "a,b;c d", "")
    sub(bad, "[\\x{1F600}-\\x{1F64F}]", "_under_score9", "a${b", 1, "_under_score9")
    case(bad, "\\.", "aXbxAB", "")
    case(bad, "(?:a?){5}a{5}", "aaaaaaaaaaaab", "0-10")
    split(bad, "[\\x{1F600}-\\x{1F64F}]", "aaa", 0, "3:aaa|")
    split(bad, "\\w{2,}?", "a", 2, "1:a|")
    case(bad, "(?i)straße", "abc", "")
    case(bad, "\\s+", "a\nb\n", "1-2;3-4")
    case0(bad, "(a*)*c", "abababababababababababab", "")
    case(bad, "(a)(?:b)(c)", "<a><b></b></a>", "")
    split(bad, "(a)(b)?(c)?", "0123456789", 2, "10:0123456789|")
    split(bad, "\"[^\"]*\"", "line1\nline2\r\nline3\n", 0, "19:line1\nline2\r\nline3\n|")
    sub(bad, "a{2}", "aaa", "<$0>", 0, "<aa>a")
    case(bad, "(?:ab)*", "a\nb\n", "0-0;1-1;2-2;3-3;4-4")
    case(bad, "(((a)))", "aaa", "0-1,0-1,0-1,0-1;1-2,1-2,1-2,1-2;2-3,2-3,2-3,2-3")
    sub(bad, "(?u)\\b\\w+\\b", "aaa", "<$0>", 0, "<aaa>")
    case0(bad, "(a*)*c", "Привет Мир", "")
    sub(bad, "(a|b)+?", "été café", "$1-$2", 0, "été ca-fé")
    case0(bad, "(a*?)*?b", "xyzzy", "")
    case(bad, "(?i)[é]+", "abc", "")
    split(bad, "a{2,}?", "_under_score9", 0, "13:_under_score9|")
    case(bad, "(.*?)(\\d+)", "", "")
    case(bad, "\\bab", "_under_score9", "")
    case(bad, "(\\w+) (\\w+)", "a,b;c d", "4-7,4-5,6-7")
}

fn groupe_13(bad: &mut i64) {
    split(bad, "[a-]", "_under_score9", 2, "13:_under_score9|")
    split(bad, "[é-ü]+", "aaaaaaaaaaaab", 0, "13:aaaaaaaaaaaab|")
    case(bad, "(?s).{2}", "aaa", "0-2")
    case(bad, "日本", "The quick brown fox jumps", "")
    sub(bad, "(?s).", "tab\tsep\tvalues", "[$1]", 1, "[]ab\tsep\tvalues")
    sub(bad, "(?i)(a)(b)", "abc", "${}", 0, "${}c")
    case(bad, "(?i)\\w+", "abc", "0-3")
    case(bad, "(?u)[^\\w]+", "Привет Мир", "12-13")
    case(bad, "$", "\n\n", "2-2")
    case(bad, "a{2,}", "aaa", "0-3")
    sub(bad, "a.*?c", "foo.bar@example.com, baz@qux.org", "$1a", 2, "foo.bom, baz@qux.org")
    case(bad, "[-a]", "abc", "0-1")
    case(bad, "^a", "αβγ ΑΒΓ", "")
    sub(bad, "(|a)", "foo bar baz", "${}", 2, "${}f${}oo bar baz")
    split(bad, "(a*)(a+)", "a", 2, "0:|0:|")
    case(bad, "(a+|b+)*c", "", "")
    case(bad, "\\Aabc\\z", "aaa", "")
    split(bad, "\\(a\\)", "été café", 2, "11:été café|")
    case(bad, "a*", "mixed 日本 and abc 123", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;9-9;12-12;13-14;15-15;16-16;17-18;19-19;20-20;21-21;22-22;23-23;24-24")
    case(bad, "(a+)*$", "2024-05-17 and 1999-12-31", "25-25,_")
    case(bad, "(?x) a b c ", "aXbxAB", "")
    sub(bad, "x", "line1\nline2\r\nline3\n", "a${b", 2, "line1\nline2\r\nline3\n")
    case(bad, "(a|b)(c|d)?e?", "\n", "")
    case(bad, "(ab)*?c", "The quick brown fox jumps", "7-8,_")
    sub(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "aaa", "$1a", 1, "aaa")
    case(bad, "(ab){1,2}", "abababababababababababab", "0-4,2-4;4-8,6-8;8-12,10-12;12-16,14-16;16-20,18-20;20-24,22-24")
    sub(bad, "((a+)+)+x", "Привет Мир", "x$y", 0, "Привет Мир")
    sub(bad, "\\w+", "foo.bar@example.com, baz@qux.org", "${0}!", 2, "foo!.bar!@example.com, baz@qux.org")
    case(bad, "(foo|bar)+", "xyzzy", "")
    case(bad, "(?i)é", "2024-05-17 and 1999-12-31", "")
    sub(bad, "(\\w)(\\w)?", "abc", "$", 1, "$c")
    case(bad, "(?i)\\w+", "emoji 😀 test 😀😀", "0-5;11-15")
    sub(bad, "(?:(a)|(b))+", "aaa", "$m/$d/$y", 1, "//")
    case(bad, "(?:ab)*", "abc", "0-2;3-3")
    sub(bad, "\\W+", "été café", "$m/$d/$y", 0, "//t//caf//")
    sub(bad, "(\\w+) (\\w+)", "a,b;c d", "$", 2, "a,b;$")
    case(bad, "(.)(.)(.)", "aXbXc", "0-3,0-1,1-2,2-3")
    case(bad, "[^a-c]+", "2024-05-17 and 1999-12-31", "0-11;12-25")
    case(bad, "(?is)A.C", "((a)(b))", "")
    sub(bad, "(?i:ab)c", "a,b;c d", "$9", 2, "a,b;c d")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "ab\r\ncd\r\n", "0-8,0-8")
    split(bad, "(ab)+", "日本語のテキスト", 2, "24:日本語のテキスト|")
    split(bad, "(a|a)*b", "a,b;c d", 0, "2:a,|4:;c d|")
    sub(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abc", "$1a", 1, "abc")
    case(bad, "(?i)abc", "hello,world,,end", "")
    case(bad, "(?s)a.c", "", "")
    case(bad, "a(?i:b)c", "abababababababababababab", "")
    case(bad, "(a|)", "<a><b></b></a>", "0-0,0-0;1-2,1-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-13,12-13;14-14,14-14")
    sub(bad, "(.*a){5}", "ab\r\ncd\r\n", "${n}${m}", 0, "ab\r\ncd\r\n")
    sub(bad, "日本", "tab\tsep\tvalues", "[$k=$v]", 0, "tab\tsep\tvalues")
    case(bad, "|a", "mixed 日本 and abc 123", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;9-9;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24")
    split(bad, "(?u)\\d+", "Mississippi", 2, "11:Mississippi|")
    sub(bad, "(a)|(b)", "\n\n", "x$y", 0, "\n\n")
    case(bad, "\\w{3}", "foo.bar@example.com, baz@qux.org", "0-3;4-7;8-11;11-14;16-19;21-24;25-28;29-32")
    case(bad, "(a+)+b", "a1b22c333", "")
    sub(bad, "(.)(.)(.)", "aaa", "é$0😀", 0, "éaaa😀")
    split(bad, "a.c", "tab\tsep\tvalues", 0, "14:tab\tsep\tvalues|")
    sub(bad, "()", "abababababababababababab", "$0$0", 2, "abababababababababababab")
    split(bad, ".{3}", "été café", 2, "0:|6: café|")
    case(bad, "\\d+", "aXbxAB", "")
}

fn groupe_14(bad: &mut i64) {
    sub(bad, "(ab){0,2}c", "Привет Мир", "$9", 0, "Привет Мир")
    split(bad, "\\w+", "abc", 0, "0:|0:|")
    case(bad, "<(\\w+)>", "a\nb\n", "")
    split(bad, "(\\d+)(?:px|em|%)", "xyzzy", 0, "5:xyzzy|")
    case(bad, "\\t", "x=1, y=22; z=333", "")
    case(bad, ".{0,3}x", "abab", "")
    split(bad, ".", "abc", 2, "0:|2:bc|")
    case(bad, ".+", "mixed 日本 and abc 123", "0-24")
    split(bad, "bar", "aXbXc", 3, "5:aXbXc|")
    case(bad, "(a)(b)?(c)?", "abc", "0-3,0-1,1-2,2-3")
    sub(bad, "[A-Z]{2,}", "\n\n", "é$0😀", 2, "\n\n")
    case(bad, "()", "a\nb\n", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4")
    sub(bad, "[^\\n]+", "The quick brown fox jumps", "${n}${m}", 0, "")
    case(bad, "(?u)\\B", "abababababababababababab", "1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23")
    split(bad, "a$", "foo bar baz", 0, "11:foo bar baz|")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "x=1, y=22; z=333", "0-3,0-1,2-3;5-9,5-6,7-9;11-16,11-12,13-16")
    sub(bad, "(\\w+\\s?)*$", "tab\tsep\tvalues", "[$k=$v]", 1, "[=]")
    sub(bad, "(?u)\\s+", "a\nb\n", "$9", 0, "ab")
    case(bad, "(a*)(b*)", "((a)(b))", "0-0,0-0,0-0;1-1,1-1,1-1;2-3,2-3,3-3;4-4,4-4,4-4;5-6,5-5,5-6;7-7,7-7,7-7;8-8,8-8,8-8")
    case(bad, "\\bfoo\\b", "a1b22c333", "")
    case(bad, "a{2,3}", "aaa", "0-3")
    case(bad, "[[:alpha:]]+", "a,b;c d", "0-1;2-3;4-5;6-7")
    split(bad, "\\d", "aXbXc", 2, "5:aXbXc|")
    case(bad, "[\\d]+", "a", "")
    case(bad, "a?", "foo.bar@example.com, baz@qux.org", "0-0;1-1;2-2;3-3;4-4;5-6;7-7;8-8;9-9;10-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-23;24-24;25-25;26-26;27-27;28-28;29-29;30-30;31-31;32-32")
    sub(bad, "<(\\w+)>", "tab\tsep\tvalues", "$", 0, "tab\tsep\tvalues")
    case(bad, "(a|aa)+b", "hello,world,,end", "")
    case(bad, "a{1,2}?", "<a><b></b></a>", "1-2;12-13")
    case(bad, "\\w{3}", "aXbXc", "0-3")
    case(bad, "[\\\\]", "abcabc", "")
    case(bad, "^$", "\n", "")
    split(bad, "\\b", "<a><b></b></a>", 2, "1:<|13:a><b></b></a>|")
    case(bad, "[😀]+", "banana", "")
    case(bad, "(ab){0,2}c", "Привет Мир", "")
    case(bad, "ab\\b", "a-b_c.d", "")
    case(bad, "x*", "aaa", "0-0;1-1;2-2;3-3")
    split(bad, "\\b\\d+\\b", "abc", 0, "3:abc|")
    sub(bad, "a\\+b", "", "[$1]", 0, "")
    case(bad, "(((a)))", "abc", "0-1,0-1,0-1,0-1")
    sub(bad, "(\\w)(\\w)?", "été café", "${1}x", 1, "étxé café")
    case(bad, "((a)b)", "aaa", "")
    case(bad, "\\w+\\s*=\\s*\\w+", "((a)(b))", "")
    sub(bad, "$", "\n", "a${b", 1, "\na${b")
    case(bad, "(?s).*", "ab\r\ncd\r\n", "0-8")
    case(bad, "[A-Z]{2,}", "abc", "")
    case(bad, "(a+)+b", "abc", "0-2,0-1")
    case0(bad, "(a*)+", "été café", "0-0;2-2;3-3;5-5;6-6;7-8;9-9;11-11")
    split(bad, "(a)(b)?(c)?", "foo.bar@example.com, baz@qux.org", 0, "5:foo.b|4:r@ex|11:mple.com, b|9:z@qux.org|")
    case(bad, "(a|aa)+b", "2024-05-17 and 1999-12-31", "")
    split(bad, "[^a-c]+", "2024-05-17 and 1999-12-31", 3, "0:|1:a|0:|")
    case(bad, "(ab)?", "word1 word2  word3", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;10-10,_;11-11,_;12-12,_;13-13,_;14-14,_;15-15,_;16-16,_;17-17,_;18-18,_")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "\n\n", "")
    case(bad, "ab", "  padded  ", "")
    case(bad, "bar", "0123456789", "")
    case(bad, "((a+)+)+x", "abc", "")
    case(bad, "(a|aa)+b", "mixed 日本 and abc 123", "17-19,17-18")
    sub(bad, "(?s)/\\*.*?\\*/", "<a><b></b></a>", "$m/$d/$y", 1, "<a><b></b></a>")
    sub(bad, "\\w+", "tab\tsep\tvalues", "$9", 0, "\t\t")
    split(bad, "(a(b)?)+", "abcabc", 2, "0:|4:cabc|")
    sub(bad, "a{2}", "  padded  ", "$9", 0, "  padded  ")
}

fn groupe_15(bad: &mut i64) {
    sub(bad, "[a-]", "0123456789", "x$y", 2, "0123456789")
    split(bad, "\\A", "line1\nline2\r\nline3\n", 2, "0:|19:line1\nline2\r\nline3\n|")
    case(bad, "\\.", "aXbXc", "")
    sub(bad, "a{0,1}", "a-b_c.d", "[$1]", 0, "[]-[]b[]_[]c[].[]d[]")
    case(bad, "(a)(b)?(c)?", "foo.bar@example.com, baz@qux.org", "5-6,5-6,_,_;10-11,10-11,_,_;22-23,22-23,_,_")
    case(bad, "(?u)\\s+", "emoji 😀 test 😀😀", "5-6;10-11;15-16")
    case(bad, "[[:digit:]]+", "\n\n", "")
    case(bad, "abc", "0123456789", "")
    case(bad, "$", "abc", "3-3")
    split(bad, "(\\w)(\\w)?", "0123456789", 2, "0:|8:23456789|")
    case(bad, "(?m)$", "Привет Мир", "19-19")
    case(bad, "(a|b)*c", "  padded  ", "")
    case(bad, "[[:punct:]]", "word1 word2  word3", "")
    split(bad, "(a|(b))*", "a,b;c d", 0, "0:|1:,|1:;|1:c|1: |1:d|0:|")
    case(bad, "(?u)\\W+", "abc", "")
    case(bad, "(.*)(\\d+)", "banana", "")
    case(bad, "[A-Z][a-z]*", "aaa", "")
    sub(bad, "\\*", "aaa", "${1}x", 0, "aaa")
    split(bad, "\\S+", "emoji 😀 test 😀😀", 0, "0:|1: |1: |1: |0:|")
    case(bad, "a*", "aaaaaaaaaaaab", "0-12;13-13")
    split(bad, "\\b(\\w+)\\s+x\\b", "banana", 0, "6:banana|")
    case(bad, "(?m)a\\z", "word1 word2  word3", "")
    case(bad, "(?s)a.*?c", "word1 word2  word3", "")
    split(bad, "a", "abc", 0, "0:|2:bc|")
    sub(bad, "(a|b)+?", "aXbXc", "${1}x", 0, "axXbxXc")
    case(bad, "(?x) a | b ", "hello,world,,end", "")
    case(bad, "(?m:^)a", "The quick brown fox jumps", "")
    case(bad, "[ab]{2,4}", "aaa", "0-3")
    case(bad, "[^]a]", "foo.bar@example.com, baz@qux.org", "0-1;1-2;2-3;3-4;4-5;6-7;7-8;8-9;9-10;11-12;12-13;13-14;14-15;15-16;16-17;17-18;18-19;19-20;20-21;21-22;23-24;24-25;25-26;26-27;27-28;28-29;29-30;30-31;31-32")
    case(bad, "(?s).", "tab\tsep\tvalues", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13;13-14")
    case(bad, "(?P<n>a)|(?P<m>b)", "abc", "0-1,0-1,_;1-2,_,1-2")
    case(bad, "ab|cd|ef", "hello,world,,end", "")
    sub(bad, "^.*$", "x=1, y=22; z=333", "${n}${m}", 0, "")
    sub(bad, "\\Aa", "abab", "$1a", 0, "bab")
    case(bad, "(ab){0,2}c", "tab\tsep\tvalues", "")
    case(bad, "(a*)(b*)", "tab\tsep\tvalues", "0-0,0-0,0-0;1-3,1-2,2-3;4-4,4-4,4-4;5-5,5-5,5-5;6-6,6-6,6-6;7-7,7-7,7-7;8-8,8-8,8-8;9-10,9-10,10-10;11-11,11-11,11-11;12-12,12-12,12-12;13-13,13-13,13-13;14-14,14-14,14-14")
    case(bad, "[A-Z]{2,}", "a1b22c333", "")
    case(bad, "😀", "aXbxAB", "")
    sub(bad, "[+-]?\\d+(?:\\.\\d+)?", "日本語のテキスト", "${n}${m}", 0, "日本語のテキスト")
    sub(bad, "[日本語]+", "\n\n", "<$0>", 0, "\n\n")
    split(bad, "(a|b)(c|d)?e?", "aaa", 0, "0:|0:|0:|0:|")
    case(bad, "(?u)[\\w]+", "hello,world,,end", "0-5;6-11;13-16")
    case(bad, "\\W+", "abcabc", "")
    case(bad, "a{2}", "  padded  ", "")
    split(bad, "(<\\w+>)(.*?)(</\\w+>)", "aaa", 3, "3:aaa|")
    case(bad, "(x+x+)+y", "aaa", "")
    split(bad, "(?m)^$", "_under_score9", 0, "13:_under_score9|")
    sub(bad, "(?u)[\\w]+", "mixed 日本 and abc 123", "$$", 1, "$ 日本 and abc 123")
    split(bad, "\\B", "Mississippi", 0, "1:M|1:i|1:s|1:s|1:i|1:s|1:s|1:i|1:p|1:p|1:i|")
    split(bad, "(?u)\\s+", "a", 2, "1:a|")
    case(bad, "[[:alpha:]]+", "a", "0-1")
    split(bad, "(a*)(b*)", "<a><b></b></a>", 0, "0:|1:<|1:>|1:<|1:>|1:<|1:/|1:>|1:<|1:/|1:>|0:|")
    case(bad, "(?-i)a", "\n", "")
    sub(bad, "(a)(?:b)(c)", "abab", "${n}${m}", 1, "abab")
    case(bad, "(a?){6}a{6}", "xyzzy", "")
    case(bad, "((a)|(b))+", "  padded  ", "3-4,3-4,3-4,_")
    case(bad, "[a-c]+", "mixed 日本 and abc 123", "13-14;17-20")
    case(bad, "(?i)(?-i)a", "word1 word2  word3", "")
    split(bad, "(.*)(\\d+)", "ab\r\ncd\r\n", 0, "8:ab\r\ncd\r\n|")
    case(bad, "a*b*c*", "aaa", "0-3")
}

fn groupe_16(bad: &mut i64) {
    case(bad, "[^\\s]+", "aXbxAB", "0-6")
    case(bad, "[^\\n]+", "abababababababababababab", "0-24")
    split(bad, "(a+)+b", "  padded  ", 0, "10:  padded  |")
    sub(bad, "(?i)[^a]", "été café", "$", 0, "$$$$$a$$")
    case(bad, "(ab)+", "a", "")
    sub(bad, "(\\d+)-(\\d+)", "((a)(b))", "${}", 1, "((a)(b))")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "aaaaaaaaaaaab", "")
    split(bad, "(?m)a$", "0123456789", 0, "10:0123456789|")
    split(bad, "[^a]", "a,b;c d", 2, "1:a|5:b;c d|")
    split(bad, "[\\s,;]+", "aaaaaaaaaaaab", 0, "13:aaaaaaaaaaaab|")
    split(bad, "(?u)\\w", "aXbxAB", 2, "0:|5:XbxAB|")
    case(bad, "\\Aabc\\z", "abab", "")
    case(bad, "(?is)A.C", "word1 word2  word3", "")
    sub(bad, "[[:upper:]][[:lower:]]*", "banana", "$", 1, "banana")
    case(bad, "(?u)\\w", "line1\nline2\r\nline3\n", "0-1;1-2;2-3;3-4;4-5;6-7;7-8;8-9;9-10;10-11;13-14;14-15;15-16;16-17;17-18")
    case(bad, "é", "a1b22c333", "")
    case(bad, "a+?", "日本語のテキスト", "")
    sub(bad, "(a(b)?)+", "abcabc", "$0$0", 0, "ababcababc")
    split(bad, "(x+x+)+y", "foo.bar@example.com, baz@qux.org", 3, "32:foo.bar@example.com, baz@qux.org|")
    case(bad, "(?i)ж+", "abc", "")
    case(bad, "(a|b)+?", "abc", "0-1,0-1;1-2,1-2")
    case(bad, "a{0,1}", "  padded  ", "0-0;1-1;2-2;3-4;5-5;6-6;7-7;8-8;9-9;10-10")
    sub(bad, "(?i)é", "abababababababababababab", "$$", 0, "abababababababababababab")
    split(bad, "[ab]{2,4}", "hello,world,,end", 2, "16:hello,world,,end|")
    case(bad, "(?s).", "mixed 日本 and abc 123", "0-1;1-2;2-3;3-4;4-5;5-6;6-9;9-12;12-13;13-14;14-15;15-16;16-17;17-18;18-19;19-20;20-21;21-22;22-23;23-24")
    sub(bad, "é", "aaa", "${0}!", 0, "aaa")
    split(bad, "[\\d]+", "banana", 3, "6:banana|")
    case(bad, "(?u)\\b\\w+\\b", "\n\n", "")
    split(bad, "(\\d+)-(\\d+)", "((a)(b))", 2, "8:((a)(b))|")
    split(bad, "a|b|c", "mixed 日本 and abc 123", 2, "13:mixed 日本 |10:nd abc 123|")
    case(bad, "(a|b)+?", "été café", "7-8,7-8")
    sub(bad, "[\\s,;]+", "x=1, y=22; z=333", "$1-$2", 0, "x=1-y=22-z=333")
    sub(bad, "(?i)\\bfoo\\b", "mixed 日本 and abc 123", "a${b", 1, "mixed 日本 and abc 123")
    split(bad, "(|a)", "<a><b></b></a>", 3, "0:|1:<|13:a><b></b></a>|")
    case(bad, "a\\z", "aaaaaaaaaaaab", "")
    sub(bad, "(a*)(a+)", "abc", "[$1]", 0, "[]bc")
    case0(bad, "(a*)+", "a-b_c.d", "0-1;2-2;3-3;4-4;5-5;6-6;7-7")
    sub(bad, "[a-]", "a-b_c.d", "$m/$d/$y", 0, "////b_c.d")
    case(bad, "(?i)[а-я]+", "Mississippi", "")
    case(bad, "(?i)É", "aXbXc", "")
    sub(bad, "(?x) a | b ", "((a)(b))", "$m/$d/$y", 0, "((//)(//))")
    sub(bad, "a??", "abc", "$0$0", 2, "abc")
    split(bad, "a|", "_under_score9", 0, "0:|1:_|1:u|1:n|1:d|1:e|1:r|1:_|1:s|1:c|1:o|1:r|1:e|1:9|0:|")
    sub(bad, "\\\\", "aaa", "$1-$2", 2, "aaa")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "<a><b></b></a>", "")
    split(bad, "a|ab|abc", "Mississippi", 3, "11:Mississippi|")
    case(bad, "", "ab\r\ncd\r\n", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    case(bad, "(?i)x+", "a\nb\n", "")
    split(bad, "(a*)(b*)", "tab\tsep\tvalues", 0, "0:|1:t|1:\t|1:s|1:e|1:p|1:\t|1:v|1:l|1:u|1:e|1:s|0:|")
    case(bad, "(((a)))", "abcabc", "0-1,0-1,0-1,0-1;3-4,3-4,3-4,3-4")
    split(bad, "\\w{2,}?", "foo.bar@example.com, baz@qux.org", 3, "0:|2:o.|26:r@example.com, baz@qux.org|")
    split(bad, "\\\\", "foo.bar@example.com, baz@qux.org", 0, "32:foo.bar@example.com, baz@qux.org|")
    case(bad, "ss", "a,b;c d", "")
    case(bad, "(?i)[а-я]+", "aaa", "")
    case(bad, "(?m)^a", "  padded  ", "")
    case(bad, "[😀]+", "abc", "")
    sub(bad, "[\\d]+", "banana", "é$0😀", 0, "banana")
    sub(bad, "(?i)(a)(b)", "a-b_c.d", "[$k=$v]", 0, "a-b_c.d")
    sub(bad, "\\w{3}", "aaa", "a${b", 1, "a${b")
    split(bad, "[😀]+", "x=1, y=22; z=333", 3, "16:x=1, y=22; z=333|")
}

fn groupe_17(bad: &mut i64) {
    case(bad, ".*", "\n\n", "0-0;1-1;2-2")
    split(bad, "a|b|c", "a", 0, "0:|0:|")
    case(bad, "(?m)$", "foo.bar@example.com, baz@qux.org", "32-32")
    case(bad, "\\Aabc\\z", "\n", "")
    split(bad, "(?i)\\bfoo\\b", "mixed 日本 and abc 123", 2, "24:mixed 日本 and abc 123|")
    split(bad, "(?x)\\ a", "\n\n", 2, "2:\n\n|")
    case(bad, "(a|b|ab)*c", "_under_score9", "8-9,_")
    sub(bad, "a{1,2}?", "aXbxAB", "[$k=$v]", 0, "[=]XbxAB")
    sub(bad, "[a-z0-9_]+", "word1 word2  word3", "$", 1, "$ word2  word3")
    case(bad, "(ab)*?c", "abc", "0-3,0-2")
    case(bad, "\\w+", "((a)(b))", "2-3;5-6")
    sub(bad, "[^a]", "a1b22c333", "$9", 0, "a")
    case(bad, "\\A", "αβγ ΑΒΓ", "0-0")
    case(bad, "(?i)[а-я]+", "banana", "")
    split(bad, "\\d+", "αβγ ΑΒΓ", 2, "13:αβγ ΑΒΓ|")
    case(bad, "(a*)(b*)", "a-b_c.d", "0-1,0-1,1-1;2-3,2-2,2-3;4-4,4-4,4-4;5-5,5-5,5-5;6-6,6-6,6-6;7-7,7-7,7-7")
    case(bad, "(.*?)(\\d+)", "<a><b></b></a>", "")
    case(bad, "<(\\w+)>", "été café", "")
    case(bad, "a|ab|abc", "x=1, y=22; z=333", "")
    case(bad, "(a*)b", "aaa", "")
    sub(bad, "(?:a?){3}", "Mississippi", "$0$0", 0, "Mississippi")
    case(bad, "(a+|b+)*c", "aXbXc", "4-5,_")
    split(bad, "[[:upper:]][[:lower:]]*", "abc", 0, "3:abc|")
    case0(bad, "(a*)+", "日本語のテキスト", "0-0;3-3;6-6;9-9;12-12;15-15;18-18;21-21;24-24")
    case(bad, "[\\w.]+", "2024-05-17 and 1999-12-31", "0-4;5-7;8-10;11-14;15-19;20-22;23-25")
    sub(bad, ".+", "mixed 日本 and abc 123", "$", 0, "$")
    split(bad, "(?:a?){5}a{5}", "aXbXc", 0, "5:aXbXc|")
    sub(bad, "(\\w+\\s?)*$", "", "é$0😀", 2, "é😀")
    case(bad, ".*", "", "0-0")
    sub(bad, "(?i)é", "abc", "x$y", 0, "abc")
    split(bad, "(?u)\\B", "0123456789", 0, "1:0|1:1|1:2|1:3|1:4|1:5|1:6|1:7|1:8|1:9|")
    split(bad, "\\(a\\)", "abc", 3, "3:abc|")
    case(bad, "[^abc]", "", "")
    sub(bad, "\\A", "line1\nline2\r\nline3\n", "[$k=$v]", 1, "[=]line1\nline2\r\nline3\n")
    split(bad, "(a)|b", "word1 word2  word3", 2, "18:word1 word2  word3|")
    case(bad, "(?m)^a", "\n\n", "")
    split(bad, "foobar|foo", "foo.bar@example.com, baz@qux.org", 3, "0:|29:.bar@example.com, baz@qux.org|")
    sub(bad, "(?i)ж+", "banana", "é$0😀", 2, "banana")
    split(bad, "[]a]", "2024-05-17 and 1999-12-31", 0, "11:2024-05-17 |13:nd 1999-12-31|")
    case(bad, "(?s)a.*?c", "hello,world,,end", "")
    sub(bad, "a{2,3}", "The quick brown fox jumps", "a${b", 2, "The quick brown fox jumps")
    case(bad, "[[:upper:]][[:lower:]]*", "<a><b></b></a>", "")
    sub(bad, "[[:punct:]]", "tab\tsep\tvalues", "[$1]", 0, "tab\tsep\tvalues")
    case(bad, "(a|b)(c|d)?e?", "aaa", "0-1,0-1,_;1-2,1-2,_;2-3,2-3,_")
    split(bad, "(?s)a.c", "banana", 2, "6:banana|")
    sub(bad, "\\W+", "abcabc", "${}", 1, "abcabc")
    case(bad, "(?u)\\w", "a-b_c.d", "0-1;2-3;3-4;4-5;6-7")
    sub(bad, "foo|foobar", "x=1, y=22; z=333", "$1-$2", 1, "x=1, y=22; z=333")
    split(bad, "(a?){3}", "aaa", 0, "0:|0:|")
    sub(bad, "\\z", "Привет Мир", "é$0😀", 0, "Привет Мирé😀")
    case(bad, "[a\\-z]", "aXbxAB", "0-1")
    sub(bad, "[[:^alpha:]]+", "  padded  ", "${1}x", 2, "xpaddedx")
    sub(bad, "a{0}", "((a)(b))", "$", 0, "$($($a$)$($b$)$)$")
    case(bad, "(?i)é", "aaa", "")
    split(bad, "ab|cd|ef", "mixed 日本 and abc 123", 0, "17:mixed 日本 and |5:c 123|")
    sub(bad, "(?m)$", "xyzzy", "[$1]", 1, "xyzzy[]")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "\n\n", "")
    case(bad, "a.c", "été café", "")
    case(bad, "foo", "xyzzy", "")
    sub(bad, "x*", "aaaaaaaaaaaab", "a${b", 1, "a${baaaaaaaaaaaab")
}

fn groupe_18(bad: &mut i64) {
    case(bad, "(?:a{2}){2}", "abc", "")
    case(bad, "(?i)\\w+", "line1\nline2\r\nline3\n", "0-5;6-11;13-18")
    case(bad, "[[:^alpha:]]+", "été café", "0-2;3-6;9-11")
    case(bad, "(?u)\\B", "ab\r\ncd\r\n", "1-1;3-3;5-5;7-7;8-8")
    case(bad, "..", "aaa", "0-2")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "Mississippi", "")
    sub(bad, "\\t", "aaa", "x$y", 2, "aaa")
    sub(bad, "(?u)\\s+", "a", "a${b", 1, "a")
    case(bad, "[^]a]", "a\nb\n", "1-2;2-3;3-4")
    split(bad, "(?:\\w+\\s){2}", "αβγ ΑΒΓ", 2, "13:αβγ ΑΒΓ|")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "Mississippi", "")
    case(bad, "a.c", "line1\nline2\r\nline3\n", "")
    case(bad, "\\*", "aaa", "")
    case(bad, "(a*)b", "\n\n", "")
    case(bad, "[^日本語]+", "line1\nline2\r\nline3\n", "0-19")
    split(bad, "\\x41", "日本語のテキスト", 2, "24:日本語のテキスト|")
    case(bad, "^abc$", "The quick brown fox jumps", "")
    split(bad, "(?i)[a-c]+", "a,b;c d", 3, "0:|1:,|4:;c d|")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "  padded  ", "")
    case(bad, "foo|foobar", "a1b22c333", "")
    case(bad, "\\B", "abc", "1-1;2-2")
    case(bad, "(a?){3}", "_under_score9", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "foo bar baz", "")
    split(bad, "(?u)\\W+", "abababababababababababab", 0, "24:abababababababababababab|")
    sub(bad, "\\d{1,3}", "Привет Мир", "$9", 0, "Привет Мир")
    split(bad, "[a-z0-9_]+", "aaa", 0, "0:|0:|")
    sub(bad, "[^a]", "a\nb\n", "a${b", 1, "aa${bb\n")
    split(bad, "(a(b)?)+", "Mississippi", 3, "11:Mississippi|")
    case(bad, "\"[^\"]*\"", "hello,world,,end", "")
    split(bad, "[\\d]+", "aaa", 0, "3:aaa|")
    split(bad, "\\b\\w+\\b", "Mississippi", 0, "0:|0:|")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abc", "")
    split(bad, "(a*)b", "((a)(b))", 0, "5:((a)(|2:))|")
    sub(bad, "\\w+\\s*=\\s*\\w+", "line1\nline2\r\nline3\n", "x$y", 0, "line1\nline2\r\nline3\n")
    case(bad, "(?x)[ab] c", "hello,world,,end", "")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "line1\nline2\r\nline3\n", "4-5;10-11;17-18")
    sub(bad, "[\\w.]+", "ab\r\ncd\r\n", "x$y", 0, "x\r\nx\r\n")
    sub(bad, "\\x{1F600}", "  padded  ", "$0$0", 0, "  padded  ")
    case(bad, "\\w{2,}?", "\n", "")
    case(bad, "(?s)a.c", "aaa", "")
    case(bad, "a|b|c", "aXbxAB", "0-1;2-3")
    case(bad, "(?m)\\Aa", "((a)(b))", "")
    case(bad, "", "The quick brown fox jumps", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25")
    case(bad, "(?i)ж+", "Mississippi", "")
    split(bad, "\\w+", "tab\tsep\tvalues", 0, "0:|1:\t|1:\t|0:|")
    sub(bad, "$", "Привет Мир", "${0}!", 0, "Привет Мир!")
    case(bad, "a{2,}", "a,b;c d", "")
    split(bad, "(?u)\\d+", "_under_score9", 0, "12:_under_score|0:|")
    sub(bad, "[[:upper:]][[:lower:]]*", "aXbXc", "é$0😀", 0, "aéXb😀éXc😀")
    split(bad, "(?s).", "aaa", 2, "0:|2:aa|")
    case(bad, "\\b", "  padded  ", "2-2;8-8")
    case(bad, "(?u)\\s+", "日本語のテキスト", "")
    case(bad, ".*", "((a)(b))", "0-8")
    case(bad, "a\\z", "2024-05-17 and 1999-12-31", "")
    case(bad, "é", "αβγ ΑΒΓ", "")
    case(bad, "(.*?)(\\d+)", "αβγ ΑΒΓ", "")
    split(bad, "(?u)\\w", "line1\nline2\r\nline3\n", 2, "0:|18:ine1\nline2\r\nline3\n|")
    case(bad, "(?x)\\ a", "", "")
    split(bad, "(a|b)+?", "aaaaaaaaaaaab", 3, "0:|0:|11:aaaaaaaaaab|")
    case(bad, "[日本語]+", "abab", "")
}

fn groupe_19(bad: &mut i64) {
    split(bad, "((a)b)", "tab\tsep\tvalues", 2, "1:t|11:\tsep\tvalues|")
    case(bad, "((a+)+)+x", "a-b_c.d", "")
    case(bad, "^$", "abc", "")
    split(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abab", 2, "4:abab|")
    sub(bad, "(?i)\\w+", "abc", "a${b", 2, "a${b")
    case(bad, "[[:^alpha:]]+", "aXbxAB", "")
    case(bad, "(?is)A.C", "_under_score9", "")
    case(bad, "[\\x41-\\x43]", "_under_score9", "")
    case(bad, "foobar|foo", "foo.bar@example.com, baz@qux.org", "0-3")
    case(bad, "(?x) a b c ", "((a)(b))", "")
    case(bad, "a+", "日本語のテキスト", "")
    case(bad, "(a)|(b)", "a", "0-1,0-1,_")
    case(bad, "(?s)/\\*.*?\\*/", "\n\n", "")
    case(bad, "(a|b)(c|d)?e?", "abab", "0-1,0-1,_;1-2,1-2,_;2-3,2-3,_;3-4,3-4,_")
    case(bad, "ab\\b", "aaa", "")
    case(bad, "(ab)*?c", "tab\tsep\tvalues", "")
    sub(bad, "(?u)\\w", "foo bar baz", "$$", 0, "$$$ $$$ $$$")
    split(bad, "\\w+@\\w+\\.\\w+", "aXbxAB", 0, "6:aXbxAB|")
    sub(bad, "an", "abc", "${1}x", 0, "abc")
    case(bad, "(a(b)?)+", "foo bar baz", "5-6,5-6,_;9-10,9-10,_")
    case(bad, "\\(a\\)", "emoji 😀 test 😀😀", "")
    case(bad, "(a+?)(a*)", "tab\tsep\tvalues", "1-2,1-2,2-2;9-10,9-10,10-10")
    split(bad, "(?:a+)+b", "hello,world,,end", 0, "16:hello,world,,end|")
    case(bad, "\"[^\"]*\"", "a1b22c333", "")
    case(bad, "[é-ü]+", "2024-05-17 and 1999-12-31", "")
    case(bad, "(?i)a(?s).b", "αβγ ΑΒΓ", "")
    sub(bad, "(<\\w+>)(.*?)(</\\w+>)", "\n\n", "$1a", 0, "\n\n")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "a,b;c d", "")
    case(bad, "[[:alnum:]_]+", "  padded  ", "2-8")
    case(bad, "(a?){6}a{6}", "abc", "")
    split(bad, "(a*?)*?b", "hello,world,,end", 2, "16:hello,world,,end|")
    split(bad, "(?:a?){3}", "日本語のテキスト", 0, "0:|3:日|3:本|3:語|3:の|3:テ|3:キ|3:ス|3:ト|0:|")
    case(bad, "(?x)\\ a", "\n\n", "")
    split(bad, "(?i)x+", "aaa", 2, "3:aaa|")
    case(bad, "(?m)^a", "日本語のテキスト", "")
    split(bad, "(<\\w+>)(.*?)(</\\w+>)", "\n\n", 2, "2:\n\n|")
    case(bad, "a*?", "abc", "0-0;1-1;2-2;3-3")
    split(bad, "(ab)?", "aaaaaaaaaaaab", 3, "0:|1:a|12:aaaaaaaaaaab|")
    split(bad, "foo", "xyzzy", 0, "5:xyzzy|")
    sub(bad, "(a)|(b)", "\n", "$1a", 0, "\n")
    case(bad, "(?:a?){5}a{5}", "Привет Мир", "")
    case(bad, "(a?){6}a{6}", "aXbXc", "")
    split(bad, "(\\d+)-(\\d+)", "hello,world,,end", 2, "16:hello,world,,end|")
    case(bad, "(a|ab)(c|bcd)(d*)", "0123456789", "")
    split(bad, "(a|b)*", "_under_score9", 0, "0:|1:_|1:u|1:n|1:d|1:e|1:r|1:_|1:s|1:c|1:o|1:r|1:e|1:9|0:|")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let mut bad_0: i64 = 0
    groupe_0(&mut bad_0)
    check(&mut failures, bad_0 == 0, "comparaison avec Python, groupe 0 du fichier 2")
    let mut bad_1: i64 = 0
    groupe_1(&mut bad_1)
    check(&mut failures, bad_1 == 0, "comparaison avec Python, groupe 1 du fichier 2")
    let mut bad_2: i64 = 0
    groupe_2(&mut bad_2)
    check(&mut failures, bad_2 == 0, "comparaison avec Python, groupe 2 du fichier 2")
    let mut bad_3: i64 = 0
    groupe_3(&mut bad_3)
    check(&mut failures, bad_3 == 0, "comparaison avec Python, groupe 3 du fichier 2")
    let mut bad_4: i64 = 0
    groupe_4(&mut bad_4)
    check(&mut failures, bad_4 == 0, "comparaison avec Python, groupe 4 du fichier 2")
    let mut bad_5: i64 = 0
    groupe_5(&mut bad_5)
    check(&mut failures, bad_5 == 0, "comparaison avec Python, groupe 5 du fichier 2")
    let mut bad_6: i64 = 0
    groupe_6(&mut bad_6)
    check(&mut failures, bad_6 == 0, "comparaison avec Python, groupe 6 du fichier 2")
    let mut bad_7: i64 = 0
    groupe_7(&mut bad_7)
    check(&mut failures, bad_7 == 0, "comparaison avec Python, groupe 7 du fichier 2")
    let mut bad_8: i64 = 0
    groupe_8(&mut bad_8)
    check(&mut failures, bad_8 == 0, "comparaison avec Python, groupe 8 du fichier 2")
    let mut bad_9: i64 = 0
    groupe_9(&mut bad_9)
    check(&mut failures, bad_9 == 0, "comparaison avec Python, groupe 9 du fichier 2")
    let mut bad_10: i64 = 0
    groupe_10(&mut bad_10)
    check(&mut failures, bad_10 == 0, "comparaison avec Python, groupe 10 du fichier 2")
    let mut bad_11: i64 = 0
    groupe_11(&mut bad_11)
    check(&mut failures, bad_11 == 0, "comparaison avec Python, groupe 11 du fichier 2")
    let mut bad_12: i64 = 0
    groupe_12(&mut bad_12)
    check(&mut failures, bad_12 == 0, "comparaison avec Python, groupe 12 du fichier 2")
    let mut bad_13: i64 = 0
    groupe_13(&mut bad_13)
    check(&mut failures, bad_13 == 0, "comparaison avec Python, groupe 13 du fichier 2")
    let mut bad_14: i64 = 0
    groupe_14(&mut bad_14)
    check(&mut failures, bad_14 == 0, "comparaison avec Python, groupe 14 du fichier 2")
    let mut bad_15: i64 = 0
    groupe_15(&mut bad_15)
    check(&mut failures, bad_15 == 0, "comparaison avec Python, groupe 15 du fichier 2")
    let mut bad_16: i64 = 0
    groupe_16(&mut bad_16)
    check(&mut failures, bad_16 == 0, "comparaison avec Python, groupe 16 du fichier 2")
    let mut bad_17: i64 = 0
    groupe_17(&mut bad_17)
    check(&mut failures, bad_17 == 0, "comparaison avec Python, groupe 17 du fichier 2")
    let mut bad_18: i64 = 0
    groupe_18(&mut bad_18)
    check(&mut failures, bad_18 == 0, "comparaison avec Python, groupe 18 du fichier 2")
    let mut bad_19: i64 = 0
    groupe_19(&mut bad_19)
    check(&mut failures, bad_19 == 0, "comparaison avec Python, groupe 19 du fichier 2")
    return finish(failures)
}
"####;

const PYTHON_3: &str = r####"
use std::regex::Regex;
use std::regex::Captures;
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;

// Sérialise toutes les correspondances : `debut-fin,debut-fin,_;…` (`_` = groupe absent).
fn ser_all(re: &Regex, source: &str, only0: bool) -> string {
    let all: Vec<Captures> = re.captures_all(source)
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < all.len() {
        if i > 0 {
            out.push_byte(59)
        }
        let caps: &Captures = all.get(i)
        let mut g: usize = 0
        let mut width: usize = caps.len()
        if only0 {
            width = 1
        }
        while g < width {
            if g > 0 {
                out.push_byte(44)
            }
            match caps.get(g) {
                Some(m) => {
                    let a: string = text::from_i64(try_as<i64>(m.start).unwrap())
                    let b: string = text::from_i64(try_as<i64>(m.end).unwrap())
                    out.push_str(&a)
                    out.push_byte(45)
                    out.push_str(&b)
                },
                None => { out.push_byte(95) },
            }
            g += 1
        }
        i += 1
    }
    return out.to_string()
}

fn ser_pieces(pieces: &Vec<string>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < pieces.len() {
        let piece: &string = pieces.get(i)
        let count: string = text::from_i64(try_as<i64>(mem.str_len(piece)).unwrap())
        out.push_str(&count)
        out.push_byte(58)
        out.push_str(piece)
        out.push_byte(124)
        i += 1
    }
    return out.to_string()
}

fn ratee(bad: &mut i64, what: &str, pat: &str, source: &str, expected: &str, got: &str) {
    print("ECHEC", what, "motif", pat, "texte", source)
    print("   attendu", expected)
    print("   obtenu ", got)
    *bad += 1
}

// Toutes les correspondances (avec groupes), `find` et `is_match` cohérents.
fn case_with(bad: &mut i64, pat: &str, source: &str, expected: &str, only0: bool) {
    match Regex::new(pat) {
        Ok(re) => {
            let got: string = ser_all(&re, source, only0)
            if got != expected {
                ratee(bad, "captures_all", pat, source, expected, &got)
            }
            if re.is_match(source) != (mem.str_len(expected) > 0) {
                ratee(bad, "is_match", pat, source, expected, "?")
            }
            match re.find(source) {
                Some(m) => {
                    if mem.str_len(expected) == 0 {
                        ratee(bad, "find (attendu: aucun)", pat, source, expected, "une correspondance")
                    } else {
                        let first: string = text::from_i64(try_as<i64>(m.start).unwrap())
                        if !text::starts_with(expected, &first) {
                            ratee(bad, "find", pat, source, expected, &first)
                        }
                    }
                },
                None => {
                    if mem.str_len(expected) > 0 {
                        ratee(bad, "find (attendu: une correspondance)", pat, source, expected, "aucune")
                    }
                },
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn case(bad: &mut i64, pat: &str, source: &str, expected: &str) {
    case_with(bad, pat, source, expected, false)
}

fn case0(bad: &mut i64, pat: &str, source: &str, expected: &str) {
    case_with(bad, pat, source, expected, true)
}

fn sub(bad: &mut i64, pat: &str, source: &str, template: &str, limit: usize, expected: &str) {
    match Regex::new(pat) {
        Ok(re) => {
            let got: string = re.replacen(source, limit, template)
            if got != expected {
                ratee(bad, "replacen", pat, source, expected, &got)
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn split(bad: &mut i64, pat: &str, source: &str, limit: usize, expected: &str) {
    match Regex::new(pat) {
        Ok(re) => {
            let pieces: Vec<string> = re.splitn(source, limit)
            let got: string = ser_pieces(&pieces)
            if got != expected {
                ratee(bad, "splitn", pat, source, expected, &got)
            }
        },
        Err(e) => {
            print("ECHEC compilation", pat, e.describe())
            *bad += 1
        },
    }
}

fn groupe_0(bad: &mut i64) {
    sub(bad, "(a*)(b*)", "Mississippi", "x$y", 0, "xMxixsxsxixsxsxixpxpxix")
    case(bad, "(?i)[а-я]+", "((a)(b))", "")
    case(bad, "(?s).{2}", "<a><b></b></a>", "0-2;2-4;4-6;6-8;8-10;10-12;12-14")
    sub(bad, "(<\\w+>)(.*?)(</\\w+>)", "2024-05-17 and 1999-12-31", "$9", 2, "2024-05-17 and 1999-12-31")
    sub(bad, ".+", "", "$1a", 0, "")
    sub(bad, "[日本語]+", "aaa", "[$k=$v]", 2, "aaa")
    case(bad, "(?u)[\\w]+", "\n\n", "")
    split(bad, "(?i)\\w+", "aaa", 0, "0:|0:|")
    split(bad, "\\w{3}", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "(?m)^$", "mixed 日本 and abc 123", "")
    case(bad, "<(\\w+)>", "a", "")
    case(bad, "\\d", "a\nb\n", "")
    case(bad, "\\b", "tab\tsep\tvalues", "0-0;3-3;4-4;7-7;8-8;14-14")
    sub(bad, "[^a]", "<a><b></b></a>", "$9", 0, "aa")
    case(bad, "(a|aa)+b", "a,b;c d", "")
    case(bad, "(a+)+b", "  padded  ", "")
    case(bad, "\\A", "abcabc", "0-0")
    split(bad, ".*?", "Mississippi", 0, "0:|1:M|1:i|1:s|1:s|1:i|1:s|1:s|1:i|1:p|1:p|1:i|0:|")
    sub(bad, "\\b\\d+\\b", "a,b;c d", "x$y", 0, "a,b;c d")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "a-b_c.d", "0-7,0-7")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "αβγ ΑΒΓ", "")
    sub(bad, "(?u)\\s+", "日本語のテキスト", "<$0>", 1, "日本語のテキスト")
    case(bad, "(a|)", "word1 word2  word3", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16;17-17,17-17;18-18,18-18")
    case(bad, "(?:a+)+b", "a-b_c.d", "")
    split(bad, "(?:a|b)*?c", "word1 word2  word3", 3, "18:word1 word2  word3|")
    sub(bad, "[^\\s]+", "aaa", "$0$0", 0, "aaaaaa")
    case(bad, "(?i:ab)c", "aXbxAB", "")
    case(bad, "(?s:.)(.)", "mixed 日本 and abc 123", "0-2,1-2;2-4,3-4;4-6,5-6;6-12,9-12;12-14,13-14;14-16,15-16;16-18,17-18;18-20,19-20;20-22,21-22;22-24,23-24")
    case(bad, "\\Aa", "a1b22c333", "0-1")
    sub(bad, "[^\\n]+", "abababababababababababab", "$m/$d/$y", 1, "//")
    case(bad, "abc", "tab\tsep\tvalues", "")
    split(bad, "(a)(b)?(c)?", "((a)(b))", 2, "2:((|5:)(b))|")
    case(bad, "(a|(b))*", "The quick brown fox jumps", "0-0,_,_;1-1,_,_;2-2,_,_;3-3,_,_;4-4,_,_;5-5,_,_;6-6,_,_;7-7,_,_;8-8,_,_;9-9,_,_;10-11,10-11,10-11;12-12,_,_;13-13,_,_;14-14,_,_;15-15,_,_;16-16,_,_;17-17,_,_;18-18,_,_;19-19,_,_;20-20,_,_;21-21,_,_;22-22,_,_;23-23,_,_;24-24,_,_;25-25,_,_")
    split(bad, "(?:a?){3}", "Mississippi", 2, "0:|11:Mississippi|")
    sub(bad, "((a)|(b))+", "aXbxAB", "[$k=$v]", 1, "[=]XbxAB")
    split(bad, "\\b", "abc", 0, "0:|3:abc|0:|")
    sub(bad, "\\A", "The quick brown fox jumps", "é$0😀", 1, "é😀The quick brown fox jumps")
    case(bad, "(a|ab)(c|bcd)(d*)", "xyzzy", "")
    split(bad, "[\\w.]+", "a-b_c.d", 0, "0:|1:-|0:|")
    split(bad, "[^\\n]+", "foo.bar@example.com, baz@qux.org", 2, "0:|0:|")
    split(bad, "[A-Z][a-z]*", "Mississippi", 0, "0:|0:|")
    sub(bad, "[\\\\]", "abcabc", "é$0😀", 0, "abcabc")
    case(bad, "\\s*\\d+\\s*", "hello,world,,end", "")
    case(bad, "\\b", "a", "0-0;1-1")
    sub(bad, "[a-z0-9_]+", "aaa", "${1}x", 2, "x")
    split(bad, "a+?", "aaa", 2, "0:|2:aa|")
    split(bad, "(?s).*", "été café", 0, "0:|0:|")
    sub(bad, "a.*?c", "\n", "é$0😀", 0, "\n")
    sub(bad, "(a|aa)+b", "日本語のテキスト", "[$k=$v]", 0, "日本語のテキスト")
    split(bad, "(((a)))", "abc", 2, "0:|2:bc|")
    case(bad, "(a)?(b)?(c)?", "aaa", "0-1,0-1,_,_;1-2,1-2,_,_;2-3,2-3,_,_")
    sub(bad, "\\x41", "2024-05-17 and 1999-12-31", "[$k=$v]", 1, "2024-05-17 and 1999-12-31")
    case(bad, "(?s:.)(.)", "foo.bar@example.com, baz@qux.org", "0-2,1-2;2-4,3-4;4-6,5-6;6-8,7-8;8-10,9-10;10-12,11-12;12-14,13-14;14-16,15-16;16-18,17-18;18-20,19-20;20-22,21-22;22-24,23-24;24-26,25-26;26-28,27-28;28-30,29-30;30-32,31-32")
    case(bad, "[^\\n]+", "The quick brown fox jumps", "0-25")
    split(bad, "\\b", "  padded  ", 0, "2:  |6:padded|2:  |")
    case(bad, "[\\w.]+@[\\w.]+", "été café", "")
    case(bad, "(?:\\w+\\s){2}", "a\nb\n", "0-4")
    case(bad, "(a*)(a+)", "abc", "0-1,0-0,0-1")
    case(bad, "a{2}", "hello,world,,end", "")
    case(bad, "\\B", "aaa", "1-1;2-2")
}

fn groupe_1(bad: &mut i64) {
    case(bad, "\\d+", "αβγ ΑΒΓ", "")
    case(bad, "(?i)[é]+", "hello,world,,end", "")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "a-b_c.d", "")
    case(bad, "a{3}", "abc", "")
    sub(bad, "(.*)(\\d+)", "2024-05-17 and 1999-12-31", "$m/$d/$y", 1, "//")
    split(bad, "(?u)\\w+", "a1b22c333", 3, "0:|0:|")
    case(bad, ".+", "foo bar baz", "0-11")
    case(bad, "(x+x+)+y", "abc", "")
    case(bad, "[é-ü]+", "((a)(b))", "")
    case(bad, "(?i)(a)(b)", "a1b22c333", "")
    case(bad, "[\\x41-\\x43]", "aaa", "")
    sub(bad, "foo", "Mississippi", "<$0>", 0, "Mississippi")
    case(bad, "(a?){3}", "The quick brown fox jumps", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16;17-17,17-17;18-18,18-18;19-19,19-19;20-20,20-20;21-21,21-21;22-22,22-22;23-23,23-23;24-24,24-24;25-25,25-25")
    case(bad, "(?i)[a-c]+", "a,b;c d", "0-1;2-3;4-5")
    split(bad, "(?i)(a)(b)", "été café", 3, "11:été café|")
    sub(bad, "(?s).*", "ab\r\ncd\r\n", "<$0>", 1, "<ab\r\ncd\r\n>")
    sub(bad, "[a\\-z]", "aXbxAB", "${}", 0, "${}XbxAB")
    sub(bad, "(a|aa)+b", "mixed 日本 and abc 123", "$", 1, "mixed 日本 and $c 123")
    case(bad, "(?s)a.c", "Привет Мир", "")
    case(bad, "a{0}", "hello,world,,end", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16")
    split(bad, "(a?){6}a{6}", "abc", 2, "3:abc|")
    case(bad, "[]a]", "a,b;c d", "0-1")
    sub(bad, "(?u)[\\w]+", "hello,world,,end", "<$0>", 0, "<hello>,<world>,,<end>")
    split(bad, "[\\s,;]+", "a-b_c.d", 0, "7:a-b_c.d|")
    case(bad, "\\\\", "hello,world,,end", "")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "<a><b></b></a>", "")
    split(bad, "\\w+@\\w+\\.\\w+", "mixed 日本 and abc 123", 3, "24:mixed 日本 and abc 123|")
    case(bad, "x", "line1\nline2\r\nline3\n", "")
    case(bad, "(.*)(\\d+)", "\n", "")
    case(bad, "(?-i)a", "hello,world,,end", "")
    sub(bad, "[a-zA-Z]+", "a1b22c333", "$$", 1, "$1b22c333")
    split(bad, "[a\\-z]", "\n", 2, "1:\n|")
    split(bad, "(\\w+\\s?)*$", "tab\tsep\tvalues", 3, "0:|0:|")
    case(bad, "[a-]", "aaa", "0-1;1-2;2-3")
    case(bad, "(?m)^", "aaa", "0-0")
    case(bad, "(?m)a\\z", "aXbxAB", "")
    case(bad, "(?i)[^a]", "ab\r\ncd\r\n", "1-2;2-3;3-4;4-5;5-6;6-7;7-8")
    split(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "_under_score9", 0, "13:_under_score9|")
    split(bad, "a{2}", "\n\n", 0, "2:\n\n|")
    split(bad, "(?s)a.c", "aaa", 2, "3:aaa|")
    sub(bad, "a??", "foo.bar@example.com, baz@qux.org", "$9", 0, "foo.bar@example.com, baz@qux.org")
    case(bad, "(?i)straße", "Привет Мир", "")
    sub(bad, "(.*?)(\\d+)", "abc", "x$y", 2, "abc")
    case(bad, "abc|abd|ab", "hello,world,,end", "")
    case(bad, "an", "xyzzy", "")
    split(bad, "(?:(a)|(b))+", "ab\r\ncd\r\n", 2, "0:|6:\r\ncd\r\n|")
    split(bad, "(?s)a.c", "xyzzy", 3, "5:xyzzy|")
    case(bad, "(?i)straße", "((a)(b))", "")
    case(bad, "(.*?)(\\d+)", "abc", "")
    case(bad, "(?u)[^\\w]+", "emoji 😀 test 😀😀", "5-11;15-24")
    case(bad, "(a|b)+?", "emoji 😀 test 😀😀", "")
    case(bad, "(.)(.)(.)", "_under_score9", "0-3,0-1,1-2,2-3;3-6,3-4,4-5,5-6;6-9,6-7,7-8,8-9;9-12,9-10,10-11,11-12")
    case(bad, "(?m)a\\z", "_under_score9", "")
    sub(bad, "(ab){1,2}", "a\nb\n", "$m/$d/$y", 1, "a\nb\n")
    case(bad, "(?-i)a", "_under_score9", "")
    sub(bad, "abc|abd|ab", "xyzzy", "$$", 0, "xyzzy")
    sub(bad, "(ab)+", "日本語のテキスト", "x$y", 1, "日本語のテキスト")
    case(bad, "[日本語]+", "\n\n", "")
    case(bad, "(a|a)*b", "mixed 日本 and abc 123", "17-19,17-18")
    case(bad, "(a|b)(c|d)?e?", "word1 word2  word3", "")
}

fn groupe_2(bad: &mut i64) {
    case(bad, "(?m)^$", "aXbXc", "")
    case(bad, "\\z", "abab", "4-4")
    split(bad, "(a|b)+?", "été café", 0, "7:été c|3:fé|")
    case(bad, "a{0}", "<a><b></b></a>", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14")
    case(bad, "(?m)\\Aa", "abc", "0-1")
    case(bad, "\\w{2,}?", "foo bar baz", "0-2;4-6;8-10")
    case(bad, "[A-Z][a-z]*", "_under_score9", "")
    case(bad, "(\\w)(\\w)?", "aXbxAB", "0-2,0-1,1-2;2-4,2-3,3-4;4-6,4-5,5-6")
    sub(bad, "(a?){3}", "aaa", "$m/$d/$y", 0, "//")
    split(bad, "\\d", "The quick brown fox jumps", 3, "25:The quick brown fox jumps|")
    split(bad, "a\\+b", "abababababababababababab", 0, "24:abababababababababababab|")
    case(bad, "(a)(?:b)(c)", "aaa", "")
    case(bad, "[a-zA-Z]+", "αβγ ΑΒΓ", "")
    case(bad, "\\A", "line1\nline2\r\nline3\n", "0-0")
    case(bad, "[\\w.]+@[\\w.]+", "ab\r\ncd\r\n", "")
    split(bad, "[[:space:]]+", "aaa", 0, "3:aaa|")
    case(bad, "(a)|b", "mixed 日本 and abc 123", "13-14,13-14;17-18,17-18;18-19,_")
    sub(bad, "^a", "xyzzy", "${}", 0, "xyzzy")
    case0(bad, "(a*)+", "aXbxAB", "0-1;2-2;3-3;4-4;5-5;6-6")
    case(bad, "(?is)A.C", "abc", "0-3")
    case(bad, "a.c", "Mississippi", "")
    sub(bad, "(ab){2}", "\n", "é$0😀", 1, "\n")
    sub(bad, "[^\\n]+", "Привет Мир", "$1-$2", 0, "-")
    case(bad, "\\x{1F600}", "a-b_c.d", "")
    split(bad, "((a+)+)+x", "word1 word2  word3", 0, "18:word1 word2  word3|")
    split(bad, "[\\x{1F600}-\\x{1F64F}]", "2024-05-17 and 1999-12-31", 0, "25:2024-05-17 and 1999-12-31|")
    split(bad, "a||b", "word1 word2  word3", 2, "0:|18:word1 word2  word3|")
    case(bad, "foo|foobar", "word1 word2  word3", "")
    case(bad, "[a-z0-9_]+", "a", "0-1")
    split(bad, "a.*c", "a-b_c.d", 0, "0:|2:.d|")
    case(bad, "(.)(.)(.)", "word1 word2  word3", "0-3,0-1,1-2,2-3;3-6,3-4,4-5,5-6;6-9,6-7,7-8,8-9;9-12,9-10,10-11,11-12;12-15,12-13,13-14,14-15;15-18,15-16,16-17,17-18")
    case(bad, "[\\x41-\\x43]", "aXbXc", "")
    case(bad, "(?u)\\W+", "abababababababababababab", "")
    case0(bad, "(a*)*c", "aaaaaaaaaaaab", "")
    case(bad, "(\\d+)(?:px|em|%)", "2024-05-17 and 1999-12-31", "")
    case(bad, ".{0,3}x", "<a><b></b></a>", "")
    case(bad, "(?:a{2}){2}", "0123456789", "")
    split(bad, "[abc]", "été café", 0, "6:été |0:|3:fé|")
    case0(bad, "(a*)*c", "a", "")
    case(bad, "x*", "foo.bar@example.com, baz@qux.org", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25;26-26;27-28;29-29;30-30;31-31;32-32")
    case(bad, "a.*c", "ab\r\ncd\r\n", "")
    case(bad, "a{0}", "abcabc", "0-0;1-1;2-2;3-3;4-4;5-5;6-6")
    split(bad, "(?u)\\s+", "a\nb\n", 3, "1:a|1:b|0:|")
    sub(bad, "\\bfoo\\b", "a1b22c333", "a${b", 2, "a1b22c333")
    split(bad, "[^日本語]+", "Mississippi", 0, "0:|0:|")
    sub(bad, "(?m)^$", "_under_score9", "${n}${m}", 1, "_under_score9")
    sub(bad, "(?s)/\\*.*?\\*/", "Привет Мир", "$9", 0, "Привет Мир")
    split(bad, "abc", "Mississippi", 0, "11:Mississippi|")
    split(bad, "[\\w.]+@[\\w.]+", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    split(bad, "(?m)$", "a,b;c d", 0, "7:a,b;c d|0:|")
    case(bad, "(a|b)*c", "foo.bar@example.com, baz@qux.org", "16-17,_")
    case(bad, "(.*?)(\\d+)", "foo bar baz", "")
    split(bad, "a.*c", "foo bar baz", 0, "11:foo bar baz|")
    split(bad, "a{3}", "abcabc", 3, "6:abcabc|")
    split(bad, "a.*c", "abab", 0, "4:abab|")
    case(bad, "(?u)\\w+", "a-b_c.d", "0-1;2-5;6-7")
    case(bad, "(?i)ΑΒΓ", "aaaaaaaaaaaab", "")
    split(bad, "(a|b|ab)*c", "ab\r\ncd\r\n", 2, "4:ab\r\n|3:d\r\n|")
    case(bad, "\\Aabc\\z", "<a><b></b></a>", "")
    split(bad, "(.*)(\\d+)", "\n", 0, "1:\n|")
}

fn groupe_3(bad: &mut i64) {
    case(bad, "(?P<n>a)|(?P<m>b)", "x=1, y=22; z=333", "")
    split(bad, "((a)b)", "aaa", 3, "3:aaa|")
    case(bad, "\\s*\\d+\\s*", "ab\r\ncd\r\n", "")
    split(bad, "(a*)(b*)", "((a)(b))", 0, "0:|1:(|1:(|1:)|1:(|1:)|1:)|0:|")
    case(bad, "\\n", "aXbXc", "")
    case(bad, "[a-]", "banana", "1-2;3-4;5-6")
    sub(bad, "(\\w+\\s?)*$", "<a><b></b></a>", "$1a", 0, "<a><b></b></a>")
    split(bad, "(?s)/\\*.*?\\*/", "a-b_c.d", 0, "7:a-b_c.d|")
    case(bad, "(ab)*", "été café", "0-0,_;2-2,_;3-3,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;11-11,_")
    case(bad, "(a+)+b", "aXbxAB", "")
    sub(bad, ".", "_under_score9", "$", 0, "$$$$$$$$$$$$$")
    case(bad, "(.*a){5}", "  padded  ", "")
    sub(bad, "(a|b)*c", "foo.bar@example.com, baz@qux.org", "$0$0", 0, "foo.bar@example.ccom, baz@qux.org")
    case(bad, "[\\w.]+@[\\w.]+", "((a)(b))", "")
    case(bad, "(?s).{2}", "", "")
    sub(bad, "[^\\n]+", "line1\nline2\r\nline3\n", "${}", 0, "${}\n${}\n${}\n")
    case(bad, "(?m)^\\s*#.*$", "aaa", "")
    case(bad, "'(?:[^'\\\\]|\\\\.)*'", "aaaaaaaaaaaab", "")
    sub(bad, "x*", "Привет Мир", "<$0>", 2, "<>П<>ривет Мир")
    case(bad, "(?i:ab)c", "aaa", "")
    case(bad, "(?s)a.*?c", "banana", "")
    case(bad, "\\b\\d+\\b", "abababababababababababab", "")
    case(bad, "(?u)\\d+", "aaa", "")
    sub(bad, "[a-]", "aaa", "$1a", 1, "aa")
    case(bad, "(?i)\\w+", "aaa", "0-3")
    split(bad, "(?u)[^\\w]+", "emoji 😀 test 😀😀", 2, "5:emoji|13:test 😀😀|")
    case(bad, "日本", "tab\tsep\tvalues", "")
    split(bad, "(?i)[é]+", "  padded  ", 0, "10:  padded  |")
    case(bad, "[\\]]", "αβγ ΑΒΓ", "")
    case(bad, "(?m)$", "_under_score9", "13-13")
    sub(bad, "(?:a+)+b", "a-b_c.d", "$m/$d/$y", 0, "a-b_c.d")
    case(bad, "\\*", "\n\n", "")
    split(bad, "[-a]", "abc", 0, "0:|2:bc|")
    case(bad, "a\\+b", "The quick brown fox jumps", "")
    split(bad, "(?u)[^\\w]+", "été café", 0, "5:été|5:café|")
    split(bad, "(?m)^.*$", "((a)(b))", 0, "0:|0:|")
    case(bad, "(.*)(\\d+)", "ab\r\ncd\r\n", "")
    split(bad, "<(\\w+)>", "hello,world,,end", 3, "16:hello,world,,end|")
    split(bad, "foo", "line1\nline2\r\nline3\n", 0, "19:line1\nline2\r\nline3\n|")
    split(bad, "(?:a{2}){2}", "xyzzy", 0, "5:xyzzy|")
    case(bad, "[a\\-z]", "xyzzy", "2-3;3-4")
    case(bad, "(a+)*$", "abababababababababababab", "24-24,_")
    case(bad, "\\Bo", "word1 word2  word3", "1-2;7-8;14-15")
    case(bad, "(?s)a.*?c", "0123456789", "")
    case(bad, "(?i)ΑΒΓ", "_under_score9", "")
    split(bad, "ss", "abab", 0, "4:abab|")
    case(bad, "\\D+", "αβγ ΑΒΓ", "0-13")
    case(bad, "[[:digit:]]+", "日本語のテキスト", "")
    case(bad, "\\w+\\s*=\\s*\\w+", "", "")
    case(bad, "(a|)", "été café", "0-0,0-0;2-2,2-2;3-3,3-3;5-5,5-5;6-6,6-6;7-8,7-8;9-9,9-9;11-11,11-11")
    sub(bad, "(?i:ab)c", "\n\n", "<$0>", 1, "\n\n")
    sub(bad, ".*?", "aaa", "$", 0, "$a$a$a$")
    split(bad, "(?i)x+", "abc", 0, "3:abc|")
    sub(bad, "bar", "aXbXc", "${1}x", 2, "aXbXc")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "a1b22c333", "")
    split(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "Mississippi", 3, "11:Mississippi|")
    case(bad, "(?m:^)a", "ab\r\ncd\r\n", "0-1")
    split(bad, "(?m:^)a", "The quick brown fox jumps", 2, "25:The quick brown fox jumps|")
    case(bad, "(ab)?", "été café", "0-0,_;2-2,_;3-3,_;5-5,_;6-6,_;7-7,_;8-8,_;9-9,_;11-11,_")
    case(bad, "(?:)", "abcabc", "0-0;1-1;2-2;3-3;4-4;5-5;6-6")
}

fn groupe_4(bad: &mut i64) {
    case(bad, "^a", "foo bar baz", "")
    case(bad, "[^abc]", "abc", "")
    case(bad, "\\w{3}", "日本語のテキスト", "")
    case(bad, "ab\\b", "abab", "2-4")
    split(bad, "|a", "abc", 3, "0:|1:a|2:bc|")
    case(bad, "(?s).*", "Привет Мир", "0-19")
    split(bad, "a{2}", "hello,world,,end", 3, "16:hello,world,,end|")
    case(bad, "(ab)*", "aXbXc", "0-0,_;1-1,_;2-2,_;3-3,_;4-4,_;5-5,_")
    sub(bad, "(a?){6}a{6}", "The quick brown fox jumps", "${}", 0, "The quick brown fox jumps")
    case(bad, "\\d", "The quick brown fox jumps", "")
    case(bad, "(a?){6}a{6}", "", "")
    case(bad, "^.*$", "a", "0-1")
    case(bad, "\\d+", "abababababababababababab", "")
    sub(bad, "[日本語]+", "αβγ ΑΒΓ", "$1a", 2, "αβγ ΑΒΓ")
    case(bad, "\\n", "_under_score9", "")
    sub(bad, "a", "The quick brown fox jumps", "<$0>", 0, "The quick brown fox jumps")
    split(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "a-b_c.d", 0, "7:a-b_c.d|")
    sub(bad, "\\b\\d+\\b", "abababababababababababab", "$1a", 2, "abababababababababababab")
    case(bad, "a|", "aXbXc", "0-1;2-2;3-3;4-4;5-5")
    sub(bad, "(?u)[^\\w]+", "tab\tsep\tvalues", "$0$0", 0, "tab\t\tsep\t\tvalues")
    case(bad, "(?s).{2}", "abab", "0-2;2-4")
    case(bad, "[\\w.]+", "The quick brown fox jumps", "0-3;4-9;10-15;16-19;20-25")
    case(bad, "a$", "((a)(b))", "")
    case(bad, "\\B", "\n\n", "0-0;1-1;2-2")
    case(bad, "a+", "été café", "7-8")
    case(bad, "[\\s,;]+", "a-b_c.d", "")
    case(bad, ".+", "abc", "0-3")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "abc", "")
    sub(bad, "(ab)*", "banana", "[$k=$v]", 0, "[=]b[=]a[=]n[=]a[=]n[=]a[=]")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "été café", "")
    split(bad, "(?x)\\ a", "a", 0, "1:a|")
    case(bad, "foo|foobar", "ab\r\ncd\r\n", "")
    case(bad, "[-a]", "a,b;c d", "0-1")
    sub(bad, "\\d+", "αβγ ΑΒΓ", "[$k=$v]", 1, "αβγ ΑΒΓ")
    case(bad, "ab\\b", "emoji 😀 test 😀😀", "")
    case(bad, "[😀]+", "x=1, y=22; z=333", "")
    sub(bad, "foobar|foo", "abcabc", "$1a", 1, "abcabc")
    case(bad, "ab", "a-b_c.d", "")
    case(bad, "|a", "été café", "0-0;2-2;3-3;5-5;6-6;7-7;8-8;9-9;11-11")
    case(bad, "(f)(o)(o)", "foo.bar@example.com, baz@qux.org", "0-3,0-1,1-2,2-3")
    case(bad, "..", "abc", "0-2")
    case(bad, "\\(a\\)", "foo bar baz", "")
    sub(bad, ".", "\n", "$m/$d/$y", 2, "\n")
    split(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
    split(bad, "^abc$", "aaa", 0, "3:aaa|")
    sub(bad, "\\n", "aXbXc", "${1}x", 0, "aXbXc")
    split(bad, "[abc]", "aaaaaaaaaaaab", 3, "0:|0:|11:aaaaaaaaaab|")
    case(bad, "\\Aa", "abcabc", "0-1")
    split(bad, "a??", "emoji 😀 test 😀😀", 0, "0:|1:e|1:m|1:o|1:j|1:i|1: |4:😀|1: |1:t|1:e|1:s|1:t|1: |4:😀|4:😀|0:|")
    case(bad, "(?m)\\Aa", "emoji 😀 test 😀😀", "")
    split(bad, "a+?", "Привет Мир", 0, "19:Привет Мир|")
    split(bad, "[A-Z][a-z]*", "word1 word2  word3", 0, "18:word1 word2  word3|")
    sub(bad, "a|", "  padded  ", "$m/$d/$y", 0, "// // //p//d//d//e//d// // //")
    sub(bad, "[日本語]+", "x=1, y=22; z=333", "${n}${m}", 2, "x=1, y=22; z=333")
    case(bad, "(a?){6}a{6}", "_under_score9", "")
    split(bad, "[^a-c]+", "\n", 0, "0:|0:|")
    sub(bad, "(?u)\\d+", "0123456789", "$0$0", 0, "01234567890123456789")
    case(bad, "(?i)[а-я]+", "日本語のテキスト", "")
    sub(bad, "(a+?)(a*)", "a1b22c333", "é$0😀", 1, "éa😀1b22c333")
    split(bad, "a$", "aaa", 3, "2:aa|0:|")
}

fn groupe_5(bad: &mut i64) {
    case(bad, "a|b|c", "\n\n", "")
    split(bad, "(?:a?){3}", "word1 word2  word3", 2, "0:|18:word1 word2  word3|")
    case(bad, "(?i:a)(?-i:b)", "0123456789", "")
    sub(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "\n", "${1}x", 1, "\nx")
    sub(bad, "(?u)\\W+", "", "$m/$d/$y", 1, "")
    sub(bad, ".{0,3}x", "abc", "<$0>", 0, "abc")
    case(bad, "a?", "aaa", "0-1;1-2;2-3")
    case(bad, "[\\x{1F600}-\\x{1F64F}]", "2024-05-17 and 1999-12-31", "")
    sub(bad, ".", "emoji 😀 test 😀😀", "${1}x", 1, "xmoji 😀 test 😀😀")
    case(bad, "((a)b)", "日本語のテキスト", "")
    case(bad, "(a|b)(c|d)?e?", "a", "0-1,0-1,_")
    case(bad, "a{2}", "aaa", "0-2")
    case(bad, "abc|abd|ab", "xyzzy", "")
    sub(bad, "\\Aabc\\z", "abcabc", "$1a", 2, "abcabc")
    case(bad, "(f)(o)(o)", "word1 word2  word3", "")
    sub(bad, "\\S+", "abababababababababababab", "$9", 0, "")
    case(bad, "[A-Z]{2,}", "αβγ ΑΒΓ", "")
    sub(bad, "(?:a+)+b", "x=1, y=22; z=333", "${1}x", 1, "x=1, y=22; z=333")
    sub(bad, "(.*)(\\d+)", "0123456789", "$0$0", 0, "01234567890123456789")
    case(bad, "\\S+", "\n\n", "")
    case(bad, "(?:a|b)*?c", "abc", "0-3")
    split(bad, "[[:punct:]]", "tab\tsep\tvalues", 0, "14:tab\tsep\tvalues|")
    case(bad, "\\z", "ab\r\ncd\r\n", "8-8")
    case(bad, "(?:(a)|(b))+", "ab\r\ncd\r\n", "0-2,0-1,1-2")
    split(bad, "..", "0123456789", 2, "0:|8:23456789|")
    case(bad, "(ab){1,2}", "((a)(b))", "")
    case(bad, "(?u)[\\w]+", "<a><b></b></a>", "1-2;4-5;8-9;12-13")
    case(bad, "\\w{2,}?", "a", "")
    case(bad, ".*?", "a\nb\n", "0-0;1-1;2-2;3-3;4-4")
    sub(bad, "(?x) a b c ", "((a)(b))", "${1}x", 0, "((a)(b))")
    sub(bad, "(a|b)+?", "a", "<$0>", 0, "<a>")
    case(bad, "(?i)ж+", "0123456789", "")
    split(bad, "\\W+", "ab\r\ncd\r\n", 0, "2:ab|2:cd|0:|")
    case(bad, "x*", "aaaaaaaaaaaab", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13")
    case(bad, "[\\w.]+@[\\w.]+", "x=1, y=22; z=333", "")
    case(bad, "a|", "((a)(b))", "0-0;1-1;2-3;4-4;5-5;6-6;7-7;8-8")
    split(bad, "a{2,}?", "a\nb\n", 3, "4:a\nb\n|")
    split(bad, "^", "a\nb\n", 3, "0:|4:a\nb\n|")
    case(bad, "(a?){3}", "aXbXc", "0-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5")
    split(bad, "(?u)\\b\\w+\\b", "foo.bar@example.com, baz@qux.org", 3, "0:|1:.|25:@example.com, baz@qux.org|")
    split(bad, "[\\\\]", "xyzzy", 3, "5:xyzzy|")
    case0(bad, "(a*)*b", "aaa", "")
    split(bad, "[^日本語]+", "abc", 0, "0:|0:|")
    case(bad, "(?-i)a", "日本語のテキスト", "")
    case(bad, "$", "emoji 😀 test 😀😀", "24-24")
    split(bad, "\"[^\"]*\"", "\n", 3, "1:\n|")
    case(bad, "(?s)a.c", "xyzzy", "")
    split(bad, ".*", "aaaaaaaaaaaab", 0, "0:|0:|")
    case(bad, "(a*)(a+)", "word1 word2  word3", "")
    split(bad, "(?x) a b c ", "été café", 0, "11:été café|")
    sub(bad, "(?i)ж+", "ab\r\ncd\r\n", "$$", 0, "ab\r\ncd\r\n")
    case(bad, "(?:a|b)*?c", "aaaaaaaaaaaab", "")
    split(bad, "(a+|b+)*c", "", 0, "0:|")
    split(bad, "(?u)\\w+", "", 3, "0:|")
    case(bad, "(?i)ΑΒΓ", "aXbxAB", "")
    case(bad, "日本", "<a><b></b></a>", "")
    sub(bad, "\\z", "\n\n", "$", 2, "\n\n$")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "a,b;c d", "4-7,4-5,6-7")
    case(bad, "a\\+b", "abab", "")
    split(bad, "a", "The quick brown fox jumps", 0, "25:The quick brown fox jumps|")
}

fn groupe_6(bad: &mut i64) {
    case(bad, "(\\w+) (\\w+)", "Привет Мир", "")
    sub(bad, "(a)|b", "word1 word2  word3", "<$0>", 1, "word1 word2  word3")
    split(bad, "$", "Привет Мир", 0, "19:Привет Мир|0:|")
    split(bad, "\\(a\\)", "emoji 😀 test 😀😀", 3, "24:emoji 😀 test 😀😀|")
    case(bad, "", "", "0-0")
    case(bad, "a$", "a1b22c333", "")
    sub(bad, "..", "abc", "${}", 2, "${}c")
    sub(bad, "()", "aXbXc", "[$k=$v]", 0, "[=]a[=]X[=]b[=]X[=]c[=]")
    sub(bad, "(?:a?){3}", "word1 word2  word3", "${n}${m}", 1, "word1 word2  word3")
    split(bad, "[]a]", "((a)(b))", 2, "2:((|5:)(b))|")
    case(bad, "(a)(b)?(c)?", "0123456789", "")
    case(bad, "\\d{1,3}", "aaa", "")
    sub(bad, "a{3}", "abc", "$1a", 0, "abc")
    case(bad, "(a|aa)+b", "日本語のテキスト", "")
    split(bad, "(?:)", "abc", 2, "0:|3:abc|")
    case(bad, "(a|a)*b", "aaa", "")
    case(bad, "a$", "aaa", "2-3")
    split(bad, "(?m)^\\s*#.*$", "aXbXc", 0, "5:aXbXc|")
    split(bad, "(ab){0,2}c", "hello,world,,end", 0, "16:hello,world,,end|")
    case(bad, "\"[^\"]*\"", "line1\nline2\r\nline3\n", "")
    split(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "foo.bar@example.com, baz@qux.org", 2, "32:foo.bar@example.com, baz@qux.org|")
    case(bad, "\\b\\d+\\b", "foo bar baz", "")
    split(bad, "(\\w)(\\w)?", "_under_score9", 2, "0:|11:nder_score9|")
    case(bad, "a{0,}", "abc", "0-1;2-2;3-3")
    case(bad, "(?i)x+", "abababababababababababab", "")
    case(bad, "(?x) a  # commentaire\n b", "aXbxAB", "")
    sub(bad, "(ab){0,2}c", "aaa", "é$0😀", 0, "aaa")
    split(bad, "(a|b)*c", "abcabc", 3, "0:|0:|0:|")
    case(bad, "(a+?)(a*)", "a", "0-1,0-1,1-1")
    split(bad, "^a", "2024-05-17 and 1999-12-31", 0, "25:2024-05-17 and 1999-12-31|")
    case(bad, "\\n", "abc", "")
    sub(bad, "(?u)\\b\\w+\\b", "foo.bar@example.com, baz@qux.org", "$1a", 2, ".@example.com, baz@qux.org")
    sub(bad, "ss", "a-b_c.d", "é$0😀", 0, "a-b_c.d")
    split(bad, "[😀]+", "aaa", 0, "3:aaa|")
    split(bad, "a{0,}", "abababababababababababab", 3, "0:|1:b|21:babababababababababab|")
    split(bad, "(a?){6}a{6}", "abababababababababababab", 2, "24:abababababababababababab|")
    split(bad, "(?x)\\ a", "abcabc", 0, "6:abcabc|")
    case(bad, "(?x)[ab] c", "aaa", "")
    sub(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "\n\n", "<$0>", 0, "\n\n")
    sub(bad, "((a)|(b))+", "\n", "$0$0", 0, "\n")
    sub(bad, "(?m)^", "2024-05-17 and 1999-12-31", "$m/$d/$y", 0, "//2024-05-17 and 1999-12-31")
    case(bad, "\\Aa", "((a)(b))", "")
    case(bad, "(?u)\\B", "abc", "1-1;2-2")
    case(bad, "[[:upper:]][[:lower:]]*", "tab\tsep\tvalues", "")
    split(bad, "b", "ab\r\ncd\r\n", 2, "1:a|6:\r\ncd\r\n|")
    sub(bad, "\\\\", "tab\tsep\tvalues", "é$0😀", 2, "tab\tsep\tvalues")
    case(bad, "[^\\s]+", "ab\r\ncd\r\n", "0-2;4-6")
    case(bad, "[\\\\]", "emoji 😀 test 😀😀", "")
    split(bad, "(ab)*", "2024-05-17 and 1999-12-31", 0, "0:|1:2|1:0|1:2|1:4|1:-|1:0|1:5|1:-|1:1|1:7|1: |1:a|1:n|1:d|1: |1:1|1:9|1:9|1:9|1:-|1:1|1:2|1:-|1:3|1:1|0:|")
    case(bad, "\\w+", "", "")
    split(bad, "bar", "a1b22c333", 2, "9:a1b22c333|")
    case(bad, "(ab){0,2}c", "hello,world,,end", "")
    case(bad, "[^日本語]+", "a-b_c.d", "0-7")
    case(bad, "(?u)\\w", "aXbxAB", "0-1;1-2;2-3;3-4;4-5;5-6")
    case(bad, "(?u)[\\w]+", "a,b;c d", "0-1;2-3;4-5;6-7")
    sub(bad, ".*?", "ab\r\ncd\r\n", "$0$0", 2, "ab\r\ncd\r\n")
    case(bad, "a", "The quick brown fox jumps", "")
    sub(bad, "[\\w.]+@[\\w.]+", "x=1, y=22; z=333", "${1}x", 2, "x=1, y=22; z=333")
    case(bad, "\\S+", "emoji 😀 test 😀😀", "0-5;6-10;11-15;16-24")
    case(bad, "^.*$", "hello,world,,end", "0-16")
}

fn groupe_7(bad: &mut i64) {
    split(bad, "(a*)*c", "foo bar baz", 0, "11:foo bar baz|")
    case(bad, "[^[:alpha:]]+", "banana", "")
    split(bad, "((a)b)", "((a)(b))", 2, "8:((a)(b))|")
    sub(bad, "(?i)[^a]", "x=1, y=22; z=333", "$1-$2", 0, "----------------")
    split(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "aaa", 0, "0:|0:|")
    case(bad, "a{2,}?", "\n", "")
    sub(bad, "(?m)$", "2024-05-17 and 1999-12-31", "$9", 0, "2024-05-17 and 1999-12-31")
    case(bad, "(?ms)^.*$", "aXbXc", "0-5")
    case(bad, "(?s).*", "été café", "0-11")
    split(bad, "(?x) a  # commentaire\n b", "a1b22c333", 2, "9:a1b22c333|")
    case(bad, "(?i)(a)(b)", "<a><b></b></a>", "")
    split(bad, "\\w{3}", "hello,world,,end", 3, "0:|3:lo,|7:ld,,end|")
    sub(bad, "a$", "a1b22c333", "[$k=$v]", 1, "a1b22c333")
    split(bad, "\\B", "", 0, "0:|0:|")
    case(bad, "^.*$", "a-b_c.d", "0-7")
    split(bad, "(?u)\\B", "foo bar baz", 3, "1:f|1:o|9:o bar baz|")
    case(bad, "a+?", "a\nb\n", "0-1")
    sub(bad, "[[:space:]]+", "\n", "$", 1, "$")
    case(bad, "[^]a]", "aXbxAB", "1-2;2-3;3-4;4-5;5-6")
    sub(bad, "[\\\\]", "line1\nline2\r\nline3\n", "$", 1, "line1\nline2\r\nline3\n")
    case(bad, "(?ms)^.*$", "aaa", "0-3")
    case0(bad, "(a*)*c", "foo bar baz", "")
    case(bad, "\\w{3}", "hello,world,,end", "0-3;6-9;13-16")
    case(bad, "[[:alpha:]]+", "ab\r\ncd\r\n", "0-2;4-6")
    case(bad, "(?u)\\B", "foo bar baz", "1-1;2-2;5-5;6-6;9-9;10-10")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "abc", "αβγ ΑΒΓ", "")
    case(bad, "(?m)a$", "abcabc", "")
    case(bad, "(?:\\w+\\s){2}", "日本語のテキスト", "")
    sub(bad, "|a", "emoji 😀 test 😀😀", "$$", 2, "$e$moji 😀 test 😀😀")
    case(bad, "(?s).*", "a", "0-1")
    sub(bad, "\\u00e9", "Mississippi", "$0$0", 0, "Mississippi")
    case(bad, "a\\+b", "abababababababababababab", "")
    case(bad, "(?m)^.*$", "a-b_c.d", "0-7")
    split(bad, "\\d{1,3}", "aaa", 0, "3:aaa|")
    case(bad, "(\\w)(\\w)?", "abababababababababababab", "0-2,0-1,1-2;2-4,2-3,3-4;4-6,4-5,5-6;6-8,6-7,7-8;8-10,8-9,9-10;10-12,10-11,11-12;12-14,12-13,13-14;14-16,14-15,15-16;16-18,16-17,17-18;18-20,18-19,19-20;20-22,20-21,21-22;22-24,22-23,23-24")
    case(bad, "[a-c]+", "a,b;c d", "0-1;2-3;4-5")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "aaa", "")
    sub(bad, "(ab){0,2}c", "abab", "$", 0, "abab")
    split(bad, "(a|b)*c", "αβγ ΑΒΓ", 2, "13:αβγ ΑΒΓ|")
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abab", "")
    split(bad, "\\d+", "aXbxAB", 0, "6:aXbxAB|")
    split(bad, "(|a)", "emoji 😀 test 😀😀", 3, "0:|1:e|23:moji 😀 test 😀😀|")
    sub(bad, "(?m)\\Aa", "abababababababababababab", "[$1]", 2, "[]bababababababababababab")
    case(bad, "(?i)straße", "ab\r\ncd\r\n", "")
    case(bad, "bar", "a1b22c333", "")
    case(bad, "a{2}", "banana", "")
    case(bad, "a|ab|abc", "Mississippi", "")
    case(bad, "(((a)))", "The quick brown fox jumps", "")
    case(bad, "(?i)É", "abcabc", "")
    split(bad, "\\s*\\d+\\s*", "ab\r\ncd\r\n", 2, "8:ab\r\ncd\r\n|")
    sub(bad, "[é-ü]+", "", "${}", 0, "")
    split(bad, "(a|b)+?", "emoji 😀 test 😀😀", 0, "24:emoji 😀 test 😀😀|")
    case(bad, "|", "été café", "0-0;2-2;3-3;5-5;6-6;7-7;8-8;9-9;11-11")
    case(bad, "\\z", "line1\nline2\r\nline3\n", "19-19")
    split(bad, "[é-ü]+", "", 0, "0:|")
    case(bad, "(?m)^(\\w+)$", "Mississippi", "0-11,0-11")
    split(bad, "((a)|(b))+", "tab\tsep\tvalues", 3, "1:t|6:\tsep\tv|4:lues|")
    split(bad, "^abc$", "((a)(b))", 0, "8:((a)(b))|")
    case(bad, "[a-zA-Z]+", "aaa", "0-3")
}

fn groupe_8(bad: &mut i64) {
    case(bad, "\\u00e9", "\n\n", "")
    case(bad, "[\\x41-\\x43]", "banana", "")
    split(bad, "(|a)", "Mississippi", 3, "0:|1:M|10:ississippi|")
    case(bad, "(?i)ж+", "banana", "")
    sub(bad, "a+", "word1 word2  word3", "$$", 2, "word1 word2  word3")
    case(bad, "(?i)[^a]", "a\nb\n", "1-2;2-3;3-4")
    case(bad, "\\s+", "emoji 😀 test 😀😀", "5-6;10-11;15-16")
    case(bad, "(?s)a.c", "abcabc", "0-3;3-6")
    sub(bad, "[é-ü]+", "line1\nline2\r\nline3\n", "[$1]", 1, "line1\nline2\r\nline3\n")
    sub(bad, "[\\x41-\\x43]", "abababababababababababab", "${0}!", 0, "abababababababababababab")
    case(bad, "[a\\-z]", "word1 word2  word3", "")
    case(bad, "b", "ab\r\ncd\r\n", "1-2")
    split(bad, "(.)(.)(.)", "foo bar baz", 0, "0:|0:|0:|2:az|")
    case(bad, "ab", "tab\tsep\tvalues", "1-3")
    case(bad, "(?m)^(\\w+)$", "The quick brown fox jumps", "")
    case(bad, "(?u)\\w+", "mixed 日本 and abc 123", "0-5;6-12;13-16;17-20;21-24")
    case(bad, "a{2,3}", "The quick brown fox jumps", "")
    case(bad, "ss", "Mississippi", "2-4;5-7")
    case(bad, "[é-ü]+", "", "")
    case(bad, "(a|)", "a,b;c d", "0-1,0-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7")
    case(bad, "a??", "2024-05-17 and 1999-12-31", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25")
    case(bad, "(\\d+)(?:px|em|%)", "tab\tsep\tvalues", "")
    split(bad, "(|a)", "_under_score9", 0, "0:|1:_|1:u|1:n|1:d|1:e|1:r|1:_|1:s|1:c|1:o|1:r|1:e|1:9|0:|")
    split(bad, "[\\x41-\\x43]", "ab\r\ncd\r\n", 3, "8:ab\r\ncd\r\n|")
    case0(bad, "(a*?)*?b", "", "")
    case(bad, "a{0}", "The quick brown fox jumps", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25")
    case(bad, "(?i)\\w+", "The quick brown fox jumps", "0-3;4-9;10-15;16-19;20-25")
    split(bad, "(f)(o)(o)", "mixed 日本 and abc 123", 0, "24:mixed 日本 and abc 123|")
    sub(bad, "\\\\", "aaaaaaaaaaaab", "${}", 2, "aaaaaaaaaaaab")
    case(bad, "(a?){3}", "x=1, y=22; z=333", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14;15-15,15-15;16-16,16-16")
    case(bad, "[^]a]", "banana", "0-1;2-3;4-5")
    case(bad, "a??", "tab\tsep\tvalues", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14")
    case(bad, "(\\w+) (\\w+)", "mixed 日本 and abc 123", "13-20,13-16,17-20")
    sub(bad, "(a)(b)?(c)?", "0123456789", "$", 1, "0123456789")
    case(bad, "(?:)", "abc", "0-0;1-1;2-2;3-3")
    case(bad, "a{2,3}", "x=1, y=22; z=333", "")
    case(bad, "a*", "a-b_c.d", "0-1;2-2;3-3;4-4;5-5;6-6;7-7")
    case(bad, "(?m)a\\z", "abab", "")
    sub(bad, "a?", "a,b;c d", "${1}x", 1, "x,b;c d")
    split(bad, "a{2,3}", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    split(bad, "a{2,}?", "été café", 0, "11:été café|")
    case(bad, "(?i)É", "line1\nline2\r\nline3\n", "")
    split(bad, "(?P<n>a)|(?P<m>b)", "x=1, y=22; z=333", 2, "16:x=1, y=22; z=333|")
    case(bad, "(a|a)*b", "aXbxAB", "2-3,_")
    case(bad, "bar", "((a)(b))", "")
    case(bad, "(?:)", "\n\n", "0-0;1-1;2-2")
    sub(bad, "(?u)\\B", "ab\r\ncd\r\n", "$1a", 0, "ab\r\ncd\r\n")
    sub(bad, "(?s)a.*?c", "((a)(b))", "a${b", 0, "((a)(b))")
    case(bad, "(?m)^$", "ab\r\ncd\r\n", "8-8")
    split(bad, "(.*)(\\d+)", "0123456789", 0, "0:|0:|")
    sub(bad, "\\w+@\\w+\\.\\w+", "\n", "[$k=$v]", 1, "\n")
    case(bad, "\\b(\\w+)\\s+x\\b", "_under_score9", "")
    split(bad, "(\\w+\\s?)*$", "  padded  ", 3, "10:  padded  |0:|")
    split(bad, "(?m)^", "word1 word2  word3", 3, "0:|18:word1 word2  word3|")
    sub(bad, "\\Aabc\\z", "aaa", "${n}${m}", 2, "aaa")
    split(bad, "(f)(o)(o)", "été café", 0, "11:été café|")
    case(bad, "(?u)\\s+", "été café", "5-6")
    case(bad, "(?m)$", "été café", "11-11")
    case(bad, "(a)|(b)", "\n", "")
    sub(bad, "a||b", "  padded  ", "x$y", 0, "x x xpxdxdxexdx x x")
}

fn groupe_9(bad: &mut i64) {
    case(bad, "a|", "_under_score9", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13")
    split(bad, "(?i)(a)(b)", "aaa", 3, "3:aaa|")
    split(bad, "a{2,}?", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "\\u00e9", "x=1, y=22; z=333", "")
    case(bad, "(?i)ΑΒΓ", "a,b;c d", "")
    sub(bad, "a.c", "emoji 😀 test 😀😀", "$$", 0, "emoji 😀 test 😀😀")
    case(bad, "an", "abc", "")
    case(bad, "(?u)\\W+", "word1 word2  word3", "5-6;11-13")
    case(bad, "(?i)A", "αβγ ΑΒΓ", "")
    split(bad, "b", "hello,world,,end", 0, "16:hello,world,,end|")
    case(bad, "((a)b)", "aXbxAB", "")
    case(bad, "(?s).", "\n", "0-1")
    case(bad, "(a|b)+?", "aXbXc", "0-1,0-1;2-3,2-3")
    case(bad, "[^\\n]+", "0123456789", "0-10")
    case(bad, "a{2,3}", "0123456789", "")
    split(bad, "(a+)*$", "2024-05-17 and 1999-12-31", 2, "25:2024-05-17 and 1999-12-31|0:|")
    case(bad, "", "<a><b></b></a>", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14")
    case(bad, ".", "a", "0-1")
    split(bad, "\\(a\\)", "Mississippi", 2, "11:Mississippi|")
    case(bad, "\\b\\d+\\b", "a,b;c d", "")
    split(bad, "^abc$", "tab\tsep\tvalues", 0, "14:tab\tsep\tvalues|")
    split(bad, "(?m)^.*$", "a-b_c.d", 2, "0:|0:|")
    case(bad, "a.*?c", "a\nb\n", "")
    case(bad, "[\\d]+", "<a><b></b></a>", "")
    sub(bad, "(?u)\\d+", "Mississippi", "<$0>", 2, "Mississippi")
    case(bad, "(?i)a(?s).b", "word1 word2  word3", "")
    case(bad, ".*?", "0123456789", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10")
    case(bad, "(a|a)*b", "foo.bar@example.com, baz@qux.org", "4-5,_;21-22,_")
    sub(bad, "(?m)$", "foo.bar@example.com, baz@qux.org", "[$1]", 0, "foo.bar@example.com, baz@qux.org[]")
    sub(bad, "(?im)^a$", "aXbxAB", "${n}${m}", 2, "aXbxAB")
    case(bad, "a{0,}", "((a)(b))", "0-0;1-1;2-3;4-4;5-5;6-6;7-7;8-8")
    case(bad, "a*?", "aaaaaaaaaaaab", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13")
    case(bad, "bar", "_under_score9", "")
    case(bad, "(a+)+", "a1b22c333", "0-1,0-1")
    split(bad, "\\b\\w+\\b", "0123456789", 2, "0:|0:|")
    case(bad, "(?i)é", "mixed 日本 and abc 123", "")
    sub(bad, "a\\+b", "abababababababababababab", "[$1]", 0, "abababababababababababab")
    split(bad, "(?i:a)(?-i:b)", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    case(bad, "x", "  padded  ", "")
    case(bad, "(((a)))", "2024-05-17 and 1999-12-31", "11-12,11-12,11-12,11-12")
    sub(bad, "\\*", "\n\n", "${n}${m}", 2, "\n\n")
    sub(bad, "(?i)straße", "emoji 😀 test 😀😀", "a${b", 0, "emoji 😀 test 😀😀")
    case(bad, "^$", "<a><b></b></a>", "")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "abc", "")
    case(bad, "\\S+", "word1 word2  word3", "0-5;6-11;13-18")
    split(bad, "a.*c", "abc", 0, "0:|0:|")
    split(bad, "\\d{4}-\\d{2}-\\d{2}", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
    split(bad, "(ab){0,2}c", "<a><b></b></a>", 3, "14:<a><b></b></a>|")
    case(bad, "\\s+", "abc", "")
    case(bad, "(a|a)*b", "line1\nline2\r\nline3\n", "")
    split(bad, "\\w+@\\w+\\.\\w+", "a\nb\n", 2, "4:a\nb\n|")
    case(bad, "a\\z", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "a||b", "banana", "0-0;1-2;3-4;5-6")
    case(bad, "abc", "a-b_c.d", "")
    case(bad, "[]a]", "2024-05-17 and 1999-12-31", "11-12")
    case(bad, "[^a]", "a\nb\n", "1-2;2-3;3-4")
    case(bad, "(a+|b+)*c", "Mississippi", "")
    sub(bad, "(a|a)*b", "line1\nline2\r\nline3\n", "[$k=$v]", 0, "line1\nline2\r\nline3\n")
    sub(bad, "[^a-c]+", "a1b22c333", "<$0>", 2, "a<1>b<22>c333")
    case(bad, "[\\\\]", "((a)(b))", "")
}

fn groupe_10(bad: &mut i64) {
    case(bad, "a$", "a", "0-1")
    sub(bad, "^(.*)\\n", "abcabc", "x$y", 2, "abcabc")
    case(bad, "(a+)+", "word1 word2  word3", "")
    split(bad, "(?-i)a", "hello,world,,end", 0, "16:hello,world,,end|")
    split(bad, "(?u)(\\w+)\\s+(\\w+)", "abc", 2, "3:abc|")
    case(bad, ".*", "aaaaaaaaaaaab", "0-13")
    split(bad, "|", "xyzzy", 2, "0:|5:xyzzy|")
    case(bad, "\\D+", "aaa", "0-3")
    split(bad, "(a|aa)+b", "a,b;c d", 3, "7:a,b;c d|")
    case(bad, "\\w{2,}?", "a\nb\n", "")
    sub(bad, "(?u)\\d+", "aaa", "$$", 2, "aaa")
    sub(bad, "a|ab|abc", "abab", "$0$0", 2, "aabaab")
    sub(bad, ".{0,3}x", "<a><b></b></a>", "$0$0", 1, "<a><b></b></a>")
    case(bad, "(?x) a b c ", "日本語のテキスト", "")
    case(bad, "a", "a\nb\n", "0-1")
    split(bad, "(?i)[é]+", "<a><b></b></a>", 0, "14:<a><b></b></a>|")
    sub(bad, "(?i)A", "αβγ ΑΒΓ", "a${b", 2, "αβγ ΑΒΓ")
    case(bad, "a{0,1}", "a-b_c.d", "0-1;2-2;3-3;4-4;5-5;6-6;7-7")
    case(bad, "(?m)^$", "foo.bar@example.com, baz@qux.org", "")
    split(bad, "(a*)(a+)", "word1 word2  word3", 2, "18:word1 word2  word3|")
    case(bad, "a|", "aaa", "0-1;1-2;2-3")
    split(bad, "(?i)\\w+", "tab\tsep\tvalues", 0, "0:|1:\t|1:\t|0:|")
    case(bad, "\\A", "abc", "0-0")
    case(bad, "((a)|(b))+", "aaa", "0-3,2-3,2-3,_")
    case(bad, "\\bfoo\\b", "abcabc", "")
    case(bad, "(a|ab)(c|bcd)(d*)", "x=1, y=22; z=333", "")
    sub(bad, "日本", "", "$9", 0, "")
    case(bad, "(a*)b", "((a)(b))", "5-6,5-5")
    case(bad, "(?u)\\W+", "aXbXc", "")
    sub(bad, "a", "((a)(b))", "$1a", 1, "(()(b))")
    case(bad, "(a|b)*", "日本語のテキスト", "0-0,_;3-3,_;6-6,_;9-9,_;12-12,_;15-15,_;18-18,_;21-21,_;24-24,_")
    split(bad, "(?x) a | b ", "aaa", 0, "0:|0:|0:|0:|")
    case(bad, "[^\\s]+", "abc", "0-3")
    split(bad, "(a|b)+?", "aXbXc", 2, "0:|4:XbXc|")
    case(bad, "(?im)^a$", "aXbxAB", "")
    sub(bad, "[[:punct:]]", "((a)(b))", "$$", 0, "$$a$$b$$")
    case(bad, "(a|)", "aaa", "0-1,0-1;1-2,1-2;2-3,2-3")
    split(bad, "(?x)[ab] c", "abcabc", 3, "1:a|1:a|0:|")
    split(bad, "(?:a?){5}a{5}", "a,b;c d", 3, "7:a,b;c d|")
    split(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "\n\n", 3, "2:\n\n|")
    case(bad, "[\\w.]+", "aaa", "0-3")
    case(bad, "a{2,3}", "a-b_c.d", "")
    sub(bad, "(?i)[а-я]+", "0123456789", "$9", 1, "0123456789")
    split(bad, "(?:)", "abcabc", 2, "0:|6:abcabc|")
    case(bad, "(ab){0,2}c", "aaa", "")
    case(bad, "\\x41", "abab", "")
    sub(bad, "[^日本語]+", "mixed 日本 and abc 123", "x$y", 1, "x日本 and abc 123")
    case(bad, "(a)|b", "word1 word2  word3", "")
    case(bad, "[^\\n]+", "Привет Мир", "0-19")
    case(bad, "\\d{1,3}", "_under_score9", "12-13")
    case(bad, "[[:alpha:]]+", "\n\n", "")
    case(bad, "(?m)$", "xyzzy", "5-5")
    case(bad, "(?i)(?-i)a", "<a><b></b></a>", "1-2;12-13")
    split(bad, "\\d{1,3}", "foo bar baz", 0, "11:foo bar baz|")
    case(bad, "(?ms)^.*$", "line1\nline2\r\nline3\n", "0-19")
    sub(bad, "[a-z0-9_]+", "_under_score9", "${0}!", 0, "_under_score9!")
    sub(bad, "(?m)^", "a1b22c333", "${0}!", 0, "!a1b22c333")
    case(bad, "[\\w.]+@[\\w.]+", "abc", "")
    case(bad, "(?i:a)(?-i:b)", "Привет Мир", "")
    case(bad, "(a|b)*c", "été café", "6-7,_")
}

fn groupe_11(bad: &mut i64) {
    split(bad, "^abc$", "line1\nline2\r\nline3\n", 0, "19:line1\nline2\r\nline3\n|")
    sub(bad, "[a\\-z]", "été café", "$9", 2, "été cfé")
    case(bad, "(\\d+)-(\\d+)", "aaa", "")
    split(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "abc", 0, "3:abc|")
    split(bad, "[\\w.]+@[\\w.]+", "aaa", 0, "3:aaa|")
    split(bad, "[[:alnum:]_]+", "aaaaaaaaaaaab", 2, "0:|0:|")
    case(bad, "(ab){1,2}", "<a><b></b></a>", "")
    case(bad, "(?i)ΑΒΓ", "aaa", "")
    sub(bad, "\\A", "foo bar baz", "$$", 1, "$foo bar baz")
    split(bad, "(\\d+)-(\\d+)", "mixed 日本 and abc 123", 0, "24:mixed 日本 and abc 123|")
    case(bad, "(a|b|ab)*c", "x=1, y=22; z=333", "")
    sub(bad, "\\Aa", "abcabc", "${n}${m}", 1, "bcabc")
    case(bad, "(?u)\\d+", "0123456789", "0-10")
    case(bad, "(a+)+b", "αβγ ΑΒΓ", "")
    case(bad, "(a|b)(c|d)?e?", "<a><b></b></a>", "1-2,1-2,_;4-5,4-5,_;8-9,8-9,_;12-13,12-13,_")
    sub(bad, "\\W+", "emoji 😀 test 😀😀", "$1a", 1, "emojitest 😀😀")
    split(bad, "a|b|c", "xyzzy", 2, "5:xyzzy|")
    sub(bad, "a|", "_under_score9", "$1-$2", 0, "-_-u-n-d-e-r-_-s-c-o-r-e-9-")
    case(bad, "(ab){1,2}", "  padded  ", "")
    case(bad, "[abc]", "The quick brown fox jumps", "7-8;10-11")
    case(bad, ".*", "aaa", "0-3")
    case(bad, "a||b", "abc", "0-1;2-2;3-3")
    sub(bad, "(?i)[^a]", "ab\r\ncd\r\n", "$9", 0, "a")
    case(bad, "|a", "((a)(b))", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8")
    sub(bad, "\\.", "x=1, y=22; z=333", "$1a", 0, "x=1, y=22; z=333")
    split(bad, "(\\w+) (\\w+)", "aaa", 2, "3:aaa|")
    case(bad, "(|a)", "Mississippi", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11")
    case(bad, ".{0,3}x", "abc", "")
    case(bad, "(?m)^(\\w+)$", "\n\n", "")
    case(bad, "(?:a|b)*?c", "word1 word2  word3", "")
    case(bad, "(?i)(a)(b)", "aaa", "")
    case(bad, "(a|(b))*", "a,b;c d", "0-1,0-1,_;2-3,2-3,2-3;4-4,_,_;5-5,_,_;6-6,_,_;7-7,_,_")
    case(bad, "foo|foobar", "日本語のテキスト", "")
    case(bad, "a??", "foo.bar@example.com, baz@qux.org", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24;25-25;26-26;27-27;28-28;29-29;30-30;31-31;32-32")
    split(bad, "\\$\\{(\\w+)\\}", "emoji 😀 test 😀😀", 0, "24:emoji 😀 test 😀😀|")
    case(bad, "", "a1b22c333", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9")
    case(bad, "[a-c]+", "The quick brown fox jumps", "7-8;10-11")
    case(bad, "[a-z0-9_]+", "_under_score9", "0-13")
    case(bad, "(?u)\\d+", "mixed 日本 and abc 123", "21-24")
    case(bad, "(?i)straße", "  padded  ", "")
    case(bad, "a+?", "\n", "")
    sub(bad, "..", "0123456789", "${0}!", 1, "01!23456789")
    case(bad, "(?i)x+", "foo.bar@example.com, baz@qux.org", "9-10;27-28")
    sub(bad, "(\\d+)(?:px|em|%)", "x=1, y=22; z=333", "<$0>", 0, "x=1, y=22; z=333")
    case(bad, "(?u)\\b\\w+\\b", "aaa", "0-3")
    case(bad, "..", "ab\r\ncd\r\n", "0-2;4-6")
    sub(bad, "a+", "été café", "[$k=$v]", 0, "été c[=]fé")
    split(bad, "(?:a|b)*?c", "été café", 0, "6:été |4:afé|")
    case(bad, "(a+)+b", "aaa", "")
    case(bad, "(a|b)*", "ab\r\ncd\r\n", "0-2,1-2;3-3,_;4-4,_;5-5,_;6-6,_;7-7,_;8-8,_")
    case(bad, "[^abc]", "αβγ ΑΒΓ", "0-2;2-4;4-6;6-7;7-9;9-11;11-13")
    sub(bad, "\\s+", "abc", "${1}x", 0, "abc")
    sub(bad, "foo", "abc", "${1}x", 2, "abc")
    split(bad, "[a-]", "0123456789", 0, "10:0123456789|")
    case(bad, "(?:a?){5}a{5}", "abc", "")
    case(bad, "[a-c]+", "xyzzy", "")
    case(bad, "(ab)*?c", "été café", "6-7,_")
    case(bad, "(?:a?){3}", "word1 word2  word3", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18")
    split(bad, "(?m)^\\s*#.*$", "The quick brown fox jumps", 2, "25:The quick brown fox jumps|")
    split(bad, "abc", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
}

fn groupe_12(bad: &mut i64) {
    split(bad, "\\$\\{(\\w+)\\}", "αβγ ΑΒΓ", 0, "13:αβγ ΑΒΓ|")
    split(bad, "a??", "((a)(b))", 0, "0:|1:(|1:(|1:a|1:)|1:(|1:b|1:)|1:)|0:|")
    case(bad, "(?s).{2}", "ab\r\ncd\r\n", "0-2;2-4;4-6;6-8")
    sub(bad, "(?u)\\b\\w+\\b", "hello,world,,end", "${1}x", 2, "x,x,,end")
    case(bad, "(a+)*$", "aXbxAB", "6-6,_")
    sub(bad, "abc", "tab\tsep\tvalues", "<$0>", 2, "tab\tsep\tvalues")
    sub(bad, "(a+)+", "  padded  ", "${}", 2, "  p${}dded  ")
    split(bad, "[\\w.]+@[\\w.]+", "ab\r\ncd\r\n", 3, "8:ab\r\ncd\r\n|")
    case(bad, "abc|abd|ab", "  padded  ", "")
    case(bad, "\\W+", "été café", "0-2;3-6;9-11")
    case(bad, "(x+x+)+y", "line1\nline2\r\nline3\n", "")
    case0(bad, "(a*?)*?b", "aaa", "")
    case(bad, "(?m)^", "word1 word2  word3", "0-0")
    case(bad, "(?i)ж+", "  padded  ", "")
    case(bad, "(a|ab)(c|bcd)(d*)", "<a><b></b></a>", "")
    case(bad, "a(?i:b)c", "  padded  ", "")
    sub(bad, "a{0,}", "abababababababababababab", "${0}!", 0, "a!ba!ba!ba!ba!ba!ba!ba!ba!ba!ba!ba!b!")
    split(bad, "(\\w+) (\\w+)", "日本語のテキスト", 3, "24:日本語のテキスト|")
    case(bad, "(.*a){5}", "xyzzy", "")
    split(bad, "(?u)\\w+", "aaa", 2, "0:|0:|")
    case(bad, "[^abc]", "abab", "")
    sub(bad, "(ab)+", "emoji 😀 test 😀😀", "$1-$2", 1, "emoji 😀 test 😀😀")
    case(bad, "[^日本語]+", "a1b22c333", "0-9")
    split(bad, "(a*?)*?b", "line1\nline2\r\nline3\n", 0, "19:line1\nline2\r\nline3\n|")
    sub(bad, "(a+?)(a*)", "Mississippi", "$1a", 2, "Mississippi")
    case(bad, "(x+x+)+y", "αβγ ΑΒΓ", "")
    case(bad, "(?:a|b)*?c", "abcabc", "0-3;3-6")
    case(bad, "(\\d+)-(\\d+)", "hello,world,,end", "")
    sub(bad, "\\*", "αβγ ΑΒΓ", "${}", 0, "αβγ ΑΒΓ")
    sub(bad, "(?i)[é]+", "abc", "$", 0, "abc")
    case(bad, "a||b", "a1b22c333", "0-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9")
    case(bad, "[\\\\]", "aaaaaaaaaaaab", "")
    split(bad, "(ab){1,2}", "abababababababababababab", 2, "0:|20:abababababababababab|")
    split(bad, "a|b|c", "a,b;c d", 0, "0:|1:,|1:;|2: d|")
    case(bad, "foo|foobar", "été café", "")
    sub(bad, "a{2,}?", "\n\n", "${n}${m}", 0, "\n\n")
    case(bad, "a{0}", "aaa", "0-0;1-1;2-2;3-3")
    case(bad, "\\t", "line1\nline2\r\nline3\n", "")
    sub(bad, "(a|ab)(c|bcd)(d*)", "<a><b></b></a>", "a${b", 0, "<a><b></b></a>")
    sub(bad, "a\\+b", "aaa", "$1a", 2, "aaa")
    case(bad, "a+", "aaa", "0-3")
    case(bad, "a\\+b", "", "")
    split(bad, "\\*", "emoji 😀 test 😀😀", 3, "24:emoji 😀 test 😀😀|")
    case(bad, "(a)|b", "abc", "0-1,0-1;1-2,_")
    sub(bad, "(a|ab)(c|bcd)(d*)", "xyzzy", "$1-$2", 0, "xyzzy")
    split(bad, "(a|b|ab)*c", "x=1, y=22; z=333", 2, "16:x=1, y=22; z=333|")
    split(bad, "\\Aa", "aXbxAB", 0, "0:|5:XbxAB|")
    case(bad, "[\\s,;]+", "été café", "5-6")
    case(bad, "[\\d]+", "x=1, y=22; z=333", "2-3;7-9;13-16")
    case(bad, "(?:^|,)(\"(?:[^\"]|\"\")*\"|[^,]*)", "\n", "0-1,0-1")
    case(bad, "a|", "word1 word2  word3", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18")
    sub(bad, "(?is)A.C", "abc", "x$y", 0, "x")
    split(bad, "(a)?(b)?(c)?", "((a)(b))", 2, "0:|8:((a)(b))|")
    case(bad, "(?i)é", "aXbXc", "")
    sub(bad, "(?i:a)(?-i:b)", "été café", "$", 1, "été café")
    sub(bad, "\\S+", "word1 word2  word3", "$m/$d/$y", 2, "// //  word3")
    sub(bad, "\\n", "abc", "$", 0, "abc")
    case(bad, "(?s)a.c", "banana", "")
    split(bad, "a*", "aaaaaaaaaaaab", 2, "0:|1:b|")
    case(bad, "^abc$", "aaa", "")
}

fn groupe_13(bad: &mut i64) {
    case(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "0123456789", "")
    case(bad, "(?<y>\\d{4})-(?<m>\\d{2})-(?<d>\\d{2})", "\n\n", "")
    case(bad, "[a\\-z]", "Привет Мир", "")
    case(bad, "(a|b)*", "\n", "0-0,_;1-1,_")
    case(bad, "a*", "abc", "0-1;2-2;3-3")
    case(bad, "((a)b)", "x=1, y=22; z=333", "")
    case(bad, "(?i)x+", "emoji 😀 test 😀😀", "")
    case(bad, "(?m)^\\s*#.*$", "\n", "")
    sub(bad, "[abc]", "été café", "$0$0", 0, "été ccaafé")
    case(bad, "\\t", "aaa", "")
    split(bad, "|", "mixed 日本 and abc 123", 2, "0:|24:mixed 日本 and abc 123|")
    sub(bad, "[+-]?\\d+(?:\\.\\d+)?", "x=1, y=22; z=333", "<$0>", 2, "x=<1>, y=<22>; z=333")
    split(bad, "\\d{4}-\\d{2}-\\d{2}", "été café", 0, "11:été café|")
    case(bad, "[^\\n]+", "foo.bar@example.com, baz@qux.org", "0-32")
    split(bad, "(?i)[а-я]+", "aXbXc", 0, "5:aXbXc|")
    split(bad, "(?i)a(?s).b", "tab\tsep\tvalues", 3, "14:tab\tsep\tvalues|")
    split(bad, "(?x)[ab] c", "hello,world,,end", 0, "16:hello,world,,end|")
    split(bad, "a*b*c*", "xyzzy", 3, "0:|1:x|4:yzzy|")
    sub(bad, "(?i)[а-я]+", "hello,world,,end", "$1a", 1, "hello,world,,end")
    sub(bad, "a?", "_under_score9", "${0}!", 0, "!_!u!n!d!e!r!_!s!c!o!r!e!9!")
    split(bad, "[^]a]", "  padded  ", 0, "0:|0:|0:|1:a|0:|0:|0:|0:|0:|0:|")
    sub(bad, "[é-ü]+", "abc", "$m/$d/$y", 2, "abc")
    case(bad, "[[:alpha:]]+", "abcabc", "0-6")
    sub(bad, "(?i)\\w+", "emoji 😀 test 😀😀", "${}", 0, "${} 😀 ${} 😀😀")
    case(bad, "(?i)a(?s).b", "a1b22c333", "0-3")
    case(bad, "\\z", "Привет Мир", "19-19")
    sub(bad, "\\x{1F600}", "abc", "$9", 2, "abc")
    case(bad, "foobar|foo", "été café", "")
    sub(bad, "[a-c]+", "The quick brown fox jumps", "$", 0, "The qui$k $rown fox jumps")
    case(bad, "(?P<n>a)|(?P<m>b)", "aaaaaaaaaaaab", "0-1,0-1,_;1-2,1-2,_;2-3,2-3,_;3-4,3-4,_;4-5,4-5,_;5-6,5-6,_;6-7,6-7,_;7-8,7-8,_;8-9,8-9,_;9-10,9-10,_;10-11,10-11,_;11-12,11-12,_;12-13,_,12-13")
    case(bad, "(a)(?:b)(c)", "aXbxAB", "")
    case(bad, "((a)b)", "tab\tsep\tvalues", "1-3,1-3,1-2")
    case(bad, "(a|b)+?", "日本語のテキスト", "")
    case(bad, "(\\w+) (\\w+)", "word1 word2  word3", "0-11,0-5,6-11")
    split(bad, "(a+)+b", "a1b22c333", 2, "9:a1b22c333|")
    case(bad, "\\s*\\d+\\s*", "foo.bar@example.com, baz@qux.org", "")
    case(bad, "(ab)*?c", "aaa", "")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "αβγ ΑΒΓ", "")
    case(bad, "(?:a?){5}a{5}", "0123456789", "")
    case(bad, "[ab]{2,4}", "a", "")
    sub(bad, "[[:space:]]+", "abcabc", "${1}x", 0, "abcabc")
    split(bad, "(?:(a)|(b))+", "foo bar baz", 0, "4:foo |2:r |1:z|")
    sub(bad, "|", "mixed 日本 and abc 123", "$1a", 1, "mixed 日本 and abc 123")
    sub(bad, "(?:(a)|(b))+", "ab\r\ncd\r\n", "${0}!", 2, "ab!\r\ncd\r\n")
    case(bad, "(?:a+)+b", "aaa", "")
    case(bad, "a|b|c", "mixed 日本 and abc 123", "13-14;17-18;18-19;19-20")
    case(bad, "日本", "abc", "")
    sub(bad, "ab|cd|ef", "The quick brown fox jumps", "$", 0, "The quick brown fox jumps")
    case(bad, "[\\s,;]+", "hello,world,,end", "5-6;11-13")
    case(bad, "(a*)(b*)", "abc", "0-2,0-1,1-2;3-3,3-3,3-3")
    case(bad, "^", "a\nb\n", "0-0")
    sub(bad, "[\\s,;]+", "hello,world,,end", "é$0😀", 0, "helloé,😀worldé,,😀end")
    split(bad, ".*?", "aaa", 2, "0:|3:aaa|")
    case(bad, "[^]a]", "abc", "1-2;2-3")
    case(bad, "a{3}", "line1\nline2\r\nline3\n", "")
    case(bad, "a{2,}?", "aaa", "0-2")
    case(bad, "a.*?c", "hello,world,,end", "")
    split(bad, "(ab){2}", "a-b_c.d", 2, "7:a-b_c.d|")
    split(bad, "\\Bo", "_under_score9", 2, "9:_under_sc|3:re9|")
    case(bad, "(?i)é", "abc", "")
}

fn groupe_14(bad: &mut i64) {
    case(bad, "\\t", "tab\tsep\tvalues", "3-4;7-8")
    case(bad, "(?i)\\bfoo\\b", "ab\r\ncd\r\n", "")
    case(bad, "[^[:alpha:]]+", "2024-05-17 and 1999-12-31", "0-11;14-25")
    split(bad, "(?u)\\w", "banana", 0, "0:|0:|0:|0:|0:|0:|0:|")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "<a><b></b></a>", "")
    case(bad, "|a", "abc", "0-0;1-1;2-2;3-3")
    case(bad, "[^\\n]+", "aaa", "0-3")
    case(bad, "a*b*c*", "abc", "0-3")
    case(bad, "(?:(a)|(b))+", "banana", "0-2,1-2,0-1;3-4,3-4,_;5-6,5-6,_")
    case(bad, "(?i)ж+", "été café", "")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "0123456789", "")
    sub(bad, "(?P<n>a)|(?P<m>b)", "Привет Мир", "[$k=$v]", 0, "Привет Мир")
    case(bad, "(?i)(?-i)a", "abcabc", "0-1;3-4")
    case(bad, "(a+)+", "abcabc", "0-1,0-1;3-4,3-4")
    sub(bad, "(?s:.)(.)", "αβγ ΑΒΓ", "x$y", 1, "xγ ΑΒΓ")
    case(bad, "(ab)?", "abab", "0-2,0-2;2-4,2-4")
    case(bad, "(.*)(\\d+)", "0123456789", "0-10,0-9,9-10")
    split(bad, "(?m)^", "a", 0, "0:|1:a|")
    case(bad, "(?i)(a)(b)", "", "")
    sub(bad, "^$", "banana", "$1a", 2, "banana")
    split(bad, "😀", "_under_score9", 2, "13:_under_score9|")
    case(bad, ".+", "a,b;c d", "0-7")
    split(bad, "a|ab|abc", "<a><b></b></a>", 2, "1:<|12:><b></b></a>|")
    sub(bad, "(?:a{2}){2}", "aaa", "${0}!", 1, "aaa")
    case(bad, "^$", "", "0-0")
    case(bad, "(a|b|ab)*c", "Mississippi", "")
    sub(bad, "[\\x{1F600}-\\x{1F64F}]", "x=1, y=22; z=333", "a${b", 1, "x=1, y=22; z=333")
    sub(bad, "a*b*c*", "xyzzy", "$1-$2", 2, "-x-yzzy")
    split(bad, "a{2,3}", "line1\nline2\r\nline3\n", 2, "19:line1\nline2\r\nline3\n|")
    case(bad, "[[:upper:]][[:lower:]]*", "aaa", "")
    sub(bad, "\\u00e9", "abc", "[$1]", 0, "abc")
    sub(bad, "(?s).", "((a)(b))", "$1-$2", 2, "--a)(b))")
    case(bad, "((a)b)", "xyzzy", "")
    sub(bad, "(?i)[^a]", "banana", "é$0😀", 1, "éb😀anana")
    case(bad, "\\S+", "aaa", "0-3")
    case(bad, "\\w+@\\w+\\.\\w+", "aaa", "")
    case(bad, "a{2,}", "a1b22c333", "")
    case(bad, "#[0-9a-fA-F]{3,6}\\b", "mixed 日本 and abc 123", "")
    case(bad, "(?i)[é]+", "aaa", "")
    sub(bad, ".*?", "\n", "<$0>", 2, "<>\n<>")
    split(bad, "x*", "0123456789", 3, "0:|1:0|9:123456789|")
    case(bad, "(a+)+", "", "")
    case(bad, "\\Aabc\\z", "abc", "0-3")
    case(bad, "[[:upper:]][[:lower:]]*", "\n", "")
    split(bad, "(?:a|b)*?c", "_under_score9", 2, "8:_under_s|4:ore9|")
    split(bad, "a\\z", "aaa", 3, "2:aa|0:|")
    case(bad, "\\bab", "foo bar baz", "")
    case(bad, "(ab)+", "日本語のテキスト", "")
    case(bad, "^a", "xyzzy", "")
    case(bad, "(a*)(a+)", "mixed 日本 and abc 123", "13-14,13-13,13-14;17-18,17-17,17-18")
    case(bad, "(?i)(?-i)a", "aaaaaaaaaaaab", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12")
    case(bad, "(.)(.)(.)", "foo bar baz", "0-3,0-1,1-2,2-3;3-6,3-4,4-5,5-6;6-9,6-7,7-8,8-9")
    sub(bad, "ab", "a\nb\n", "$m/$d/$y", 2, "a\nb\n")
    case(bad, "\\s*\\d+\\s*", "αβγ ΑΒΓ", "")
    case(bad, "[a-z0-9_]+", "abab", "0-4")
    case(bad, "\\b\\w+\\b", "x=1, y=22; z=333", "0-1;2-3;5-6;7-9;11-12;13-16")
    split(bad, "\\z", "ab\r\ncd\r\n", 3, "8:ab\r\ncd\r\n|0:|")
    case(bad, "\\b\\w+\\b", "0123456789", "0-10")
    case(bad, "\\S+", "((a)(b))", "0-8")
    sub(bad, "a??", "emoji 😀 test 😀😀", "$1-$2", 2, "-e-moji 😀 test 😀😀")
}

fn groupe_15(bad: &mut i64) {
    split(bad, "(?u)\\w+", "a-b_c.d", 2, "0:|6:-b_c.d|")
    case(bad, "[é-ü]+", "abab", "")
    case(bad, "\\.", "x=1, y=22; z=333", "")
    split(bad, "[^abc]", "abab", 0, "4:abab|")
    split(bad, "(?i:a)(?-i:b)", "banana", 0, "6:banana|")
    case(bad, "[a-c]+", "abcabc", "0-6")
    case(bad, "[é-ü]+", "abc", "")
    case(bad, "foobar|foo", "aaa", "")
    case(bad, "[^a-c]+", "abc", "")
    case(bad, "(?u)\\w+", "aaa", "0-3")
    case(bad, "[a\\-z]", "\n", "")
    sub(bad, "[[:^alpha:]]+", "αβγ ΑΒΓ", "[$1]", 0, "[]")
    split(bad, "\\d{4}-\\d{2}-\\d{2}", "abc", 2, "3:abc|")
    case(bad, "(\\d+)(?:px|em|%)", "word1 word2  word3", "")
    split(bad, "(?:a+)+b", "emoji 😀 test 😀😀", 2, "24:emoji 😀 test 😀😀|")
    split(bad, "^$", "a-b_c.d", 0, "7:a-b_c.d|")
    sub(bad, "(?i)(?-i)a", "abcabc", "${0}!", 1, "a!bcabc")
    case(bad, "(\\d+)(?:px|em|%)", "The quick brown fox jumps", "")
    case(bad, "(a+)+b", "日本語のテキスト", "")
    case(bad, "a{2,}", "abab", "")
    case(bad, "[^abc]", "a1b22c333", "1-2;3-4;4-5;6-7;7-8;8-9")
    sub(bad, "a{2,}?", "\n", "<$0>", 1, "\n")
    split(bad, "(a*)(b*)", "The quick brown fox jumps", 0, "0:|1:T|1:h|1:e|1: |1:q|1:u|1:i|1:c|1:k|1: |1:r|1:o|1:w|1:n|1: |1:f|1:o|1:x|1: |1:j|1:u|1:m|1:p|1:s|0:|")
    case(bad, "[[:punct:]]", "((a)(b))", "0-1;1-2;3-4;4-5;6-7;7-8")
    case(bad, "\\s*\\d+\\s*", "aXbxAB", "")
    case(bad, "(?i)É", "a\nb\n", "")
    case(bad, "(?i:ab)c", "((a)(b))", "")
    case(bad, "a.*?c", "abc", "0-3")
    split(bad, "(a)(b)?(c)?", "\n\n", 2, "2:\n\n|")
    split(bad, "(a*)*b", "\n\n", 0, "2:\n\n|")
    case(bad, "[\\]]", "mixed 日本 and abc 123", "")
    case(bad, "(?s)a.*?c", "αβγ ΑΒΓ", "")
    split(bad, "(?-i)a", "日本語のテキスト", 0, "24:日本語のテキスト|")
    case(bad, "\\b\\d+\\b", "abc", "")
    case(bad, "(?s:.)(.)", "a", "")
    case(bad, "[abc]", "abc", "0-1;1-2;2-3")
    case(bad, "(?s)/\\*.*?\\*/", "a-b_c.d", "")
    case(bad, "an", "((a)(b))", "")
    sub(bad, "^.*$", "hello,world,,end", "[$k=$v]", 0, "[=]")
    sub(bad, "(?:a?){3}", "mixed 日本 and abc 123", "x$y", 2, "xmxixed 日本 and abc 123")
    split(bad, "(?u)[\\w]+", "mixed 日本 and abc 123", 0, "0:|1: |1: |1: |1: |0:|")
    sub(bad, "(?i)abc", "hello,world,,end", "$", 2, "hello,world,,end")
    case(bad, "a.*c", "banana", "")
    split(bad, "(ab){0,2}c", "été café", 0, "6:été |4:afé|")
    case(bad, "[é-ü]+", "emoji 😀 test 😀😀", "")
    case(bad, "a|", "aaaaaaaaaaaab", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;13-13")
    case(bad, "(a)(?:b)(c)", "abab", "")
    case(bad, "", "line1\nline2\r\nline3\n", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19")
    case(bad, "x", "", "")
    sub(bad, "a+?", "aaa", "${n}${m}", 2, "a")
    sub(bad, "(?s).{2}", "aaaaaaaaaaaab", "$m/$d/$y", 2, "////aaaaaaaab")
    split(bad, "(?im)^a$", "The quick brown fox jumps", 3, "25:The quick brown fox jumps|")
    split(bad, "[a-]", "a", 0, "0:|0:|")
    case(bad, "|", "mixed 日本 and abc 123", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;9-9;12-12;13-13;14-14;15-15;16-16;17-17;18-18;19-19;20-20;21-21;22-22;23-23;24-24")
    case(bad, "\\s*\\d+\\s*", "aaa", "")
    split(bad, "|", "emoji 😀 test 😀😀", 3, "0:|1:e|23:moji 😀 test 😀😀|")
    case(bad, "[[:alpha:]]+", "aaa", "0-3")
    split(bad, "\\S+", "aaa", 2, "0:|0:|")
    split(bad, "(a|(b))*", "a1b22c333", 0, "0:|1:1|1:2|1:2|1:c|1:3|1:3|1:3|0:|")
    case(bad, "(?u)\\d+", "abababababababababababab", "")
}

fn groupe_16(bad: &mut i64) {
    case(bad, "a{2}", "word1 word2  word3", "")
    case(bad, "(?s).", "a1b22c333", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9")
    split(bad, "(a+)+b", "aaa", 2, "3:aaa|")
    case(bad, "ab|cd|ef", "line1\nline2\r\nline3\n", "")
    case(bad, "foo", "line1\nline2\r\nline3\n", "")
    case(bad, "\\\\", "aXbXc", "")
    split(bad, "an", "((a)(b))", 3, "8:((a)(b))|")
    sub(bad, "(.*a){5}", "abc", "$$", 1, "abc")
    case(bad, "[a-]", "abababababababababababab", "0-1;2-3;4-5;6-7;8-9;10-11;12-13;14-15;16-17;18-19;20-21;22-23")
    case(bad, "(?i)abc", "_under_score9", "")
    sub(bad, "a{3}", "line1\nline2\r\nline3\n", "${n}${m}", 1, "line1\nline2\r\nline3\n")
    case(bad, "\\u00e9", "abc", "")
    split(bad, "ab|cd|ef", "The quick brown fox jumps", 2, "25:The quick brown fox jumps|")
    split(bad, "ab", "  padded  ", 3, "10:  padded  |")
    sub(bad, "(?:a?){3}", "ab\r\ncd\r\n", "é$0😀", 2, "éa😀bé😀\r\ncd\r\n")
    case(bad, "(?m)\\Aa", "<a><b></b></a>", "")
    split(bad, "\\Bo", "word1 word2  word3", 0, "1:w|5:rd1 w|6:rd2  w|3:rd3|")
    case(bad, "(\\w+) (\\w+)", "a", "")
    split(bad, ".{3}", "\n\n", 0, "2:\n\n|")
    case(bad, "(?m)^(\\w+)$", "mixed 日本 and abc 123", "")
    sub(bad, "((a)b)", "((a)(b))", "<$0>", 0, "((a)(b))")
    case(bad, "(?:\\w+\\s){2}", "abc", "")
    sub(bad, "(?s)a.c", "xyzzy", "$", 1, "xyzzy")
    split(bad, "(a+?)(a*)", "abc", 0, "0:|2:bc|")
    case(bad, "\\*", "été café", "")
    sub(bad, "ss", "emoji 😀 test 😀😀", "${0}!", 0, "emoji 😀 test 😀😀")
    case(bad, "\\d{1,3}", "foo bar baz", "")
    case(bad, "(?m:^)a", "_under_score9", "")
    split(bad, "(a*)*b", "2024-05-17 and 1999-12-31", 3, "25:2024-05-17 and 1999-12-31|")
    case(bad, "\\x41", "line1\nline2\r\nline3\n", "")
    split(bad, "abc|abd|ab", "banana", 3, "6:banana|")
    case(bad, "a|ab|abc", "The quick brown fox jumps", "")
    sub(bad, "\\bfoo\\b", "abababababababababababab", "${0}!", 1, "abababababababababababab")
    case(bad, "(?P<n>a)|(?P<m>b)", "\n", "")
    case(bad, "(?i)straße", "emoji 😀 test 😀😀", "")
    case(bad, "\\A", "foo bar baz", "0-0")
    case(bad, "[ab]{2,4}", "αβγ ΑΒΓ", "")
    split(bad, "ab", "a-b_c.d", 2, "7:a-b_c.d|")
    case(bad, "\\u00e9", "  padded  ", "")
    sub(bad, "a{2,}", "aaa", "$$", 2, "$")
    sub(bad, "(?:\\w+\\s){2}", "The quick brown fox jumps", "$1-$2", 0, "--jumps")
    split(bad, "(?x)\\ a", "été café", 0, "11:été café|")
    sub(bad, "[+-]?\\d+(?:\\.\\d+)?", "line1\nline2\r\nline3\n", "x$y", 1, "linex\nline2\r\nline3\n")
    split(bad, "[^\\s]+", "ab\r\ncd\r\n", 2, "0:|6:\r\ncd\r\n|")
    sub(bad, "[😀]+", "x=1, y=22; z=333", "$$", 2, "x=1, y=22; z=333")
    case(bad, "(?i)abc", "abcabc", "0-3;3-6")
    case(bad, "a*b*c*", "foo.bar@example.com, baz@qux.org", "0-0;1-1;2-2;3-3;4-5;5-6;7-7;8-8;9-9;10-11;12-12;13-13;14-14;15-15;16-17;18-18;19-19;20-20;21-22;22-23;24-24;25-25;26-26;27-27;28-28;29-29;30-30;31-31;32-32")
    sub(bad, "(?:\\w+\\s){2}", "((a)(b))", "$$", 2, "((a)(b))")
    case(bad, "^", "aXbxAB", "0-0")
    sub(bad, "(?s)a.c", "abcabc", "[$1]", 0, "[][]")
    split(bad, "\\d+", "aXbXc", 0, "5:aXbXc|")
    case(bad, "é", "mixed 日本 and abc 123", "")
    case(bad, "\\t", "日本語のテキスト", "")
    split(bad, "\\Aa", "abab", 2, "0:|3:bab|")
    case(bad, "a??", "emoji 😀 test 😀😀", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;10-10;11-11;12-12;13-13;14-14;15-15;16-16;20-20;24-24")
    case(bad, "(((a)))", "((a)(b))", "2-3,2-3,2-3,2-3")
    case(bad, "\\b\\d+\\b", "banana", "")
    split(bad, "[[:digit:]]+", "The quick brown fox jumps", 3, "25:The quick brown fox jumps|")
    case(bad, "(?:a|b)*?c", "aaa", "")
    case(bad, "(.*)(\\d+)", "hello,world,,end", "")
}

fn groupe_17(bad: &mut i64) {
    case(bad, "(?i)[é]+", "abababababababababababab", "")
    split(bad, "", "", 2, "0:|0:|")
    split(bad, "(x+x+)+y", "line1\nline2\r\nline3\n", 0, "19:line1\nline2\r\nline3\n|")
    split(bad, ".{0,3}x", "abab", 0, "4:abab|")
    split(bad, "a??", "aaa", 0, "0:|1:a|1:a|1:a|0:|")
    case(bad, "x*", "Привет Мир", "0-0;2-2;4-4;6-6;8-8;10-10;12-12;13-13;15-15;17-17;19-19")
    case(bad, "(ab)+", "mixed 日本 and abc 123", "17-19,17-19")
    case(bad, "\\.", "aaa", "")
    case(bad, "(?x) a | b ", "aaa", "0-1;1-2;2-3")
    case(bad, "^(a+)+$", "a,b;c d", "")
    sub(bad, "(?x)\\ a", "a", "${n}${m}", 1, "a")
    case(bad, "[A-Z][a-z]*", "x=1, y=22; z=333", "")
    case(bad, "\\W+", "Привет Мир", "0-19")
    case(bad, "[a\\-z]", "été café", "7-8")
    split(bad, "(?u)\\w+", "abc", 2, "0:|0:|")
    sub(bad, "\\B", "", "<$0>", 1, "<>")
    split(bad, "(?s).", "abc", 0, "0:|0:|0:|0:|")
    sub(bad, "(.*a){5}", "  padded  ", "x$y", 2, "  padded  ")
    case(bad, "\\b(\\w+)\\s+x\\b", "aaa", "")
    sub(bad, "(?s).{2}", "ab\r\ncd\r\n", "$$", 2, "$$cd\r\n")
    sub(bad, "(?m)\\Aa", "\n", "$$", 0, "\n")
    case(bad, "a.c", "tab\tsep\tvalues", "")
    case(bad, "(ab){0,2}c", "été café", "6-7,_")
    case(bad, "(foo|bar)+", "ab\r\ncd\r\n", "")
    case(bad, "(a|(b))*", "abc", "0-2,1-2,1-2;3-3,_,_")
    case(bad, "a\\z", "aaa", "2-3")
    sub(bad, "a", "", "$1a", 0, "")
    case(bad, "\\W+", "tab\tsep\tvalues", "3-4;7-8")
    sub(bad, "(?i)[a-c]+", "aaa", "[$k=$v]", 0, "[=]")
    sub(bad, "\\d", "a\nb\n", "[$1]", 0, "a\nb\n")
    sub(bad, "[[:upper:]][[:lower:]]*", "tab\tsep\tvalues", "${}", 1, "tab\tsep\tvalues")
    split(bad, "^a", "foo bar baz", 2, "11:foo bar baz|")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "été café", "")
    case(bad, "[\\d]+", "aaa", "")
    case(bad, "b", "abab", "1-2;3-4")
    split(bad, "[A-Z]{2,}", "abc", 0, "3:abc|")
    sub(bad, "(a)|b", "été café", "[$1]", 2, "été c[a]fé")
    case(bad, "[[:^alpha:]]+", "  padded  ", "0-2;8-10")
    split(bad, "a(?i:b)c", "  padded  ", 0, "10:  padded  |")
    case(bad, "a{2,}", "aXbXc", "")
    case(bad, "foobar|foo", "abcabc", "")
    case(bad, "x*", "word1 word2  word3", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16;17-17;18-18")
    case(bad, "(<\\w+>)(.*?)(</\\w+>)", "ab\r\ncd\r\n", "")
    case(bad, "[-a]", "foo.bar@example.com, baz@qux.org", "5-6;10-11;22-23")
    case(bad, "\\B", "αβγ ΑΒΓ", "0-0;2-2;4-4;6-6;7-7;9-9;11-11;13-13")
    case(bad, "(?is)A.C", "\n\n", "")
    sub(bad, "a*b*c*", "word1 word2  word3", "${n}${m}", 2, "word1 word2  word3")
    case(bad, "abc", "Mississippi", "")
    sub(bad, "\\d", "aXbXc", "é$0😀", 0, "aXbXc")
    case(bad, "[\\w.]+@[\\w.]+", "The quick brown fox jumps", "")
    case(bad, "[abc]", "aaaaaaaaaaaab", "0-1;1-2;2-3;3-4;4-5;5-6;6-7;7-8;8-9;9-10;10-11;11-12;12-13")
    sub(bad, "(?im)^a$", "abcabc", "${n}${m}", 0, "abcabc")
    case(bad, "(?u)(\\w+)\\s+(\\w+)", "emoji 😀 test 😀😀", "")
    case(bad, "(?i:a)(?-i:b)", "  padded  ", "")
    split(bad, "abc|abd|ab", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    sub(bad, "(a+)+b", "a,b;c d", "${1}x", 0, "a,b;c d")
    case(bad, "(a)?(b)?(c)?", "((a)(b))", "0-0,_,_,_;1-1,_,_,_;2-3,2-3,_,_;4-4,_,_,_;5-6,_,5-6,_;7-7,_,_,_;8-8,_,_,_")
    case(bad, "(f)(o)(o)", "mixed 日本 and abc 123", "")
    case(bad, "abc|abd|ab", "banana", "")
    sub(bad, "[a-z0-9_]+", "\n", "$$", 0, "\n")
}

fn groupe_18(bad: &mut i64) {
    case(bad, "[\\d]+", "word1 word2  word3", "4-5;10-11;17-18")
    case(bad, "(?s).{2}", "aaaaaaaaaaaab", "0-2;2-4;4-6;6-8;8-10;10-12")
    sub(bad, "(?i:ab)c", "hello,world,,end", "${1}x", 2, "hello,world,,end")
    sub(bad, "\\w+\\s*=\\s*\\w+", "a,b;c d", "$1a", 1, "a,b;c d")
    split(bad, "[😀]+", "a,b;c d", 0, "7:a,b;c d|")
    case(bad, "a+", "abab", "0-1;2-3")
    sub(bad, "a{3}", "tab\tsep\tvalues", "${}", 2, "tab\tsep\tvalues")
    split(bad, "é", "emoji 😀 test 😀😀", 3, "24:emoji 😀 test 😀😀|")
    case(bad, "b", "hello,world,,end", "")
    case(bad, "(a*)(b*)", "The quick brown fox jumps", "0-0,0-0,0-0;1-1,1-1,1-1;2-2,2-2,2-2;3-3,3-3,3-3;4-4,4-4,4-4;5-5,5-5,5-5;6-6,6-6,6-6;7-7,7-7,7-7;8-8,8-8,8-8;9-9,9-9,9-9;10-11,10-10,10-11;12-12,12-12,12-12;13-13,13-13,13-13;14-14,14-14,14-14;15-15,15-15,15-15;16-16,16-16,16-16;17-17,17-17,17-17;18-18,18-18,18-18;19-19,19-19,19-19;20-20,20-20,20-20;21-21,21-21,21-21;22-22,22-22,22-22;23-23,23-23,23-23;24-24,24-24,24-24;25-25,25-25,25-25")
    case(bad, "(?:a{2}){2}", "a1b22c333", "")
    split(bad, "(x+x+)+y", "αβγ ΑΒΓ", 3, "13:αβγ ΑΒΓ|")
    case(bad, "[[:alnum:]_]+", "abc", "0-3")
    case(bad, "(?i)\\bfoo\\b", "aXbxAB", "")
    case(bad, "(|a)", "<a><b></b></a>", "0-0,0-0;1-1,1-1;2-2,2-2;3-3,3-3;4-4,4-4;5-5,5-5;6-6,6-6;7-7,7-7;8-8,8-8;9-9,9-9;10-10,10-10;11-11,11-11;12-12,12-12;13-13,13-13;14-14,14-14")
    case(bad, "[[:^alpha:]]+", "αβγ ΑΒΓ", "0-13")
    case(bad, "((a+)+)+x", "  padded  ", "")
    sub(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "a-b_c.d", "x$y", 2, "a-b_c.d")
    sub(bad, "(?i)a(?s).b", "word1 word2  word3", "${0}!", 0, "word1 word2  word3")
    case(bad, "(?s:.)(.)", "((a)(b))", "0-2,1-2;2-4,3-4;4-6,5-6;6-8,7-8")
    sub(bad, "\\s+", "aaa", "[$k=$v]", 1, "aaa")
    split(bad, "(?u)\\w", "\n\n", 2, "2:\n\n|")
    split(bad, "a|b|c", "aXbxAB", 2, "0:|5:XbxAB|")
    case(bad, "(?i)[a-c]+", "\n", "")
    case(bad, "(?:(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(?:25[0-5]|2[0-4]\\d|1?\\d?\\d)", "a-b_c.d", "")
    sub(bad, "\\u00e9", "aXbXc", "a${b", 0, "aXbXc")
    case(bad, "[a-]", "_under_score9", "")
    sub(bad, "(?u)\\B", "abc", "$m/$d/$y", 2, "a//b//c")
    case(bad, "[^a-c]+", "The quick brown fox jumps", "0-7;8-10;11-25")
    case(bad, ".{0,3}x", "日本語のテキスト", "")
    case(bad, "ss", "abc", "")
    sub(bad, ".{0,3}x", "été café", "${1}x", 1, "été café")
    case(bad, "\\d{4}-\\d{2}-\\d{2}", "abc", "")
    case(bad, "a??", "aaa", "0-0;1-1;2-2;3-3")
    case(bad, "(?u)\\W+", "", "")
    case(bad, "(?s)/\\*.*?\\*/", "<a><b></b></a>", "")
    case(bad, "\\w+", "foo.bar@example.com, baz@qux.org", "0-3;4-7;8-15;16-19;21-24;25-28;29-32")
    sub(bad, "\\b", "  padded  ", "${0}!", 0, "  !padded!  ")
    case(bad, "[日本語]+", "\n", "")
    split(bad, "(.*?)(\\d+)", "abc", 2, "3:abc|")
    split(bad, "a??", "tab\tsep\tvalues", 3, "0:|1:t|13:ab\tsep\tvalues|")
    split(bad, "\\S+", "word1 word2  word3", 2, "0:|13: word2  word3|")
    split(bad, "(ab){0,2}c", "a,b;c d", 0, "4:a,b;|2: d|")
    case(bad, "[\\]]", "<a><b></b></a>", "")
    case(bad, "\\d+", "aaa", "")
    case(bad, "(a|b)+?", "a", "0-1,0-1")
    case(bad, "(ab)+", "foo.bar@example.com, baz@qux.org", "")
    split(bad, "(\\w+) (\\w+)", "Привет Мир", 3, "19:Привет Мир|")
    case(bad, "\\B", "a\nb\n", "4-4")
    case(bad, "(?u)\\d+", "Mississippi", "")
    case(bad, "a{2,}", "ab\r\ncd\r\n", "")
    case(bad, "|a", "banana", "0-0;1-1;2-2;3-3;4-4;5-5;6-6")
    sub(bad, "[-a]", "aaa", "$0$0", 2, "aaaaa")
    case(bad, "(a|b|ab)*c", "The quick brown fox jumps", "7-8,_")
    split(bad, "a(?i:b)c", "日本語のテキスト", 2, "24:日本語のテキスト|")
    sub(bad, "a{1,2}?", "foo bar baz", "a${b", 1, "foo ba${br baz")
    case(bad, "[a-]", "a", "0-1")
    split(bad, "(a?){3}", "a", 3, "0:|0:|")
    case(bad, "\\Bo", "a,b;c d", "")
    case(bad, "\\x41", "2024-05-17 and 1999-12-31", "")
}

fn groupe_19(bad: &mut i64) {
    case(bad, "(?:ab)*", "x=1, y=22; z=333", "0-0;1-1;2-2;3-3;4-4;5-5;6-6;7-7;8-8;9-9;10-10;11-11;12-12;13-13;14-14;15-15;16-16")
    sub(bad, "a(?i:b)c", "日本語のテキスト", "é$0😀", 2, "日本語のテキスト")
    sub(bad, "(a+|b+)*c", "abcabc", "$0$0", 2, "abcabcabcabc")
    case(bad, "abc", "aaaaaaaaaaaab", "")
    case(bad, "a{1,2}?", "Привет Мир", "")
    case(bad, "a.*?c", "mixed 日本 and abc 123", "13-20")
    sub(bad, "(?m)^(\\w+)$", "banana", "<$0>", 0, "<banana>")
    split(bad, "(a+)+b", "aXbxAB", 2, "6:aXbxAB|")
    split(bad, "a|ab|abc", "x=1, y=22; z=333", 0, "16:x=1, y=22; z=333|")
    case(bad, "é", "abc", "")
    sub(bad, "\\S+", "((a)(b))", "$1a", 0, "")
    sub(bad, "^.*$", "a", "é$0😀", 0, "éa😀")
    case(bad, "\"[^\"]*\"", "2024-05-17 and 1999-12-31", "")
    case(bad, "(a+)*$", "aXbXc", "5-5,_")
    case(bad, "(?:a{2}){2}", "xyzzy", "")
    case(bad, "|", "abc", "0-0;1-1;2-2;3-3")
    sub(bad, "[a-]", "abababababababababababab", "a${b", 0, "a${bba${bba${bba${bba${bba${bba${bba${bba${bba${bba${bba${bb")
    split(bad, "[^a]", "a1b22c333", 0, "1:a|0:|0:|0:|0:|0:|0:|0:|0:|")
    case(bad, "[+-]?\\d+(?:\\.\\d+)?", "日本語のテキスト", "")
    split(bad, "(?u)\\b\\w+\\b", "\n\n", 2, "2:\n\n|")
    case(bad, "..", "abababababababababababab", "0-2;2-4;4-6;6-8;8-10;10-12;12-14;14-16;16-18;18-20;20-22;22-24")
    case(bad, "\\bab", "", "")
    case(bad, "\\w+\\s*=\\s*\\w+", "a", "")
    case(bad, "(?u)\\s+", "a\nb\n", "1-2;3-4")
    case(bad, "(?u)\\w+", "", "")
    sub(bad, "a{0,}", "aaa", "x$y", 0, "x")
    case(bad, "(?i:ab)c", "abababababababababababab", "")
    case(bad, "(?i)(a)(b)", "2024-05-17 and 1999-12-31", "")
    case(bad, "an", "tab\tsep\tvalues", "")
    case(bad, "(a|b)*c", "emoji 😀 test 😀😀", "")
    split(bad, "(?m)^.*$", "line1\nline2\r\nline3\n", 2, "0:|14:\nline2\r\nline3\n|")
    case(bad, "(?u)[\\w]+", "aaa", "0-3")
    case(bad, "(\\d+)-(\\d+)", "Mississippi", "")
    case(bad, "\\b\\w+\\b", "Mississippi", "0-11")
    case(bad, "(?u)[^\\w]+", "été café", "5-6")
    sub(bad, "(a|b)*", "abc", "$0$0", 1, "ababc")
    sub(bad, "\\t", "xyzzy", "$", 2, "xyzzy")
    case(bad, "\\w+@\\w+\\.\\w+", "x=1, y=22; z=333", "")
    case(bad, "ss", "αβγ ΑΒΓ", "")
    split(bad, "(?P<k>\\w+)=(?P<v>\\d+)", "abc", 0, "3:abc|")
    sub(bad, "[ab]{2,4}", "abababababababababababab", "é$0😀", 0, "éabab😀éabab😀éabab😀éabab😀éabab😀éabab😀")
    case(bad, "[^a-c]+", "tab\tsep\tvalues", "0-1;3-9;10-14")
    sub(bad, "é", "mixed 日本 and abc 123", "é$0😀", 0, "mixed 日本 and abc 123")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    let mut bad_0: i64 = 0
    groupe_0(&mut bad_0)
    check(&mut failures, bad_0 == 0, "comparaison avec Python, groupe 0 du fichier 3")
    let mut bad_1: i64 = 0
    groupe_1(&mut bad_1)
    check(&mut failures, bad_1 == 0, "comparaison avec Python, groupe 1 du fichier 3")
    let mut bad_2: i64 = 0
    groupe_2(&mut bad_2)
    check(&mut failures, bad_2 == 0, "comparaison avec Python, groupe 2 du fichier 3")
    let mut bad_3: i64 = 0
    groupe_3(&mut bad_3)
    check(&mut failures, bad_3 == 0, "comparaison avec Python, groupe 3 du fichier 3")
    let mut bad_4: i64 = 0
    groupe_4(&mut bad_4)
    check(&mut failures, bad_4 == 0, "comparaison avec Python, groupe 4 du fichier 3")
    let mut bad_5: i64 = 0
    groupe_5(&mut bad_5)
    check(&mut failures, bad_5 == 0, "comparaison avec Python, groupe 5 du fichier 3")
    let mut bad_6: i64 = 0
    groupe_6(&mut bad_6)
    check(&mut failures, bad_6 == 0, "comparaison avec Python, groupe 6 du fichier 3")
    let mut bad_7: i64 = 0
    groupe_7(&mut bad_7)
    check(&mut failures, bad_7 == 0, "comparaison avec Python, groupe 7 du fichier 3")
    let mut bad_8: i64 = 0
    groupe_8(&mut bad_8)
    check(&mut failures, bad_8 == 0, "comparaison avec Python, groupe 8 du fichier 3")
    let mut bad_9: i64 = 0
    groupe_9(&mut bad_9)
    check(&mut failures, bad_9 == 0, "comparaison avec Python, groupe 9 du fichier 3")
    let mut bad_10: i64 = 0
    groupe_10(&mut bad_10)
    check(&mut failures, bad_10 == 0, "comparaison avec Python, groupe 10 du fichier 3")
    let mut bad_11: i64 = 0
    groupe_11(&mut bad_11)
    check(&mut failures, bad_11 == 0, "comparaison avec Python, groupe 11 du fichier 3")
    let mut bad_12: i64 = 0
    groupe_12(&mut bad_12)
    check(&mut failures, bad_12 == 0, "comparaison avec Python, groupe 12 du fichier 3")
    let mut bad_13: i64 = 0
    groupe_13(&mut bad_13)
    check(&mut failures, bad_13 == 0, "comparaison avec Python, groupe 13 du fichier 3")
    let mut bad_14: i64 = 0
    groupe_14(&mut bad_14)
    check(&mut failures, bad_14 == 0, "comparaison avec Python, groupe 14 du fichier 3")
    let mut bad_15: i64 = 0
    groupe_15(&mut bad_15)
    check(&mut failures, bad_15 == 0, "comparaison avec Python, groupe 15 du fichier 3")
    let mut bad_16: i64 = 0
    groupe_16(&mut bad_16)
    check(&mut failures, bad_16 == 0, "comparaison avec Python, groupe 16 du fichier 3")
    let mut bad_17: i64 = 0
    groupe_17(&mut bad_17)
    check(&mut failures, bad_17 == 0, "comparaison avec Python, groupe 17 du fichier 3")
    let mut bad_18: i64 = 0
    groupe_18(&mut bad_18)
    check(&mut failures, bad_18 == 0, "comparaison avec Python, groupe 18 du fichier 3")
    let mut bad_19: i64 = 0
    groupe_19(&mut bad_19)
    check(&mut failures, bad_19 == 0, "comparaison avec Python, groupe 19 du fichier 3")
    return finish(failures)
}
"####;

const API: &str = r####"
use std::regex::Regex;
use std::regex::RegexSet;
use std::regex::Options;
use std::regex::Match;
use std::regex::Captures;
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;

// ----- aides -----

fn re(pat: &str) -> Regex {
    match Regex::new(pat) {
        Ok(r) => { return r },
        Err(e) => {
            print("motif de test invalide", pat, e.describe())
            panic("motif de test invalide")
        },
    }
}

fn re_opts(pat: &str, opts: &Options) -> Regex {
    match Regex::with_options(pat, opts) {
        Ok(r) => { return r },
        Err(e) => {
            print("motif de test invalide", pat, e.describe())
            panic("motif de test invalide")
        },
    }
}

fn span_is(found: Option<Match>, a: usize, b: usize) -> bool {
    match found {
        Some(m) => { return m.start == a && m.end == b },
        None => { return false },
    }
}

fn is_none(found: Option<Match>) -> bool {
    match found {
        Some(m) => { return false },
        None => { return true },
    }
}

// `0-1,2-3`
fn spans(all: Vec<Match>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < all.len() {
        if i > 0 {
            out.push_byte(44)
        }
        let m: &Match = all.get(i)
        let a: string = text::from_i64(try_as<i64>(m.start).unwrap())
        let b: string = text::from_i64(try_as<i64>(m.end).unwrap())
        out.push_str(&a)
        out.push_byte(45)
        out.push_str(&b)
        i += 1
    }
    return out.to_string()
}

fn joined(pieces: Vec<string>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < pieces.len() {
        if i > 0 {
            out.push_byte(124)
        }
        out.push_str(pieces.get(i))
        i += 1
    }
    return out.to_string()
}

fn group_text(caps: &Captures, index: usize) -> string {
    match caps.text(index) {
        Some(t) => { return t },
        None => { return String.from("<absent>") },
    }
}

fn bytes_text(values: &Vec<u8>) -> string {
    return text::from_bytes(values)
}

fn upper_group_one(caps: &Captures) -> string {
    match caps.text(1) {
        Some(t) => { return text::to_uppercase(&t) },
        None => { return String.from("?") },
    }
}

fn bracket_all(caps: &Captures) -> string {
    let whole: string = group_text(caps, 0)
    let mut out = StringBuilder::new()
    out.push_byte(91)
    out.push_str(&whole)
    out.push_byte(93)
    return out.to_string()
}

// ----- groupes de tests -----

fn test_basics(failures: &mut i64) {
    let r = re("a+b")
    check(failures, r.as_str() == "a+b", "as_str rend le motif")
    check(failures, r.is_match("xxaab"), "is_match vrai")
    check(failures, !r.is_match("xxbba"), "is_match faux")
    check(failures, span_is(r.find("xxaabyy"), 2, 5), "find : positions en octets")
    check(failures, is_none(r.find("xxbba")), "find : aucune correspondance")
    match r.find("xxaabyy") {
        Some(m) => {
            check(failures, m.as_str("xxaabyy") == "aab", "Match::as_str")
            check(failures, m.len() == 3 && !m.is_empty(), "Match::len / is_empty")
        },
        None => { check(failures, false, "find a rendu None") },
    }
    // positions en OCTETS : 'é' en occupe deux
    check(failures, span_is(re("b").find("éb"), 2, 3), "find sur du texte multi-octets")
    check(failures, re("").is_match(""), "motif vide sur texte vide")
    check(failures, span_is(re("").find("abc"), 0, 0), "motif vide : correspondance vide en 0")
    check(failures, is_none(re("a").find("")), "texte vide sans correspondance")
    check(failures, re("^$").is_match(""), "^$ sur texte vide")
    check(failures, !re("^$").is_match("a"), "^$ refuse un texte non vide")
}

fn test_find_at(failures: &mut i64) {
    let word = re("\\bfoo")
    check(failures, span_is(word.find("xfoo foo"), 5, 8), "\\bfoo saute xfoo")
    check(failures, span_is(word.find_at("xfoo foo", 1), 5, 8), "find_at garde le contexte avant le départ")
    check(failures, span_is(word.find_at("xfoo foo", 5), 5, 8), "find_at sur le départ exact")
    check(failures, is_none(word.find_at("xfoo foo", 6)), "find_at après la dernière correspondance")
    check(failures, is_none(word.find_at("abc", 4)), "find_at au-delà du texte")
    check(failures, is_none(re("^a").find_at("aa", 1)), "^ ne s'ancre pas au départ de find_at")
    check(failures, span_is(re("(?m)^a").find_at("b\na", 1), 2, 3), "(?m)^ après un saut de ligne")
    check(failures, span_is(re("").find_at("abc", 3), 3, 3), "motif vide en fin de texte")
}

fn test_find_all(failures: &mut i64) {
    check(failures, spans(re("").find_all("abc")) == "0-0,1-1,2-2,3-3", "motif vide : une correspondance par position")
    check(failures, spans(re("").find_all("é😀")) == "0-0,2-2,6-6", "motif vide : avance d'un point de code")
    check(failures, spans(re("a*").find_all("baaac")) == "0-0,1-4,5-5", "a* : vide collée à la précédente ignorée")
    check(failures, spans(re("x*").find_all("abxd")) == "0-0,1-1,2-3,4-4", "x* sur abxd")
    check(failures, spans(re("a").find_all("banana")) == "1-2,3-4,5-6", "a dans banana")
    check(failures, spans(re("aa").find_all("aaaaa")) == "0-2,2-4", "sans chevauchement")
    check(failures, spans(re("a|").find_all("ba")) == "0-0,1-2", "alternative vide en seconde (la vide finale colle à la précédente)")
    check(failures, spans(re("|a").find_all("a")) == "0-0,1-1", "alternative vide en première")
    check(failures, re("x").find_all("abc").len() == 0, "aucune correspondance : vecteur vide")
    check(failures, spans(re("\\b").find_all("ab cd")) == "0-0,2-2,3-3,5-5", "\\b : frontières de mots")
    check(failures, spans(re("^").find_all("a\nb")) == "0-0", "^ seul : une fois")
    check(failures, spans(re("(?m)^").find_all("a\nb\n")) == "0-0,2-2,4-4", "(?m)^ : début de chaque ligne")
    check(failures, spans(re("(?m)$").find_all("a\nb\n")) == "1-1,3-3,4-4", "(?m)$ : fin de chaque ligne")
    check(failures, spans(re("$").find_all("a\n")) == "2-2", "$ strict : fin du texte seulement")
    check(failures, spans(re(".").find_all("é😀a")) == "0-2,2-6,6-7", "un point de code entier par `.`")
}

fn test_captures(failures: &mut i64) {
    let r = re("(?P<annee>\\d{4})-(?P<mois>\\d{2})(-(?P<jour>\\d{2}))?")
    check(failures, r.captures_len() == 5, "captures_len compte le groupe 0")
    let names: Vec<string> = r.capture_names()
    check(failures, names.len() == 5 && *names.get(0) == "" && *names.get(1) == "annee" && *names.get(3) == "" && *names.get(4) == "jour", "capture_names")
    match r.captures("le 2024-05-17 et 1999-12") {
        Some(caps) => {
            check(failures, caps.len() == 5, "Captures::len")
            check(failures, group_text(&caps, 0) == "2024-05-17", "groupe 0")
            check(failures, group_text(&caps, 1) == "2024", "groupe 1")
            check(failures, group_text(&caps, 2) == "05", "groupe 2")
            check(failures, group_text(&caps, 4) == "17", "groupe 4")
            check(failures, span_is(caps.get(1), 3, 7), "get(1) en octets du texte entier")
            check(failures, span_is(caps.name("mois"), 8, 10), "name(\"mois\")")
            check(failures, span_is(caps.name("jour"), 11, 13), "name(\"jour\")")
            match caps.text_named("annee") {
                Some(t) => { check(failures, t == "2024", "text_named") },
                None => { check(failures, false, "text_named a rendu None") },
            }
            check(failures, is_none(caps.name("inconnu")), "nom inconnu")
            check(failures, is_none(caps.get(9)), "numéro hors limites")
        },
        None => { check(failures, false, "captures a rendu None") },
    }
    let all: Vec<Captures> = r.captures_all("2024-05-17 et 1999-12")
    check(failures, all.len() == 2, "captures_all : deux dates")
    check(failures, is_none(all.get(1).get(4)), "groupe qui n'a pas participé : None")
    check(failures, group_text(all.get(1), 4) == "<absent>", "text d'un groupe absent")
    check(failures, group_text(all.get(1), 0) == "1999-12", "texte du groupe 0 de la seconde correspondance")
    check(failures, span_is(all.get(1).get(2), 19, 21), "positions de la seconde correspondance dans le texte entier")

    // dernière itération d'un groupe répété
    match re("(\\w)+").captures("abc") {
        Some(caps) => {
            check(failures, group_text(&caps, 1) == "c", "(\\w)+ : dernière itération")
        },
        None => { check(failures, false, "(\\w)+ sans correspondance") },
    }
    // alternative : un seul groupe participe
    match re("(a)|(b)").captures("b") {
        Some(caps) => {
            check(failures, is_none(caps.get(1)) && span_is(caps.get(2), 0, 1), "(a)|(b) sur b")
        },
        None => { check(failures, false, "(a)|(b) sans correspondance") },
    }
    // groupes imbriqués répétés : le groupe interne est remis à jour à chaque tour
    match re("((a)|(b))+").captures("abba") {
        Some(caps) => {
            check(failures, group_text(&caps, 1) == "a" && group_text(&caps, 2) == "a" && group_text(&caps, 3) == "b", "((a)|(b))+ sur abba")
        },
        None => { check(failures, false, "((a)|(b))+ sans correspondance") },
    }
    // paresseux contre glouton
    match re("<(.+)>").captures("<a><b>") {
        Some(caps) => { check(failures, group_text(&caps, 1) == "a><b", "<(.+)> glouton") },
        None => { check(failures, false, "glouton sans correspondance") },
    }
    match re("<(.+?)>").captures("<a><b>") {
        Some(caps) => { check(failures, group_text(&caps, 1) == "a", "<(.+?)> paresseux") },
        None => { check(failures, false, "paresseux sans correspondance") },
    }
    // nom entre chevrons à la façon de Rust
    match re("(?<k>\\w+)=(?<v>\\w+)").captures("x=1") {
        Some(caps) => {
            check(failures, group_text(&caps, 1) == "x" && caps.text_named("v").unwrap() == "1", "(?<nom>…)")
        },
        None => { check(failures, false, "(?<nom>) sans correspondance") },
    }
}

fn test_replace(failures: &mut i64) {
    let r = re("(\\w+)@(\\w+)")
    check(failures, r.replace_all("a@b et c@d", "$2:$1") == "b:a et d:c", "$2:$1")
    check(failures, r.replace("a@b et c@d", "[$0]") == "[a@b] et c@d", "replace : seulement la première")
    check(failures, r.replacen("a@b c@d e@f", 2, "<$1>") == "<a> <c> e@f", "replacen limité à 2")
    check(failures, r.replacen("a@b c@d", 0, "!") == "! !", "replacen 0 = toutes")
    check(failures, r.replace_all("rien", "x") == "rien", "sans correspondance : texte inchangé")
    check(failures, r.replace_all("a@b", "$$1") == "$1", "$$ donne un dollar")
    check(failures, r.replace_all("a@b", "${1}x") == "ax", "${1}x")
    check(failures, r.replace_all("a@b", "$1x") == "", "$1x désigne le groupe nommé 1x (inexistant)")
    check(failures, r.replace_all("a@b", "$9") == "", "groupe inexistant : texte vide")
    check(failures, r.replace_all("a@b", "a$") == "a$", "$ final littéral")
    check(failures, r.replace_all("a@b", "${1") == "${1", "${ non fermé : littéral")
    check(failures, r.replace_all("a@b", "${}") == "${}", "${} littéral")
    check(failures, r.replace_all("a@b", "é$0😀") == "éa@b😀", "modèle multi-octets")
    let named = re("(?P<k>\\w+)=(?P<v>\\d+)")
    check(failures, named.replace_all("a=1, b=22", "$v:$k") == "1:a, 22:b", "$nom")
    check(failures, named.replace_all("a=1", "${k}_${v}") == "a_1", "${nom}")
    check(failures, named.replace_all("a=1", "$k_$v") == "1", "$k_ prend le nom k_ (inexistant, vide) puis $v")
    let opt = re("(a)|(b)")
    check(failures, opt.replace_all("ab", "[$1|$2]") == "[a|][|b]", "groupes absents : texte vide")
    check(failures, re("x*").replace_all("abxd", "-") == "-a-b-d-", "x* : correspondances vides et non vides")
    check(failures, re("").replace_all("é", "-") == "-é-", "motif vide sur du multi-octets")
    check(failures, re("\\s+").replace_all("a  b \t c", " ") == "a b c", "espaces repliés")
    check(failures, re("^").replace_all("a\nb", "> ") == "> a\nb", "^ une fois")
    check(failures, re("(?m)^").replace_all("a\nb", "> ") == "> a\n> b", "(?m)^ à chaque ligne")
    check(failures, re("(\\w)(\\w*)").replace_with("hello big world", upper_group_one) == "H B W", "replace_with : fonction")
    check(failures, re("[aeiou]").replace_with("education", bracket_all) == "[e]d[u]c[a]t[i][o]n", "replace_with : texte entier")
    check(failures, re("x").replace_with("abc", bracket_all) == "abc", "replace_with sans correspondance")
    check(failures, re("[aeiou]").replacen_with("education", 2, bracket_all) == "[e]d[u]cation", "replacen_with limité à 2")
}

fn test_split(failures: &mut i64) {
    check(failures, joined(re(",").split("a,b,,c")) == "a|b||c", "split sur ,")
    check(failures, re(",").split("a,b,,c").len() == 4, "split garde les morceaux vides")
    check(failures, re(",").split("").len() == 1, "split d'un texte vide : un morceau vide")
    check(failures, joined(re(",").split(",a,")) == "|a|", "split : morceaux vides de bord")
    check(failures, joined(re("\\s+").split("a  b\tc")) == "a|b|c", "split sur espaces")
    check(failures, joined(re("x").split("abc")) == "abc", "split sans correspondance")
    check(failures, joined(re("").split("abc")) == "|a|b|c|", "split sur motif vide")
    check(failures, joined(re(",").splitn("a,b,c,d", 2)) == "a|b,c,d", "splitn 2")
    check(failures, joined(re(",").splitn("a,b,c,d", 3)) == "a|b|c,d", "splitn 3")
    check(failures, joined(re(",").splitn("a,b", 5)) == "a|b", "splitn plus grand que le nombre de morceaux")
    check(failures, joined(re(",").splitn("a,b,c", 1)) == "a,b,c", "splitn 1 = texte entier")
    check(failures, joined(re("é").split("aébé")) == "a|b|", "split sur une lettre multi-octets")
    check(failures, joined(re("(,)").split("a,b")) == "a|b", "les groupes ne sont pas insérés dans split")
}

fn test_escape(failures: &mut i64) {
    check(failures, Regex::escape("a.b*c") == "a\\.b\\*c", "escape de . et *")
    check(failures, Regex::escape("(a|b)[c]{2}^$+?\\#&-~") == "\\(a\\|b\\)\\[c\\]\\{2\\}\\^\\$\\+\\?\\\\\\#\\&\\-\\~", "escape de tous les métacaractères")
    check(failures, Regex::escape("é😀 plain") == "é😀 plain", "escape ne touche pas le reste")
    check(failures, Regex::escape("") == "", "escape du vide")
    let special: string = String.from("1+1=2? (oui) [x] {y} a|b ^$ \\ . * # & - ~")
    let pattern: string = Regex::escape(&special)
    let r = re(&pattern)
    check(failures, r.is_match(&special) && span_is(r.find(&special), 0, mem.str_len(&special)), "le motif échappé reconnaît le littéral")
    check(failures, !r.is_match("1+1=2? (oui) [x] {y} a|b ^$ \\ . * # & -"), "…et seulement lui")
}

fn test_set(failures: &mut i64) {
    let mut patterns: Vec<string> = Vec::new()
    patterns.push(String.from("^a"))
    patterns.push(String.from("b+"))
    patterns.push(String.from("\\d"))
    patterns.push(String.from("z$"))
    match RegexSet::new(&patterns) {
        Ok(set) => {
            check(failures, set.len() == 4, "RegexSet::len")
            let hits: Vec<usize> = set.matches("abb1")
            check(failures, hits.len() == 3 && *hits.get(0) == 0 && *hits.get(1) == 1 && *hits.get(2) == 2, "RegexSet::matches")
            let only: Vec<usize> = set.matches("xyz")
            check(failures, only.len() == 1 && *only.get(0) == 3, "RegexSet : un seul motif")
            check(failures, set.matches("").len() == 0, "RegexSet : aucun motif")
            check(failures, set.is_match("5") && !set.is_match("xy"), "RegexSet::is_match")
        },
        Err(e) => { check(failures, false, "RegexSet::new a échoué") },
    }
    patterns.push(String.from("("))
    match RegexSet::new(&patterns) {
        Ok(set) => { check(failures, false, "RegexSet avec un motif invalide doit échouer") },
        Err(e) => { check(failures, e.position() == 0 && e.kind() == "syntax", "RegexSet : l'erreur du motif invalide") },
    }
}

fn test_utf8(failures: &mut i64) {
    check(failures, span_is(re(".").find("é"), 0, 2), ". reconnaît é en entier")
    check(failures, span_is(re(".").find("😀"), 0, 4), ". reconnaît un emoji en entier")
    check(failures, re("^.$").is_match("😀") && re("^.$").is_match("é") && !re("^.$").is_match("ab"), "^.$ sur un point de code")
    check(failures, span_is(re("[^a]").find("aé"), 1, 3), "[^a] reconnaît é")
    check(failures, span_is(re("é").find("café"), 3, 5), "littéral é")
    check(failures, span_is(re("\\u00e9").find("café"), 3, 5), "\\u00e9")
    check(failures, span_is(re("\\x{1F600}").find("a😀"), 1, 5), "\\x{1F600}")
    check(failures, span_is(re("\\xE9").find("café"), 3, 5), "\\xE9 est U+00E9")
    check(failures, span_is(re("[à-ÿ]+").find("xxcafé"), 5, 7), "classe de Latin-1")
    check(failures, span_is(re("[日-本]+").find("a日本b"), 1, 7), "classe CJK")
    check(failures, span_is(re("[^日本]").find("日本a"), 6, 7), "classe CJK niée")
    check(failures, span_is(re("(?i)é").find("É"), 0, 2), "(?i)é et É")
    check(failures, span_is(re("(?i)[а-я]+").find("ПРИВЕТ"), 0, 12), "(?i) cyrillique")
    check(failures, span_is(re("(?i)ΑΒΓ").find("αβγ"), 0, 6), "(?i) grec")
    check(failures, span_is(re("(?i)ÿ").find("Ÿ"), 0, 2), "(?i)ÿ et Ÿ")
    check(failures, span_is(re("x{2}").find("éxx"), 2, 4), "répétition après du multi-octets")
    check(failures, re("(?s).").find_all("é😀a\n").len() == 4, "(?s). reconnaît \\n")
    check(failures, re(".").find_all("é😀a\n").len() == 3, ". refuse \\n")
}

fn test_invalid_text(failures: &mut i64) {
    // 'a' 0xFF 'b' 0xC3 : 0xFF est invalide, 0xC3 est un début de séquence tronqué
    let mut v: Vec<u8> = Vec::new()
    v.push(97)
    v.push(255)
    v.push(98)
    v.push(195)
    let text1: string = bytes_text(&v)
    check(failures, spans(re(".").find_all(&text1)) == "0-1,2-3", ". saute les octets invalides")
    check(failures, spans(re("[^a]").find_all(&text1)) == "2-3", "[^a] ne reconnaît pas un octet invalide")
    check(failures, spans(re("(?s).").find_all(&text1)) == "0-1,2-3", "(?s). non plus")
    check(failures, re("a.b").find_all(&text1).len() == 0, "a.b ne traverse pas un octet invalide")
    check(failures, spans(re("").find_all(&text1)) == "0-0,1-1,2-2,3-3,4-4", "correspondances vides : un octet invalide par position")
    check(failures, spans(re("\\w+").find_all(&text1)) == "0-1,2-3", "\\w s'arrête aux octets invalides")
    check(failures, spans(re("\\b").find_all(&text1)) == "0-0,1-1,2-2,3-3", "\\b autour des octets invalides")
    check(failures, re("^a$").find_all(&text1).len() == 0, "^a$")
    // Latin-1 isolé : 0xE9 seul
    let mut l: Vec<u8> = Vec::new()
    l.push(99)
    l.push(233)
    let latin: string = bytes_text(&l)
    check(failures, re("é").find_all(&latin).len() == 0, "0xE9 isolé n'est pas é")
    check(failures, span_is(re("c").find(&latin), 0, 1), "texte valide avant l'octet invalide")
    // séquences UTF-8 mal formées : surlongue, substitut, au-delà de U+10FFFF, tronquée
    let mut bad: Vec<u8> = Vec::new()
    bad.push(192)
    bad.push(128)
    bad.push(237)
    bad.push(160)
    bad.push(128)
    bad.push(244)
    bad.push(144)
    bad.push(128)
    bad.push(128)
    bad.push(226)
    bad.push(130)
    let broken: string = bytes_text(&bad)
    check(failures, re("(?s).").find_all(&broken).len() == 0, "surlongue, substitut, > U+10FFFF et séquence tronquée : rien ne correspond")
    check(failures, re("").find_all(&broken).len() == 12, "…et chaque octet est une position")
    // une séquence valide au milieu reste lue
    let mut mixed: Vec<u8> = Vec::new()
    mixed.push(255)
    mixed.push(195)
    mixed.push(169)
    mixed.push(255)
    let around: string = bytes_text(&mixed)
    check(failures, spans(re("é").find_all(&around)) == "1-3", "é entouré d'octets invalides")
    check(failures, spans(re(".").find_all(&around)) == "1-3", ". lit é entouré d'octets invalides")
    // un octet invalide à la toute fin, motif ancré à la fin
    check(failures, re("$").find_all(&text1).len() == 1, "$ en fin de texte invalide")
    check(failures, !re("b$").is_match(&text1), "b$ : l'octet 0xC3 final n'est pas la fin de b")
}

fn test_flags(failures: &mut i64) {
    check(failures, re("(?i)abc").is_match("xABCx") && !re("abc").is_match("xABCx"), "(?i)")
    check(failures, re("a(?i)b").is_match("aB") && !re("a(?i)b").is_match("AB"), "drapeau au milieu du motif")
    check(failures, re("a(?i:b)c").is_match("aBc") && !re("a(?i:b)c").is_match("aBC"), "(?i:…) borné")
    check(failures, re("(?i)a(?-i)b").is_match("Ab") && !re("(?i)a(?-i)b").is_match("AB"), "(?-i)")
    check(failures, re("(a(?i)b)c").is_match("aBc") && !re("(a(?i)b)c").is_match("aBC"), "un drapeau ne sort pas de son groupe")
    check(failures, re("(?m)^b$").is_match("a\nb\nc") && !re("^b$").is_match("a\nb\nc"), "(?m)")
    check(failures, re("(?s)a.b").is_match("a\nb") && !re("a.b").is_match("a\nb"), "(?s)")
    check(failures, re("(?x) a b # commentaire\n c").is_match("abc"), "(?x)")
    check(failures, re("(?x)a\\ b").is_match("a b"), "(?x) et espace échappée")
    // CRLF : `$` ne reconnaît que `\n`
    check(failures, !re("(?m)^a$").is_match("a\r\nb"), "(?m)$ ne voit pas \\r\\n comme fin de ligne")
    check(failures, re("(?m)^a\\r?$").is_match("a\r\nb"), "(?m)^a\\r?$ sur CRLF")
    check(failures, spans(re("(?m)^.*$").find_all("ab\r\ncd")) == "0-3,4-6", "(?m)^.*$ garde le \\r dans la ligne")
    check(failures, !re("a$").is_match("a\n") && re("a\\n$").is_match("a\n"), "$ strict : ni avant ni après un \\n final")
    check(failures, re("\\Aa\\z").is_match("a") && !re("\\Aa\\z").is_match("a\n"), "\\A et \\z")
    check(failures, !re("(?m)\\Ab").is_match("a\nb") && !re("(?m)a\\z").is_match("a\nb"), "\\A et \\z ignorent (?m)")
    // mêmes drapeaux par les options
    let mut o = Options::new()
    o.case_insensitive = true
    check(failures, re_opts("abc", &o).is_match("ABC"), "Options.case_insensitive")
    let mut o2 = Options::new()
    o2.multi_line = true
    check(failures, re_opts("^b$", &o2).is_match("a\nb\nc"), "Options.multi_line")
    let mut o3 = Options::new()
    o3.dot_all = true
    check(failures, re_opts("a.b", &o3).is_match("a\nb"), "Options.dot_all")
    let mut o4 = Options::new()
    o4.extended = true
    check(failures, re_opts("a b", &o4).is_match("ab"), "Options.extended")
    let mut o5 = Options::new()
    o5.unicode = true
    check(failures, re_opts("^\\w+$", &o5).is_match("été"), "Options.unicode")
    check(failures, !re("^\\w+$").is_match("été"), "\\w ASCII par défaut")
}

fn test_unicode_classes(failures: &mut i64) {
    check(failures, span_is(re("\\w+").find("été"), 2, 3), "\\w ASCII : seulement le t")
    check(failures, span_is(re("(?u)\\w+").find("été"), 0, 5), "(?u)\\w+ : lettres accentuées")
    check(failures, span_is(re("(?u)\\w+").find("日本語 abc"), 0, 9), "(?u)\\w+ : CJK")
    check(failures, span_is(re("(?u)\\w+").find("Привет мир"), 0, 12), "(?u)\\w+ : cyrillique")
    check(failures, !re("\\d").is_match("٣٤"), "\\d ASCII refuse les chiffres arabes")
    check(failures, span_is(re("(?u)\\d+").find("a٣٤b"), 1, 5), "(?u)\\d+ : chiffres arabo-indiens")
    check(failures, span_is(re("(?u)\\d+").find("x１２３y"), 1, 10), "(?u)\\d+ : chiffres pleine chasse")
    check(failures, !re("\\s").is_match(" ") , "\\s ASCII refuse l'espace insécable")
    check(failures, re("(?u)\\s").is_match(" ") && re("(?u)\\s").is_match("　"), "(?u)\\s : insécable et idéographique")
    check(failures, span_is(re("(?u)\\bété\\b").find("l'été"), 2, 7), "(?u)\\b entre apostrophe et lettres accentuées")
    check(failures, span_is(re("\\bt").find("été t"), 2, 3), "\\b ASCII : é n'est pas un mot, le t à l'intérieur est une frontière")
    check(failures, span_is(re("(?u)[^\\w]+").find("ab, cd"), 2, 4), "(?u)[^\\w]+")
    check(failures, re("(?u)\\W").is_match("-") && !re("(?u)\\W").is_match("é"), "(?u)\\W")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_basics(&mut failures)
    test_find_at(&mut failures)
    test_find_all(&mut failures)
    test_captures(&mut failures)
    test_replace(&mut failures)
    test_split(&mut failures)
    test_escape(&mut failures)
    test_set(&mut failures)
    test_utf8(&mut failures)
    test_invalid_text(&mut failures)
    test_flags(&mut failures)
    test_unicode_classes(&mut failures)
    return finish(failures)
}
"####;

const SYNTAXE: &str = r####"
use std::regex::Regex;
use std::regex::RegexError;
use std::regex::Options;
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;

// Le motif doit être refusé : genre d'erreur et indice de l'octet fautif.
fn refuse(failures: &mut i64, pat: &str, kind: &str, position: usize) {
    match Regex::new(pat) {
        Ok(r) => {
            print("accepté à tort :", pat)
            check(failures, false, "motif refusé")
        },
        Err(e) => {
            let ok: bool = e.kind() == kind && e.position() == position
            if !ok {
                print("motif", pat, "genre", e.kind(), "position", e.position(), "message", e.message(), "attendu", kind, position)
            }
            check(failures, ok, pat)
        },
    }
}

fn accepte(failures: &mut i64, pat: &str) {
    match Regex::new(pat) {
        Ok(r) => { check(failures, true, pat) },
        Err(e) => {
            print("refusé à tort :", pat, e.describe())
            check(failures, false, pat)
        },
    }
}

fn refuse_avec(failures: &mut i64, pat: &str, opts: &Options, kind: &str, what: &str) {
    match Regex::with_options(pat, opts) {
        Ok(r) => {
            print("accepté à tort :", pat)
            check(failures, false, what)
        },
        Err(e) => {
            if e.kind() != kind {
                print("motif", pat, "genre", e.kind(), "attendu", kind)
            }
            check(failures, e.kind() == kind, what)
        },
    }
}

fn repeat(chunk: &str, times: usize) -> string {
    let mut b = StringBuilder::with_capacity(mem.str_len(chunk) * times + 10)
    let mut i: usize = 0
    while i < times {
        b.push_str(chunk)
        i += 1
    }
    return b.to_string()
}

fn test_syntax_errors(failures: &mut i64) {
    refuse(failures, "(", "syntax", 0)
    refuse(failures, ")", "syntax", 0)
    refuse(failures, "a)", "syntax", 1)
    refuse(failures, "(a", "syntax", 0)
    refuse(failures, "((a)", "syntax", 0)
    refuse(failures, "[a-", "syntax", 0)
    refuse(failures, "[a", "syntax", 0)
    refuse(failures, "[", "syntax", 0)
    refuse(failures, "[]", "syntax", 0)
    refuse(failures, "a{2,1}", "syntax", 1)
    refuse(failures, "a{", "syntax", 1)
    refuse(failures, "a{x}", "syntax", 1)
    refuse(failures, "a{1", "syntax", 1)
    refuse(failures, "a{,2}", "syntax", 1)
    refuse(failures, "*a", "syntax", 0)
    refuse(failures, "+", "syntax", 0)
    refuse(failures, "?", "syntax", 0)
    refuse(failures, "{2}", "syntax", 0)
    refuse(failures, "a|*", "syntax", 2)
    refuse(failures, "(*)", "syntax", 1)
    refuse(failures, "(?i)*", "syntax", 4)
    refuse(failures, "(?P<n>a)(?P<n>b)", "duplicate_name", 8)
    refuse(failures, "(?P<n>a)(?<n>b)", "duplicate_name", 8)
    refuse(failures, "(?P<1a>x)", "syntax", 4)
    refuse(failures, "(?P<>x)", "syntax", 4)
    refuse(failures, "(?P<n", "syntax", 0)
    refuse(failures, "\\", "syntax", 0)
    refuse(failures, "a\\", "syntax", 1)
    refuse(failures, "\\q", "syntax", 0)
    refuse(failures, "\\Z", "syntax", 0)
    refuse(failures, "[z-a]", "syntax", 1)
    refuse(failures, "[\\d-z]", "syntax", 3)
    refuse(failures, "[[:foo:]]", "syntax", 1)
    refuse(failures, "(?z)", "syntax", 2)
    refuse(failures, "(?i", "syntax", 0)
    refuse(failures, "(?)", "syntax", 0)
    refuse(failures, "(?-)", "syntax", 0)
    refuse(failures, "(?i-)", "syntax", 4)
    refuse(failures, "\\x", "syntax", 2)
    refuse(failures, "\\x4", "syntax", 3)
    refuse(failures, "\\xZZ", "syntax", 2)
    refuse(failures, "\\x{110000}", "syntax", 0)
    refuse(failures, "\\x{D800}", "syntax", 0)
    refuse(failures, "\\x{}", "syntax", 0)
    refuse(failures, "\\u12", "syntax", 4)
}

fn test_unsupported(failures: &mut i64) {
    refuse(failures, "\\1", "unsupported", 0)
    refuse(failures, "(a)\\1", "unsupported", 3)
    refuse(failures, "(?P=n)", "unsupported", 0)
    refuse(failures, "(?=a)", "unsupported", 0)
    refuse(failures, "(?!a)", "unsupported", 0)
    refuse(failures, "(?<=a)", "unsupported", 0)
    refuse(failures, "(?<!a)", "unsupported", 0)
    refuse(failures, "(?>a)", "unsupported", 0)
    accepte(failures, "\\p{L}")
    accepte(failures, "\\pL")
    refuse(failures, "\\p{Greek}", "unsupported", 0)
    refuse(failures, "\\P{Greek}", "unsupported", 0)
    refuse(failures, "[\\p{Greek}]", "unsupported", 1)
    refuse(failures, "[[a]]", "unsupported", 1)
    refuse(failures, "[a&&b]", "unsupported", 2)
    refuse(failures, "(?U)a", "unsupported", 2)
    refuse(failures, "\\b{start}", "unsupported", 0)
    match Regex::new("(?=a)") {
        Ok(r) => { check(failures, false, "is_unsupported") },
        Err(e) => { check(failures, e.is_unsupported(), "is_unsupported pour l'anticipation") },
    }
    match Regex::new("(") {
        Ok(r) => { check(failures, false, "is_unsupported faux") },
        Err(e) => { check(failures, !e.is_unsupported(), "is_unsupported faux pour une erreur de syntaxe") },
    }
    // les points d'accroche des propriétés : Any et ASCII sont connues
    accepte(failures, "\\p{Any}")
    accepte(failures, "\\p{ASCII}+")
    accepte(failures, "[^\\p{ASCII}]")
    match Regex::new("\\p{ASCII}+") {
        Ok(r) => { check(failures, r.is_match("abc") && !r.is_match("é"), "\\p{ASCII}") },
        Err(e) => { check(failures, false, "\\p{ASCII} refusé") },
    }
}

fn test_accepted(failures: &mut i64) {
    accepte(failures, "")
    accepte(failures, "a**")
    accepte(failures, "(?:a|)*")
    accepte(failures, "a{0}")
    accepte(failures, "a{1000}")
    accepte(failures, "[]a]")
    accepte(failures, "[^]a]")
    accepte(failures, "[a-]")
    accepte(failures, "[-a]")
    accepte(failures, "[a\\-z]")
    accepte(failures, "\\.\\*\\+\\?\\(\\)\\[\\]\\{\\}\\|\\^\\$\\\\\\/\\-\\#")
    accepte(failures, "(?i)(?m)(?s)(?x)(?u)")
    accepte(failures, "(?i-m)a")
    accepte(failures, "(?P<_n1>a)(?P<N2>b)")
    accepte(failures, "(?<a>x)(?<b>y)")
    accepte(failures, "é{2}")
    accepte(failures, "[[:alpha:][:digit:]_]")
    accepte(failures, "\\x41\\x{41}\\u0041\\U00000041")
    accepte(failures, "(?x) a # commentaire")
    accepte(failures, "\\0")
}

fn test_utf8_pattern(failures: &mut i64) {
    // le motif lui-même doit être de l'UTF-8 valide
    let mut v: Vec<u8> = Vec::new()
    v.push(97)
    v.push(255)
    let pat: string = text::from_bytes(&v)
    refuse(failures, &pat, "invalid_utf8", 1)
    let mut w: Vec<u8> = Vec::new()
    w.push(91)
    w.push(195)
    w.push(93)
    let pat2: string = text::from_bytes(&w)
    refuse(failures, &pat2, "invalid_utf8", 1)
    let mut z: Vec<u8> = Vec::new()
    z.push(237)
    z.push(160)
    z.push(128)
    let pat3: string = text::from_bytes(&z)
    refuse(failures, &pat3, "invalid_utf8", 0)
}

fn test_limits(failures: &mut i64) {
    let big: string = repeat("a", 1000000)
    refuse(failures, &big, "pattern_too_large", 262144)
    let deep: string = repeat("(", 100000)
    refuse(failures, &deep, "too_deep", 250)
    let deep_nc: string = repeat("(?:", 100000)
    refuse(failures, &deep_nc, "pattern_too_large", 262144)
    let deep_mid: string = repeat("(?:", 5000)
    refuse(failures, &deep_mid, "too_deep", 750)
    let closing: string = repeat(")", 100000)
    refuse(failures, &closing, "syntax", 0)
    let stars: string = repeat("a*", 100000)
    refuse(failures, &stars, "program_too_large", 66667)
    refuse(failures, "a{1000}{1000}", "program_too_large", 0)
    refuse(failures, "a{1001}", "repeat_too_large", 1)
    refuse(failures, "a{99999999999}", "repeat_too_large", 1)
    refuse(failures, "(a{1000}){1000}", "program_too_large", 1)
    refuse(failures, "((a{100}){100}){100}", "program_too_large", 2)
    refuse(failures, "(?:){1000}{1000}{1000}", "program_too_large", 3)
    refuse(failures, "(?:a{0,1000}){0,1000}", "program_too_large", 3)
    let alts: string = repeat("a|", 100000)
    refuse(failures, &alts, "program_too_large", 0)
    let groups: string = repeat("()", 50000)
    refuse(failures, &groups, "program_too_large", 99998)
    let stacked: string = repeat("*", 300)
    let mut sb = StringBuilder::new()
    sb.push_str("a")
    sb.push_str(&stacked)
    let many_stars: string = sb.to_string()
    refuse(failures, &many_stars, "too_deep", 251)
    // groupes imbriqués ET répétitions empilées à chaque niveau : la hauteur de l'arbre est bornée aussi
    let tail: string = repeat("*", 100)
    let mut nested: string = String.from("a")
    let mut level: usize = 0
    while level < 200 {
        let mut grow = StringBuilder::new()
        grow.push_byte(40)
        grow.push_str(&nested)
        grow.push_byte(41)
        grow.push_str(&tail)
        nested = grow.to_string()
        level += 1
    }
    let default_options: Options = Options::new()
    refuse_avec(failures, &nested, &default_options, "too_deep", "hauteur de l'arbre bornée (200 niveaux × 100 étoiles)")
    accepte(failures, "a{1000}")
    accepte(failures, "[a-z]{1000}x{1000}")
    accepte(failures, "(a|b){1000}")
    accepte(failures, "(?u)\\w{1000}")
    // limites configurables
    let mut o = Options::new()
    o.max_pattern_bytes = 10
    refuse_avec(failures, "abcdefghijk", &o, "pattern_too_large", "max_pattern_bytes")
    match Regex::with_options("abcdefghij", &o) {
        Ok(r) => { check(failures, true, "motif de 10 octets accepté") },
        Err(e) => { check(failures, false, "motif de 10 octets accepté") },
    }
    let mut o2 = Options::new()
    o2.max_nesting = 3
    refuse_avec(failures, "((((a))))", &o2, "too_deep", "max_nesting")
    accepte_avec(failures, "(((a)))", &o2, "max_nesting : 3 niveaux acceptés")
    let mut o3 = Options::new()
    o3.max_program = 50
    refuse_avec(failures, "a{100}", &o3, "program_too_large", "max_program")
    accepte_avec(failures, "a{20}", &o3, "max_program : 20 instructions")
    let mut o4 = Options::new()
    o4.max_repeat = 5
    refuse_avec(failures, "a{6}", &o4, "repeat_too_large", "max_repeat")
    accepte_avec(failures, "a{5}", &o4, "max_repeat : 5 accepté")
    let mut o5 = Options::new()
    o5.max_repeat = 100000
    refuse_avec(failures, "a{1001}", &o5, "repeat_too_large", "max_repeat ne dépasse jamais 1000")
    let mut o6 = Options::new()
    o6.max_memory = 20000
    refuse_avec(failures, "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)(m)(n)(o)(p)(q)(r)(s)(t){50}", &o6, "program_too_large", "max_memory")
    let mut o7 = Options::new()
    o7.max_program = 1000000
    o7.max_pattern_bytes = 2000000
    let huge: string = repeat("a", 1000000)
    refuse_avec(failures, &huge, &o7, "program_too_large", "motif de 1 Mo avec des limites relevées : programme trop grand")
    o7.max_program = 3000000
    o7.max_memory = 1000000000000
    match Regex::with_options("abc", &o7) {
        Ok(r) => { check(failures, r.is_match("xabc"), "limites très relevées : le motif ordinaire marche") },
        Err(e) => { check(failures, false, "limites très relevées") },
    }
}

fn accepte_avec(failures: &mut i64, pat: &str, opts: &Options, what: &str) {
    match Regex::with_options(pat, opts) {
        Ok(r) => { check(failures, true, what) },
        Err(e) => {
            print("refusé à tort :", pat, e.describe())
            check(failures, false, what)
        },
    }
}

fn test_messages(failures: &mut i64) {
    match Regex::new("a{2,1}") {
        Ok(r) => { check(failures, false, "message") },
        Err(e) => {
            check(failures, e.position() == 1, "position de l'erreur")
            let d: string = e.describe()
            check(failures, text::contains(&d, "(octet 1)"), "describe contient la position")
            let m: string = e.message()
            check(failures, mem.str_len(&m) > 0, "message non vide")
        },
    }
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_syntax_errors(&mut failures)
    test_unsupported(&mut failures)
    test_accepted(&mut failures)
    test_utf8_pattern(&mut failures)
    test_limits(&mut failures)
    test_messages(&mut failures)
    return finish(failures)
}
"####;

const CHARGE: &str = r####"
use std::regex::Regex;
use std::regex::Match;
use std::regex::Captures;
use std::collections::vec::Vec;
use std::text;
use std::text::StringBuilder;
use std::time::Instant;
use std::threading;
use std::threading::Shared;
use std::threading::Thread;
use std::threading::Send;

fn re(pat: &str) -> Regex {
    match Regex::new(pat) {
        Ok(r) => { return r },
        Err(e) => {
            print("motif de test invalide", pat, e.describe())
            panic("motif de test invalide")
        },
    }
}

fn repeat(chunk: &str, times: usize) -> string {
    let mut b = StringBuilder::with_capacity(mem.str_len(chunk) * times + 10)
    let mut i: usize = 0
    while i < times {
        b.push_str(chunk)
        i += 1
    }
    return b.to_string()
}

fn span_is(found: Option<Match>, a: usize, b: usize) -> bool {
    match found {
        Some(m) => { return m.start == a && m.end == b },
        None => { return false },
    }
}

fn is_none(found: Option<Match>) -> bool {
    match found {
        Some(m) => { return false },
        None => { return true },
    }
}

// Durée (ms) de `is_match`, `find` et `captures` sur `source`, dont aucun ne
// doit trouver de correspondance ; rend la plus longue des trois.
fn slowest_miss(r: &Regex, source: &str) -> i64 {
    let t1 = Instant::now()
    let hit: bool = r.is_match(source)
    let a: i64 = t1.elapsed_ms()
    let t2 = Instant::now()
    let found = r.find(source)
    let b: i64 = t2.elapsed_ms()
    let t3 = Instant::now()
    let caps = r.captures(source)
    let c: i64 = t3.elapsed_ms()
    let mut none = !hit && is_none(found)
    match caps {
        Some(x) => { none = false },
        None => { },
    }
    if !none {
        print("une correspondance inattendue")
        return 1000000
    }
    let mut worst: i64 = a
    if b > worst {
        worst = b
    }
    if c > worst {
        worst = c
    }
    return worst
}

// Le motif échoue sur `n` et sur `4n` caractères en temps linéaire.
fn linear_miss(failures: &mut i64, pat: &str, unit: &str, n: usize) {
    let r = re(pat)
    let small: string = repeat(unit, n)
    let big: string = repeat(unit, n * 4)
    let t_small: i64 = slowest_miss(&r, &small)
    let t_big: i64 = slowest_miss(&r, &big)
    print(pat, "n =", n, ":", t_small, "ms ;", n * 4, ":", t_big, "ms")
    check(failures, t_small < 20000 && t_big < 60000, pat)
    // linéaire : ×4 sur le texte ne coûte pas plus de ×12 plus 3 s de bruit (une machine chargée fausse les mesures courtes)
    check(failures, t_big <= 12 * t_small + 3000, pat)
}

fn test_pathological(failures: &mut i64) {
    linear_miss(failures, "(a+)+b", "a", 100000)
    linear_miss(failures, "(a*)*c", "a", 100000)
    linear_miss(failures, "(x+x+)+y", "x", 100000)
    linear_miss(failures, "(a|aa)+b", "a", 100000)
    linear_miss(failures, "(a|a)*b", "a", 100000)
    linear_miss(failures, "((a+)+)+b", "a", 50000)
    linear_miss(failures, "(?:a+)+b", "a", 100000)
    linear_miss(failures, "(a?){30}a{30}b", "a", 20000)
    linear_miss(failures, "(.*a){10}b", "a", 20000)
    linear_miss(failures, "(\\w+\\s?)*\\d$", "ab ", 30000)
    // et le cas qui réussit : tout le texte
    let all_a: string = repeat("a", 100000)
    let with_b: string = repeat("a", 100000)
    let mut sb = StringBuilder::new()
    sb.push_str(&with_b)
    sb.push_str("b")
    let text_b: string = sb.to_string()
    check(failures, span_is(re("(a+)+b").find(&text_b), 0, 100001), "(a+)+b trouve la fin")
    check(failures, span_is(re("(a*)*b").find(&text_b), 0, 100001), "(a*)*b trouve la fin")
    check(failures, span_is(re("(x+x+)+y").find("xxxxxxxxy"), 0, 9), "(x+x+)+y sur un texte court")
    check(failures, re("^(a+)+$").is_match(&all_a), "^(a+)+$ sur 100 000 a")
    match re("(a+)+b").captures(&text_b) {
        Some(c) => {
            match c.get(1) {
                Some(m) => { check(failures, m.start == 0 && m.end == 100000, "groupe de (a+)+b : dernière itération") },
                None => { check(failures, false, "groupe 1 absent") },
            }
        },
        None => { check(failures, false, "captures de (a+)+b") },
    }
}

fn test_big_text(failures: &mut i64) {
    let filler: string = repeat("the quick brown fox jumps over the lazy dog. ", 222222)
    let mut sb = StringBuilder::new()
    sb.push_str(&filler)
    sb.push_str("needle 12345 end")
    let haystack: string = sb.to_string()
    let size: usize = mem.str_len(&haystack)
    check(failures, size == 10000006, "10 Mo de texte")
    let t = Instant::now()
    check(failures, span_is(re("needle").find(&haystack), 9999990, 9999996), "littéral à la fin de 10 Mo")
    check(failures, span_is(re("[0-9]+").find(&haystack), 9999997, 10000002), "classe à la fin de 10 Mo")
    check(failures, span_is(re("(?i)NEEDLE").find(&haystack), 9999990, 9999996), "(?i) à la fin de 10 Mo")
    check(failures, span_is(re("needle|haystack").find(&haystack), 9999990, 9999996), "alternative de littéraux")
    check(failures, span_is(re("^the").find(&haystack), 0, 3), "ancré au début")
    check(failures, is_none(re("^needle").find(&haystack)), "ancré : refus immédiat")
    check(failures, span_is(re("end$").find(&haystack), 10000003, 10000006), "ancré à la fin")
    check(failures, re("lazy dog\\.").find_all(&haystack).len() == 222222, "find_all : 222 222 occurrences")
    let ms: i64 = t.elapsed_ms()
    print("recherches sur 10 Mo :", ms, "ms")
    check(failures, ms < 120000, "les recherches sur 10 Mo se terminent")

    // motifs plus coûteux sur 2 Mo
    let small: string = repeat("the quick brown fox jumps over the lazy dog. ", 44444)
    let mut sb2 = StringBuilder::new()
    sb2.push_str(&small)
    sb2.push_str("needle 12345 end")
    let part: string = sb2.to_string()
    let psize: usize = mem.str_len(&part)
    let t2 = Instant::now()
    check(failures, is_none(re("\\w+@\\w+\\.com").find(&part)), "motif sans correspondance sur 2 Mo")
    check(failures, span_is(re("\\w+ \\d+ \\w+").find(&part), psize - 16, psize), "motif composé sur 2 Mo")
    let words: Vec<Match> = re("\\w+").find_all(&part)
    check(failures, words.len() == 399999, "399 999 mots")
    let replaced: string = re("fox").replace_all(&part, "cat")
    check(failures, mem.str_len(&replaced) == psize, "replace_all sur 2 Mo")
    let pieces: Vec<string> = re("\\. ").split(&part)
    check(failures, pieces.len() == 44445, "split sur 2 Mo")
    print("motifs coûteux sur 2 Mo :", t2.elapsed_ms(), "ms")
    check(failures, t2.elapsed_ms() < 180000, "les motifs coûteux sur 2 Mo se terminent")
}

fn test_many_matches(failures: &mut i64) {
    let ab: string = repeat("ab", 500000)
    check(failures, re("ab").find_all(&ab).len() == 500000, "500 000 correspondances")
    check(failures, re("").find_all(&ab).len() == 1000001, "correspondances vides en série")
    check(failures, re("a*?").find_all(&ab).len() == 1000001, "a*? : une vide par position")
    let caps: Vec<Captures> = re("(a)(b)").captures_all(&ab)
    check(failures, caps.len() == 500000, "500 000 captures")
    let no_b: string = re("b").replace_all(&ab, "")
    check(failures, mem.str_len(&no_b) == 500000, "replace_all supprime les b")
    let u: string = repeat("é😀", 100000)
    check(failures, re(".").find_all(&u).len() == 200000, "200 000 points de code multi-octets")
    check(failures, re("").find_all(&u).len() == 200001, "vides sur du multi-octets")
}

fn test_edges(failures: &mut i64) {
    let a1000: string = repeat("a", 1000)
    let a999: string = repeat("a", 999)
    check(failures, span_is(re("a{1000}").find(&a1000), 0, 1000), "a{1000}")
    check(failures, is_none(re("a{1000}").find(&a999)), "a{1000} sur 999 a")
    check(failures, span_is(re("(?:a{2}){500}").find(&a1000), 0, 1000), "(?:a{2}){500}")
    check(failures, span_is(re("a{500,1000}").find(&a1000), 0, 1000), "a{500,1000} glouton")
    check(failures, span_is(re("a{500,1000}?").find(&a1000), 0, 500), "a{500,1000}? paresseux")
    check(failures, span_is(re("(a|b){1000}").find(&a1000), 0, 1000), "(a|b){1000}")
    check(failures, re("(a)(a)(a)").captures_len() == 4, "captures_len")
    let many: string = repeat("(a)", 500)
    let r = re(&many)
    check(failures, r.captures_len() == 501, "500 groupes")
    let five_hundred: string = repeat("a", 500)
    match r.captures(&five_hundred) {
        Some(c) => {
            check(failures, c.len() == 501 && c.text(500).unwrap() == "a", "500 groupes : le dernier")
        },
        None => { check(failures, false, "500 groupes : correspondance") },
    }
    // profondeur : 250 niveaux passent, 251 non
    let open250: string = repeat("(", 250)
    let close250: string = repeat(")", 250)
    let mut sb = StringBuilder::new()
    sb.push_str(&open250)
    sb.push_str("a")
    sb.push_str(&close250)
    let deep_ok: string = sb.to_string()
    match Regex::new(&deep_ok) {
        Ok(r2) => { check(failures, r2.is_match("a") && r2.captures_len() == 251, "250 niveaux de groupes") },
        Err(e) => { check(failures, false, "250 niveaux de groupes") },
    }
    let open251: string = repeat("(", 251)
    let close251: string = repeat(")", 251)
    let mut sb2 = StringBuilder::new()
    sb2.push_str(&open251)
    sb2.push_str("a")
    sb2.push_str(&close251)
    let deep_bad: string = sb2.to_string()
    match Regex::new(&deep_bad) {
        Ok(r3) => { check(failures, false, "251 niveaux refusés") },
        Err(e) => { check(failures, e.kind() == "too_deep" && e.position() == 250, "251 niveaux refusés") },
    }
}

// ----- partage entre threads -----

struct Job {
    re: Shared<Regex>,
    text: string,
    expected: i64,
}

fn run_job(job: Job) -> i64 {
    let r: &Regex = job.re.get()
    let mut round: i64 = 0
    let mut bad: i64 = 0
    while round < 200 {
        let found: Vec<Match> = r.find_all(&job.text)
        if found.len() != try_as<usize>(job.expected).unwrap() {
            bad += 1
        }
        if !r.is_match(&job.text) {
            bad += 1
        }
        let replaced: string = r.replace_all(&job.text, "<$1>")
        if mem.str_len(&replaced) != mem.str_len(&job.text) + 2 * try_as<usize>(job.expected).unwrap() {
            bad += 1
        }
        round += 1
    }
    return bad
}

fn test_threads(failures: &mut i64) {
    let shared: Shared<Regex> = Shared::new(re("(\\d+)"))
    let mut fils: Vec<Thread<i64>> = Vec::new()
    let mut k: i64 = 0
    while k < 6 {
        let source: string = repeat("ab 12 cd 345 ", try_as<usize>(k + 1).unwrap() * 50)
        let job: Job = Job { re: shared.clone(), text: source, expected: (k + 1) * 100 }
        fils.push(threading::spawn(run_job, job))
        k += 1
    }
    let mut bad: i64 = 0
    while fils.len() > 0 {
        match fils.pop() {
            Some(f) => { bad += f.join() },
            None => { },
        }
    }
    check(failures, bad == 0, "six threads cherchent dans le même Regex")
    check(failures, shared.holders() == 1, "le Regex partagé n'a plus qu'un détenteur")
    check(failures, shared.get().is_match("x1"), "le Regex partagé reste utilisable")
}

fn main() -> i32 {
    let mut failures: i64 = 0
    test_pathological(&mut failures)
    test_edges(&mut failures)
    test_many_matches(&mut failures)
    test_threads(&mut failures)
    test_big_text(&mut failures)
    return finish(failures)
}
"####;

#[test]
fn python_1() {
    support::verifier("regex_python_1", PYTHON_1);
}

#[test]
fn python_2() {
    support::verifier("regex_python_2", PYTHON_2);
}

#[test]
fn python_3() {
    support::verifier("regex_python_3", PYTHON_3);
}

#[test]
fn api() {
    support::verifier("regex_api", API);
}

#[test]
fn syntaxe() {
    support::verifier_avec("regex_syntaxe", SYNTAXE, &[], Duration::from_secs(900));
}

#[test]
fn charge() {
    support::verifier_avec("regex_charge", CHARGE, &[], Duration::from_secs(900));
}

const PROPRIETES: &str = r####"
use std::regex::Regex;
use std::regex::RegexError;
use std::collections::vec::Vec;

// Propriétés Unicode `\p{…}` : catégories générales lues dans `std::unicode`.
fn trouve(failures: &mut i64, motif: &str, texte: &str, debut: usize, fin: usize) {
    match Regex::new(motif) {
        Ok(r) => {
            match r.find(texte) {
                Some(m) => {
                    check(failures, m.start == debut && m.end == fin, motif)
                    if m.start != debut || m.end != fin {
                        print(motif, m.start, m.end, "attendu", debut, fin)
                    }
                },
                None => { check(failures, false, motif) },
            }
        },
        Err(e) => {
            print(motif, e.describe())
            check(failures, false, motif)
        },
    }
}

fn absent(failures: &mut i64, motif: &str, texte: &str) {
    match Regex::new(motif) {
        Ok(r) => { check(failures, r.find(texte).is_none(), motif) },
        Err(e) => { check(failures, false, motif) },
    }
}

fn main() -> i32 {
    let mut failures: i64 = 0
    // é = 2 octets, ١٢٣ (chiffres arabo-indiens) = 6 octets
    let texte: &str = "été 42 Ça va, ÉLÈVE ١٢٣ x"
    trouve(&mut failures, "\\p{L}+", texte, 0, 5)
    trouve(&mut failures, "\\p{Letter}+", texte, 0, 5)
    trouve(&mut failures, "\\p{Lu}", texte, 9, 11)
    trouve(&mut failures, "\\p{Uppercase_Letter}+", texte, 9, 11)
    trouve(&mut failures, "\\p{Ll}+", texte, 0, 5)
    trouve(&mut failures, "\\p{Nd}+", texte, 6, 8)
    trouve(&mut failures, "\\P{L}+", texte, 5, 9)
    trouve(&mut failures, "\\p{^L}+", texte, 5, 9)
    trouve(&mut failures, "\\p{Letter}\\p{Punctuation}", texte, 14, 16)
    trouve(&mut failures, "\\p{P}", texte, 15, 16)
    trouve(&mut failures, "[\\p{Lu}\\p{Nd}]+", texte, 6, 8)
    trouve(&mut failures, "\\p{Zs}", texte, 5, 6)
    trouve(&mut failures, "\\p{Nd}+", "x ١٢٣ y", 2, 8)
    trouve(&mut failures, "\\p{Any}", "z", 0, 1)
    trouve(&mut failures, "\\p{ASCII}+", "ab日", 0, 2)
    absent(&mut failures, "\\p{Lu}", "tout en minuscules 123")
    absent(&mut failures, "\\p{Nd}", "pas de chiffre")
    // un nom inconnu ou un script n'est pas pris en charge
    match Regex::new("\\p{Greek}") {
        Ok(r) => { check(&mut failures, false, "script refusé") },
        Err(e) => { check(&mut failures, e.kind() == "unsupported", "script refusé") },
    }
    match Regex::new("\\p{Inconnu}") {
        Ok(r) => { check(&mut failures, false, "nom inconnu refusé") },
        Err(e) => { check(&mut failures, e.kind() == "unsupported", "nom inconnu refusé") },
    }
    return finish(failures)
}
"####;

#[test]
fn proprietes() {
    support::verifier("regex_proprietes", PROPRIETES);
}
