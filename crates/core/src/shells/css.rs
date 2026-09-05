//! One stylesheet per theme: the engine's base sheet, each chain member's
//! own styles, and the site's `.style.scss` overlay, each in its own
//! cascade layer.

use anyhow::{Context, Result};
use std::path::Path;

use crate::pipeline::types::Stats;
use crate::store::split_front_matter;

/// grass prepends `@charset "UTF-8";` when its output holds a non-ASCII
/// byte. A `@charset` is valid only as the first bytes of a sheet, and every
/// fragment here lands after the sheet's own first line.
pub(crate) fn strip_charset(css: &str) -> &str {
    css.strip_prefix("@charset \"UTF-8\";\n").unwrap_or(css)
}

// Imports are inlined here because the engine's own partials exist only in
// the binary and grass's `load_path` reads disk alone. A grass error is
// recorded and the fragment dropped. `build` refuses to publish on any
// recorded error and `serve` keeps going.
fn compile_theme_layer_fragment(
    text: &str,
    ctx_path: &Path,
    theme_dir: &Path,
    theme_layer: &mut Vec<String>,
    imported: &mut Vec<String>,
    stats: &mut Stats,
) -> Result<()> {
    let mut seen = Vec::new();
    let flat = inline_imports(text, theme_dir, &mut seen)?;
    imported.append(&mut seen);
    match grass::from_string(flat, &grass::Options::default().load_path(theme_dir)) {
        Ok(css) => theme_layer.push(strip_charset(&css).to_string()),
        Err(e) => {
            eprintln!("scss: {}: {e}", ctx_path.display());
            stats
                .css_errors
                .push(format!("{}: {e}", ctx_path.display()));
        }
    }
    Ok(())
}

/// One theme in an extends chain. `name` becomes the sub-layer
/// `theme.{name}`. `head_style` is the text of the `<style>` elements in
/// the member's `root.html` head.
pub(crate) struct CssMember<'a> {
    pub name: &'a str,
    pub dir: &'a Path,
    pub head_style: &'a str,
}

