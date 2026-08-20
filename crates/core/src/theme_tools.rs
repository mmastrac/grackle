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

/// Prints every theme, its chain and subthemes.
pub fn list(ctx: &ThemeCtx) -> Result<()> {
    let themes = ctx.themes()?;
    let names: Vec<&str> = themes.names().collect();
    if names.is_empty() {
        println!("no themes under {}", ctx.root.join("themes").display());
        return Ok(());
    }
    for name in names {
        let t = themes.get(Some(name))?;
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

/// Scaffolds a derived theme: `theme.toml` plus `_tokens.scss`.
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
    let mut tokens = String::from("// The token contract. Uncomment to override.\n:root {\n");
    for name in css_defines(crate::base::partial("tokens").unwrap_or_default()) {
        tokens.push_str(&format!("//  {name}: ;\n"));
    }
    tokens.push_str("}\n");
    std::fs::write(dir.join("_tokens.scss"), tokens)?;
    println!("scaffolded {}", dir.display());
    Ok(())
}

/// Validates themes and lints resolved chains.
///
/// Load and CSS errors fail. Lints warn: a split `kind`/`kind--variant`
/// pair, an identity slot a child root dropped, a token no chain member or
/// the base defines.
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
        let css = crate::shells::css::css_pass(&members, None, &mut stats)?;
        for e in stats.css_errors {
            errors.push(format!("{name}: {e}"));
        }
        for w in stats.css_warnings {
            warnings.push(format!("{name}: {w}"));
        }
        let chain = t.css_members();
        // Later members shadow: last provider wins.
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

/// Custom properties the text defines.
fn css_defines(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(i) = rest.find("--") {
        rest = &rest[i..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let len = name.len();
        let after = &rest[len..];
        if len > 2 && after.trim_start().starts_with(':') {
            out.insert(name);
        }
        rest = &rest[len.max(2)..];
    }
    out
}

/// Custom properties the text reads.
fn css_reads(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(i) = rest.find("var(--") {
        rest = &rest[i + 4..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let len = name.len();
        if len > 2 {
            out.insert(name);
        }
        rest = &rest[len.max(2)..];
    }
    out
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
