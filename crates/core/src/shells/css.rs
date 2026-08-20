//! Theme stylesheet compilation (the megacss).

use anyhow::{Context, Result};
use std::path::Path;

use crate::pipeline::types::Stats;
use crate::store::split_front_matter;

/// `@charset` is legal only as the very first thing in a stylesheet, and
/// grass emits one per compilation unit, two of which sit inside layer
/// blocks. Strip them there and write one at the top of the file.
pub(crate) fn strip_charset(css: &str) -> &str {
    css.strip_prefix("@charset \"UTF-8\";\n").unwrap_or(css)
}

/// Inline `@import`s, compile with grass, and push the result into the theme
/// layer, or, on failure, report and record it. `ctx_path` names the source
/// in the error. Reported so `serve` shows it immediately, and recorded so
/// `build` can refuse: a stylesheet that silently failed to compile looks
/// deployable.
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

/// One chain member's CSS inputs.
pub(crate) struct CssMember<'a> {
    pub name: &'a str,
    pub dir: &'a Path,
    pub head_style: &'a str,
}

/// Compiles the base plus one chain.
pub(crate) fn css_pass(
    members: &[CssMember<'_>],
    overlay: Option<&str>,
    stats: &mut Stats,
) -> Result<Vec<u8>> {
    // Any member's theme.scss declines the skins.
    let wants_skin = !members.iter().any(|m| m.dir.join("theme.scss").exists());

    // Every layer declared, built or not.
    let mut css = format!(
        "@charset \"UTF-8\";\n@layer reset, base, theme, overlay, post;\n\
         @layer base {{\n{}\n}}\n",
        strip_charset(crate::base::css(wants_skin))
    );
    // Member order: sheet, then head style.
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
        // Pooled imports feed the orphan check.
        let mut imported: Vec<String> = Vec::new();
        // Tokens-only compiles the partial itself.
        let tokens_only = own.as_deref() == Some(tokens.as_path());
        if let Some(src) = own {
            let text = std::fs::read_to_string(&src)?;
            let (_, _, body) = split_front_matter(&text);
            compile_theme_layer_fragment(body, &src, m.dir, &mut layer, &mut imported, stats)?;
        }
        // Head styles compile like theme.scss.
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
        // An unread palette is only a warning.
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
    // Sub-layers: a child outranks its parent.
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
    // Rung 1: the site's own sheet, above every theme's. Appended to each
    // theme's stylesheet rather than served separately, so it applies
    // whichever theme is active and a knob set here survives a theme switch.
    if let Some(o) = overlay {
        css.push_str(&format!("@layer overlay {{\n{}\n}}\n", strip_charset(o)));
    }
    stats.css += css.len();
    Ok(css.into_bytes())
}

/// The site's own stylesheets: every `.style.scss` in the tree, compiled once
/// and handed to every theme's sheet.
///
/// The root file is rung 1 of the ladder: `:root { --accent: ... }` in a file
/// the site owns, landing in the `overlay` layer above theme CSS. The token
/// names are a cross-theme contract, so an override written here survives
/// switching themes.
///
/// A subtree's file compiles inside `[data-scope~="dir"]`. Scoping is
/// mandatory because listings mix subtrees, and every rendered row carries
/// its scope chain. `style_dirs` arrives outermost first, then lexical, so at
/// equal specificity (an attribute selector weighs the same as a class) a
/// deeper subtree wins by source order.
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
        // The root file stays unscoped, so `:root` works there. A subtree's
        // is wrapped in its scope selector, and SCSS nesting does the
        // scoping.
        let scss = if scope.is_empty() {
            text
        } else {
            format!("[data-scope~=\"{scope}\"] {{\n{text}\n}}")
        };
        match grass::from_string(scss, &grass::Options::default().load_path(root.join(dir))) {
            Ok(css) => {
                // `:root` in a scoped sheet compiles to
                // `[data-scope~=...] :root`, which matches nothing, so the
                // failure is reported instead of silent. Site-wide custom
                // properties belong in the root file.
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

/// Resolve `@import "name"` textually against `_sass/_name.scss`, recursively.
///
/// `grass` rejects a nested `@import` ("this at-rule is not allowed here"),
/// but `_sass/_post.scss:240` has one, `pre > code { @import "rouge"; }`, to
/// scope Rouge's syntax classes. libsass (what Jekyll uses) allows it, so the
/// site is legal input that grass will not take. Inlining first gives grass
/// the flattened source it wants without touching the site's sass.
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
            continue; // already inlined; sass imports are idempotent here
        }
        // The theme's own partial wins; failing that, the engine base's, so
        // a theme can `@import "tokens"` to build on the base vocabulary
        // without carrying a copy of it. Neither: leave the line for grass,
        // which will say so.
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
        // Preserve the indentation so nested imports stay inside their block.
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

    /// `who` names the caller: these run in parallel threads, and a shared
    /// scratch directory means one test compiles another's theme.
    /// (`CARGO_TARGET_TMPDIR` would be tidier, but Cargo defines it only for
    /// integration tests, a unit test gets the system temp dir or nothing.)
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

    /// The smallest theme worth having: retune the palette, inherit every
    /// rule. A directory holding only `_tokens.scss` once shipped a
    /// stylesheet that never read the file.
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
        // It never wrote a sheet, so it never declined the decorative half.
        assert!(css.contains("border-left"), "and inherits the skins too");
    }

    /// The heading ladder is unconditional: a theme never loses it by writing
    /// a stylesheet. The ladder reads only tokens, which a theme retunes
    /// through `--size`/`--scale`, and measured inert under the one theme
    /// with a complete type sheet of its own.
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

    /// The skins ship only when asked for. Measured under grack.com, applying
    /// them moves a paragraph 19px and the blog listing 61px, because a theme
    /// with its own blockquote rules fights them.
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

    /// The cascade order is declared in full, including `overlay` and `post`,
    /// which nothing emits into yet, so the order does not depend on which
    /// layers happen to exist.
    #[test]
    fn the_full_cascade_order_is_declared() {
        let css = compile_as("layer-order", &[("theme.scss", ".x { color: red; }")]);
        assert!(
            css.contains("@layer reset, base, theme, overlay, post;"),
            "the sheet declares order: {}",
            &css[..css.len().min(120)]
        );
    }

    /// The reset keeps a long code line from scrolling the whole page, even
    /// for a theme that imports no typography. `vanilla` is the theme that
    /// would otherwise ship that bug.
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

    /// Positional sheets: the root file stays unscoped, a subtree's compiles
    /// inside its scope selector, outermost first so the deeper file wins by
    /// source order. A scoped `:root` is a recorded stylesheet error, its
    /// block is dropped, and a publishing build refuses on it.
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
        // grass unquotes a plain attribute value and keeps quotes for one
        // carrying a slash; both spellings match the emitted data-scope.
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