/// Compiles one theme's sheet from the base, its chain and the overlay.
/// `members` is root ancestor first. Later sub-layers outrank earlier ones,
/// so a descendant theme beats its ancestor.
pub(crate) fn css_pass(
    members: &[CssMember<'_>],
    overlay: Option<&str>,
    stats: &mut Stats,
) -> Result<Vec<u8>> {
    // The base ships its skin partial (code panel, blockquote rule, table
    // borders) only when no member wrote a theme.scss. A tokens-only theme
    // still receives it.
    let wants_skin = !members.iter().any(|m| m.dir.join("theme.scss").exists());

    // Every layer is declared up front so rank does not depend on which
    // blocks exist.
    let mut css = format!(
        "@charset \"UTF-8\";\n@layer reset, base, theme, overlay, post;\n\
         @layer base {{\n{}\n}}\n",
        strip_charset(crate::base::css(wants_skin))
    );
    let mut blocks: Vec<(String, Vec<String>)> = Vec::new();
    for m in members {
        let full = m.dir.join("theme.scss");
        let tokens = m.dir.join("_tokens.scss");
        let own = match (full.exists(), tokens.exists()) {
            (true, _) => Some(full),
            (false, true) => Some(tokens.clone()),
            (false, false) => None,
        };
        let mut layer: Vec<String> = Vec::new();
        // `imported` pools both compiles: the head style may be what imports
        // the tokens, and the orphan warning below must see that.
        let mut imported: Vec<String> = Vec::new();
        let tokens_only = own.as_deref() == Some(tokens.as_path());
        if let Some(src) = own {
            let text = std::fs::read_to_string(&src)?;
            let (_, _, body) = split_front_matter(&text);
            compile_theme_layer_fragment(body, &src, m.dir, &mut layer, &mut imported, stats)?;
        }
        // The head style goes after theme.scss. Both share one sub-layer, so
        // source order breaks ties and the root's head style wins.
        if !m.head_style.is_empty() {
            let root_html = m.dir.join("root.html");
            compile_theme_layer_fragment(
                m.head_style,
                &root_html,
                m.dir,
                &mut layer,
                &mut imported,
                stats,
            )?;
        }
        if tokens.exists() && !tokens_only && !imported.iter().any(|s| s == "tokens") {
            let w = format!(
                "{} has a _tokens.scss that nothing imports — add `@import \
                 \"tokens\";` to theme.scss, or the palette is dead weight",
                m.dir.display()
            );
            eprintln!("grackle: {w}");
            stats.css_warnings.push(w);
        }
        blocks.push((m.name.to_string(), layer));
    }
    if blocks.iter().any(|(_, l)| !l.is_empty()) {
        let order: Vec<String> = blocks.iter().map(|(n, _)| format!("theme.{n}")).collect();
        css.push_str(&format!("@layer {};\n", order.join(", ")));
        for (name, layer) in &blocks {
            if !layer.is_empty() {
                css.push_str(&format!(
                    "@layer theme.{name} {{\n{}\n}}\n",
                    layer.join("\n")
                ));
            }
        }
    }
    // The overlay is appended to every theme's sheet because a page links
    // one stylesheet.
    if let Some(o) = overlay {
        css.push_str(&format!("@layer overlay {{\n{}\n}}\n", strip_charset(o)));
    }
    stats.css += css.len();
    Ok(css.into_bytes())
}

/// Compiles every `.style.scss` under `root` into the overlay. It is compiled
/// once and handed to every theme's sheet.
///
/// A subtree's file compiles inside `[data-scope~="dir"]`. Every rendered row
/// carries its ancestor directories in `data-scope` as space-separated
/// tokens, so a subtree's rules apply inside a listing too. `style_dirs`
/// arrives outermost first. Scoped selectors have equal specificity, so
/// source order lets the deeper directory win.
pub(crate) fn site_overlay(
    root: &Path,
    style_dirs: &[std::path::PathBuf],
    stats: &mut Stats,
) -> Option<String> {
    let mut out = String::new();
    for dir in style_dirs {
        let src = root.join(dir).join(".style.scss");
        let text = match std::fs::read_to_string(&src) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let scope = dir.to_string_lossy().replace('\\', "/");
        let scss = if scope.is_empty() {
            text
        } else {
            format!("[data-scope~=\"{scope}\"] {{\n{text}\n}}")
        };
        match grass::from_string(scss, &grass::Options::default().load_path(root.join(dir))) {
            Ok(css) => {
                if !scope.is_empty() && css.contains(":root") {
                    let e = format!(
                        "{}: `:root` inside a scoped .style.scss never applies \
                         — the block is nested under its scope selector. \
                         Site-wide custom properties belong in the root \
                         .style.scss",
                        src.display()
                    );
                    eprintln!("scss: {e}");
                    stats.css_errors.push(e);
                    continue;
                }
                out.push_str(strip_charset(&css).trim_end());
                out.push('\n');
            }
            Err(e) => {
                eprintln!("scss: {}: {e}", src.display());
                stats.css_errors.push(format!("{}: {e}", src.display()));
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Replaces each `@import "name";` line in `src` with the partial's text,
/// recursively. A line matches only with double quotes, one name and no
/// `url(`. Any other import line is left for grass.
///
/// `_{name}.scss` under `load` is tried first, then the engine's partial, so
/// a theme's own `_tokens.scss` shadows the base's. A name is inlined at its
/// first import only. Later imports of it, at any depth, are dropped. `seen`
/// collects the names inlined, which the orphan tokens warning reads.
pub(crate) fn inline_imports(src: &str, load: &Path, seen: &mut Vec<String>) -> Result<String> {
    let mut out = String::with_capacity(src.len() * 2);
    for line in src.lines() {
        let t = line.trim();
        let name = t
            .strip_prefix("@import")
            .map(|r| r.trim().trim_end_matches(';').trim())
            .filter(|r| r.starts_with('"') && r.ends_with('"') && !r.contains("url("))
            .map(|r| r.trim_matches('"'));
        let Some(name) = name else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        if seen.iter().any(|s| s == name) {
            continue;
        }
        let path = load.join(format!("_{name}.scss"));
        let inner = if path.exists() {
            std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?
        } else if let Some(src) = crate::base::partial(name) {
            src.to_string()
        } else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        seen.push(name.to_string());
        let indent = &line[..line.len() - line.trim_start().len()];
        for l in inline_imports(&inner, load, seen)?.lines() {
            out.push_str(indent);
            out.push_str(l);
            out.push('\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
mod css_pass_tests {
    use super::*;
    use crate::pipeline::types::Stats;

    /// `who` keys the scratch directory, since tests run in parallel. Cargo
    /// sets `CARGO_TARGET_TMPDIR` for integration tests only, so a unit test
    /// uses the system temp dir.
    fn compile_as(who: &str, files: &[(&str, &str)]) -> String {
        let dir = std::env::temp_dir().join(format!("grackle-css-pass-{who}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in files {
            std::fs::write(dir.join(name), body).unwrap();
        }
        let mut stats = Stats::default();
        let members = [CssMember {
            name: "t",
            dir: &dir,
            head_style: "",
        }];
        let bytes = css_pass(&members, None, &mut stats).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        String::from_utf8(bytes).unwrap()
    }

    /// Regression: a theme holding only `_tokens.scss` once shipped a sheet
    /// that never read the file.
    #[test]
    fn a_theme_of_only_tokens_is_compiled() {
        let css = compile_as(
            "tokens-only",
            &[("_tokens.scss", ":root { --measure: 33rem; }")],
        );
        assert!(
            css.contains("33rem"),
            "a tokens-only theme must reach the stylesheet: {css}"
        );
        assert!(css.contains("border-left"), "and inherits the skins too");
    }

    /// `text-wrap: balance` comes from the base's `_type.scss`, the heading
    /// ladder.
    #[test]
    fn every_theme_keeps_the_heading_ladder() {
        for files in [
            vec![("theme.scss", ".x { color: var(--fg); }")],
            vec![("_tokens.scss", ":root { --measure: 33rem; }")],
            vec![],
        ] {
            let css = compile_as(&format!("ladder-{}", files.len()), &files);
            assert!(
                css.contains("text-wrap: balance"),
                "a theme cannot lose the ladder by accident: {css}"
            );
        }
    }

    /// The blockquote rule asserted absent comes from the base's `_skin.scss`.
    #[test]
    fn a_theme_with_a_sheet_is_not_given_the_skins() {
        let css = compile_as(
            "no-imposed-skin",
            &[("theme.scss", ".x { color: var(--fg); }")],
        );
        assert!(css.contains(".x"), "the theme's own rules ship");
        assert!(
            !css.contains("border-left: calc(var(--border) * 3)"),
            "but the base does not impose a blockquote rule: {css}"
        );
    }

    #[test]
    fn the_full_cascade_order_is_declared() {
        let css = compile_as("layer-order", &[("theme.scss", ".x { color: red; }")]);
        assert!(
            css.contains("@layer reset, base, theme, overlay, post;"),
            "the sheet declares order: {}",
            &css[..css.len().min(120)]
        );
    }

    /// `overflow-x: auto` on `pre` comes from the base's `_base.scss`, the
    /// reset, which ships with or without a theme.scss.
    #[test]
    fn a_wide_code_block_never_scrolls_the_page() {
        let bare = compile_as("pre-bare", &[]);
        assert!(
            bare.contains("overflow-x: auto"),
            "the base reset scrolls `pre` itself: {bare}"
        );
        let themed = compile_as("pre-themed", &[("theme.scss", ".x { color: red; }")]);
        assert!(
            themed.contains("overflow-x: auto"),
            "and so does a theme that imports no typography"
        );
    }

    #[test]
    fn positional_style_scopes_and_refuses_scoped_root() {
        use std::path::PathBuf;
        let dir = std::env::temp_dir().join("grackle-css-positional");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("code/legacy")).unwrap();
        std::fs::write(dir.join(".style.scss"), ":root { --accent: red; }").unwrap();
        std::fs::write(dir.join("code/.style.scss"), ".gh { color: blue; }").unwrap();
        std::fs::write(dir.join("code/legacy/.style.scss"), ".gh { color: green; }").unwrap();
        let dirs: Vec<PathBuf> = vec!["".into(), "code".into(), "code/legacy".into()];

        let mut stats = Stats::default();
        let css = site_overlay(&dir, &dirs, &mut stats).unwrap();
        assert!(stats.css_errors.is_empty(), "{:?}", stats.css_errors);
        assert!(css.contains(":root"), "{css}");
        // grass drops the quotes around an attribute value that is a bare
        // identifier and keeps them around `code/legacy`.
        assert!(css.contains("[data-scope~=code] .gh"), "{css}");
        assert!(css.contains("[data-scope~=\"code/legacy\"] .gh"), "{css}");
        assert!(
            css.find("~=code]").unwrap() < css.find("~=\"code/legacy\"]").unwrap(),
            "outermost first: {css}"
        );

        std::fs::write(dir.join("code/.style.scss"), ":root { --x: 1; }").unwrap();
        let mut stats = Stats::default();
        let css = site_overlay(&dir, &dirs, &mut stats).unwrap_or_default();
        assert_eq!(stats.css_errors.len(), 1, "{:?}", stats.css_errors);
        assert!(
            stats.css_errors[0].contains("never applies"),
            "{:?}",
            stats.css_errors
        );
        assert!(!css.contains("--x"), "the dead block must not ship: {css}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
