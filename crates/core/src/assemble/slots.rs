//! `.slots/` directories beside content fill named slots of the theme root
//! for the directory that holds them and everything below. `<slot>.md`
//! renders through comrak. `<slot>.html` is verbatim markup with links
//! resolved. `<slot>.<lang>.md` is the fill for one language. Lookup is
//! nearest directory wins. Fills load once per site and every theme reads
//! the same set. Rendering happens once per page.

use anyhow::{bail, Context, Result};
use grackle_source::store::{NotContent, THEMES};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One fill as loaded, before rendering.
#[derive(Debug)]
pub struct Fill {
    /// Source text as read from the file.
    pub raw: String,
    pub format: Format,
    /// The directory holding the `.slots/` directory. Relative links in the
    /// fill resolve from here.
    pub owner: PathBuf,
    /// Path of the fill.
    pub file: PathBuf,
}

/// The pipeline a fill's extension selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `.md`, rendered through comrak.
    Md,
    /// `.html`, verbatim markup with links resolved.
    Html,
}

/// A fill rendered for one page.
#[derive(Debug)]
pub struct RenderedFill {
    /// The rendered html, every top-level block.
    pub blocks: String,
    /// Inner html of the one top-level element. `Some` only when
    /// `block_count` is 1 and that block is an element with a closing tag.
    pub inline: Option<String>,
    /// Top-level nodes in `blocks`: elements, void elements and text runs.
    pub block_count: usize,
    /// Path of the fill, for error messages.
    pub file: PathBuf,
}

impl Fill {
    /// Renders the fill through `resolve`, the same link resolver page
    /// content uses. Markdown goes through comrak. Html only has its links
    /// resolved.
    pub fn render(
        &self,
        resolve: &dyn Fn(crate::links::Cite, &str) -> anyhow::Result<Option<String>>,
    ) -> Result<RenderedFill> {
        let markdown = self.format == Format::Md;
        let (html, _) = crate::markdown::render_source(self.raw.trim(), markdown, resolve)
            .with_context(|| format!("slot fill {}", self.file.display()))?;
        let (block_count, inline) = block_shape(&html);
        Ok(RenderedFill {
            blocks: html,
            inline,
            block_count,
            file: self.file.clone(),
        })
    }
}

/// Every fill in the site, keyed by owner directory then stem.
#[derive(Debug, Default)]
pub struct SlotFills {
    by_dir: BTreeMap<PathBuf, BTreeMap<String, Fill>>,
}

impl SlotFills {
    /// Scans `root` for `.slots/` directories. The scan prunes with the
    /// same `NotContent` as the content walk and skips directories whose
    /// name starts with `.` or `_`. `.slots` is the one exception.
    pub fn load(root: &Path, not: &NotContent) -> Result<SlotFills> {
        let mut fills = SlotFills::default();
        walk(root, root, not, &mut fills)?;
        Ok(fills)
    }

    /// Returns the fill for `slot` nearest to `dir`, climbing to `root`.
    /// In each directory `<slot>.<lang>` is tried before `<slot>`, so a
    /// nearer plain fill beats a farther localized one.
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

    /// Every fill as `(stem, file)`, ordered by directory then stem. A
    /// localized stem keeps its suffix: `nav.fr`.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Path)> + '_ {
        self.by_dir
            .values()
            .flat_map(|m| m.iter().map(|(stem, f)| (stem.as_str(), f.file.as_path())))
    }

    /// Every `chrome.html` fill, ordered by owner directory. Theme loading
    /// calls this before `check_chrome_fills` runs, so other spellings of
    /// `chrome` are skipped here and refused there.
    pub fn chrome_sources(&self) -> impl Iterator<Item = &Fill> {
        self.by_dir
            .values()
            .filter_map(|m| m.get("chrome"))
            .filter(|f| f.format == Format::Html)
    }
}

