use crate::filter;

#[derive(Clone, Debug)]
pub struct GroupKey {
    pub sort: SortKey,
    pub params: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SortKey {
    Int(i64),
    Str(String),
}

impl SortKey {
    pub fn display(&self) -> String {
        match self {
            SortKey::Int(n) if *n < 10 => format!("0{n}"),
            SortKey::Int(n) => n.to_string(),
            SortKey::Str(s) => s.clone(),
        }
    }
}

pub fn group_params(spec: &str, display: &str) -> Vec<(String, String)> {
    let mut params = vec![("key".to_string(), display.to_string())];
    if spec != "key" {
        params.push((spec.to_string(), display.to_string()));
    }
    if let Some((_, part)) = spec.rsplit_once('.') {
        if matches!(part, "year" | "month" | "day") {
            params.push((part.to_string(), display.to_string()));
        }
    }
    params
}

fn group_keys(row: &dyn filter::Row, spec: &str) -> Vec<GroupKey> {
    let mk = |sort: SortKey, display: String| GroupKey {
        sort,
        params: group_params(spec, &display),
    };
    match row.field(spec) {
        filter::Value::List(items) => items
            .into_iter()
            .filter_map(|v| match v {
                filter::Value::Str(t) => Some(mk(SortKey::Str(t.clone()), t)),
                _ => None,
            })
            .collect(),
        filter::Value::Str(s) => vec![mk(SortKey::Str(s.clone()), s)],
        filter::Value::Int(i) => vec![mk(SortKey::Int(i), i.to_string())],
        filter::Value::Double(d) => vec![mk(SortKey::Str(d.to_string()), d.to_string())],
        filter::Value::Bool(b) => vec![mk(SortKey::Str(b.to_string()), b.to_string())],
        filter::Value::Content(_)
        | filter::Value::Outline(_)
        | filter::Value::Embedding(_)
        | filter::Value::Rank { .. }
        | filter::Value::Map(_)
        | filter::Value::Null => Vec::new(),
    }
}

pub fn key_combos(row: &dyn filter::Row, chain: &[String]) -> Vec<Vec<GroupKey>> {
    let mut combos: Vec<Vec<GroupKey>> = vec![Vec::new()];
    for spec in chain {
        let keys = group_keys(row, spec);
        if keys.is_empty() {
            return Vec::new();
        }
        combos = combos
            .into_iter()
            .flat_map(|c| {
                keys.iter().map(move |k| {
                    let mut c2 = c.clone();
                    c2.push(k.clone());
                    c2
                })
            })
            .collect();
    }
    combos
}
