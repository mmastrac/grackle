//! Tokenizing, stemming, index building and ranking, compiled twice: natively
//! for `grackle build`, and to WebAssembly (`search-wasm`) to answer queries
//! in the browser. The code that stems a query is the code that built the
//! index, so the two sides cannot disagree.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Words dropped from the index and from queries. Alphabetical and wrapped
/// short so a word can be found by eye. rustfmt would repack the lines to
/// full width, hence the skip.
///
/// `ll`, `re`, `s`, `t` and `ve`: the tokenizer splits on a curly apostrophe
/// (U+2019), so `we'll` written with one becomes `we` and `ll`.
#[rustfmt::skip]
const STOPWORDS: &[&str] = &[
    "a", "about", "after", "all", "also", "an", "and", "any", "are", "as",
    "at", "be", "because", "been", "before", "but", "by", "can", "could",
    "did", "do", "does", "for", "from", "get", "had", "has", "have", "here",
    "how", "i", "if", "in", "into", "is", "it", "its", "just", "like", "ll",
    "me", "more", "most", "my", "no", "not", "now", "of", "on", "one",
    "only", "or", "other", "our", "out", "over", "re", "s", "same", "so",
    "some", "such", "t", "than", "that", "the", "their", "them", "then",
    "there", "these", "they", "this", "those", "through", "to", "too",
    "under", "up", "ve", "very", "was", "we", "were", "what", "when",
    "where", "which", "while", "who", "why", "will", "with", "would", "you",
    "your",
];

/// Lowercases a word and strips one suffix. Returns `None` for a stopword or
/// a word outside 2..=24 bytes.
///
/// Only the first suffix that leaves `min_stem` bytes is removed, so `using`
/// stays `using`. `ies` becomes `y` so `libraries` and `library` share a
/// term.
pub fn stem(word: &str) -> Option<String> {
    let w = word.to_lowercase();
    if w.len() < 2 || w.len() > 24 || STOPWORDS.contains(&w.as_str()) {
        return None;
    }
    let mut s = w;
    if let Some(p) = s.strip_suffix("'s") {
        s = p.to_string();
    }
    for (suffix, min_stem) in [
        ("ies", 3),
        ("ing", 4),
        ("edly", 4),
        ("ed", 4),
        ("ly", 4),
        ("es", 3),
        ("s", 3),
    ] {
        if let Some(p) = s.strip_suffix(suffix) {
            if p.len() >= min_stem {
                s = if suffix == "ies" {
                    format!("{p}y")
                } else {
                    p.to_string()
                };
                break;
            }
        }
    }
    (s.len() >= 2).then_some(s)
}

/// Splits text into stemmed terms. A straight apostrophe stays inside a
/// token so `stem` can strip a possessive.
pub fn tokenize(text: &str) -> Vec<String> {
    text.split(is_separator).filter_map(stem).collect()
}

fn is_separator(c: char) -> bool {
    !c.is_alphanumeric() && c != '\''
}

/// Returns the text of an HTML fragment with each tag replaced by one space
/// and the bodies of `<script>` and `<style>` dropped. A `<` with no later
/// `>` drops the rest of the input.
///
/// Dropping only the tags would index a stylesheet's identifiers as terms.
pub fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        out.push(' ');
        let tail = &rest[i..];
        // `get`, since a slice panics when `open.len()` lands inside a
        // multi-byte char.
        let raw = ["<script", "<style"].into_iter().find(|open| {
            tail.get(..open.len())
                .is_some_and(|h| h.eq_ignore_ascii_case(open))
                && tail[open.len()..].starts_with(|c: char| c == '>' || c.is_whitespace())
        });
        rest = match raw {
            Some(open) => {
                let close = format!("</{}", &open[1..]);
                match tail.to_ascii_lowercase().find(&close) {
                    Some(j) => &tail[j..],
                    None => "",
                }
            }
            None => match tail.find('>') {
                Some(j) => &tail[j + 1..],
                None => "",
            },
        };
    }
    out.push_str(rest);
    out
}

/// The index shipped to the browser. Its postcard encoding is the file
/// served at the search route. A change to these fields changes that format
/// and needs a bump of `SEARCH_VER` in grackle-core's search shell.
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Index {
    /// `(url, store)` per doc, in the order given to `build_index`.
    pub docs: Vec<(String, BTreeMap<String, String>)>,
    /// Stem to postings, highest score first and at most `MAX_POSTINGS` long.
    pub terms: BTreeMap<String, Vec<Posting>>,
}

/// One doc under a term.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub struct Posting {
    /// Position in `Index::docs`.
    pub doc: u32,
    pub score: u16,
}