impl RenderedFill {
    /// Returns the inner html of a one-block fill, for a slot element that
    /// takes phrasing content only. Any other shape is an error naming the
    /// file and the block count.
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

/// Refuses `chrome.md` and `chrome.<lang>.html`. `chrome_sources` reads
/// `chrome.html` only, so either spelling would load with nothing reading it.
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

/// Returns one warning per fill whose stem names no slot in `known`. A
/// stem `<slot>.<loc>` with `loc` in `locales` counts as `<slot>`.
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
        // Stems match byte for byte, so `Nav.md` fills nothing even on a
        // case-insensitive filesystem. The hint names that case.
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
            crate::util::join_or_none(known)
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
        // Same pruning as the content walk in `grackle_source::store`.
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

/// Names both files with their pipelines, sorted by path so the message
/// reads the same whichever order `read_dir` returned them in.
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

/// Counts top-level nodes in `html` and returns the inner html of the
/// first element when the count is 1. Elements, void elements and text
/// runs each count once. Comments are skipped. The tag scan trusts the
/// markup: a hand-written `.html` fill with unbalanced tags miscounts, and
/// the error at `inline_or_err` names the file.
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
            if depth == 0 && !s[i..].chars().next().is_some_and(char::is_whitespace) {
                count += 1;
                let end = s[i..].find('<').map(|e| i + e).unwrap_or(s.len());
                i = end;
                continue;
            }
            i += 1;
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
mod tests {
    use super::*;

    #[test]
    fn single_paragraph_unwraps() {
        let (n, inline) = block_shape("<p>© 1998 <a href=\"/c/\">contact</a></p>\n");
        assert_eq!(n, 1);
        assert_eq!(
            inline.as_deref(),
            Some("© 1998 <a href=\"/c/\">contact</a>")
        );
    }

    #[test]
    fn multiple_blocks_do_not_unwrap() {
        let (n, inline) = block_shape("<p>a</p>\n<p>b</p>");
        assert_eq!(n, 2);
        assert!(inline.is_none());
    }

    #[test]
    fn list_is_one_block() {
        let (n, inline) = block_shape("<ul>\n<li>x</li>\n<li>y</li>\n</ul>");
        assert_eq!(n, 1);
        assert_eq!(inline.as_deref(), Some("\n<li>x</li>\n<li>y</li>\n"));
    }

    #[test]
    fn nested_divs_are_one_block() {
        let (n, _) = block_shape("<div><div>a</div><p>b</p></div>");
        assert_eq!(n, 1);
    }

    /// `who` keeps each test's scratch directory apart, since tests run in
    /// parallel threads.
    fn tree(who: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grackle-slots-{who}"));
        let _ = std::fs::remove_dir_all(&dir);
        for (rel, body) in files {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().expect("a fill has a directory")).unwrap();
            std::fs::write(&p, body).unwrap();
        }
        dir
    }

    #[test]
    fn two_fills_of_one_stem_in_one_directory_is_an_error() {
        let dir = tree(
            "same-stem",
            &[
                (".slots/nav.md", "[home](/)"),
                (".slots/nav.html", "<p><a href=\"/\">home</a></p>"),
            ],
        );
        let e = SlotFills::load(&dir, &NotContent::none())
            .expect_err("one stem, two pipelines, one directory: nothing ranks them")
            .to_string();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(e.contains("nav.html"), "{e}");
        assert!(e.contains("nav.md"), "{e}");
        assert!(e.contains("fill slot \"nav\""), "{e}");
        assert!(e.find("nav.html") < e.find("nav.md"), "{e}");
        assert_eq!(
            conflict(Path::new(".slots/nav.md"), Path::new(".slots/nav.html")),
            conflict(Path::new(".slots/nav.html"), Path::new(".slots/nav.md"))
        );
    }

