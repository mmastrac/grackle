use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use grackle_config::Config;
use grackle_model::SiteDb;

const DIM: usize = 384;

pub type Vector = Vec<f32>;

#[derive(Debug, Clone, Copy)]
pub struct RankPolicy {
    pub limit: usize,
    pub min_score: Option<f32>,
    pub year_penalty: Option<f32>,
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

pub(crate) fn cache_key(p: &grackle_model::Row) -> String {
    p.rel.to_string_lossy().to_string()
}

pub(crate) fn text_of(cfg: &Config, p: &grackle_model::Row, body: &str) -> Result<String> {
    cfg.embedding_text(p, body)
}

pub struct Pending {
    pub name: String,
    pub hash: String,
    pub text: String,
}

pub type ReadBody<'a> = &'a dyn Fn(&Path) -> Result<String>;

pub struct Loaded {
    pub keys: Vec<grackle_model::Key>,
    pub vectors: Vec<Option<Vector>>,
    pub pending: Vec<Pending>,
}

pub fn load(db: &SiteDb, cfg: &Config, cache_dir: &Path, read_body: ReadBody) -> Result<Loaded> {
    std::fs::create_dir_all(cache_dir)?;
    let index = read_index(cache_dir);
    let mut keys = Vec::new();
    let mut vectors = Vec::new();
    let mut pending = Vec::new();

    for p in db.rows.iter().filter(|p| cfg.body_held(p)) {
        keys.push(p.key.clone());
        let text = text_of(cfg, p, &read_body(&p.path)?)?;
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

pub fn fresh(db: &SiteDb, cfg: &Config, cache_dir: &Path, read_body: ReadBody) -> Result<Loaded> {
    let l = load(db, cfg, cache_dir, read_body)?;
    if l.pending.is_empty() {
        return Ok(l);
    }
    embed_pending(cache_dir, &l.pending)?;
    load(db, cfg, cache_dir, read_body)
}

pub struct Related {
    pub by_post: HashMap<grackle_model::Key, Vec<(grackle_model::Key, f32)>>,
}

pub fn rank(
    db: &SiteDb,
    keys: &[grackle_model::Key],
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
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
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
mod embed_test;
