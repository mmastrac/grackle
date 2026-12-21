use anyhow::{Context, Result};
use std::path::Path;

use crate::pipeline::types::Stats;
use crate::store::split_front_matter;

pub(crate) fn strip_charset(css: &str) -> &str {
    css.strip_prefix("@charset \"UTF-8\";\n").unwrap_or(css)
}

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
        Err(e) => css_error(stats, format!("{}: {e}", ctx_path.display())),
    }
    Ok(())
}

fn css_error(stats: &mut Stats, msg: String) {
    eprintln!("scss: {msg}");
    stats.css_errors.push(msg);
}

pub(crate) struct CssMember<'a> {
    pub name: &'a str,
    pub dir: &'a Path,
    pub head_style: &'a str,
}

pub(crate) fn css_pass(
    members: &[CssMember<'_>],
    font_faces: &str,
    overlay: Option<&str>,
    stats: &mut Stats,
) -> Result<Vec<u8>> {
    let wants_skin = !members.iter().any(|m| m.dir.join("theme.scss").exists());

    let mut css = format!(
        "@charset \"UTF-8\";\n@layer reset, base, theme, overlay, post;\n{font_faces}\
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
        let mut imported: Vec<String> = Vec::new();
        let tokens_only = own.as_deref() == Some(tokens.as_path());
        if let Some(src) = own {
            let text = std::fs::read_to_string(&src)?;
            let (_, _, body) = split_front_matter(&text);
            compile_theme_layer_fragment(body, &src, m.dir, &mut layer, &mut imported, stats)?;
        }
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
    if let Some(o) = overlay {
        css.push_str(&format!("@layer overlay {{\n{}\n}}\n", strip_charset(o)));
    }
    stats.css += css.len();
    Ok(css.into_bytes())
}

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
                    css_error(
                        stats,
                        format!(
                            "{}: `:root` inside a scoped .style.scss never applies \
                             — the block is nested under its scope selector. \
                             Site-wide custom properties belong in the root \
                             .style.scss",
                            src.display()
                        ),
                    );
                    continue;
                }
                out.push_str(strip_charset(&css).trim_end());
                out.push('\n');
            }
            Err(e) => css_error(stats, format!("{}: {e}", src.display())),
        }
    }
    (!out.is_empty()).then_some(out)
}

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
        let bytes = css_pass(&members, "", None, &mut stats).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        String::from_utf8(bytes).unwrap()
    }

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
