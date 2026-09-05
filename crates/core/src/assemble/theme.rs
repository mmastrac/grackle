//! Theme loading and page rendering. A theme is a directory of binder
//! fragments plus CSS, loaded with its `extends` chain over the fragments
//! the engine carries.
//!
//! Identity slots are the root's `html`-typed slots minus `content`. The
//! theme places them and the site fills them from `.slots/` files, nearest
//! directory first. A `.slots/chrome.html` replaces the `chrome` fragment
//! the same way.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use super::binder::{self, Fragments};
use super::parts::{Part, PartMap, PartType, Schemas};
use crate::base;
use crate::slots::SlotFills;
use grackle_source::store::NotContent;

pub struct Theme {
    /// The merged fragments: base, then each chain member, then the site's
    /// chrome overrides.
    pub fragments: Fragments,
    schemas: Schemas,
    fills: SlotFills,
    root: PathBuf,
    /// Root slots the site fills from `.slots/`, in schema order. The bool
    /// marks a phrasing-only element, whose fill must be one block.
    identity: Vec<(&'static str, bool)>,
    /// Root ancestor first. Empty for the base theme.
    chain: Vec<ChainMember>,
    manifest: Manifest,
    /// Directory owning a `.slots/chrome.html` -> the fragment name it
    /// registered under.
    chrome_overrides: std::collections::BTreeMap<PathBuf, String>,
}

/// A theme.toml, merged down the chain.
#[derive(Debug, Default)]
pub struct Manifest {
    declared: bool,
    extends: Option<String>,
    subthemes: std::collections::BTreeMap<String, Option<Scheme>>,
}

/// (fragment name, source text, file path for errors).
type Sources = Vec<(String, String, String)>;

/// One directory of a theme's chain.
pub struct ChainMember {
    pub name: String,
    pub dir: PathBuf,
    /// Text of the `<style>` elements in the root's `<head>`. The CSS pass
    /// compiles it after theme.scss.
    pub style: String,
    /// Stems of the `.html` files this directory ships.
    pub fragment_names: Vec<String>,
    /// Slots this directory's own root.html places. Empty without one.
    pub root_slots: Vec<String>,
}

/// The colour scheme a subtheme token pins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}

// `extends` and `contract` are typed loosely so `parse` can name the
// rejected form.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    name: Option<String>,
    extends: Option<toml::Value>,
    contract: Option<toml::Value>,
    #[serde(default)]
    subthemes: std::collections::BTreeMap<String, SubthemeDef>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SubthemeDef {
    scheme: Option<String>,
}

impl Manifest {
    /// `dir_name` is the directory the optional `name` key must match. The
    /// base passes None.
    fn parse(src: &str, what: &str, dir_name: Option<&str>) -> Result<Manifest> {
        let file: ManifestFile =
            toml::from_str(src).with_context(|| format!("{what}: theme.toml"))?;
        let extends = match file.extends {
            None => None,
            Some(toml::Value::String(s)) => Some(s),
            Some(toml::Value::Table(_)) => anyhow::bail!(
                "{what}: theme.toml declares an installable parent \
                 (extends = {{ git = ... }}), which is unbuilt. Name a directory \
                 under themes/ instead"
            ),
            Some(other) => anyhow::bail!(
                "{what}: theme.toml `extends` takes a theme directory name, \
                 got {other}"
            ),
        };
        if file.contract.is_some() {
            anyhow::bail!(
                "{what}: theme.toml declares `contract`, whose consumer is \
                 `theme add`, unbuilt. Delete the key"
            );
        }
        if let (Some(name), Some(dir)) = (file.name.as_deref(), dir_name) {
            if name != dir {
                anyhow::bail!(
                    "{what}: theme.toml says name = {name:?} but the directory is \
                     {dir:?} — the directory name is a theme's identity"
                );
            }
        }
        let mut subthemes = std::collections::BTreeMap::new();
        for (token, def) in file.subthemes {
            let scheme = match def.scheme.as_deref() {
                None => None,
                Some("dark") => Some(Scheme::Dark),
                Some("light") => Some(Scheme::Light),
                Some(other) => anyhow::bail!(
                    "{what}: theme.toml subtheme {token:?} declares scheme = {other:?} — \
                     a scheme is \"dark\" or \"light\""
                ),
            };
            subthemes.insert(token, scheme);
        }
        Ok(Manifest {
            declared: true,
            extends,
            subthemes,
        })
    }

    fn merge_over(&self, parent: &Manifest) -> Manifest {
        let mut subthemes = parent.subthemes.clone();
        for (k, v) in &self.subthemes {
            subthemes.insert(k.clone(), *v);
        }
        Manifest {
            declared: self.declared || parent.declared,
            extends: self.extends.clone(),
            subthemes,
        }
    }

    fn scheme_of(&self, token: &str) -> Option<Scheme> {
        self.subthemes.get(token).copied().flatten()
    }

