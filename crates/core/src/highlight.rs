//! Span classes are rouge's token classes: `k` keyword, `n` name, `s`
//! string, `c1` comment. `markdown.rs` wraps the output in rouge's
//! `highlighter-rouge` markup. Block comments also get `c1`.

use std::fmt::Write as _;

struct Lang {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    strings: &'static [char],
    keywords: &'static [&'static str],
    ignore_case: bool,
}

impl Lang {
    fn is_keyword(&self, word: &str) -> bool {
        self.keywords
            .iter()
            .any(|k| *k == word || self.ignore_case && k.eq_ignore_ascii_case(word))
    }
}

fn lang(name: &str) -> Option<Lang> {
    let l = match name {
        "rust" => Lang {
            line: &["//"],
            block: Some(("/*", "*/")),
            // Only `"`: a lifetime tick (`'a`) would read as an unclosed string.
            strings: &['"'],
            keywords: &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while",
            ],
            ignore_case: false,
        },
        "c" => Lang {
            line: &["//"],
            block: Some(("/*", "*/")),
            strings: &['"', '\''],
            keywords: &[
                "auto", "break", "case", "char", "const", "continue", "default", "do", "double",
                "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long",
                "register", "restrict", "return", "short", "signed", "sizeof", "static", "struct",
                "switch", "typedef", "union", "unsigned", "void", "volatile", "while", "bool",
                "true", "false",
            ],
            ignore_case: false,
        },
        "java" => Lang {
            line: &["//"],
            block: Some(("/*", "*/")),
            strings: &['"', '\''],
            keywords: &[
                "abstract",
                "boolean",
                "break",
                "byte",
                "case",
                "catch",
                "char",
                "class",
                "const",
                "continue",
                "default",
                "do",
                "double",
                "else",
                "enum",
                "extends",
                "final",
                "finally",
                "float",
                "for",
                "if",
                "implements",
                "import",
                "instanceof",
                "int",
                "interface",
                "long",
                "native",
                "new",
                "package",
                "private",
                "protected",
                "public",
                "return",
                "short",
                "static",
                "super",
                "switch",
                "synchronized",
                "this",
                "throw",
                "throws",
                "try",
                "void",
                "volatile",
                "while",
                "true",
                "false",
                "null",
            ],
            ignore_case: false,
        },
        "nasm" | "asm" => Lang {
            line: &[";"],
            block: None,
            strings: &['"', '\''],
            keywords: &[
                "mov", "movzx", "movsx", "lea", "add", "sub", "mul", "imul", "div", "idiv", "inc",
                "dec", "and", "or", "xor", "not", "neg", "shl", "shr", "sal", "sar", "cmp", "test",
                "jmp", "je", "jne", "jz", "jnz", "jg", "jge", "jl", "jle", "ja", "jb", "call",
                "ret", "push", "pop", "seto", "sete", "setne", "nop", "syscall", "rax", "rbx",
                "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "eax", "ebx", "ecx", "edx", "esi", "edi",
                "al", "bl", "cl", "dl",
            ],
            ignore_case: false,
        },
        "bash" | "sh" | "shell" => Lang {
            line: &["#"],
            block: None,
            strings: &['"', '\''],
            keywords: &[
                "if", "then", "elif", "else", "fi", "for", "while", "until", "do", "done", "case",
                "esac", "in", "function", "return", "local", "export", "echo", "read", "set",
                "unset", "source", "exit", "true", "false",
            ],
            ignore_case: false,
        },
        "python" | "py" => Lang {
            line: &["#"],
            block: None,
            strings: &['"', '\''],
            keywords: &[
                "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
                "continue", "def", "del", "elif", "else", "except", "finally", "for", "from",
                "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass",
                "raise", "return", "try", "while", "with", "yield",
            ],
            ignore_case: false,
        },
        "yaml" | "yml" => Lang {
            line: &["#"],
            block: None,
            strings: &['"', '\''],
            // yes, no, on and off are YAML 1.1 booleans.
            keywords: &["true", "false", "null", "yes", "no", "on", "off"],
            ignore_case: false,
        },
        "json" => Lang {
            line: &[],
            block: None,
            strings: &['"'],
            keywords: &["true", "false", "null"],
            ignore_case: false,
        },
        "javascript" | "js" => Lang {
            line: &["//"],
            block: Some(("/*", "*/")),
            strings: &['"', '\'', '`'],
            keywords: &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "function",
                "if",
                "import",
                "in",
                "instanceof",
                "let",
                "new",
                "null",
                "of",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "typeof",
                "undefined",
                "var",
                "void",
                "while",
                "yield",
            ],
            ignore_case: false,
        },
        "sql" => Lang {
            line: &["--"],
            block: Some(("/*", "*/")),
            strings: &['\''],
            keywords: &[
                "ALL",
                "ALTER",
                "AND",
                "AS",
                "ASC",
                "BEGIN",
                "BETWEEN",
                "BY",
                "CASE",
                "COMMIT",
                "CREATE",
                "CROSS",
                "DELETE",
                "DESC",
                "DISTINCT",
                "DROP",
                "ELSE",
                "END",
                "EXCEPT",
                "EXISTS",
                "FALSE",
                "FROM",
                "FULL",
                "GROUP",
                "HAVING",
                "IN",
                "INNER",
                "INSERT",
                "INTERSECT",
                "INTO",
                "IS",
                "JOIN",
                "LEFT",
                "LIKE",
                "LIMIT",
                "NOT",
                "NULL",
                "OFFSET",
                "ON",
                "OR",
                "ORDER",
                "OUTER",
                "OVER",
                "PARTITION",
                "REPLACE",
                "RIGHT",
                "ROLLBACK",
                "SELECT",
                "SET",
                "TABLE",
                "THEN",
                "TRUE",
                "UNION",
                "UPDATE",
                "USING",
                "VALUES",
                "VIEW",
                "WHEN",
                "WHERE",
                "WITH",
            ],
            ignore_case: true,
        },
        "toml" => Lang {
            line: &["#"],
            block: None,
            strings: &['"', '\''],
            keywords: &["true", "false", "inf", "nan"],
            ignore_case: false,
        },
        _ => return None,
    };
    Some(l)
}