    #[test]
    fn a_locale_suffix_is_a_different_slot_not_a_collision() {
        let dir = tree(
            "locale",
            &[
                (".slots/nav.md", "default"),
                (".slots/nav.fr.md", "français"),
            ],
        );
        let fills = SlotFills::load(&dir, &NotContent::none())
            .expect("nav.md beside nav.fr.md is the designed shape");
        assert_eq!(
            fills.resolve(&dir, &dir, "nav", "fr").map(|f| &f.raw[..]),
            Some("français")
        );
        assert_eq!(
            fills.resolve(&dir, &dir, "nav", "en").map(|f| &f.raw[..]),
            Some("default")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fill_naming_no_slot_is_reported_with_the_knowns() {
        let dir = tree(
            "unknown-stem",
            &[
                (".slots/copyright.md", "© 1998"),
                (".slots/copyrite.md", "© 1998, misspelt"),
            ],
        );
        let fills =
            SlotFills::load(&dir, &NotContent::none()).expect("both stems load; only one is read");
        let w = unknown_stems(&fills, &["copyright", "nav"], &["en"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(w.len(), 1, "only the misspelt one is dead: {w:?}");
        assert!(w[0].contains("copyrite.md"), "{}", w[0]);
        assert!(w[0].contains("\"copyrite\""), "{}", w[0]);
        assert!(w[0].contains("copyright, nav"), "{}", w[0]);
    }

    #[test]
    fn a_case_variant_of_a_known_slot_says_so() {
        let dir = tree("case-variant", &[(".slots/Nav.md", "[home](/)")]);
        let fills = SlotFills::load(&dir, &NotContent::none()).expect("a stem is a stem");
        let w = unknown_stems(&fills, &["copyright", "nav"], &["en"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("did you mean `nav`?"), "{}", w[0]);
        assert!(w[0].contains("case counts"), "{}", w[0]);
    }

    #[test]
    fn a_localized_fill_is_known_when_its_locale_is() {
        let dir = tree(
            "localized-stem",
            &[
                (".slots/nav.md", "nav"),
                (".slots/nav.fr.md", "navigation"),
                (".slots/nav.frr.md", "typo"),
            ],
        );
        let fills = SlotFills::load(&dir, &NotContent::none()).expect("locale suffixes are stems");
        let w = unknown_stems(&fills, &["nav"], &["en", "fr"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(w.len(), 1, "only the undeclared locale is dead: {w:?}");
        assert!(w[0].contains("nav.frr.md"), "{}", w[0]);
    }

    #[test]
    fn the_same_stem_at_two_levels_is_still_nearest_wins() {
        let dir = tree(
            "two-levels",
            &[
                (".slots/nav.md", "site nav"),
                ("blog/.slots/nav.md", "blog nav"),
            ],
        );
        let fills = SlotFills::load(&dir, &NotContent::none())
            .expect("different levels are ranked by nearness");
        assert_eq!(
            fills
                .resolve(&dir, &dir.join("blog"), "nav", "en")
                .map(|f| &f.raw[..]),
            Some("blog nav")
        );
        assert_eq!(
            fills.resolve(&dir, &dir, "nav", "en").map(|f| &f.raw[..]),
            Some("site nav")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_excluded_directory_is_not_scanned_for_fills() {
        let dir = tree(
            "excluded-fill",
            &[
                (".slots/nav.md", "site nav"),
                ("vendor/.slots/nav.md", "vendored nav"),
            ],
        );
        let not = NotContent::from_globs(&["**/vendor"], &[]).unwrap();
        let fills = SlotFills::load(&dir, &not).expect("the site tree loads");
        assert_eq!(
            fills
                .resolve(&dir, &dir.join("vendor"), "nav", "en")
                .map(|f| &f.raw[..]),
            Some("site nav"),
            "an excluded directory's fill must not shadow the root's"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cluster_override_has_one_legal_spelling() {
        for (rel, legal) in [
            (".slots/chrome.html", true),
            ("deep/.slots/chrome.html", true),
            (".slots/chrome.md", false),
            (".slots/chrome.fr.html", false),
        ] {
            let dir = std::env::temp_dir().join("grackle-chrome-spelling");
            let _ = std::fs::remove_dir_all(&dir);
            let file = dir.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(
                &file,
                "<span data-slot=\"search\" data-fragment=\"search_button\"></span>",
            )
            .unwrap();
            let fills = SlotFills::load(&dir, &NotContent::none()).expect("fills load");
            let got = super::check_chrome_fills(&fills, &dir);
            let _ = std::fs::remove_dir_all(&dir);
            match legal {
                true => got.expect("a legal spelling loads"),
                false => {
                    let err = got.expect_err(rel).to_string();
                    assert!(err.contains("chrome.html"), "{rel}: {err}");
                }
            }
        }
    }
}