    fn covers_both_schemes(&self) -> bool {
        let mut dark = false;
        let mut light = false;
        for s in self.subthemes.values().flatten() {
            match s {
                Scheme::Dark => dark = true,
                Scheme::Light => light = true,
            }
        }
        dark && light
    }
}

/// Inputs for the chrome parts, built per page with labels in the page's
/// locale. A `None` fact leaves its part empty, and the theme's element for
/// it is deleted.
#[derive(Debug, Default, Clone)]
pub struct ChromeInput {
    /// (button label, search script URL). Set when a `shell = "search"`
    /// route exists.
    pub search: Option<(String, String)>,
    /// (link label, feed URL). Set when a `shell = "atom"` route exists.
    pub feed: Option<(String, String)>,
    pub scheme: SchemeLabels,
    /// Skip-link text. Empty drops the link.
    pub skip: String,
}

/// aria-labels for the scheme button's three states.
#[derive(Debug, Default, Clone)]
pub struct SchemeLabels {
    pub auto: String,
    pub light: String,
    pub dark: String,
}

/// Applies the scheme stored under localStorage key `grackle:scheme` to
/// `data-subtheme` before the body paints. Emitted first in `<body>` when
/// the scheme button is offered. The key and the token filter must match
/// the scheme_button onclick in assets/base/root.html.
const SCHEME_BOOT: &str = "<script>try{var s=localStorage.getItem('grackle:scheme');\
if(s=='dark'||s=='light'){var h=document.documentElement,\
t=(h.getAttribute('data-subtheme')||'').split(' ')\
.filter(function(x){return x&&x!='dark'&&x!='light'});t.push(s);\
h.setAttribute('data-subtheme',t.join(' '))}}catch(e){}</script>";

/// Splits a theme spec into the directory name and its subtheme tokens.
/// `"recipes:spicy:festive"` gives `("recipes", Some("spicy festive"))`.
/// Tokens are space-joined so CSS can select one with
/// `[data-subtheme~="spicy"]`. Empty tokens are dropped.
pub fn split_spec(spec: &str) -> (&str, Option<String>) {
    match spec.split_once(':') {
        Some((name, rest)) => {
            let toks: Vec<&str> = rest.split(':').filter(|t| !t.is_empty()).collect();
            (name, (!toks.is_empty()).then(|| toks.join(" ")))
        }
        None => (spec, None),
    }
}

/// Returns the unhashed stylesheet URL for a theme. `None` and `"default"`
/// both give `{baseurl}/css/main.css`.
pub fn css_url(baseurl: &str, theme: Option<&str>) -> String {
    match theme {
        None | Some("default") => format!("{baseurl}/css/main.css"),
        Some(n) => format!("{baseurl}/css/{n}.css"),
    }
}

/// Every theme under `themes/`, keyed by directory name, plus the base
/// theme for sites that ship none.
pub struct Themes {
    map: std::collections::BTreeMap<String, Theme>,
    null: Theme,
    site_name: Option<String>,
    site_sub: Option<String>,
    /// The preview server's `?theme=` override. Wins over every spec.
    forced: Option<(String, Option<String>)>,
}

impl Themes {
    /// Loads every theme directory under `themes_dir` with its `extends`
    /// chain. A missing `themes_dir` loads the base alone. Errors: a bad
    /// manifest, a bad chain, or a `site_theme` naming no theme or an
    /// undeclared token.
    pub fn load_all(
        themes_dir: &Path,
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        site_theme: Option<&str>,
        not: &NotContent,
    ) -> Result<Themes> {
        let mut dirs: std::collections::BTreeMap<String, PathBuf> =
            std::collections::BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir(themes_dir) {
            for e in rd.filter_map(|e| e.ok()) {
                let name = e.file_name().to_string_lossy().to_string();
                // Directories with a leading `_` are skipped, as the `.slots/`
                // walk skips them.
                if e.path().is_dir() && !name.starts_with('_') {
                    dirs.insert(name, e.path());
                }
            }
        }
        let mut manifests: std::collections::BTreeMap<String, Manifest> =
            std::collections::BTreeMap::new();
        for (name, dir) in &dirs {
            let m = match std::fs::read_to_string(dir.join("theme.toml")) {
                Ok(src) => Manifest::parse(&src, &dir.display().to_string(), Some(name))?,
                Err(_) => Manifest::default(),
            };
            manifests.insert(name.clone(), m);
        }
        let mut map = std::collections::BTreeMap::new();
        for name in dirs.keys() {
            let chain = resolve_chain(name, &manifests, &dirs, themes_dir)?;
            let members: Vec<(&str, &Path, &Manifest)> = chain
                .iter()
                .map(|n| (n.as_str(), dirs[n].as_path(), &manifests[n]))
                .collect();
            map.insert(
                name.clone(),
                Theme::load_chain(&members, site_root, fields, not)?,
            );
        }
        let (site_name, site_sub) = match site_theme {
            Some(spec) => {
                let (n, sub) = split_spec(spec);
                if n != "default" && !map.contains_key(n) {
                    let known: Vec<&str> = map.keys().map(String::as_str).collect();
                    anyhow::bail!(
                        "[site] theme = {spec:?} names no theme — themes in {}: {}",
                        themes_dir.display(),
                        crate::util::join_or_none(&known)
                    );
                }
                (Some(n.to_string()), sub)
            }
            None => (None, None),
        };
        let themes = Themes {
            map,
            null: Theme::null(site_root, fields, not)?,
            site_name,
            site_sub,
            forced: None,
        };
        if let Some(spec) = site_theme {
            themes
                .check_spec(spec)
                .with_context(|| format!("[site] theme = {spec:?}"))?;
        }
        Ok(themes)
    }

    /// `[site] theme` split into name and tokens. `None` when the site
    /// declares none.
    pub fn site_default(&self) -> (Option<&str>, Option<String>) {
        (self.site_name.as_deref(), self.site_sub.clone())
    }

    /// Resolves a row's spec: the forced spec, else `spec`, else the site
    /// default. A row naming a theme carries only its own tokens. The site's
    /// tokens reach only rows that name nothing.
    pub fn resolve<'a>(&'a self, spec: Option<&'a str>) -> (Option<&'a str>, Option<String>) {
        if let Some((n, sub)) = &self.forced {
            return (Some(n), sub.clone());
        }
        match spec {
            Some(s) => {
                let (n, sub) = split_spec(s);
                (Some(n), sub)
            }
            None => self.site_default(),
        }
    }

    /// Makes every later `resolve` return `spec`, for the preview server's
    /// `?theme=` query. Errors on an unknown theme or token.
    pub fn force_spec(&mut self, spec: &str) -> Result<()> {
        self.check_spec(spec)?;
        let (n, sub) = split_spec(spec);
        self.forced = Some((n.to_string(), sub));
        Ok(())
    }

    /// Looks up a theme by directory name. `None` and `"default"` give the
    /// `default` directory, or the base theme when there is none. Any other
    /// unknown name is an error.
    pub fn get(&self, name: Option<&str>) -> Result<&Theme> {
        match name {
            None | Some("default") => Ok(self.map.get("default").unwrap_or(&self.null)),
            Some(n) => self.map.get(n).ok_or_else(|| {
                let known: Vec<&str> = self.map.keys().map(String::as_str).collect();
                anyhow::anyhow!(
                    "no theme named {n:?} — themes: {}",
                    crate::util::join_or_none(&known)
                )
            }),
        }
    }

    /// Theme directory names in sorted order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

    /// The union of identity slots over every theme `get` can return, in
    /// sorted order without duplicates. The base counts only when no
    /// `themes/default` shadows it.
    pub fn identity_slots(&self) -> Vec<&'static str> {
        let base = (!self.map.contains_key("default")).then_some(&self.null);
        let mut out: Vec<&'static str> = base
            .into_iter()
            .flat_map(|t| t.identity_slots())
            .chain(self.map.values().flat_map(|t| t.identity_slots()))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The site's `.slots/` fills. Every theme loads the same set.
    pub fn fills(&self) -> &SlotFills {
        &self.null.fills
    }

