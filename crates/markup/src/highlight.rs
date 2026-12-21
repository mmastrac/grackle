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

pub(crate) fn escape_plain(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    escape_into(&mut o, s);
    o
}

#[cfg(test)]
mod highlight_test;
