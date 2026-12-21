use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use super::binder::{self, Fragments, Source};
use super::parts::{Part, PartMap, PartType, Schemas};
use crate::base;
use crate::slots::SlotFills;
use grackle_media::fonts::{FontDecl, FontDef};
use grackle_source::store::NotContent;

pub struct Theme {
    pub fragments: Fragments,
    schemas: Schemas,
    fills: SlotFills,
    root: PathBuf,
    identity: Vec<(&'static str, bool)>,
    chain: Vec<ChainMember>,
    manifest: Manifest,
    chrome_overrides: std::collections::BTreeMap<PathBuf, String>,
}

#[derive(Debug, Default)]
pub struct Manifest {
    declared: bool,
    extends: Option<String>,
    subthemes: std::collections::BTreeMap<String, Option<Scheme>>,
    fonts: std::collections::BTreeMap<String, FontDecl>,
}

pub struct ChainMember {
    pub name: String,
    pub dir: PathBuf,
    pub style: String,
    pub fragment_names: Vec<String>,
    pub root_slots: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    name: Option<String>,
    extends: Option<toml::Value>,
    contract: Option<toml::Value>,
    #[serde(default)]
    subthemes: std::collections::BTreeMap<String, SubthemeDef>,
    #[serde(default)]
    fonts: std::collections::BTreeMap<String, FontDef>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SubthemeDef {
    scheme: Option<String>,
}

impl Manifest {
    fn parse(src: &str, what: &str, dir: Option<&Path>) -> Result<Manifest> {
        let dir_name = dir.and_then(Path::file_name).and_then(|n| n.to_str());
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
        let home = dir.unwrap_or(Path::new(""));
        let mut fonts = std::collections::BTreeMap::new();
        for (key, def) in file.fonts {
            let decl = FontDecl::parse(&key, def, home)
                .with_context(|| format!("{what}: theme.toml [fonts.{key}]"))?;
            if !decl.roles.is_empty() && subthemes.insert(key.clone(), None).is_some() {
                anyhow::bail!(
                    "{what}: theme.toml [fonts.{key}] has roles, so {key:?} is a subtheme \
                     token, and [subthemes] declares it too"
                );
            }
            fonts.insert(key, decl);
        }
        Ok(Manifest {
            declared: true,
            extends,
            subthemes,
            fonts,
        })
    }

