//! `grackle theme`: list, new, check.

use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::assemble::theme::{Scheme, Themes};
use crate::config::Config;
use grackle_source::store::NotContent;

/// Theme loading inputs, with or without a site.
pub struct ThemeCtx {
    root: PathBuf,
    fields: Vec<(String, grackle_source::schema::FieldType)>,
    not: NotContent,
    site_theme: Option<String>,
}

impl ThemeCtx {
    /// Reads the site config when one exists.
    ///
    /// If `config_path` does not exist, the site root is the current
    /// directory with no declared fields and no site theme. `new` needs this
    /// to scaffold a theme before any config exists.
    pub fn load(config_path: &Path, profile: Option<&str>) -> Result<ThemeCtx> {
        if config_path.exists() {
            let cfg = Config::load_profile(config_path, profile)?;
            return Ok(ThemeCtx {
                root: cfg.root(),
                fields: crate::pipeline::part_fields_from_cfg(&cfg),
                not: cfg.not_content()?,
                site_theme: cfg.site.theme.clone(),
            });
        }
        Ok(ThemeCtx {
            root: PathBuf::from("."),
            fields: Vec::new(),
            not: NotContent::none(),
            site_theme: None,
        })
    }

    fn themes(&self) -> Result<Themes> {
        Themes::load_all(
            &self.root.join("themes"),
            &self.root,
            &self.fields,
            self.site_theme.as_deref(),
            &self.not,
        )
    }
}

/// Prints every theme, its parents nearest first, and its subthemes.
pub fn list(ctx: &ThemeCtx) -> Result<()> {
    let themes = ctx.themes()?;
    let names: Vec<&str> = themes.names().collect();
    if names.is_empty() {
        println!("no themes under {}", ctx.root.join("themes").display());
        return Ok(());
    }
    for name in names {
        let t = themes.get(Some(name))?;
        // css_members runs from the outermost parent to the theme itself and
        // never holds the base.
        let chain: Vec<&str> = t
            .css_members()
            .iter()
            .rev()
            .skip(1)
            .map(|m| m.name.as_str())
            .collect();
        let mut line = name.to_string();
        if !chain.is_empty() {
            line.push_str(&format!(" -> {}", chain.join(" -> ")));
        }
        let subs: Vec<String> = t
            .subthemes()
            .map(|(k, s)| match s {
                Some(Scheme::Dark) => format!("{k} (dark)"),
                Some(Scheme::Light) => format!("{k} (light)"),
                None => k.to_string(),
            })
            .collect();
        if !subs.is_empty() {
            line.push_str(&format!("  subthemes: {}", subs.join(", ")));
        }
        println!("{line}");
    }
    Ok(())
}

/// Scaffolds a theme directory: `theme.toml` plus `_tokens.scss`.
///
/// With no `theme.scss` the theme is tokens-only and builds as is. A
/// `theme.scss` added later must `@import "tokens"` or the css pass warns.
pub fn new(ctx: &ThemeCtx, name: &str, extends: Option<&str>) -> Result<()> {
    let dir = ctx.root.join("themes").join(name);
    if dir.exists() {
        anyhow::bail!("{} already exists", dir.display());
    }
    if let Some(parent) = extends {
        let pdir = ctx.root.join("themes").join(parent);
        if !pdir.is_dir() {
            anyhow::bail!("--extends {parent:?}: no theme at {}", pdir.display());
        }
    }
    std::fs::create_dir_all(&dir)?;
    let manifest = match extends {
        Some(p) => format!(
            "extends = \"{p}\"\n\n[subthemes]\n# dark  = {{ scheme = \"dark\" }}\n\
             # light = {{ scheme = \"light\" }}\n"
        ),
        None => "# extends = \"parent-theme\"\n\n[subthemes]\n\
                 # dark  = { scheme = \"dark\" }\n# light = { scheme = \"light\" }\n"
            .to_string(),
    };
    std::fs::write(dir.join("theme.toml"), manifest)?;
    let base_tokens = crate::base::partial("tokens").expect("the base tokens partial is embedded");
    let mut tokens = String::from("// The token contract. Uncomment to override.\n:root {\n");
    for name in css_defines(base_tokens) {
        tokens.push_str(&format!("//  {name}: ;\n"));
    }
    tokens.push_str("}\n");
    std::fs::write(dir.join("_tokens.scss"), tokens)?;
    println!("scaffolded {}", dir.display());
    Ok(())
}