/// One document as the build side hands it to `build_index`.
pub struct SearchDoc {
    pub url: String,
    /// Fields returned with a hit. The browser reads `title` and `date`.
    pub store: BTreeMap<String, String>,
    /// `(boost, text)`. The boost multiplies every term count from that text.
    pub streams: Vec<(u32, String)>,
}

/// Counts from `build_index`, for the build log.
pub struct IndexStats {
    pub docs: usize,
    pub terms: usize,
    /// Sum of posting list lengths after truncation.
    pub postings: usize,
}

/// Each term keeps its highest scoring docs only. The index ships whole to
/// the browser, so a term in every doc would otherwise cost one posting per
/// doc. A doc cut from a term's list counts one match fewer for a query that
/// includes the term.
const MAX_POSTINGS: usize = 40;

/// Scores every term of every doc as `tf * idf * 100`, saturated at
/// `u16::MAX`. `idf` is `ln(docs / docs containing the term)`, floored at
/// 0.05 so a term in every doc still ranks by `tf`.
pub fn build_index(docs: &[SearchDoc]) -> (Index, IndexStats) {
    let n = docs.len();
    let tfs: Vec<HashMap<String, u32>> = docs
        .iter()
        .map(|d| {
            let mut tf: HashMap<String, u32> = HashMap::new();
            for (boost, text) in &d.streams {
                for t in tokenize(text) {
                    *tf.entry(t).or_default() += boost;
                }
            }
            tf
        })
        .collect();

    let mut df: HashMap<&str, u32> = HashMap::new();
    for tf in &tfs {
        for term in tf.keys() {
            *df.entry(term).or_default() += 1;
        }
    }

    let mut terms: BTreeMap<String, Vec<Posting>> = BTreeMap::new();
    for (i, tf) in tfs.iter().enumerate() {
        for (term, &count) in tf {
            let idf = (n as f32 / df[term.as_str()] as f32).ln().max(0.05);
            let score = ((count as f32 * idf) * 100.0).min(65535.0) as u16;
            terms.entry(term.clone()).or_default().push(Posting {
                doc: i as u32,
                score,
            });
        }
    }
    let mut postings = 0;
    for list in terms.values_mut() {
        list.sort_by_key(|p| std::cmp::Reverse(p.score));
        list.truncate(MAX_POSTINGS);
        postings += list.len();
    }

    let stats = IndexStats {
        docs: docs.len(),
        terms: terms.len(),
        postings,
    };
    (
        Index {
            docs: docs
                .iter()
                .map(|d| (d.url.clone(), d.store.clone()))
                .collect(),
            terms,
        },
        stats,
    )
}

/// One hit: `(url, store)`.
pub type Hit = (String, BTreeMap<String, String>);