    fn merge_over(&self, parent: &Manifest) -> Manifest {
        let mut subthemes = parent.subthemes.clone();
        for (k, v) in &self.subthemes {
            subthemes.insert(k.clone(), *v);
        }
        let mut fonts = parent.fonts.clone();
        fonts.extend(self.fonts.clone());
        Manifest {
            declared: self.declared || parent.declared,
            extends: self.extends.clone(),
            subthemes,
            fonts,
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

#[derive(Debug, Default, Clone)]
pub struct ChromeInput {
    pub search: Option<(String, String)>,
    pub feed: Option<(String, String)>,
    pub scheme: SchemeLabels,
    pub skip: String,
}

#[derive(Debug, Default, Clone)]
pub struct SchemeLabels {
    pub auto: String,
    pub light: String,
    pub dark: String,
}

const SCHEME_BOOT: &str = "<script>try{var s=localStorage.getItem('grackle:scheme');\
if(s=='dark'||s=='light'){var h=document.documentElement,\
t=(h.getAttribute('data-subtheme')||'').split(' ')\
.filter(function(x){return x&&x!='dark'&&x!='light'});t.push(s);\
h.setAttribute('data-subtheme',t.join(' '))}}catch(e){}</script>";

pub fn split_spec(spec: &str) -> (&str, Option<String>) {
    match spec.split_once(':') {
        Some((name, rest)) => {
            let toks: Vec<&str> = rest.split(':').filter(|t| !t.is_empty()).collect();
            (name, (!toks.is_empty()).then(|| toks.join(" ")))
        }
        None => (spec, None),
    }
}

pub fn css_url(baseurl: &str, theme: Option<&str>) -> String {
    match theme {
        None | Some("default") => format!("{baseurl}/css/main.css"),
        Some(n) => format!("{baseurl}/css/{n}.css"),
    }
}

pub struct Themes {
    map: std::collections::BTreeMap<String, Theme>,
    null: Theme,
    site_name: Option<String>,
    site_sub: Option<String>,
    forced: Option<(String, Option<String>)>,
}

impl Themes {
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
                if e.path().is_dir() && !name.starts_with('_') {
                    dirs.insert(name, e.path());
                }
            }
        }
        let mut manifests: std::collections::BTreeMap<String, Manifest> =
            std::collections::BTreeMap::new();
        for (name, dir) in &dirs {
            let m = match std::fs::read_to_string(dir.join("theme.toml")) {
                Ok(src) => Manifest::parse(&src, &dir.display().to_string(), Some(dir))?,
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
                        grackle_markup::util::join_or_none(&known)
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

    pub fn site_default(&self) -> (Option<&str>, Option<String>) {
        (self.site_name.as_deref(), self.site_sub.clone())
    }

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

    pub fn force_spec(&mut self, spec: &str) -> Result<()> {
        self.check_spec(spec)?;
        let (n, sub) = split_spec(spec);
        self.forced = Some((n.to_string(), sub));
        Ok(())
    }

    pub fn get(&self, name: Option<&str>) -> Result<&Theme> {
        match name {
            None | Some("default") => Ok(self.map.get("default").unwrap_or(&self.null)),
            Some(n) => self.map.get(n).ok_or_else(|| {
                let known: Vec<&str> = self.map.keys().map(String::as_str).collect();
                anyhow::anyhow!(
                    "no theme named {n:?} — themes: {}",
                    grackle_markup::util::join_or_none(&known)
                )
            }),
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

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

    pub fn fills(&self) -> &SlotFills {
        &self.null.fills
    }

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
                grackle_markup::util::join_or_none(&known)
            );
        }
        walked.push(parent.clone());
        cur = parent;
    }
    walked.reverse();
    Ok(walked)
}

impl Theme {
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

    pub fn load_chain(
        members: &[(&str, &Path, &Manifest)],
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        not: &NotContent,
    ) -> Result<Theme> {
        let mut prepped: Vec<(ChainMember, Vec<Source>)> = Vec::new();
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
            if let Some(i) = own.iter().position(|s| s.name == "root") {
                let split = binder::split_root(&own[i].text, &own[i].file)?;
                if let Some(s) = split.style {
                    style = s.trim().to_string();
                }
                match split.body {
                    Some(body) => own[i].text = body,
                    None => {
                        own.remove(i);
                    }
                }
            }
            if let Some(i) = own.iter().position(|s| s.name == "root") {
                let solo = Fragments::parse(vec![own[i].clone()])
                    .with_context(|| format!("parsing theme {}", dir.display()))?;
                root_slots = solo.slot_tags("root").into_iter().map(|(s, _)| s).collect();
            }
            let fragment_names = own.iter().map(|s| s.name.clone()).collect();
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

    pub fn schemas(&self) -> &Schemas {
        &self.schemas
    }

    fn assemble(
        mut members: Vec<(ChainMember, Vec<Source>)>,
        site_root: &Path,
        fields: &[(String, grackle_source::schema::FieldType)],
        what: &str,
        manifest: Manifest,
        not: &NotContent,
    ) -> Result<Theme> {
        let base_sources = base::base_sources();
        let mut fragments =
            Fragments::parse(base_sources).with_context(|| format!("parsing theme {what}"))?;
        for (m, own) in &mut members {
            if !own.is_empty() {
                fragments
                    .overlay(std::mem::take(own))
                    .with_context(|| format!("parsing theme {}", m.dir.display()))?;
            }
        }
        let fills = SlotFills::load(site_root, not)?;
        let mut chrome_overrides = std::collections::BTreeMap::new();
        for (i, fill) in fills.chrome_sources().enumerate() {
            let name = format!("chrome--{i}");
            fragments
                .overlay(vec![Source {
                    name: name.clone(),
                    text: fill.raw.clone(),
                    file: fill.file.display().to_string(),
                }])
                .with_context(|| format!("parsing {}", fill.file.display()))?;
            chrome_overrides.insert(fill.owner.clone(), name);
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

    fn check_token(&self, token: &str, theme_name: &str) -> Result<()> {
        if !self.manifest.declared || self.manifest.subthemes.contains_key(token) {
            return Ok(());
        }
        let known: Vec<&str> = self.manifest.subthemes.keys().map(String::as_str).collect();
        anyhow::bail!(
            "theme {theme_name:?} declares no subtheme {token:?} — declared in its \
             theme.toml: {}",
            grackle_markup::util::join_or_none(&known)
        )
    }

    pub fn scheme_choice_offered(&self, subtheme: Option<&str>) -> bool {
        self.manifest.covers_both_schemes()
            && !subtheme.is_some_and(|toks| {
                toks.split(' ')
                    .any(|t| self.manifest.scheme_of(t).is_some())
            })
    }

    pub fn identity_slots(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.identity.iter().map(|(n, _)| *n)
    }

    pub fn css_members(&self) -> &[ChainMember] {
        &self.chain
    }

    pub fn fonts(&self) -> impl Iterator<Item = &FontDecl> + '_ {
        self.manifest.fonts.values()
    }

    pub fn subthemes(&self) -> impl Iterator<Item = (&str, Option<Scheme>)> + '_ {
        self.manifest
            .subthemes
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub fn page(
        &self,
        head_html: String,
        site_title: &str,
        content: String,
        source_dir: &Path,
        lang: &str,
        html_attrs: &[(String, String)],
        body_attrs: &[(String, String)],
        resolve_link: &dyn Fn(grackle_markup::Cite, &Path, &str) -> Result<Option<String>>,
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
            let mut s = PartMap::new("scheme_button");
            s.set("label", Part::Text(chrome.scheme.auto.clone()));
            s.set("label_auto", Part::Text(chrome.scheme.auto.clone()));
            s.set("label_light", Part::Text(chrome.scheme.light.clone()));
            s.set("label_dark", Part::Text(chrome.scheme.dark.clone()));
            place("scheme", Part::Map(s));
        }
        if !cluster.is_empty() || (chrome_face.is_some() && root_slots.contains("chrome")) {
            m.set("chrome", Part::Map(cluster));
        }
        for (name, phrasing) in &self.identity {
            if let Some(fill) = self.fills.resolve(&self.root, source_dir, name, lang) {
                let rendered = fill.render(&|form, href| resolve_link(form, &fill.owner, href))?;
                let html = if *phrasing {
                    rendered.inline_or_err()?.to_string()
                } else {
                    rendered.blocks
                };
                m.set(name, Part::Html(html));
            }
        }
        m.set("content", Part::Html(content));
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
mod theme_test;