    /// Validates a spec's theme name and each subtheme token. A theme with
    /// no theme.toml accepts every token.
    pub fn check_spec(&self, spec: &str) -> Result<()> {
        let (name, tokens) = split_spec(spec);
        let thm = self.get(Some(name))?;
        if let Some(tokens) = tokens {
            for t in tokens.split(' ') {
                thm.check_token(t, name)?;
            }
        }
        Ok(())
    }
}

/// Follows `extends` from `leaf`. Returns the chain root first.
fn resolve_chain(
    leaf: &str,
    manifests: &std::collections::BTreeMap<String, Manifest>,
    dirs: &std::collections::BTreeMap<String, PathBuf>,
    themes_dir: &Path,
) -> Result<Vec<String>> {
    let mut walked = vec![leaf.to_string()];
    let mut cur = leaf.to_string();
    while let Some(parent) = manifests[&cur].extends.clone() {
        if walked.contains(&parent) {
            walked.push(parent);
            anyhow::bail!("theme {leaf:?}: `extends` cycles — {}", walked.join(" -> "));
        }
        if !dirs.contains_key(&parent) {
            let known: Vec<&str> = dirs.keys().map(String::as_str).collect();
            walked.push(parent.clone());
            anyhow::bail!(
                "theme {cur:?} extends {parent:?}, which is not a theme in {} — \
                 chain: {}; themes: {}",
                themes_dir.display(),
                walked.join(" -> "),
                crate::util::join_or_none(&known)
            );
        }
        walked.push(parent.clone());
        cur = parent;
    }
    walked.reverse();
    Ok(walked)
}

impl Theme {
    /// The base theme: the engine's own fragments and manifest, with the
    /// site's `.slots/` fills and chrome overrides applied.
    pub fn null(
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        not: &NotContent,
    ) -> Result<Theme> {
        let manifest = Manifest::parse(base::manifest(), "the base theme", None)?;
        Theme::assemble(
            Vec::new(),
            site_root,
            fields,
            "the base theme",
            manifest,
            not,
        )
    }

    /// Loads one directory as a single-member chain. Its `extends` is read
    /// and ignored.
    pub fn load(
        theme_dir: &Path,
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        not: &NotContent,
    ) -> Result<Theme> {
        let what = theme_dir.display().to_string();
        let manifest = match std::fs::read_to_string(theme_dir.join("theme.toml")) {
            Ok(src) => {
                let dir_name = theme_dir.file_name().and_then(|n| n.to_str());
                Manifest::parse(&src, &what, dir_name)?
            }
            Err(_) => Manifest::default(),
        };
        let name = theme_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        Theme::load_chain(&[(&name, theme_dir, &manifest)], site_root, fields, not)
    }

    /// Loads a resolved chain, root ancestor first. A `root.html` shaped as
    /// `<head>` and `<body>` is split: the head's styles go to
    /// `ChainMember::style` and the body becomes the `root` fragment.
    pub fn load_chain(
        members: &[(&str, &Path, &Manifest)],
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        not: &NotContent,
    ) -> Result<Theme> {
        let mut prepped: Vec<(ChainMember, Sources)> = Vec::new();
        for (name, dir, _) in members {
            if dir.join("shell.html").exists() && !dir.join("root.html").exists() {
                anyhow::bail!(
                    "{}: `shell.html` is `root.html` now — the chrome part kind renamed \
                     shell → root, and a theme root may carry a <head> as well as a body. \
                     Rename the file; its contents are the body chrome, unchanged.",
                    dir.display()
                );
            }
            let mut own = binder::dir_sources(dir)
                .with_context(|| format!("loading theme {}", dir.display()))?;
            let mut style = String::new();
            let mut root_slots = Vec::new();
            if let Some(i) = own.iter().position(|(n, _, _)| n == "root") {
                let split = binder::split_root(&own[i].1, &own[i].2)?;
                if let Some(s) = split.style {
                    style = s.trim().to_string();
                }
                match split.body {
                    Some(body) => own[i].1 = body,
                    None => {
                        own.remove(i);
                    }
                }
            }
            if let Some(i) = own.iter().position(|(n, _, _)| n == "root") {
                let solo = Fragments::parse(vec![own[i].clone()])
                    .with_context(|| format!("parsing theme {}", dir.display()))?;
                root_slots = solo.slot_tags("root").into_iter().map(|(s, _)| s).collect();
            }
            let fragment_names = own.iter().map(|(n, _, _)| n.clone()).collect();
            prepped.push((
                ChainMember {
                    name: name.to_string(),
                    dir: dir.to_path_buf(),
                    style,
                    fragment_names,
                    root_slots,
                },
                own,
            ));
        }
        let mut manifest = Manifest::default();
        for (_, _, m) in members {
            manifest = m.merge_over(&manifest);
        }
        let what = members
            .last()
            .map(|(_, d, _)| d.display().to_string())
            .unwrap_or_else(|| "the base theme".to_string());
        Theme::assemble(prepped, site_root, fields, &what, manifest, not)
    }

    /// Part schemas per kind, from the merged fragments and each member's
    /// `.schema.toml`.
    pub fn schemas(&self) -> &Schemas {
        &self.schemas
    }