/// Loads one theme or all of them and reports chain problems.
///
/// A theme load error or an scss compile error returns Err after printing
/// it. Warnings print and the call still returns Ok: a `kind` and
/// `kind--variant` pair split across chain members, a root slot a child
/// dropped, and a custom property read that neither the base nor the chain
/// defines.
pub fn check(ctx: &ThemeCtx, name: Option<&str>) -> Result<()> {
    let themes = ctx.themes().context("loading themes")?;
    let targets: Vec<&str> = match name {
        Some(n) => {
            themes.get(Some(n))?;
            vec![n]
        }
        None => themes.names().collect(),
    };
    if targets.is_empty() {
        println!("no themes under {}", ctx.root.join("themes").display());
        return Ok(());
    }
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    for name in &targets {
        let t = themes.get(Some(name))?;
        let members: Vec<crate::shells::css::CssMember> = t
            .css_members()
            .iter()
            .map(|m| crate::shells::css::CssMember {
                name: &m.name,
                dir: &m.dir,
                head_style: &m.style,
            })
            .collect();
        let mut stats = crate::pipeline::types::Stats::default();
        // No site overlay, so a .style.scss cannot hide a property the theme
        // leaves undefined.
        let css = crate::shells::css::css_pass(&members, None, &mut stats)?;
        for e in stats.css_errors {
            errors.push(format!("{name}: {e}"));
        }
        for w in stats.css_warnings {
            warnings.push(format!("{name}: {w}"));
        }
        let chain = t.css_members();
        // The chain is root-first, so the nearest provider wins.
        let mut provider: std::collections::BTreeMap<&str, &str> = Default::default();
        for m in chain {
            for f in &m.fragment_names {
                provider.insert(f.as_str(), m.name.as_str());
            }
        }
        for (frag, by) in &provider {
            let Some((kind, _)) = frag.split_once("--") else {
                continue;
            };
            if let Some(base_by) = provider.get(kind) {
                if base_by != by {
                    warnings.push(format!(
                        "{name}: {kind}.html comes from {base_by:?} and \
                         {frag}.html from {by:?} — a chain splitting a \
                         kind/variant pair restyles them apart"
                    ));
                }
            }
        }
        let roots: Vec<_> = chain.iter().filter(|m| !m.root_slots.is_empty()).collect();
        for pair in roots.windows(2) {
            let (parent, child) = (pair[0], pair[1]);
            for slot in &parent.root_slots {
                // The engine fills `content` with the page body. No .slots/ file
                // can fill it, so dropping it is outside this check.
                if slot != "content" && !child.root_slots.contains(slot) {
                    warnings.push(format!(
                        "{name}: {}'s root drops slot {slot:?} that {}'s \
                         placed — a .slots/{slot}.* fill goes dark",
                        child.name, parent.name
                    ));
                }
            }
        }
        let css = String::from_utf8_lossy(&css);
        let defined = css_defines(&css);
        for read in css_reads(&css) {
            if !defined.contains(&read) {
                warnings.push(format!(
                    "{name}: var({read}) is read and no chain member or the \
                     base defines it"
                ));
            }
        }
    }
    for w in &warnings {
        println!("warning: {w}");
    }
    if !errors.is_empty() {
        for e in &errors {
            eprintln!("error: {e}");
        }
        anyhow::bail!("{} error(s)", errors.len());
    }
    println!(
        "{} theme(s) ok{}",
        targets.len(),
        match warnings.len() {
            0 => String::new(),
            n => format!(", {n} warning(s)"),
        }
    );
    Ok(())
}

// Neither scanner recognizes comments or strings. check passes compiled CSS.
// new passes the base scss partial, where a commented out `// --x: ;` counts.
fn css_defines(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(i) = rest.find("--") {
        rest = &rest[i..];
        let (name, after) = property_name(rest);
        if after.trim_start().starts_with(':') {
            out.extend(name);
        }
        rest = after;
    }
    out
}

fn css_reads(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(i) = rest.find("var(--") {
        rest = &rest[i + 4..];
        let (name, after) = property_name(rest);
        out.extend(name);
        rest = after;
    }
    out
}

// `text` starts with `--`. The returned text starts past the name, or past
// the `--` when there is none, so a scan always advances.
fn property_name(text: &str) -> (Option<String>, &str) {
    let name: String = text
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let len = name.len();
    let after = &text[len.max(2)..];
    ((len > 2).then_some(name), after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defines_and_reads_scan_css() {
        let css = ":root{--bg: #fff; --fg-muted:red} a{color:var(--bg)} b{x:var(--gone, 1px)}";
        let d = css_defines(css);
        assert!(d.contains("--bg") && d.contains("--fg-muted"), "{d:?}");
        let r = css_reads(css);
        assert!(r.contains("--bg") && r.contains("--gone"), "{r:?}");
        assert!(!d.contains("--gone"));
    }
}
