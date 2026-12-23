use anyhow::{bail, Context, Result};
use grackle_config::{NotContent, THEMES};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Fill {
    pub raw: String,
    pub format: Format,
    pub owner: PathBuf,
    pub file: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Md,
    Html,
}

#[derive(Debug)]
pub struct RenderedFill {
    pub blocks: String,
    pub inline: Option<String>,
    pub block_count: usize,
    pub file: PathBuf,
}

impl Fill {
    pub fn render(
        &self,
        resolve: &dyn Fn(grackle_markup::Cite, &str) -> anyhow::Result<Option<String>>,
    ) -> Result<RenderedFill> {
        let markdown = self.format == Format::Md;
        let html = grackle_markup::markdown::render_source(self.raw.trim(), markdown, resolve)
            .with_context(|| format!("slot fill {}", self.file.display()))?
            .whole;
        let (block_count, inline) = block_shape(&html);
        Ok(RenderedFill {
            blocks: html,
            inline,
            block_count,
            file: self.file.clone(),
        })
    }
}

#[derive(Debug, Default)]
pub struct SlotFills {
    by_dir: BTreeMap<PathBuf, BTreeMap<String, Fill>>,
}

impl SlotFills {
    pub fn load(root: &Path, not: &NotContent) -> Result<SlotFills> {
        let mut fills = SlotFills::default();
        walk(root, root, not, &mut fills)?;
        Ok(fills)
    }

    pub fn resolve(&self, root: &Path, dir: &Path, slot: &str, lang: &str) -> Option<&Fill> {
        let localized = format!("{slot}.{lang}");
        let mut cur = dir;
        loop {
            if let Some(m) = self.by_dir.get(cur) {
                if let Some(f) = m.get(&localized).or_else(|| m.get(slot)) {
                    return Some(f);
                }
            }
            if cur == root {
                return None;
            }
            cur = cur.parent()?;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Path)> + '_ {
        self.by_dir
            .values()
            .flat_map(|m| m.iter().map(|(stem, f)| (stem.as_str(), f.file.as_path())))
    }

    pub fn chrome_sources(&self) -> impl Iterator<Item = &Fill> {
        self.by_dir
            .values()
            .filter_map(|m| m.get("chrome"))
            .filter(|f| f.format == Format::Html)
    }
}

impl RenderedFill {
    pub fn inline_or_err(&self) -> Result<&str> {
        self.inline.as_deref().ok_or_else(|| {
            anyhow::anyhow!(
                "{}: fills a phrasing-only slot element, so it must be exactly one \
                 block — it has {}",
                self.file.display(),
                self.block_count
            )
        })
    }
}

pub fn check_chrome_fills(fills: &SlotFills, _root: &Path) -> Result<()> {
    for (stem, file) in fills.iter() {
        if stem == "chrome" && file.extension().is_some_and(|e| e == "html") {
            continue;
        }
        if stem != "chrome" && !stem.starts_with("chrome.") {
            continue;
        }
        anyhow::bail!(
            "{}: the chrome cluster override is spelled `chrome.html` — it \
             shadows the `chrome` FRAGMENT for its subtree, so it is html, \
             never markdown, and never locale-suffixed (the holes it places \
             fill with localized parts already).",
            file.display()
        );
    }
    Ok(())
}

pub fn unknown_stems(fills: &SlotFills, known: &[&str], locales: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for (stem, file) in fills.iter() {
        let slot = match stem.rsplit_once('.') {
            Some((base, loc)) if locales.contains(&loc) => base,
            _ => stem,
        };
        if known.contains(&slot) {
            continue;
        }
        let lowered = slot.to_ascii_lowercase();
        let hint = known
            .iter()
            .find(|k| **k == lowered)
            .map(|k| {
                format!(" (did you mean `{k}`? slot names are matched exactly, so case counts)")
            })
            .unwrap_or_default();
        out.push(format!(
            "{}: fills slot {slot:?}, which no loaded theme's root places{hint} — \
             slots the tree may fill: {}",
            file.display(),
            grackle_markup::util::join_or_none(known)
        ));
    }
    out
}