    fn assemble(
        mut members: Vec<(ChainMember, Sources)>,
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        what: &str,
        manifest: Manifest,
        not: &NotContent,
    ) -> Result<Theme> {
        let base_sources = base::base_sources();
        let mut fragments =
            Fragments::parse(base_sources).with_context(|| format!("parsing theme {what}"))?;
        // Base first: fragments extracted inline from a base fragment stay
        // when a member replaces that fragment.
        for (m, own) in &mut members {
            if !own.is_empty() {
                fragments
                    .overlay(std::mem::take(own))
                    .with_context(|| format!("parsing theme {}", m.dir.display()))?;
            }
        }
        // Each `.slots/chrome.html` becomes a `chrome--N` fragment. The
        // `chrome--` prefix binds it to the chrome kind, so it validates
        // against that schema and `set_face` can select it.
        let fills = SlotFills::load(site_root, not)?;
        let mut chrome_overrides = std::collections::BTreeMap::new();
        for (i, (owner, file, src)) in fills.chrome_sources().into_iter().enumerate() {
            let name = format!("chrome--{i}");
            fragments
                .overlay(vec![(name.clone(), src, file.display().to_string())])
                .with_context(|| format!("parsing {}", file.display()))?;
            chrome_overrides.insert(owner, name);
        }
        let mut schemas = Schemas::derive(&fragments, fields);
        for (m, _) in &members {
            schemas = schemas.extend_theme_dir(&m.dir)?;
        }
        fragments
            .validate_against(&schemas)
            .with_context(|| format!("loading theme {what}"))?;
        let engine = ["content"];
        let mut identity = Vec::new();
        for (slot, tag) in fragments.slot_tags("root") {
            if engine.contains(&slot.as_str()) {
                continue;
            }
            let (name, ty) = schemas
                .get("root")
                .and_then(|s| s.iter().find(|(n, _)| **n == *slot).copied())
                .with_context(|| format!("root fragment slots unknown part `{slot}`"))?;
            if ty != PartType::Html {
                continue;
            }
            identity.push((name, binder::is_phrasing_only(&tag)));
        }
        Ok(Theme {
            fragments,
            schemas,
            fills,
            root: site_root.to_path_buf(),
            identity,
            chain: members.into_iter().map(|(m, _)| m).collect(),
            manifest,
            chrome_overrides,
        })
    }

    /// A theme whose chain has no theme.toml accepts every token.
    fn check_token(&self, token: &str, theme_name: &str) -> Result<()> {
        if !self.manifest.declared || self.manifest.subthemes.contains_key(token) {
            return Ok(());
        }
        let known: Vec<&str> = self.manifest.subthemes.keys().map(String::as_str).collect();
        anyhow::bail!(
            "theme {theme_name:?} declares no subtheme {token:?} — declared in its \
             theme.toml: {}",
            crate::util::join_or_none(&known)
        )
    }

    /// True when the manifest declares both a dark and a light subtheme and
    /// no token in `subtheme` pins one.
    pub fn scheme_choice_offered(&self, subtheme: Option<&str>) -> bool {
        self.manifest.covers_both_schemes()
            && !subtheme.is_some_and(|toks| {
                toks.split(' ')
                    .any(|t| self.manifest.scheme_of(t).is_some())
            })
    }

    /// Slots the site may fill from `.slots/` for this theme, in schema
    /// order.
    pub fn identity_slots(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.identity.iter().map(|(n, _)| *n)
    }

    /// The chain, root ancestor first. Empty for the base theme.
    pub fn css_members(&self) -> &[ChainMember] {
        &self.chain
    }

