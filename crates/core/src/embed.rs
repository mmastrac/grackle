//! Embedding vectors for rows, cached on disk.
//!
//! The cache is `<hash>.vec` (DIM little-endian f32 values, unit length) and
//! `index.json` (root-relative path to the hash of the text last embedded for
//! that row). Superseded `.vec` files stay on disk.
//!
//! `rank` and `RankPolicy` serve the `grackle query similar` command. Site
//! relations score in `relate` over the same vectors.
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::model::SiteDb;

// AllMiniLML6V2, the model `load_model` names, emits 384 values. `read_vec`
// rejects any other length, so a model change re-embeds every row.
const DIM: usize = 384;

/// One row's embedding: DIM values, unit length, so a dot product is the cosine.
pub type Vector = Vec<f32>;

/// Ranking knobs for `grackle query similar`, the only caller. The CLI sets
/// `limit` and leaves the rest at their defaults.
#[derive(Debug, Clone, Copy)]
pub struct RankPolicy {
    /// Neighbours kept per row.
    pub limit: usize,
    /// Candidates scoring below this, after the year penalty, are dropped.
    pub min_score: Option<f32>,
    /// Subtracted from the cosine per year of `date` gap.
    pub year_penalty: Option<f32>,
    /// Candidates with a larger `date` gap in years are dropped.
    pub max_years: Option<i32>,
}

impl Default for RankPolicy {
    fn default() -> Self {
        RankPolicy {
            limit: 4,
            min_score: None,
            year_penalty: None,
            max_years: None,
        }
    }
}

/// The `index.json` key for a row: its root-relative path, the same string
/// as its `Key`.
pub fn cache_key(p: &crate::model::Row) -> String {
    p.rel.to_string_lossy().to_string()
}

/// The text a row embeds as: the site's embedding field evaluated with
/// `content` bound to `body`. Empty when the site declares no embedding field.
pub fn text_of(cfg: &Config, p: &crate::model::Row, body: &str) -> Result<String> {
    cfg.embedding_text(p, body)
}

/// A row whose current text has no vector in the cache.
pub struct Pending {
    /// `cache_key` of the row.
    pub name: String,
    /// blake3 hex of `text`. Names the `.vec` file.
    pub hash: String,
    pub text: String,
}

/// The cache read for every body-held row. `keys[i]` pairs with `vectors[i]`.
pub struct Loaded {
    /// In `db.rows` order.
    pub keys: Vec<crate::model::Key>,
    /// The vector for the row's current text, else the vector of its last
    /// embedded text, else `None`.
    pub vectors: Vec<Option<Vector>>,
    /// Rows whose current text needs embedding.
    pub pending: Vec<Pending>,
}

/// Reads the cache without loading the model. A row with an empty embedding
/// text gets `None` and is never pending. Every call reads each held row's
/// body from disk and evaluates the embedding field.
///
/// Stale vectors let `serve` render at once and embed `pending` on a
/// background thread. `build` embeds `pending` before rendering.
pub fn load(db: &SiteDb, cfg: &Config, cache_dir: &Path) -> Result<Loaded> {
    std::fs::create_dir_all(cache_dir)?;
    let index = read_index(cache_dir);
    let keys: Vec<crate::model::Key> = db
        .rows
        .iter()
        .filter(|p| cfg.body_held(p))
        .map(|p| p.key.clone())
        .collect();
    let mut vectors = Vec::with_capacity(keys.len());
    let mut pending = Vec::new();

    for k in &keys {
        let Some(p) = db.rows.get(k) else {
            vectors.push(None);
            continue;
        };
        let text = text_of(cfg, p, &crate::store::read_body(&p.path)?)?;
        if text.trim().is_empty() {
            vectors.push(None);
            continue;
        }
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        let fresh = read_vec(&vec_path(cache_dir, &hash));
        if fresh.is_none() {
            let stale = index
                .get(&cache_key(p))
                .and_then(|old| read_vec(&vec_path(cache_dir, old)));
            vectors.push(stale);
            pending.push(Pending {
                name: cache_key(p),
                hash,
                text,
            });
        } else {
            vectors.push(fresh);
        }
    }
    Ok(Loaded {
        keys,
        vectors,
        pending,
    })
}