fn walk(root: &Path, dir: &Path, not: &NotContent, fills: &mut SlotFills) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for e in entries.filter_map(|e| e.ok()) {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if name == ".slots" {
            load_dir(dir, &p, fills)?;
            continue;
        }
        if name.starts_with('.') || name.starts_with('_') {
            continue;
        }
        let rel = p.strip_prefix(root).unwrap_or(&p);
        if rel == Path::new(THEMES) && !not.included_dir(rel) {
            continue;
        }
        if !not.keeps_dir(rel) {
            continue;
        }
        walk(root, &p, not, fills)?;
    }
    Ok(())
}

fn conflict(a: &Path, b: &Path) -> String {
    let mut both = [a, b];
    both.sort();
    format!(
        "{} {}, {} {}",
        both[0].display(),
        pipeline(both[0]),
        both[1].display(),
        pipeline(both[1])
    )
}

fn pipeline(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()) {
        Some("md") => "renders through comrak",
        _ => "is verbatim markup",
    }
}

fn load_dir(owner: &Path, slots_dir: &Path, fills: &mut SlotFills) -> Result<()> {
    for e in std::fs::read_dir(slots_dir)?.filter_map(|e| e.ok()) {
        let p = e.path();
        let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        let Some(ext) = p.extension().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        let format = match ext.as_str() {
            "md" => Format::Md,
            "html" => Format::Html,
            _ => bail!(
                "{}: unknown slot fill extension .{ext} (md renders, html is verbatim)",
                p.display()
            ),
        };
        let text = std::fs::read_to_string(&p)
            .with_context(|| format!("reading slot fill {}", p.display()))?;
        let slot = fills.by_dir.entry(owner.to_path_buf()).or_default();
        if let Some(prev) = slot.get(&stem) {
            bail!(
                "{} — two files in {} fill slot {stem:?}. Extension picks the \
                 pipeline, so these are different fills of one name, and \
                 nothing ranks two files in one directory: nearest-wins ranks \
                 directory levels. Delete one, or give them different names — \
                 a locale suffix is a different name ({stem}.fr.md beside \
                 {stem}.md is pairing, not a collision).",
                conflict(&prev.file, &p),
                slots_dir.display()
            );
        }
        slot.insert(
            stem,
            Fill {
                raw: text,
                format,
                owner: owner.to_path_buf(),
                file: p,
            },
        );
    }
    Ok(())
}

fn block_shape(html: &str) -> (usize, Option<String>) {
    let s = html.trim();
    let mut depth = 0usize;
    let mut count = 0usize;
    let mut first_inner: Option<(usize, usize)> = None;
    let mut i = 0;
    let b = s.as_bytes();
    let mut open_end = 0usize;
    while i < b.len() {
        if b[i] == b'<' {
            let rest = &s[i..];
            if rest.starts_with("<!--") {
                i += rest.find("-->").map(|e| e + 3).unwrap_or(rest.len());
                continue;
            }
            let close = rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
            let tag = &rest[..close];
            if tag.starts_with("</") {
                depth = depth.saturating_sub(1);
                if depth == 0 && count == 1 && first_inner.is_none() {
                    first_inner = Some((open_end, i));
                }
            } else if !tag.ends_with("/>") && !is_void_tag(tag) {
                if depth == 0 {
                    count += 1;
                    open_end = i + close;
                }
                depth += 1;
            } else if depth == 0 {
                count += 1;
            }
            i += close;
        } else {
            let end = s[i..].find('<').map(|e| i + e).unwrap_or(s.len());
            if depth == 0 && !s[i..end].trim().is_empty() {
                count += 1;
            }
            i = end;
        }
    }
    let inline = if count == 1 {
        first_inner.map(|(a, z)| s[a..z].to_string())
    } else {
        None
    };
    (count, inline)
}

fn is_void_tag(tag: &str) -> bool {
    let name: String = tag
        .trim_start_matches('<')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    super::binder::VOID.contains(&name.as_str())
}

#[cfg(test)]
mod slots_test;
