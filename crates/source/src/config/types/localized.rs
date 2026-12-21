use super::*;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum LocalizedStr {
    One(String),
    PerMember(BTreeMap<String, String>),
}

impl PartialEq<&str> for LocalizedStr {
    fn eq(&self, other: &&str) -> bool {
        matches!(self, LocalizedStr::One(s) if s == *other)
    }
}

impl PartialEq<str> for LocalizedStr {
    fn eq(&self, other: &str) -> bool {
        matches!(self, LocalizedStr::One(s) if s == other)
    }
}

impl PartialEq<String> for LocalizedStr {
    fn eq(&self, other: &String) -> bool {
        matches!(self, LocalizedStr::One(s) if s == other)
    }
}

pub(crate) fn parse_table_ref(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix('@').filter(|r| !r.starts_with('@'))?;
    let (name, after) = rest.split_once('[')?;
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let close = after.find(']')?;
    Some((name, &after[..close]))
}

pub(crate) fn normalize_table_index(index: &str) -> String {
    if !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()) {
        let trimmed = index.trim_start_matches('0');
        if trimmed.is_empty() {
            "0".into()
        } else {
            trimmed.into()
        }
    } else {
        index.to_string()
    }
}

pub(crate) fn table_ref_names(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    scan_table_refs(text, |seg| {
        if let TableRefSeg::Ref { name, .. } = seg {
            out.push(name);
        }
    });
    out
}

pub(crate) enum TableRefSeg<'a> {
    Text(&'a str),
    Ref { name: &'a str, index: &'a str },
}

pub(crate) fn scan_table_refs<'a>(text: &'a str, mut f: impl FnMut(TableRefSeg<'a>)) {
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        f(TableRefSeg::Text(&rest[..at]));
        let after = &rest[at + 1..];
        if let Some(stripped) = after.strip_prefix('@') {
            f(TableRefSeg::Text("@"));
            rest = stripped;
            continue;
        }
        if let Some((name, index)) = parse_table_ref(&rest[at..]) {
            f(TableRefSeg::Ref { name, index });
            rest = &rest[at + 1 + name.len() + 1 + index.len() + 1..];
            continue;
        }
        f(TableRefSeg::Text("@"));
        rest = after;
    }
    f(TableRefSeg::Text(rest));
}

impl LocalizedStr {
    pub fn reference(&self) -> Option<&str> {
        match self {
            LocalizedStr::One(s) => s
                .strip_prefix('@')
                .filter(|rest| !rest.starts_with('@') && !rest.contains('[')),
            LocalizedStr::PerMember(_) => None,
        }
    }

    pub fn table_ref(&self) -> Option<(&str, &str)> {
        match self {
            LocalizedStr::One(s) => {
                let (name, index) = parse_table_ref(s)?;
                let span = 1 + name.len() + 1 + index.len() + 1;
                (span == s.len()).then_some((name, index))
            }
            LocalizedStr::PerMember(_) => None,
        }
    }

    pub fn table_names(&self) -> Vec<&str> {
        match self {
            LocalizedStr::One(s) if s.starts_with("@@") => Vec::new(),
            LocalizedStr::One(s) => table_ref_names(s),
            LocalizedStr::PerMember(m) => m.values().flat_map(|v| table_ref_names(v)).collect(),
        }
    }

    pub fn get<'a>(&'a self, member: &str, canonical: &str) -> &'a str {
        match self {
            LocalizedStr::One(s) => {
                if s.starts_with("@@") {
                    s.strip_prefix('@').unwrap_or(s)
                } else if s.starts_with('@') && s.contains('[') {
                    s
                } else {
                    s.strip_prefix('@').unwrap_or(s)
                }
            }
            LocalizedStr::PerMember(m) => m
                .get(member)
                .or_else(|| m.get(canonical))
                .map(String::as_str)
                .unwrap_or(""),
        }
    }
}