/// Embeds `pending` in one model call, writes the vectors and updates
/// `index.json`. Blocks. The model downloads on first use, so this needs the
/// network once.
pub fn embed_pending(cache_dir: &Path, pending: &[Pending]) -> Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let mut model = load_model(cache_dir)?;
    let texts: Vec<&str> = pending.iter().map(|p| p.text.as_str()).collect();
    let embedded = model
        .embed(texts, None)
        .map_err(|e| anyhow::anyhow!("embedding {} posts: {e}", pending.len()))?;
    let mut index = read_index(cache_dir);
    for (p, mut v) in pending.iter().zip(embedded) {
        normalize(&mut v);
        write_vec(&vec_path(cache_dir, &p.hash), &v)
            .with_context(|| format!("writing embedding for {}", p.name))?;
        index.insert(p.name.clone(), p.hash.clone());
    }
    write_index(cache_dir, &index)?;
    Ok(())
}

/// `load`, then `embed_pending`, then `load` again. Blocks on the model.
pub fn fresh(db: &SiteDb, cfg: &Config, cache_dir: &Path) -> Result<Loaded> {
    let l = load(db, cfg, cache_dir)?;
    if l.pending.is_empty() {
        return Ok(l);
    }
    embed_pending(cache_dir, &l.pending)?;
    load(db, cfg, cache_dir)
}

/// Each ranked row to its neighbours, best first, with the penalized score.
pub struct Related {
    pub by_post: HashMap<crate::model::Key, Vec<(crate::model::Key, f32)>>,
}

/// Ranks every row with a vector against every other. `keys[i]` pairs with
/// `vectors[i]`. Cost is one dot product per ordered pair.
///
/// Rows sharing a non-empty `logical` are file-axis twins (a translation, for
/// example). Twins never rank each other.
pub fn rank(
    db: &SiteDb,
    keys: &[crate::model::Key],
    vectors: &[Option<Vector>],
    cfg: &RankPolicy,
) -> Related {
    use chrono::Datelike;
    let row = |i: usize| keys.get(i).and_then(|k| db.rows.get(k));
    let year = |i: usize| row(i).and_then(|r| r.as_date("date")).map(|d| d.year());
    let mut by_post = HashMap::new();
    for (i, vi) in vectors.iter().enumerate() {
        let Some(vi) = vi else { continue };
        let mut scored: Vec<(usize, f32)> = vectors
            .iter()
            .enumerate()
            .filter(|(j, vj)| *j != i && vj.is_some())
            .filter(|(j, _)| match (row(i), row(*j)) {
                (Some(a), Some(b)) => {
                    a.logical.is_empty() || b.logical.is_empty() || a.logical != b.logical
                }
                _ => false,
            })
            .filter_map(|(j, vj)| {
                let gap = match (year(i), year(j)) {
                    (Some(a), Some(b)) => (a - b).abs(),
                    _ => 0,
                };
                if cfg.max_years.is_some_and(|m| gap > m) {
                    return None;
                }
                let score =
                    dot(vi, vj.as_ref().unwrap()) - cfg.year_penalty.unwrap_or(0.0) * gap as f32;
                if cfg.min_score.is_some_and(|m| score < m) {
                    return None;
                }
                Some((j, score))
            })
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(cfg.limit);
        let Some(mine) = keys.get(i) else { continue };
        by_post.insert(
            mine.clone(),
            scored
                .into_iter()
                .filter_map(|(j, s)| keys.get(j).map(|k| (k.clone(), s)))
                .collect(),
        );
    }
    Related { by_post }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// Model files go beside the vector cache: `_cache/models` for the
// `_cache/embeddings` every caller passes.
fn load_model(cache_dir: &Path) -> Result<fastembed::TextEmbedding> {
    use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};
    let models = cache_dir.parent().unwrap_or(cache_dir).join("models");
    TextEmbedding::try_new(
        InitOptions::new(EmbeddingModel::AllMiniLML6V2)
            .with_cache_dir(models)
            .with_show_download_progress(true),
    )
    .map_err(|e| anyhow::anyhow!("loading embedding model: {e}"))
}