    /// Declared subtheme tokens, merged down the chain.
    pub fn subthemes(&self) -> impl Iterator<Item = (&str, Option<Scheme>)> + '_ {
        self.manifest
            .subthemes
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    /// Renders one full page. `main` is the rendered body html. `source_dir`
    /// selects the nearest `.slots/` fills and chrome override, searching up
    /// to the site root. `subtheme` is the space-joined token string from
    /// `split_spec`. `resolve_link` gets the fill's owner directory as the
    /// base for relative links.
    pub fn page(
        &self,
        head_html: String,
        site_title: &str,
        main: String,
        source_dir: &Path,
        lang: &str,
        html_attrs: &[(String, String)],
        body_attrs: &[(String, String)],
        resolve_link: &dyn Fn(crate::links::Cite, &Path, &str) -> Result<Option<String>>,
        subtheme: Option<&str>,
        profile: Option<&str>,
        axis: &[grackle_model::AxisMember],
        axes: Vec<PartMap>,
        chrome: &ChromeInput,
    ) -> Result<String> {
        let mut m = PartMap::new("root");
        m.set("site_title", Part::Text(site_title.to_string()));
        let root_slots: std::collections::BTreeSet<String> = self
            .fragments
            .slot_tags("root")
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        if !chrome.skip.is_empty() && root_slots.contains("skip") {
            m.set("skip", Part::Text(chrome.skip.clone()));
        }
        let mut cluster = PartMap::new("chrome");
        // The nearest `.slots/chrome.html` from source_dir up to the site
        // root.
        let chrome_face = {
            let mut cur = source_dir;
            loop {
                if let Some(name) = self.chrome_overrides.get(cur) {
                    break Some(name.clone());
                }
                if cur == self.root {
                    break None;
                }
                match cur.parent() {
                    Some(p) => cur = p,
                    None => break None,
                }
            }
        };
        if let Some(name) = &chrome_face {
            cluster.set_face(name.clone());
        }
        // A slot the root places directly wins. Otherwise the part goes into
        // the chrome cluster, when the root places `chrome`.
        let mut place = |name: &'static str, part: Part| {
            if root_slots.contains(name) {
                m.set(name, part);
            } else if root_slots.contains("chrome") {
                cluster.set(name, part);
            }
        };
        if !axes.is_empty() {
            place("axes", Part::Stream(axes));
        }
        if let Some((label, js)) = &chrome.search {
            let mut b = PartMap::new("search_button");
            b.set("label", Part::Text(label.clone()));
            b.set("js", Part::Text(js.clone()));
            place("search", Part::Map(b));
        }
        if let Some((label, url)) = &chrome.feed {
            let mut f = PartMap::new("feed_link");
            f.set("url", Part::Text(url.clone()));
            f.set("label", Part::Text(label.clone()));
            place("feed", Part::Map(f));
        }
        let scheme_on = self.scheme_choice_offered(subtheme);
        if scheme_on {
            // `label` is the initial aria-label. The `label_*` parts become
            // `data-l-*` attributes the onclick swaps in.
            let mut s = PartMap::new("scheme_button");
            s.set("label", Part::Text(chrome.scheme.auto.clone()));
            s.set("label_auto", Part::Text(chrome.scheme.auto.clone()));
            s.set("label_light", Part::Text(chrome.scheme.light.clone()));
            s.set("label_dark", Part::Text(chrome.scheme.dark.clone()));
            place("scheme", Part::Map(s));
        }
        // An override carrying only author markup still renders.
        if !cluster.is_empty() || (chrome_face.is_some() && root_slots.contains("chrome")) {
            m.set("chrome", Part::Map(cluster));
        }
        for (name, phrasing) in &self.identity {
            if let Some(fill) = self.fills.resolve(&self.root, source_dir, name, lang) {
                let rendered = fill.render(&|form, href| resolve_link(form, &fill.owner, href))?;
                let html = if *phrasing {
                    SlotFills::inline_or_err(&rendered)?.to_string()
                } else {
                    rendered.blocks
                };
                m.set(name, Part::Html(html));
            }
        }
        m.set("content", Part::Html(main));
        let mut body = self.fragments.render_body(&m);
        if scheme_on {
            body = format!("{SCHEME_BOOT}\n{body}");
        }
        Ok(crate::render::root_shell(
            &head_html, html_attrs, body_attrs, subtheme, profile, axis, &body,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{split_spec, NotContent, Theme, Themes};
    use crate::parts::first_dropped;
    use std::path::{Path, PathBuf};

    #[test]
    fn theme_specs_split_on_colons() {
        assert_eq!(split_spec("recipes"), ("recipes", None));
        assert_eq!(
            split_spec("recipes:spicy"),
            ("recipes", Some("spicy".into()))
        );
        assert_eq!(
            split_spec("recipes:spicy:festive"),
            ("recipes", Some("spicy festive".into()))
        );
        assert_eq!(split_spec("recipes:"), ("recipes", None));
    }

    #[test]
    fn site_theme_resolve() {
        let root = crate::workspace_root();
        let fields: &[(String, grackle_source::schema::FieldType)] = &[];

        let none = Themes::load_all(&gallery(), &root, fields, None, &no_tree_fills()).unwrap();
        assert_eq!(none.resolve(None), (None, None));
        assert_eq!(none.site_default(), (None, None));

        let site = Themes::load_all(
            &gallery(),
            &root,
            fields,
            Some("ledger:dark"),
            &no_tree_fills(),
        )
        .unwrap();
        assert_eq!(site.resolve(None), (Some("ledger"), Some("dark".into())));
        assert!(std::ptr::eq(
            site.get(site.resolve(None).0).unwrap(),
            site.get(Some("ledger")).unwrap()
        ));
        assert_eq!(site.resolve(Some("terminal")), (Some("terminal"), None));
        assert_eq!(
            site.resolve(Some("terminal:wide")),
            (Some("terminal"), Some("wide".into()))
        );

        let err = Themes::load_all(&gallery(), &root, fields, Some("legder"), &no_tree_fills())
            .map(|_| ())
            .expect_err("misspelled site theme")
            .to_string();
        assert!(err.contains("legder") && err.contains("ledger"), "{err}");

        let empty = root.join("themes-that-do-not-exist");
        let base =
            Themes::load_all(&empty, &root, fields, Some("default"), &no_tree_fills()).unwrap();
        assert_eq!(base.resolve(None), (Some("default"), None));
        base.get(Some("default")).expect("base answers");
        let err = Themes::load_all(&empty, &root, fields, Some("ledger"), &no_tree_fills())
            .map(|_| ())
            .expect_err("no directory")
            .to_string();
        assert!(err.contains("(none)"), "{err}");
    }

    fn gallery() -> PathBuf {
        crate::workspace_root().join("themes")
    }

    /// Excludes every `.slots/` fill. The workspace root holds fixture trees
    /// under crates/ with their own.
    fn no_tree_fills() -> NotContent {
        NotContent::from_globs(&["**"], &[]).unwrap()
    }

    fn theme_files(dir: &Path, ext: &str) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(theme_files(&p, ext));
            } else if p.extension().is_some_and(|x| x == ext) {
                out.push(p);
            }
        }
        out.sort();
        out
    }

    #[test]
    fn the_base_theme_drops_only_what_it_means_to() {
        // (kind, part, why)
        const EXEMPT: &[(&str, &str, &str)] = &[
            (
                "row",
                "url",
                "self-link is chrome; themes that want a permalink place it",
            ),
            ("row", "date", "member faces place dates"),
            ("row", "date_pretty", "rides with date"),
            ("row", "description", "member faces place the blurb"),
            ("row", "truncated", "card CSS fact; default face has no cue"),
            (
                "chrome",
                "feed",
                "the base places feed in the footer; the cluster hole exists \
                 for a chrome.html that wants it in the widget row",
            ),
        ];

        let thm = Theme::null(&crate::workspace_root(), &[], &no_tree_fills()).expect("base loads");
        let schemas = thm.schemas();
        for kind in schemas.kind_names() {
            // root renders through `Theme::page`.
            if kind == "root" {
                continue;
            }
            // Depth 0 leaves `relation.items` unset, so the check covers the
            // relation fragment rather than the row parts its face declines.
            let depth = if kind == "relation" { 0 } else { 2 };
            let full = crate::parts::populate(schemas, kind, depth);
            let out = thm.fragments.render(&full);
            // Exemptions apply at every depth.
            if let Some(missing) = first_dropped(&full, &out, EXEMPT) {
                panic!(
                    "the base drops `{missing}` and does not say why. Either \
                     place it, or add it to EXEMPT with a reason:\n{out}"
                );
            }
        }
    }

    /// A theme may drop parts, so completeness is not checked. It may not
    /// drop the row's name.
    #[test]
    fn every_gallery_theme_keeps_a_rows_name() {
        let root = crate::workspace_root();
        let themes = Themes::load_all(&gallery(), &root, &[], None, &no_tree_fills())
            .expect("gallery loads");
        let schemas = themes.get(None).unwrap().schemas();
        let names: Vec<String> = themes.names().map(str::to_string).collect();
        assert!(names.len() >= 6, "expected the gallery, found {names:?}");

        for name in &names {
            let thm = themes.get(Some(name)).unwrap();
            for kind in schemas.kind_names() {
                if kind == "root" {
                    continue;
                }
                let m = crate::parts::populate(schemas, kind, 2);
                let out = thm.fragments.render(&m);
                assert!(
                    out.contains(&format!("data-kind=\"{kind}\"")),
                    "theme {name} rendered kind `{kind}` as `{out}`"
                );
                for part in ["title", "label", "name", "n"] {
                    if m.get(part).is_some() {
                        let expect = format!("text-{kind}-{part}");
                        assert!(
                            out.contains(&expect),
                            "theme {name} rendered `{kind}` without its {part}:\n{out}"
                        );
                        break;
                    }
                }
            }
        }
    }

    /// The part type decides: `axes` is a stream and `site_title` is text,
    /// so neither is an identity slot.
    #[test]
    fn the_identity_slots_are_the_html_ones_the_engine_does_not_fill() {
        let base =
            Theme::null(&crate::workspace_root(), &[], &no_tree_fills()).expect("base loads");
        let slots: Vec<&str> = base.identity_slots().collect();
        assert_eq!(
            slots,
            ["nav", "copyright"],
            "canonical order, from the schema"
        );
        let placed: Vec<String> = base
            .fragments
            .slot_tags("root")
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        for engine in ["chrome", "content", "site_title"] {
            assert!(placed.contains(&engine.to_string()), "the root places it");
            assert!(!slots.contains(&engine), "but the tree does not fill it");
        }
    }

    #[test]
    fn a_stem_one_loaded_theme_places_is_not_dead() {
        let dir = std::env::temp_dir().join("grackle-theme-union");
        let _ = std::fs::remove_dir_all(&dir);
        for (theme, places) in [("default", ""), ("other", "<nav data-slot=\"nav\"></nav>")] {
            let d = dir.join("themes").join(theme);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("root.html"),
                format!(
                    "<header><a data-slot=\"site_title\"></a>{places}</header>\
                     <main data-slot=\"content\"></main>"
                ),
            )
            .unwrap();
        }
        std::fs::create_dir_all(dir.join(".slots")).unwrap();
        for stem in ["nav", "copyright", "copyrite"] {
            std::fs::write(dir.join(".slots").join(format!("{stem}.md")), "words").unwrap();
        }
        let themes = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
            .expect("two roots load");
        assert_eq!(
            themes.identity_slots(),
            ["nav"],
            "one theme's slot, and the base's are out of reach"
        );
        let w = crate::slots::unknown_stems(themes.fills(), &themes.identity_slots(), &["en"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(w.len(), 2, "one theme placing `nav` is enough: {w:?}");
        assert!(w[0].contains("copyright.md"), "{}", w[0]);
        assert!(w[1].contains("copyrite.md"), "{}", w[1]);
    }

    #[test]
    fn no_theme_root_drops_an_identity_slot() {
        let base: std::collections::HashSet<String> = slots_of(
            super::base::fragments()
                .iter()
                .find(|(n, _)| *n == "root")
                .map(|(_, s)| *s)
                .expect("the base ships a root"),
        );
        assert!(base.contains("copyright"), "sanity: the base places it");

        for dir in std::fs::read_dir(gallery()).unwrap().flatten() {
            let root = dir.path().join("root.html");
            if !root.exists() {
                continue;
            }
            let own = slots_of(&std::fs::read_to_string(&root).unwrap());
            let missing: Vec<&String> = base
                .difference(&own)
                // Chrome widgets, typed map. The site cannot fill them.
                .filter(|s| !["search", "scheme", "feed"].contains(&s.as_str()))
                .collect();
            assert!(
                missing.is_empty(),
                "{}: its root drops {missing:?}. Every identity slot the \
                 base's root places is a place the tree fills, so dropping \
                 one loses the site's own words with no error anywhere",
                root.display()
            );
        }
    }

    fn slots_of(src: &str) -> std::collections::HashSet<String> {
        let f = crate::assemble::Fragments::parse(vec![(
            "root".into(),
            src.to_string(),
            "root.html".into(),
        )])
        .expect("root parses");
        f.slot_tags("root").into_iter().map(|(s, _)| s).collect()
    }

    #[test]
    fn a_manifest_refuses_what_it_cannot_honor() {
        let err = |src: &str| {
            format!(
                "{:#}",
                super::Manifest::parse(src, "themes/t", Some("t")).expect_err("should refuse")
            )
        };
        assert!(err("extends = { git = \"https://x\" }").contains("unbuilt"));
        assert!(err("extends = 3").contains("directory name"));
        assert!(err("contract = 1").contains("unbuilt"));
        let m = super::Manifest::parse("extends = \"ledger\"", "themes/t", Some("t"))
            .expect("a string parent parses");
        assert_eq!(m.extends.as_deref(), Some("ledger"));
        assert!(err("name = \"other\"").contains("identity"));
        assert!(err("[subthemes]\nd = { scheme = \"drak\" }").contains("\"dark\" or \"light\""));
        assert!(err("wat = 1").contains("wat"));

        let m = super::Manifest::parse(
            "name = \"t\"\n[subthemes]\ndark = { scheme = \"dark\" }\nwide = { }\n",
            "themes/t",
            Some("t"),
        )
        .expect("a good manifest parses");
        assert!(m.declared && !m.covers_both_schemes());
        assert_eq!(m.scheme_of("dark"), Some(super::Scheme::Dark));
        assert_eq!(m.scheme_of("wide"), None);
    }

    #[test]
    fn subtheme_tokens_validate_against_the_manifest() {
        let dir = std::env::temp_dir().join("grackle-subtheme-validation");
        let _ = std::fs::remove_dir_all(&dir);
        for (theme, manifest) in [("declared", true), ("grandfathered", false)] {
            let d = dir.join("themes").join(theme);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("root.html"),
                "<a data-slot=\"site_title\"></a><main data-slot=\"content\"></main>",
            )
            .unwrap();
            if manifest {
                std::fs::write(
                    d.join("theme.toml"),
                    "[subthemes]\ndark = { scheme = \"dark\" }\n",
                )
                .unwrap();
            }
        }
        let themes = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
            .expect("load");
        themes.check_spec("declared:dark").expect("declared token");
        themes
            .check_spec("grandfathered:anything")
            .expect("no manifest, no validation");
        let err = themes
            .check_spec("declared:drak")
            .expect_err("undeclared token")
            .to_string();
        assert!(err.contains("drak") && err.contains("dark"), "{err}");

        let err = Themes::load_all(
            &dir.join("themes"),
            &dir,
            &[],
            Some("declared:drak"),
            &NotContent::none(),
        )
        .map(|_| ())
        .expect_err("site spec validates")
        .to_string();
        assert!(err.contains("drak"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chrome_parts_fill_from_facts_and_stand_down() {
        let root = crate::workspace_root();
        let thm = Theme::null(&root, &[], &no_tree_fills()).expect("base loads");
        let no_link = |_: crate::links::Cite, _: &Path, _: &str| Ok(None);
        let page = |subtheme: Option<&str>, chrome: &super::ChromeInput| {
            thm.page(
                String::new(),
                "T",
                "<p>hi</p>".into(),
                &root,
                "en",
                &[],
                &[],
                &no_link,
                subtheme,
                None,
                &[],
                Vec::new(),
                chrome,
            )
            .expect("page renders")
        };

        let full = super::ChromeInput {
            search: Some(("Search".into(), "/search.js".into())),
            feed: Some(("Feed".into(), "/atom.xml".into())),
            scheme: super::SchemeLabels {
                auto: "Colors: auto".into(),
                light: "Colors: light".into(),
                dark: "Colors: dark".into(),
            },
            skip: "Skip to content".into(),
        };
        let html = page(None, &full);
        assert!(html.contains("data-search-js=\"/search.js\""), "{html}");
        assert!(html.contains("href=\"/atom.xml\""), "{html}");
        assert!(html.contains("Feed"), "{html}");
        assert!(html.contains("data-l-dark=\"Colors: dark\""), "{html}");
        assert!(html.contains("grackle:scheme"), "{html}");

        let bare = page(None, &super::ChromeInput::default());
        assert!(!bare.contains("data-search-js"), "{bare}");
        assert!(!bare.contains("/atom.xml"), "{bare}");

        let forced = page(Some("dark"), &full);
        assert!(!forced.contains("grackle:scheme"), "{forced}");
        assert!(!forced.contains("data-l-dark"), "{forced}");
        let wide = page(Some("wide"), &full);
        assert!(wide.contains("grackle:scheme"), "{wide}");
    }

    #[test]
    fn an_individually_placed_slot_beats_the_clusters_copy() {
        let dir = std::env::temp_dir().join("grackle-chrome-split");
        let _ = std::fs::remove_dir_all(&dir);
        let d = dir.join("themes").join("split");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("root.html"),
            "<a data-slot=\"site_title\"></a>\
             <span data-slot=\"search\" data-fragment=\"search_button\"></span>\
             <div data-slot=\"chrome\" data-fragment=\"chrome\"></div>\
             <main data-slot=\"content\"></main>",
        )
        .unwrap();
        std::fs::write(
            d.join("theme.toml"),
            "[subthemes]\ndark = { scheme = \"dark\" }\nlight = { scheme = \"light\" }\n",
        )
        .unwrap();
        let themes = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
            .expect("loads");
        let thm = themes.get(Some("split")).unwrap();
        let html = render_chrome_page(thm, &dir, &dir, None, &full_chrome());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            html.matches("data-search-js").count(),
            1,
            "exactly one search button:\n{html}"
        );
        assert!(
            html.find("data-search-js").unwrap() < html.find("data-slot=\"chrome\"").unwrap(),
            "the direct placement renders where the root put it:\n{html}"
        );
        assert!(
            html.contains("data-l-dark"),
            "cluster keeps scheme:\n{html}"
        );
    }

    #[test]
    fn a_site_chrome_html_reorders_and_mints() {
        let dir = std::env::temp_dir().join("grackle-chrome-site");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".slots")).unwrap();
        std::fs::write(
            dir.join(".slots/chrome.html"),
            "<span data-slot=\"scheme\" data-fragment=\"scheme_button\"></span>\
             <details data-chrome=\"dropdown\"><summary>Elsewhere</summary>\
             <a href=\"/x/\">x</a></details>\
             <span data-slot=\"search\" data-fragment=\"search_button\"></span>",
        )
        .unwrap();
        let thm =
            Theme::null(&dir, &[], &NotContent::none()).expect("base loads with the override");
        let html = render_chrome_page(&thm, &dir, &dir, None, &full_chrome());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(html.contains("Elsewhere"), "author chrome renders:\n{html}");
        assert!(
            html.find("data-l-dark").unwrap() < html.find("Elsewhere").unwrap()
                && html.find("Elsewhere").unwrap() < html.find("data-search-js").unwrap(),
            "the override's order stands: scheme, author markup, search:\n{html}"
        );
    }

    #[test]
    fn positional_chrome_resolves_nearest_per_page() {
        let dir = std::env::temp_dir().join("grackle-chrome-positional");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".slots")).unwrap();
        std::fs::create_dir_all(dir.join("docs/.slots")).unwrap();
        std::fs::write(
            dir.join(".slots/chrome.html"),
            "<i>ROOTMARK</i><span data-slot=\"search\" data-fragment=\"search_button\"></span>",
        )
        .unwrap();
        std::fs::write(
            dir.join("docs/.slots/chrome.html"),
            "<i>DOCSMARK</i><span data-slot=\"scheme\" data-fragment=\"scheme_button\"></span>",
        )
        .unwrap();
        let thm = Theme::null(&dir, &[], &NotContent::none()).expect("base loads");

        let at_root = render_chrome_page(&thm, &dir, &dir, None, &full_chrome());
        assert!(
            at_root.contains("ROOTMARK") && !at_root.contains("DOCSMARK"),
            "{at_root}"
        );
        assert!(at_root.contains("data-search-js"), "{at_root}");

        let deep = dir.join("docs/deep");
        let under_docs = render_chrome_page(&thm, &dir, &deep, None, &full_chrome());
        assert!(
            under_docs.contains("DOCSMARK") && !under_docs.contains("ROOTMARK"),
            "{under_docs}"
        );
        assert!(
            !under_docs.contains("data-search-js") && under_docs.contains("data-l-dark"),
            "the docs override dropped the search hole and kept scheme:\n{under_docs}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_author_only_override_renders_without_facts() {
        let dir = std::env::temp_dir().join("grackle-chrome-authoronly");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".slots")).unwrap();
        std::fs::write(dir.join(".slots/chrome.html"), "<b>ELSEMARK</b>").unwrap();
        let thm = Theme::null(&dir, &[], &NotContent::none()).expect("base loads");
        // A forced scheme and no facts leave the cluster empty.
        let html = render_chrome_page(
            &thm,
            &dir,
            &dir,
            Some("dark"),
            &super::ChromeInput::default(),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(html.contains("ELSEMARK"), "{html}");
    }

    fn full_chrome() -> super::ChromeInput {
        super::ChromeInput {
            search: Some(("Search".into(), "/search.js".into())),
            feed: Some(("Feed".into(), "/atom.xml".into())),
            scheme: super::SchemeLabels {
                auto: "Colors: auto".into(),
                light: "Colors: light".into(),
                dark: "Colors: dark".into(),
            },
            skip: "Skip to content".into(),
        }
    }

    fn render_chrome_page(
        thm: &Theme,
        _root: &Path,
        source_dir: &Path,
        subtheme: Option<&str>,
        chrome: &super::ChromeInput,
    ) -> String {
        let no_link = |_: crate::links::Cite, _: &Path, _: &str| Ok(None);
        thm.page(
            String::new(),
            "T",
            "<p>hi</p>".into(),
            source_dir,
            "en",
            &[],
            &[],
            &no_link,
            subtheme,
            None,
            &[],
            Vec::new(),
            chrome,
        )
        .expect("page renders")
    }

    /// CSS treats an undefined custom property as empty, with no error.
    #[test]
    fn no_theme_uses_a_token_nothing_defines() {
        let base = super::base::partial("tokens").expect("base tokens");
        let defined = |src: &str| -> std::collections::HashSet<String> {
            src.lines()
                .filter_map(|l| l.trim().strip_prefix("--"))
                .filter_map(|l| l.split_once(':'))
                .map(|(n, _)| format!("--{n}"))
                .collect()
        };
        let base_tokens = defined(base);

        for dir in std::fs::read_dir(gallery()).unwrap().flatten() {
            if !dir.path().is_dir() {
                continue;
            }
            let files = theme_files(&dir.path(), "scss");
            let src: String = files
                .iter()
                .filter_map(|p| std::fs::read_to_string(p).ok())
                .collect();
            let mut known = base_tokens.clone();
            known.extend(defined(&src));
            for (i, _) in src.match_indices("var(--") {
                let rest = &src[i + 4..];
                let end = rest.find([')', ',', ' ']).unwrap_or(rest.len());
                let token = &rest[..end];
                assert!(
                    known.contains(token),
                    "{}: uses `{token}`, which neither the theme nor the base defines",
                    dir.path().display()
                );
            }
        }
    }

    #[test]
    fn no_literals_outside_a_themes_token_file() {
        let colour = regex_lite_colour;
        for dir in std::fs::read_dir(gallery()).unwrap().flatten() {
            if !dir.path().is_dir() {
                continue;
            }
            for file in theme_files(&dir.path(), "scss") {
                if file.file_name().is_some_and(|f| f == "_tokens.scss") {
                    continue;
                }
                let src = std::fs::read_to_string(&file).unwrap();
                for (n, line) in src.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("");
                    assert!(
                        !colour(code),
                        "{}:{}: names a colour below the token file: `{}`",
                        file.display(),
                        n + 1,
                        line.trim()
                    );
                }
            }
        }
    }

    fn regex_lite_colour(code: &str) -> bool {
        if code.contains("rgb(") || code.contains("hsl(") {
            return true;
        }
        let b = code.as_bytes();
        b.iter().enumerate().any(|(i, c)| {
            *c == b'#'
                && b[i + 1..]
                    .iter()
                    .take_while(|x| x.is_ascii_hexdigit())
                    .count()
                    >= 3
        })
    }

    #[test]
    fn a_chain_merges_fragments_and_a_child_root_shadows() {
        let dir = std::env::temp_dir().join("grackle-theme-chain");
        let _ = std::fs::remove_dir_all(&dir);
        let parent = dir.join("themes/parent");
        std::fs::create_dir_all(&parent).unwrap();
        std::fs::write(
            parent.join("root.html"),
            "<header><a data-slot=\"site_title\"></a></header>\
             <main data-slot=\"content\"></main>\
             <footer><p data-slot=\"copyright\"></p></footer>",
        )
        .unwrap();
        std::fs::write(
            parent.join("theme.toml"),
            "[subthemes]\ndark = { scheme = \"dark\" }\n",
        )
        .unwrap();
        let tokens_only = dir.join("themes/tokens-only");
        std::fs::create_dir_all(&tokens_only).unwrap();
        std::fs::write(
            tokens_only.join("theme.toml"),
            "extends = \"parent\"\n[subthemes]\nlight = { scheme = \"light\" }\n",
        )
        .unwrap();
        std::fs::write(tokens_only.join("_tokens.scss"), ":root { --accent: red; }").unwrap();
        let own_root = dir.join("themes/own-root");
        std::fs::create_dir_all(&own_root).unwrap();
        std::fs::write(own_root.join("theme.toml"), "extends = \"parent\"\n").unwrap();
        std::fs::write(
            own_root.join("root.html"),
            "<nav data-slot=\"nav\"></nav><main data-slot=\"content\"></main>",
        )
        .unwrap();
        let themes = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
            .expect("chains load");

        let t = themes.get(Some("tokens-only")).unwrap();
        let chain: Vec<&str> = t.css_members().iter().map(|m| m.name.as_str()).collect();
        assert_eq!(chain, ["parent", "tokens-only"]);
        let slots: Vec<&str> = t.identity_slots().collect();
        assert!(
            slots.contains(&"copyright"),
            "parent root inherited: {slots:?}"
        );
        assert!(
            t.scheme_choice_offered(None),
            "subthemes union: parent dark + child light"
        );
        assert!(
            !themes
                .get(Some("parent"))
                .unwrap()
                .scheme_choice_offered(None),
            "the parent alone declares one scheme"
        );

        let t = themes.get(Some("own-root")).unwrap();
        let slots: Vec<&str> = t.identity_slots().collect();
        assert!(slots.contains(&"nav"), "{slots:?}");
        assert!(
            !slots.contains(&"copyright"),
            "child root shadows: {slots:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_chain_is_an_error_naming_it() {
        let dir = std::env::temp_dir().join("grackle-theme-chain-bad");
        let _ = std::fs::remove_dir_all(&dir);
        for (name, parent) in [("a", "b"), ("b", "a")] {
            let d = dir.join("themes").join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("theme.toml"), format!("extends = \"{parent}\"\n")).unwrap();
        }
        let err = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
            .map(|_| ())
            .expect_err("cycles refuse");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("cycles") && msg.contains("a -> b -> a"),
            "{msg}"
        );

        let _ = std::fs::remove_dir_all(&dir);
        let d = dir.join("themes/c");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("theme.toml"), "extends = \"ghost\"\n").unwrap();
        let err = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
            .map(|_| ())
            .expect_err("unknown parents refuse");
        let msg = format!("{err:#}");
        assert!(msg.contains("ghost") && msg.contains("c -> ghost"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