impl Index {
    /// Decodes the bytes `to_bytes` wrote.
    pub fn from_bytes(bytes: &[u8]) -> Result<Index, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    /// Encodes the index as postcard bytes. Panics if postcard fails to
    /// encode.
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("index serializes")
    }

    /// Ranks docs for a query. Every token but the last must match a stem
    /// exactly. The last token is a prefix over the term list, since the user
    /// is still typing it. Docs matching more tokens rank first, then by
    /// summed score, then by position in `docs`.
    ///
    /// The last token skips `stem`'s guards, so a stopword or single letter
    /// still matches as a prefix.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let raw: Vec<&str> = query
            .split(is_separator)
            .filter(|t| !t.is_empty())
            .collect();
        if raw.is_empty() {
            return Vec::new();
        }
        // (tokens matched, summed score) per doc.
        let mut matched: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut hit = |doc: u32, score: u32| {
            let e = matched.entry(doc).or_default();
            e.0 += 1;
            e.1 += score;
        };

        let exact: Vec<String> = raw[..raw.len() - 1]
            .iter()
            .filter_map(|t| stem(t))
            .collect();
        for s in &exact {
            if let Some(postings) = self.terms.get(s) {
                for p in postings {
                    hit(p.doc, p.score as u32);
                }
            }
        }

        // Stem the prefix so "parsing" and "pars" reach the same range. A doc
        // scores its best single expansion only. Summing would let a short
        // prefix with many expansions outrank the exact tokens.
        let last = raw[raw.len() - 1].to_lowercase();
        let prefix = stem(&last).unwrap_or(last);
        let mut best: HashMap<u32, u32> = HashMap::new();
        for (term, postings) in self.terms.range(prefix.clone()..) {
            if !term.starts_with(&prefix) {
                break;
            }
            for p in postings {
                let b = best.entry(p.doc).or_default();
                *b = (*b).max(p.score as u32);
            }
        }
        for (doc, score) in best {
            hit(doc, score);
        }

        let mut ranked: Vec<(u32, (u32, u32))> = matched.into_iter().collect();
        ranked.sort_by(|a, b| (b.1 .0, b.1 .1, a.0).cmp(&(a.1 .0, a.1 .1, b.0)));
        ranked
            .into_iter()
            .take(limit)
            .filter_map(|(doc, _)| self.docs.get(doc as usize).cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stemming_is_light_and_guarded() {
        assert_eq!(stem("Parsing").as_deref(), Some("pars"));
        assert_eq!(stem("parsed").as_deref(), Some("pars"));
        assert_eq!(stem("parses").as_deref(), Some("pars"));
        assert_eq!(stem("libraries").as_deref(), Some("library"));
        assert_eq!(stem("rust's").as_deref(), Some("rust"));
        assert_eq!(stem("using").as_deref(), Some("using"));
        assert_eq!(stem("the"), None);
        assert_eq!(stem("2010").as_deref(), Some("2010"));
    }

    fn corpus() -> Vec<SearchDoc> {
        vec![
            SearchDoc {
                url: "/a/".into(),
                store: BTreeMap::from([
                    ("title".into(), "Hacking Bluetooth to Brew Coffee".into()),
                    ("date".into(), "1 January 2012".into()),
                ]),
                streams: vec![
                    (5, "Hacking Bluetooth to Brew Coffee".into()),
                    (5, "hardware".into()),
                    (1, "an espresso machine speaks bluetooth now".into()),
                ],
            },
            SearchDoc {
                url: "/b/".into(),
                store: BTreeMap::from([
                    ("title".into(), "Rust linkers".into()),
                    ("date".into(), "2 June 2026".into()),
                ]),
                streams: vec![
                    (5, "Rust linkers".into()),
                    (5, "rust".into()),
                    (1, "bluetooth mentioned once, in passing".into()),
                ],
            },
            SearchDoc {
                url: "/c/".into(),
                store: BTreeMap::from([
                    ("title".into(), "Unrelated".into()),
                    ("date".into(), "3 March 2020".into()),
                ]),
                streams: vec![(5, "Unrelated".into()), (1, "nothing relevant here".into())],
            },
        ]
    }

    #[test]
    fn title_hits_outrank_body_mentions() {
        let (idx, _) = build_index(&corpus());
        let hits = idx.search("bluetooth", 10);
        assert_eq!(hits[0].0, "/a/");
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn last_token_is_a_live_prefix() {
        let (idx, _) = build_index(&corpus());
        let hits = idx.search("blu", 10);
        assert_eq!(hits[0].0, "/a/");
        let hits = idx.search("espresso blu", 10);
        assert_eq!(hits.len(), 2, "espresso-only doc still ranks first");
        assert_eq!(hits[0].0, "/a/");
    }

    #[test]
    fn round_trips_through_postcard() {
        let (idx, _) = build_index(&corpus());
        let bytes = idx.to_bytes();
        let back = Index::from_bytes(&bytes).unwrap();
        assert_eq!(back.docs.len(), 3);
        assert_eq!(back.search("bluetooth", 10)[0].0, "/a/");
    }

    #[test]
    fn postings_are_capped() {
        let docs: Vec<SearchDoc> = (0..60)
            .map(|i| SearchDoc {
                url: format!("/{i}/"),
                store: BTreeMap::from([("title".into(), "x".into())]),
                streams: vec![(1, "common word here".into())],
            })
            .collect();
        let (idx, stats) = build_index(&docs);
        assert!(idx.terms["common"].len() <= MAX_POSTINGS);
        assert_eq!(stats.docs, 60);
    }

    #[test]
    fn empty_and_stopword_queries_return_nothing_sane() {
        let (idx, _) = build_index(&corpus());
        assert!(idx.search("", 10).is_empty());
        assert!(idx.search("   ", 10).is_empty());
    }

    /// CSS inside `<style>` reached the index as terms (rgba, margin).
    #[test]
    fn raw_text_elements_are_not_indexable_prose() {
        let html = "<p>real prose</p><style>.a { color: rgba(0,0,0,.5); }</style>\
                    <p>more</p><script>var margin = 4;</script><p>end</p>";
        let text = strip_tags(html);
        for code in ["rgba", "color", "margin", "var"] {
            assert!(!text.contains(code), "{code:?} leaked into {text:?}");
        }
        for prose in ["real prose", "more", "end"] {
            assert!(text.contains(prose), "{prose:?} lost from {text:?}");
        }
        // `<` followed by a multi-byte char: the tag check must not slice
        // mid-char.
        assert_eq!(strip_tags("a < \u{2019}b\u{2019} c").trim(), "a");
        assert!(strip_tags("<p>\u{2019}quoted\u{2019}</p>").contains('\u{2019}'));
        let t2 = strip_tags("<p>a</p><STYLE type=\"text/css\">.x{color:red}</STYLE><p>b</p>");
        assert!(!t2.contains("color"), "{t2:?}");
        assert!(t2.contains('a') && t2.contains('b'), "{t2:?}");
    }
}