/// Returns `code` as HTML with rouge's token classes on spans.
///
/// If `name` is not a listed language, this returns the escaped code with no
/// spans. Quotes stay literal. The caller must place the output as element
/// content.
pub fn render(name: &str, code: &str) -> String {
    let Some(l) = lang(name) else {
        return escape_plain(code);
    };
    let b = code.as_bytes();
    let mut out = String::with_capacity(code.len() + code.len() / 4);
    let mut i = 0;
    while i < b.len() {
        let rest = &code[i..];

        if l.line.iter().any(|m| rest.starts_with(m)) {
            let end = i + rest.find('\n').unwrap_or(rest.len());
            span(&mut out, "c1", &code[i..end]);
            i = end;
            continue;
        }
        if let Some((open, close)) = l.block {
            if rest.starts_with(open) {
                let after = &code[i + open.len()..];
                let end = after
                    .find(close)
                    .map(|n| i + open.len() + n + close.len())
                    .unwrap_or(code.len());
                span(&mut out, "c1", &code[i..end]);
                i = end;
                continue;
            }
        }
        let c = b[i] as char;
        if l.strings.contains(&c) {
            let end = string_end(b, i, b[i]);
            span(&mut out, "s", &code[i..end]);
            i = end;
            continue;
        }
        if c == '_' || c.is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len() && (b[j] == b'_' || (b[j] as char).is_ascii_alphanumeric()) {
                j += 1;
            }
            let word = &code[i..j];
            span(&mut out, if l.is_keyword(word) { "k" } else { "n" }, word);
            i = j;
            continue;
        }
        let n = rest.chars().next().expect("rest is non-empty").len_utf8();
        escape_into(&mut out, &code[i..i + n]);
        i += n;
    }
    out
}

// After a backslash `i` can land on a UTF-8 continuation byte. A continuation
// byte differs from every ASCII quote, so the loop steps over it and the
// returned index is a char boundary.
fn string_end(b: &[u8], start: usize, q: u8) -> usize {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            x if x == q => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

fn span(out: &mut String, class: &str, text: &str) {
    let _ = write!(out, "<span class=\"{class}\">");
    escape_into(out, text);
    out.push_str("</span>");
}

fn escape_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

/// Escapes `&`, `<` and `>` for element content. comrak's escaper would also
/// turn `"` into `&quot;`.
pub(crate) fn escape_plain(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    escape_into(&mut o, s);
    o
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn keywords_strings_and_comments_get_their_classes() {
        let out = render("rust", "let x = \"hi\"; // done");
        assert!(out.contains(r#"<span class="k">let</span>"#), "{out}");
        assert!(out.contains(r#"<span class="n">x</span>"#), "{out}");
        assert!(out.contains(r#"<span class="s">"hi"</span>"#), "{out}");
        assert!(out.contains(r#"<span class="c1">// done</span>"#), "{out}");
    }

    #[test]
    fn python_gets_its_keywords_strings_and_comments() {
        assert_eq!(
            render("python", "return 'hi' # done"),
            r#"<span class="k">return</span> <span class="s">'hi'</span> <span class="c1"># done</span>"#
        );
    }

    #[test]
    fn a_javascript_template_literal_is_one_string() {
        assert_eq!(
            render("js", "const x = `it's ${y}`; // done"),
            r#"<span class="k">const</span> <span class="n">x</span> = <span class="s">`it's ${y}`</span>; <span class="c1">// done</span>"#
        );
    }

    #[test]
    fn sql_keywords_match_in_any_case() {
        assert_eq!(
            render("sql", "SELECT name from t -- done"),
            r#"<span class="k">SELECT</span> <span class="n">name</span> <span class="k">from</span> <span class="n">t</span> <span class="c1">-- done</span>"#
        );
    }

    #[test]
    fn toml_gets_its_keywords_strings_and_comments() {
        assert_eq!(
            render("toml", "draft = true # done\ntitle = 'hi'"),
            "<span class=\"n\">draft</span> = <span class=\"k\">true</span> <span class=\"c1\"># done</span>\n<span class=\"n\">title</span> = <span class=\"s\">'hi'</span>"
        );
    }

    #[test]
    fn an_unknown_language_is_plain_but_escaped() {
        assert_eq!(render("text", "a < b && c"), "a &lt; b &amp;&amp; c");
        assert_eq!(render("brainfuck", "x>y"), "x&gt;y");
    }

    #[test]
    fn quotes_are_not_escaped_inside_strings() {
        let out = render("c", "char* s = \"a\";");
        assert!(out.contains(r#"<span class="s">"a"</span>"#), "{out}");
        assert!(!out.contains("&quot;"), "{out}");
    }

    #[test]
    fn a_backslash_escape_does_not_close_a_string() {
        let out = render("c", r#"printf("a\"b");"#);
        assert!(out.contains(r#"<span class="s">"a\"b"</span>"#), "{out}");
    }

    #[test]
    fn a_block_comment_spans_lines() {
        let out = render("c", "/* one\ntwo */ x");
        assert!(
            out.contains("<span class=\"c1\">/* one\ntwo */</span>"),
            "{out}"
        );
    }
}