fn normalize(v: &mut [f32]) {
    let n: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

fn vec_path(cache_dir: &Path, hash: &str) -> PathBuf {
    cache_dir.join(format!("{hash}.vec"))
}

fn index_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("index.json")
}

fn read_index(cache_dir: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(index_path(cache_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_index(cache_dir: &Path, index: &HashMap<String, String>) -> Result<()> {
    std::fs::write(index_path(cache_dir), serde_json::to_string_pretty(index)?)?;
    Ok(())
}

fn read_vec(path: &Path) -> Option<Vector> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() != DIM * 4 {
        return None;
    }
    Some(
        bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
    )
}

fn write_vec(path: &Path, v: &[f32]) -> Result<()> {
    let mut bytes = Vec::with_capacity(v.len() * 4);
    for x in v {
        bytes.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Row;

    fn post(title: &str, year: i32, v: Option<Vec<f32>>) -> (Row, Option<Vector>) {
        let mut p = Row {
            title: Some(title.into()),
            rel: std::path::PathBuf::from(format!("{title}.md")),
            ..Row::default()
        };
        p.fields.insert(
            "date".into(),
            grackle_db::Value::Str(format!("{year}-01-01")),
        );
        (p, v)
    }

    fn mkdb(posts: Vec<Row>) -> SiteDb {
        SiteDb::seed(posts)
    }

    fn keys(db: &SiteDb) -> Vec<crate::model::Key> {
        db.rows.iter().map(|r| r.key.clone()).collect()
    }

    fn key(title: &str) -> crate::model::Key {
        crate::model::Key::new(format!("{title}.md"))
    }

    fn embed_cfg() -> crate::config::Config {
        crate::config::Config::from_toml(
            "extends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname=\"posts\"\nsource=\"_posts\"\n\
             [[collections.rules]]\nmatch=\"**\"\nroute=\"/{slug}/\"\n\
             [schema]\ntags = { type = \"list\" }\n\
             [schema.fields]\n\
             embedding = 'embed(\"title: \" + title + \" tags: \" + join(tags) + \" body: \" + plain(content))'\n",
        )
        .unwrap()
    }

    #[test]
    fn embed_text_carries_title_and_tags() {
        let p = Row {
            title: Some("T".into()),
            fields: [(
                "tags".into(),
                grackle_db::Value::str_list(vec!["a".into(), "b".into()]),
            )]
            .into(),
            ..Row::default()
        };
        assert_eq!(
            text_of(&embed_cfg(), &p, "hello").unwrap(),
            "title: T tags: a, b body: hello"
        );
    }

    #[test]
    fn year_penalty_reorders_and_min_score_drops() {
        let a = vec![1.0, 0.0];
        let near = vec![0.999, 0.045];
        let close = vec![0.97, 0.24];
        let (p0, v0) = post("anchor", 2020, Some(a));
        let (p1, v1) = post("old", 2004, Some(near));
        let (p2, v2) = post("recent", 2019, Some(close));
        let db = mkdb(vec![p0, p1, p2]);
        let vecs = vec![v0, v1, v2];

        let raw = rank(
            &db,
            &keys(&db),
            &vecs,
            &RankPolicy {
                limit: 2,
                ..Default::default()
            },
        );
        assert_eq!(
            raw.by_post[&key("anchor")][0].0,
            key("old"),
            "raw cosine prefers the old post"
        );

        let pen = RankPolicy {
            limit: 2,
            year_penalty: Some(0.01),
            ..Default::default()
        };
        let penalized = rank(&db, &keys(&db), &vecs, &pen);
        assert_eq!(
            penalized.by_post[&key("anchor")][0].0,
            key("recent"),
            "penalty prefers the recent post"
        );

        let strict = RankPolicy {
            limit: 2,
            year_penalty: Some(0.01),
            min_score: Some(0.9),
            ..Default::default()
        };
        let dropped = rank(&db, &keys(&db), &vecs, &strict);
        assert_eq!(
            dropped.by_post[&key("anchor")].len(),
            1,
            "the penalized old post falls below min"
        );
    }

    #[test]
    fn a_post_never_matches_itself() {
        let v = vec![1.0, 0.0];
        let (p0, v0) = post("a", 2020, Some(v.clone()));
        let (p1, v1) = post("b", 2020, Some(v));
        let db = mkdb(vec![p0, p1]);
        let r = rank(&db, &keys(&db), &[v0, v1], &RankPolicy::default());
        for (i, list) in &r.by_post {
            assert!(list.iter().all(|(j, _)| j != i), "post {i} matched itself");
        }
        assert_eq!(r.by_post[&key("a")][0].0, key("b"), "the twin ranks first");
    }

    #[test]
    fn axis_twins_do_not_rank_each_other() {
        let v = vec![1.0, 0.0];
        let (mut en, v0) = post("a", 2020, Some(v.clone()));
        en.logical = "a.md".into();
        let (mut fr, v1) = post("a.fr", 2020, Some(v.clone()));
        fr.logical = "a.md".into();
        let (other, v2) = post("b", 2020, Some(v));
        let db = mkdb(vec![en, fr, other]);
        let r = rank(&db, &keys(&db), &[v0, v1, v2], &RankPolicy::default());
        let en_hits = &r.by_post[&key("a")];
        assert!(
            en_hits.iter().all(|(k, _)| k != &key("a.fr")),
            "a translation must not rank: {en_hits:?}"
        );
        assert_eq!(en_hits[0].0, key("b"));
    }

    #[test]
    fn max_years_is_a_hard_cap() {
        let (p0, v0) = post("a", 2020, Some(vec![1.0, 0.0]));
        let (p1, v1) = post("b", 2004, Some(vec![1.0, 0.0]));
        let db = mkdb(vec![p0, p1]);
        let cfg = RankPolicy {
            limit: 4,
            max_years: Some(10),
            ..Default::default()
        };
        let r = rank(&db, &keys(&db), &[v0, v1], &cfg);
        assert!(r.by_post[&key("a")].is_empty());
    }

    #[test]
    fn stale_vectors_serve_until_reprocessed() {
        let dir = std::env::temp_dir().join(format!("grackle-embed-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let src = dir.join("a.md");
        std::fs::write(&src, "---\ntitle: x\n---\nbody").unwrap();
        let mut p = Row {
            path: src.clone(),
            rel: std::path::PathBuf::from("_posts/2020/a.md"),
            collection: "posts".into(),
            rendered: true,
            title: Some("old title".into()),
            ..Row::default()
        };
        let old_hash = blake3::hash(text_of(&embed_cfg(), &p, "body").unwrap().as_bytes())
            .to_hex()
            .to_string();
        let v: Vec<f32> = (0..DIM).map(|i| i as f32).collect();
        write_vec(&vec_path(&dir, &old_hash), &v).unwrap();
        write_index(&dir, &HashMap::from([(cache_key(&p), old_hash)])).unwrap();

        p.title = Some("new title".into());
        let db = mkdb(vec![p]);
        let loaded = load(&db, &embed_cfg(), &dir).unwrap();
        assert_eq!(
            loaded.vectors[0].as_ref().unwrap(),
            &v,
            "stale vector served"
        );
        assert_eq!(loaded.pending.len(), 1, "re-embed queued");
        assert!(loaded.pending[0].text.contains("new title"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_length_cache_entries_are_rejected() {
        let dir = std::env::temp_dir().join("grackle-embed-test");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("bad.vec");
        std::fs::write(&p, [0u8; 12]).unwrap();
        assert!(read_vec(&p).is_none());
        let _ = std::fs::remove_file(&p);
    }
}
