use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const LOCK_FILE: &str = "fonts.lock";
const PUBLISH_DIR: &str = "/static/fonts";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FontDecl {
    pub(crate) key: String,
    pub(crate) family: String,
    pub(crate) source: FontSource,
    pub(crate) weights: Weights,
    pub(crate) styles: Vec<FontStyle>,
    pub(crate) roles: Vec<Role>,
    pub(crate) home: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Role {
    Body,
    Head,
    Ui,
    Mono,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FontSource {
    File(String),
    Google(String),
    Fontsource { package: String, version: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Weights {
    Range(u16, u16),
    List(Vec<u16>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FontStyle {
    Normal,
    Italic,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FontDef {
    family: Option<String>,
    source: String,
    weights: Option<toml::Value>,
    styles: Option<Vec<String>>,
    #[serde(default)]
    roles: Vec<String>,
}

impl Role {
    fn parse(name: &str) -> Result<Role> {
        match name {
            "body" => Ok(Role::Body),
            "head" => Ok(Role::Head),
            "ui" => Ok(Role::Ui),
            "mono" => Ok(Role::Mono),
            other => bail!("role {other:?} is not \"body\", \"head\", \"ui\" or \"mono\""),
        }
    }

    fn token(self) -> &'static str {
        match self {
            Role::Body => "--font-body",
            Role::Head => "--font-head",
            Role::Ui => "--font-ui",
            Role::Mono => "--font-mono",
        }
    }

    fn fallback(self) -> &'static str {
        match self {
            Role::Mono => "ui-monospace, monospace",
            _ => "system-ui",
        }
    }
}

impl FontStyle {
    fn as_str(self) -> &'static str {
        match self {
            FontStyle::Normal => "normal",
            FontStyle::Italic => "italic",
        }
    }
}

impl Weights {
    fn parse(value: Option<toml::Value>) -> Result<Weights> {
        let weight = |n: i64| u16::try_from(n).ok().filter(|w| (1..=1000).contains(w));
        let parsed = match value {
            None => Some(Weights::List(vec![400])),
            Some(toml::Value::Integer(n)) => weight(n).map(|w| Weights::List(vec![w])),
            Some(toml::Value::Array(items)) => items
                .iter()
                .map(|v| v.as_integer().and_then(weight))
                .collect::<Option<Vec<u16>>>()
                .filter(|ws| !ws.is_empty())
                .map(Weights::List),
            Some(toml::Value::String(s)) => match s.split_once("..") {
                Some((lo, hi)) => match (lo.trim().parse(), hi.trim().parse()) {
                    (Ok(lo), Ok(hi)) => weight(lo)
                        .zip(weight(hi))
                        .filter(|(lo, hi)| lo < hi)
                        .map(|(lo, hi)| Weights::Range(lo, hi)),
                    _ => None,
                },
                None => s
                    .trim()
                    .parse()
                    .ok()
                    .and_then(weight)
                    .map(|w| Weights::List(vec![w])),
            },
            Some(_) => None,
        };
        parsed.context("`weights` takes 400, [400, 700] or \"400..700\", each from 1 to 1000")
    }

    fn descriptor(&self) -> String {
        match self {
            Weights::Range(lo, hi) => format!("{lo} {hi}"),
            Weights::List(ws) if ws.len() == 1 => ws[0].to_string(),
            Weights::List(ws) => {
                format!("{} {}", ws.iter().min().unwrap(), ws.iter().max().unwrap())
            }
        }
    }

    fn spec(&self) -> String {
        match self {
            Weights::Range(lo, hi) => format!("{lo}..{hi}"),
            Weights::List(ws) => ws.iter().map(u16::to_string).collect::<Vec<_>>().join(","),
        }
    }
}

impl FontSource {
    fn parse(src: &str) -> Result<FontSource> {
        let Some((scheme, rest)) = src.split_once(':') else {
            bail!("source {src:?} names no scheme: use file:, google: or fontsource:");
        };
        if rest.trim().is_empty() {
            bail!("source {src:?} names no font after {scheme}:");
        }
        match scheme {
            "file" => Ok(FontSource::File(rest.to_string())),
            "google" => Ok(FontSource::Google(rest.trim().to_string())),
            "fontsource" => match rest.split_once('@') {
                Some((package, version)) if !package.is_empty() && !version.is_empty() => {
                    Ok(FontSource::Fontsource {
                        package: package.to_string(),
                        version: version.to_string(),
                    })
                }
                _ => bail!("source {src:?} needs a pinned version, as in fontsource:newsreader@5.1.0"),
            },
            other => bail!("source {src:?} has the unknown scheme {other:?}: use file:, google: or fontsource:"),
        }
    }

    fn spec(&self) -> String {
        match self {
            FontSource::File(p) => format!("file:{p}"),
            FontSource::Google(f) => format!("google:{f}"),
            FontSource::Fontsource { package, version } => {
                format!("fontsource:{package}@{version}")
            }
        }
    }
}

impl FontDecl {
    pub(crate) fn parse(key: &str, def: FontDef, home: &Path) -> Result<FontDecl> {
        let source = FontSource::parse(&def.source)?;
        let weights = Weights::parse(def.weights)?;
        let mut styles = Vec::new();
        for s in def.styles.unwrap_or_else(|| vec!["normal".into()]) {
            styles.push(match s.as_str() {
                "normal" => FontStyle::Normal,
                "italic" => FontStyle::Italic,
                other => bail!("style {other:?} is not \"normal\" or \"italic\""),
            });
        }
        styles.sort();
        styles.dedup();
        if styles.is_empty() {
            bail!("`styles` is empty");
        }
        if let FontSource::File(path) = &source {
            if styles.len() > 1 && !path.contains("{style}") {
                bail!(
                    "file:{path} serves {} styles, so the path needs a {{style}} placeholder",
                    styles.len()
                );
            }
        }
        let mut roles = def
            .roles
            .iter()
            .map(String::as_str)
            .map(Role::parse)
            .collect::<Result<Vec<Role>>>()?;
        roles.sort();
        roles.dedup();
        Ok(FontDecl {
            key: key.to_string(),
            family: def.family.unwrap_or_else(|| match &source {
                FontSource::Google(family) => family.clone(),
                _ => key.to_string(),
            }),
            source,
            weights,
            styles,
            roles,
            home: home.to_path_buf(),
        })
    }

    fn request(&self) -> Request {
        Request {
            source: self.source.spec(),
            weights: self.weights.spec(),
            styles: self.styles.iter().map(|s| s.as_str().to_string()).collect(),
        }
    }
}

pub(crate) trait Fetch {
    fn get(&self, url: &str) -> Result<Vec<u8>>;
}

pub(crate) struct Http;

const USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

impl Fetch for Http {
    fn get(&self, url: &str) -> Result<Vec<u8>> {
        let mut response = ureq::get(url)
            .header("User-Agent", USER_AGENT)
            .call()
            .with_context(|| format!("fetching {url}"))?;
        response
            .body_mut()
            .read_to_vec()
            .with_context(|| format!("reading {url}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Request {
    source: String,
    weights: String,
    styles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Pinned {
    url: String,
    name: String,
    blake3: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct LockedFace {
    style: String,
    weight: String,
    unicode_range: Option<String>,
    file: Pinned,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct LockedFont {
    #[serde(flatten)]
    request: Request,
    license: Option<Pinned>,
    faces: Vec<LockedFace>,
}

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Lock {
    #[serde(default)]
    font: BTreeMap<String, LockedFont>,
}

impl Lock {
    fn read(home: &Path) -> Result<Lock> {
        let path = home.join(LOCK_FILE);
        match std::fs::read_to_string(&path) {
            Ok(src) => toml::from_str(&src).with_context(|| format!("reading {}", path.display())),
            Err(_) => Ok(Lock::default()),
        }
    }

    fn write(&self, home: &Path) -> Result<()> {
        let path = home.join(LOCK_FILE);
        let text = toml::to_string(self)?;
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    }
}

#[derive(Debug, Clone)]
struct Face {
    family: String,
    style: String,
    weight: String,
    unicode_range: Option<String>,
    name: String,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct FontStore {
    faces: BTreeMap<(PathBuf, String), Vec<Face>>,
    licenses: BTreeMap<(PathBuf, String), (String, Vec<u8>)>,
}

#[derive(Debug, Default)]
pub(crate) struct ThemeFonts {
    pub(crate) css: String,
    pub(crate) files: Vec<(String, Vec<u8>)>,
}

impl FontStore {
    pub(crate) fn sync(
        decls: &[&FontDecl],
        site_root: &Path,
        cache: &Path,
        fetch: &dyn Fetch,
    ) -> Result<FontStore> {
        let mut by_home: BTreeMap<&Path, Vec<&FontDecl>> = BTreeMap::new();
        for d in decls {
            by_home.entry(d.home.as_path()).or_default().push(d);
        }
        let mut store = FontStore::default();
        for (home, decls) in by_home {
            let old = Lock::read(home)?;
            let mut lock = Lock::default();
            for d in decls {
                let id = (d.home.clone(), d.key.clone());
                let context = || format!("{}: font {:?}", home.join("theme.toml").display(), d.key);
                if let FontSource::File(path) = &d.source {
                    let faces = local_faces(d, path, site_root).with_context(context)?;
                    store.faces.insert(id, faces);
                    continue;
                }
                let entry = match old.font.get(&d.key) {
                    Some(e) if e.request == d.request() => e.clone(),
                    _ => locate(d, fetch).with_context(context)?,
                };
                let mut faces = Vec::new();
                for f in &entry.faces {
                    faces.push(Face {
                        family: d.family.clone(),
                        style: f.style.clone(),
                        weight: f.weight.clone(),
                        unicode_range: f.unicode_range.clone(),
                        name: f.file.name.clone(),
                        bytes: pinned_bytes(&f.file, cache, fetch).with_context(context)?,
                    });
                }
                store.faces.insert(id.clone(), faces);
                if let Some(l) = &entry.license {
                    let bytes = pinned_bytes(l, cache, fetch).with_context(context)?;
                    store.licenses.insert(id, (l.name.clone(), bytes));
                }
                lock.font.insert(d.key.clone(), entry);
            }
            if lock != old {
                lock.write(home)?;
            }
        }
        Ok(store)
    }

    pub(crate) fn theme_fonts<'a>(
        &self,
        decls: impl IntoIterator<Item = &'a FontDecl>,
        baseurl: &str,
    ) -> ThemeFonts {
        let mut out = ThemeFonts::default();
        for d in decls {
            let id = (d.home.clone(), d.key.clone());
            for face in self.faces.get(&id).into_iter().flatten() {
                let url = format!("{baseurl}{PUBLISH_DIR}/{}", face.name);
                out.css.push_str(&face_rule(face, &url));
                out.files.push((url, face.bytes.clone()));
            }
            if let Some((name, bytes)) = self.licenses.get(&id) {
                out.files
                    .push((format!("{baseurl}{PUBLISH_DIR}/{name}"), bytes.clone()));
            }
            out.css.push_str(&role_rule(d));
        }
        out
    }
}

pub(crate) fn check(decls: &[&FontDecl], site_root: &Path, cache: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let mut locks: BTreeMap<&Path, Result<Lock>> = BTreeMap::new();
    for d in decls {
        let at = format!("{}: font {:?}", d.home.join("theme.toml").display(), d.key);
        if let FontSource::File(path) = &d.source {
            for style in &d.styles {
                if let Err(e) = find_local(d, path, *style, site_root) {
                    problems.push(format!("{at}: {e}"));
                }
            }
            continue;
        }
        let lock = locks.entry(&d.home).or_insert_with(|| Lock::read(&d.home));
        let entry = match lock {
            Err(e) => {
                problems.push(format!("{at}: {e:#}"));
                continue;
            }
            Ok(lock) => lock.font.get(&d.key),
        };
        match entry {
            None => problems.push(format!("{at}: not in {LOCK_FILE}. Run `grackle build` to fetch and lock it")),
            Some(e) if e.request != d.request() => problems.push(format!(
                "{at}: {LOCK_FILE} pins {} {} {}, theme.toml asks for {} {} {}. Run `grackle build` to relock",
                e.request.source,
                e.request.weights,
                e.request.styles.join(","),
                d.source.spec(),
                d.weights.spec(),
                d.request().styles.join(",")
            )),
            Some(e) => {
                for pinned in e.faces.iter().map(|f| &f.file).chain(&e.license) {
                    if let Ok(bytes) = std::fs::read(cache.join(&pinned.blake3)) {
                        if hash(&bytes) != pinned.blake3 {
                            problems.push(format!("{at}: cached {} does not match its pinned hash", pinned.name));
                        }
                    }
                }
            }
        }
    }
    problems
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn pinned_bytes(p: &Pinned, cache: &Path, fetch: &dyn Fetch) -> Result<Vec<u8>> {
    let cached = cache.join(&p.blake3);
    if let Ok(bytes) = std::fs::read(&cached) {
        if hash(&bytes) == p.blake3 {
            return Ok(bytes);
        }
    }
    let bytes = fetch.get(&p.url)?;
    if hash(&bytes) != p.blake3 {
        bail!(
            "{} changed upstream and no longer matches {LOCK_FILE}. Delete its entry to relock",
            p.url
        );
    }
    std::fs::create_dir_all(cache)?;
    std::fs::write(&cached, &bytes)?;
    Ok(bytes)
}

fn find_local(d: &FontDecl, path: &str, style: FontStyle, site_root: &Path) -> Result<PathBuf> {
    let rel = path.replace("{style}", style.as_str());
    [d.home.join(&rel), site_root.join(&rel)]
        .into_iter()
        .find(|p| p.is_file())
        .with_context(|| {
            format!(
                "file:{rel} is in neither {} nor {}",
                d.home.display(),
                site_root.display()
            )
        })
}

fn local_faces(d: &FontDecl, path: &str, site_root: &Path) -> Result<Vec<Face>> {
    let mut faces = Vec::new();
    for style in &d.styles {
        let file = find_local(d, path, *style, site_root)?;
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        faces.push(Face {
            family: d.family.clone(),
            style: style.as_str().to_string(),
            weight: d.weights.descriptor(),
            unicode_range: None,
            name,
            bytes: std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?,
        });
    }
    Ok(faces)
}

fn locate(d: &FontDecl, fetch: &dyn Fetch) -> Result<LockedFont> {
    let (sheets, licenses) = match &d.source {
        FontSource::Google(family) => (
            vec![google_css_url(family, &d.weights, &d.styles)],
            google_licenses(family),
        ),
        FontSource::Fontsource { package, version } => {
            fontsource_urls(package, version, &d.weights, &d.styles)
        }
        FontSource::File(_) => unreachable!("file: sources are never locked"),
    };
    let mut faces = Vec::new();
    for sheet in sheets {
        let css = String::from_utf8(fetch.get(&sheet)?)
            .with_context(|| format!("{sheet} is not UTF-8"))?;
        let parsed = parse_faces(&css, &sheet);
        if parsed.is_empty() {
            bail!("{sheet} declares no woff2 @font-face");
        }
        for f in parsed {
            let bytes = fetch.get(&f.url)?;
            faces.push(LockedFace {
                style: f.style,
                weight: f.weight,
                unicode_range: f.unicode_range,
                file: Pinned {
                    name: publish_name(&d.key, &f.url),
                    url: f.url,
                    blake3: hash(&bytes),
                },
            });
        }
    }
    let license = licenses.into_iter().find_map(|url| {
        fetch.get(&url).ok().map(|bytes| Pinned {
            name: publish_name(&d.key, &url),
            url,
            blake3: hash(&bytes),
        })
    });
    Ok(LockedFont {
        request: d.request(),
        license,
        faces,
    })
}

fn publish_name(key: &str, url: &str) -> String {
    let base = url.rsplit('/').next().unwrap_or(url);
    if base.starts_with(key) {
        base.to_string()
    } else {
        format!("{key}-{base}")
    }
}

fn google_css_url(family: &str, weights: &Weights, styles: &[FontStyle]) -> String {
    let weight_specs: Vec<String> = match weights {
        Weights::Range(lo, hi) => vec![format!("{lo}..{hi}")],
        Weights::List(ws) => {
            let mut ws = ws.clone();
            ws.sort_unstable();
            ws.iter().map(u16::to_string).collect()
        }
    };
    let name = family.replace(' ', "+");
    let axes = if styles == [FontStyle::Normal] {
        format!("wght@{}", weight_specs.join(";"))
    } else {
        let tuples: Vec<String> = styles
            .iter()
            .flat_map(|s| {
                let ital = (*s == FontStyle::Italic) as u8;
                weight_specs.iter().map(move |w| format!("{ital},{w}"))
            })
            .collect();
        format!("ital,wght@{}", tuples.join(";"))
    };
    format!("https://fonts.googleapis.com/css2?family={name}:{axes}&display=swap")
}

fn google_licenses(family: &str) -> Vec<String> {
    let slug: String = family
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    [
        ("ofl", "OFL.txt"),
        ("apache", "LICENSE.txt"),
        ("ufl", "UFL.txt"),
    ]
    .iter()
    .map(|(dir, file)| {
        format!("https://raw.githubusercontent.com/google/fonts/main/{dir}/{slug}/{file}")
    })
    .collect()
}

fn fontsource_urls(
    package: &str,
    version: &str,
    weights: &Weights,
    styles: &[FontStyle],
) -> (Vec<String>, Vec<String>) {
    let suffix = |s: &FontStyle| match s {
        FontStyle::Normal => "",
        FontStyle::Italic => "-italic",
    };
    let (base, stems): (String, Vec<String>) = match weights {
        Weights::Range(..) => (
            format!("https://cdn.jsdelivr.net/npm/@fontsource-variable/{package}@{version}/"),
            styles
                .iter()
                .map(|s| format!("wght{}", suffix(s)))
                .collect(),
        ),
        Weights::List(ws) => (
            format!("https://cdn.jsdelivr.net/npm/@fontsource/{package}@{version}/"),
            ws.iter()
                .flat_map(|w| styles.iter().map(move |s| format!("{w}{}", suffix(s))))
                .collect(),
        ),
    };
    let sheets = stems.iter().map(|s| format!("{base}{s}.css")).collect();
    (sheets, vec![format!("{base}LICENSE")])
}

#[derive(Debug, PartialEq, Eq)]
struct SourceFace {
    style: String,
    weight: String,
    unicode_range: Option<String>,
    url: String,
}

fn parse_faces(css: &str, sheet_url: &str) -> Vec<SourceFace> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(at) = rest.find("@font-face") {
        let after = &rest[at..];
        let (Some(open), Some(close)) = (after.find('{'), after.find('}')) else {
            break;
        };
        let body = &after[open + 1..close];
        rest = &after[close + 1..];
        let mut descriptors: BTreeMap<&str, &str> = BTreeMap::new();
        for decl in body.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                descriptors.insert(k.trim(), v.trim());
            }
        }
        let Some(url) = descriptors.get("src").and_then(|s| woff2_url(s)) else {
            continue;
        };
        out.push(SourceFace {
            style: descriptors
                .get("font-style")
                .unwrap_or(&"normal")
                .to_string(),
            weight: descriptors.get("font-weight").unwrap_or(&"400").to_string(),
            unicode_range: descriptors.get("unicode-range").map(|s| s.to_string()),
            url: resolve_url(sheet_url, &url),
        });
    }
    out
}

fn woff2_url(src: &str) -> Option<String> {
    src.split("url(").skip(1).find_map(|candidate| {
        let (inner, after) = candidate.split_once(')')?;
        let url = inner.trim().trim_matches(['"', '\'']);
        (url.ends_with(".woff2") || after.contains("woff2")).then(|| url.to_string())
    })
}

fn resolve_url(sheet_url: &str, url: &str) -> String {
    if url.contains("://") {
        return url.to_string();
    }
    let dir = &sheet_url[..sheet_url.rfind('/').map_or(0, |i| i + 1)];
    format!("{dir}{}", url.trim_start_matches("./"))
}

fn face_rule(face: &Face, url: &str) -> String {
    let range = face
        .unicode_range
        .as_ref()
        .map(|r| format!("\n  unicode-range: {r};"))
        .unwrap_or_default();
    format!(
        "@font-face {{\n  font-family: \"{}\";\n  font-style: {};\n  font-weight: {};\n  font-display: swap;\n  src: url(\"{url}\") format(\"woff2\");{range}\n}}\n",
        face.family, face.style, face.weight
    )
}

fn role_rule(d: &FontDecl) -> String {
    if d.roles.is_empty() {
        return String::new();
    }
    let declarations: String = d
        .roles
        .iter()
        .map(|r| format!("  {}: \"{}\", {};\n", r.token(), d.family, r.fallback()))
        .collect();
    format!(":root[data-subtheme~=\"{}\"] {{\n{declarations}}}\n", d.key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Canned {
        answers: BTreeMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl Fetch for Canned {
        fn get(&self, url: &str) -> Result<Vec<u8>> {
            self.asked.borrow_mut().push(url.to_string());
            self.answers
                .get(url)
                .cloned()
                .with_context(|| format!("404 {url}"))
        }
    }

    fn decl(home: &Path, src: &str) -> FontDecl {
        let def: FontDef = toml::from_str(src).unwrap();
        FontDecl::parse("newsreader", def, home).unwrap()
    }

    fn scratch(who: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grackle-fonts-{who}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn declarations_refuse_what_no_provider_serves() {
        let err = |src: &str| {
            let def: FontDef = toml::from_str(src).unwrap();
            format!(
                "{:#}",
                FontDecl::parse("f", def, Path::new("t")).unwrap_err()
            )
        };
        assert!(err("source = \"ftp:x\"").contains("unknown scheme"));
        assert!(err("source = \"fontsource:newsreader\"").contains("pinned version"));
        assert!(err("source = \"google:X\"\nweights = \"700..400\"").contains("weights"));
        assert!(err("source = \"google:X\"\nstyles = [\"oblique\"]").contains("oblique"));
        assert!(err("source = \"google:X\"\nroles = [\"footer\"]").contains("footer"));
        assert!(
            err("source = \"file:x.woff2\"\nstyles = [\"normal\", \"italic\"]").contains("{style}")
        );

        let d = decl(Path::new("t"), "family = \"Newsreader\"\nsource = \"google:Newsreader\"\nweights = \"400..700\"\nstyles = [\"italic\", \"normal\"]");
        assert_eq!(d.weights, Weights::Range(400, 700));
        assert_eq!(d.styles, [FontStyle::Normal, FontStyle::Italic]);
        assert_eq!(
            google_css_url("PT Sans", &Weights::List(vec![700, 400]), &d.styles),
            "https://fonts.googleapis.com/css2?family=PT+Sans:ital,wght@0,400;0,700;1,400;1,700&display=swap"
        );
    }

    #[test]
    fn provider_css_keeps_woff2_subsets() {
        let css = "/* latin */\n@font-face {\n  font-family: 'Newsreader';\n  font-style: italic;\n  font-weight: 400 700;\n  src: url(./files/n-latin.woff2) format('woff2'), url(./files/n-latin.woff) format('woff');\n  unicode-range: U+0000-00FF, U+0131;\n}\n@font-face { src: url(x.ttf) format('truetype'); }";
        let faces = parse_faces(css, "https://cdn.example/pkg@1/wght-italic.css");
        assert_eq!(
            faces,
            [SourceFace {
                style: "italic".into(),
                weight: "400 700".into(),
                unicode_range: Some("U+0000-00FF, U+0131".into()),
                url: "https://cdn.example/pkg@1/files/n-latin.woff2".into(),
            }]
        );
    }

    #[test]
    fn a_locked_font_builds_offline_and_a_changed_file_is_refused() {
        let dir = scratch("lock");
        let (home, cache) = (dir.join("themes/t"), dir.join("_cache/fonts"));
        std::fs::create_dir_all(&home).unwrap();
        let d = decl(&home, "family = \"Newsreader\"\nsource = \"fontsource:newsreader@5.1.0\"\nweights = \"400..700\"");
        let sheet = "https://cdn.jsdelivr.net/npm/@fontsource-variable/newsreader@5.1.0/wght.css";
        let file = "https://cdn.jsdelivr.net/npm/@fontsource-variable/newsreader@5.1.0/files/newsreader-latin-wght-normal.woff2";
        let license = "https://cdn.jsdelivr.net/npm/@fontsource-variable/newsreader@5.1.0/LICENSE";
        let online = Canned {
            answers: BTreeMap::from([
                (sheet.into(), b"@font-face{font-style:normal;font-weight:200 800;src:url(./files/newsreader-latin-wght-normal.woff2) format('woff2-variations');unicode-range:U+0000-00FF}".to_vec()),
                (file.into(), b"woff2 bytes".to_vec()),
                (license.into(), b"OFL".to_vec()),
            ]),
            asked: RefCell::default(),
        };
        let store = FontStore::sync(&[&d], &dir, &cache, &online).unwrap();
        assert!(check(&[&d], &dir, &cache).is_empty());
        let fonts = store.theme_fonts([&d], "/base");
        assert!(
            fonts.css.contains("font-family: \"Newsreader\""),
            "{}",
            fonts.css
        );
        assert!(
            fonts
                .css
                .contains("url(\"/base/static/fonts/newsreader-latin-wght-normal.woff2\")"),
            "{}",
            fonts.css
        );
        assert!(
            fonts.css.contains("unicode-range: U+0000-00FF;"),
            "{}",
            fonts.css
        );
        assert!(fonts
            .files
            .iter()
            .any(|(u, b)| u == "/base/static/fonts/newsreader-LICENSE" && b == b"OFL"));

        let offline = Canned {
            answers: BTreeMap::new(),
            asked: RefCell::default(),
        };
        FontStore::sync(&[&d], &dir, &cache, &offline).expect("locked and cached");
        assert!(offline.asked.borrow().is_empty());

        std::fs::remove_dir_all(&cache).unwrap();
        let tampered = Canned {
            answers: BTreeMap::from([(file.into(), b"other bytes".to_vec())]),
            asked: RefCell::default(),
        };
        let err = format!(
            "{:#}",
            FontStore::sync(&[&d], &dir, &cache, &tampered)
                .err()
                .unwrap()
        );
        assert!(err.contains("changed upstream"), "{err}");

        let mut wider = d.clone();
        wider.styles.push(FontStyle::Italic);
        assert!(check(&[&wider], &dir, &cache)[0].contains("relock"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_local_font_resolves_per_style_from_the_theme_then_the_site() {
        let dir = scratch("local");
        let home = dir.join("themes/t");
        std::fs::create_dir_all(dir.join("assets/fonts")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(dir.join("assets/fonts/n-normal.woff2"), b"n").unwrap();
        let d = decl(&home, "family = \"Newsreader\"\nsource = \"file:assets/fonts/n-{style}.woff2\"\nweights = \"400..700\"\nstyles = [\"normal\", \"italic\"]\nroles = [\"ui\", \"body\"]");
        let problems = check(&[&d], &dir, &dir);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("n-italic.woff2"), "{problems:?}");

        std::fs::write(dir.join("assets/fonts/n-italic.woff2"), b"i").unwrap();
        let store = FontStore::sync(&[&d], &dir, &dir, &Http).unwrap();
        let fonts = store.theme_fonts([&d], "");
        assert!(
            fonts
                .css
                .contains("font-style: italic;\n  font-weight: 400 700;"),
            "{}",
            fonts.css
        );
        assert_eq!(fonts.files.len(), 2);
        assert!(
            fonts.css.contains(
                ":root[data-subtheme~=\"newsreader\"] {\n  --font-body: \"Newsreader\", system-ui;\n  --font-ui: \"Newsreader\", system-ui;\n}"
            ),
            "{}",
            fonts.css
        );
        assert!(!home.join(LOCK_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
