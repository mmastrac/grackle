//! Expands the Liquid-shaped `{% tag %}` and `{{ var }}` constructs in a body.
//! `crate::markup::scan` walks the text and this module holds the handlers:
//! `{% image %}`, `{% view %}`, `{% include %}`, `{{ site.baseurl }}` and the
//! `prepend: site.baseurl` filter form. Unknown constructs stay verbatim.

use crate::markup::scan;
use crate::model::SiteDb;
use crate::render::Site;
use anyhow::{bail, Context, Result};
use grackle_model::{Ask, Rendition};
use std::path::{Path, PathBuf};

/// Everything the tag handlers read. `Ctx::new` sets every optional field to
/// None, and each field's doc says what its tag does without it.
#[derive(Clone)]
pub struct Ctx<'a> {
    /// The rows and routeless views `{% view %}` reads.
    pub db: &'a SiteDb,
    /// What `{{ site.baseurl }}` expands to.
    pub baseurl: &'a str,
    /// The file the body came from. It only prefixes error messages.
    pub source: String,
    /// Directory `{% include %}` reads from. None makes the tag an error.
    pub includes: Option<PathBuf>,
    pub site: Option<&'a Site<'a>>,
    /// Renditions this build made, keyed by ask. None makes every
    /// `{% image %}` link the full-size file.
    pub thumbs: Option<&'a crate::thumbs::Renditions>,
    /// Theme whose fragments render `{% view %}` members. None makes the tag
    /// an error.
    pub theme: Option<&'a crate::theme::Theme>,
    /// Widgets by name. None leaves every widget tag verbatim.
    pub widgets: Option<&'a std::collections::BTreeMap<String, crate::config::WidgetDef>>,
    /// None makes `{% view %}` and bare widget arguments errors.
    pub cfg: Option<&'a crate::config::Config>,
    /// The row a bare widget argument evaluates against. None makes such an
    /// argument an error.
    pub row: Option<&'a crate::model::Row>,
    /// Gives `{% image %}` the content address of an unrouted source. None
    /// links `baseurl/src`.
    pub links: Option<&'a crate::links::LinkSpace>,
    /// Include files open on the stack, innermost last.
    pub open_includes: Vec<PathBuf>,
    /// (view name, html) for a landing page whose row places `{% view name %}`.
    /// The html stands in for the lookup. The caller passes a sentinel so the
    /// markdown parser sees only the sentinel, and swaps the real HTML in
    /// afterwards.
    pub embed: Option<(&'a str, &'a str)>,
}

impl<'a> Ctx<'a> {
    /// A context with the three required fields set and every optional field
    /// None.
    pub fn new(db: &'a SiteDb, baseurl: &'a str, source: impl Into<String>) -> Self {
        Ctx {
            db,
            baseurl,
            source: source.into(),
            includes: None,
            site: None,
            thumbs: None,
            theme: None,
            widgets: None,
            cfg: None,
            row: None,
            links: None,
            open_includes: Vec::new(),
            embed: None,
        }
    }
}

pub use grackle_model::ImageTag;

/// Parses `{% image [left|right|inline] SRC [width=N] %}`. The error carries
/// no file name because `image_asks` drops it and `image` adds its own.
fn image_tag(arg: &str) -> Result<ImageTag, String> {
    let mut parts = arg.split_whitespace();
    let first = parts.next().unwrap_or_default();
    let (mode, src) = match first {
        "left" => ("floatleft", parts.next().unwrap_or_default()),
        "right" => ("floatright", parts.next().unwrap_or_default()),
        "inline" => ("inline", parts.next().unwrap_or_default()),
        other => ("standard", other),
    };
    if src.is_empty() {
        return Err("{% image %} with no source".into());
    }
    let mut rendition = Rendition::THUMB;
    for tok in parts {
        // A bare token is an error. Reading it as no parameter would publish
        // the default rendition for a misspelt width.
        let Some((key, value)) = tok.split_once('=') else {
            return Err(format!(
                "{{% image %}}: {tok:?} is not a parameter — the form is `width=N`"
            ));
        };
        match key {
            "width" => {
                let w: u32 = value
                    .parse()
                    .map_err(|_| format!("{{% image %}}: width={value:?} is not a pixel count"))?;
                if w == 0 {
                    return Err("{% image %}: width=0 asks for nothing".into());
                }
                rendition = Rendition::width(w);
            }
            other => {
                return Err(format!(
                    "{{% image %}}: unknown parameter {other:?} — known: width"
                ))
            }
        }
    }
    Ok(ImageTag {
        mode,
        src: src.to_string(),
        rendition,
    })
}

/// Returns the ask of every `{% image %}` tag in `body`.
///
/// The thumbs pass calls this on raw bodies before any `Ctx` exists, so it
/// scans by hand. A malformed tag is dropped here and reported by `expand`
/// with the file name. Only the body is scanned: an `{% image %}` inside an
/// `_includes` file gets no rendition and links the full-size file.
pub fn image_asks(body: &str) -> Vec<Ask> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("{%") {
        let after = &rest[i + 2..];
        let Some(end) = after.find("%}") else { break };
        let inner = after[..end].trim();
        if let Some(arg) = inner
            .strip_prefix("image")
            .filter(|a| a.starts_with(char::is_whitespace))
        {
            if let Ok(t) = image_tag(arg.trim()) {
                out.push(t.ask());
            }
        }
        rest = &after[end + 2..];
    }
    out
}

/// Renders one `{% image %}`. The `<a>` links the full-size file and the
/// `<img>` shows the rendition made for this exact ask, when this build made
/// one.
fn image(arg: &str, cx: &Ctx) -> Result<String> {
    let t = image_tag(arg).map_err(|e| anyhow::anyhow!("{}: {e}", cx.source))?;
    let (mode, src) = (t.mode, t.src.as_str());
    let thumb = cx.thumbs.and_then(|m| m.get(&t.ask()));
    let full = match cx.links.and_then(|s| s.strong_of_source(src)) {
        Some(strong) => strong.to_string(),
        None => format!("{}/{}", cx.baseurl, src),
    };
    let img_src = match thumb {
        Some(t) => t.url.clone(),
        None => full.clone(),
    };
    // Width and height let the browser reserve the box before the bytes land.
    let dims = match thumb.and_then(|t| t.dims) {
        Some((w, h)) => format!(" width='{w}' height='{h}'"),
        None => String::new(),
    };
    Ok(format!(
        "<a class='image {mode}' href='{full}'><img src='{img_src}' alt=''{dims}></a>"
    ))
}

/// Renders `{% view NAME %}` wrapped in `<!--grackle:view-->` markers. The
/// postpass blanks the wrapped region when it counts citations, so only
/// authored links count, and strips the markers from the finished output.
fn view(name: &str, cx: &Ctx) -> Result<String> {
    let html = view_inner(name, cx)?;
    Ok(format!("<!--grackle:view-->{html}<!--/grackle:view-->"))
}

/// The theme must ship a `row--{layout}` face (or `row--{variant}` when the
/// view declares a variant) for every layout except `tree`.
fn view_inner(name: &str, cx: &Ctx) -> Result<String> {
    let mut name = name.trim();
    let mut layout_override: Option<&str> = None;
    if let Some((n, lay)) = name.split_once('|') {
        name = n.trim();
        layout_override = Some(lay.trim());
    }
    if let Some((owner, html)) = cx.embed {
        if owner == name {
            return Ok(html.to_string());
        }
    }
    let Some(v) = cx.db.views.get(name) else {
        bail!(
            "{}: {{% view {name} %}} matches no routeless view. \
             A view with a route is materialized, not embedded.",
            cx.source
        );
    };
    let theme = cx.theme.ok_or_else(|| {
        anyhow::anyhow!("{}: {{% view {name} %}} needs a theme context", cx.source)
    })?;
    let layout = layout_override.or(v.layout.as_deref()).ok_or_else(|| {
        anyhow::anyhow!(
            "{}: view {name} is query-only (no layout), so it cannot be embedded",
            cx.source
        )
    })?;
    let none = crate::thumbs::Renditions::new();
    let thumbs = cx.thumbs.unwrap_or(&none);
    let Some(cfg) = cx.cfg else {
        bail!(
            "{}: {{% view {name} %}} needs a config context for member fill",
            cx.source
        );
    };
    let resolve_asset = |src: &str| -> String {
        crate::thumbs::default_of(thumbs, src)
            .map(|t| t.url.clone())
            .unwrap_or_else(|| crate::build::asset_url(cx.baseurl, src))
    };
    if layout == "tree" {
        let rows: Vec<&crate::model::Row> =
            v.members.iter().filter_map(|k| cx.db.rows.get(k)).collect();
        let proto = cfg.views.get(name);
        // The empty page URL marks no entry `aria-current`, and the empty
        // outline keeps headings out of the embed.
        return crate::assemble::chain::tree_faces(
            crate::assemble::chain::TreeSpec {
                view: name,
                first_child: proto.and_then(|p| p.first_child.as_deref()),
                next_sibling: proto.and_then(|p| p.next_sibling.as_deref()),
                depth: proto.and_then(|p| p.depth),
            },
            theme,
            &rows,
            "",
            &|_| Vec::new(),
        )
        .with_context(|| format!("{}: view {name}", cx.source));
    }
    let mut items = Vec::new();
    for k in &v.members {
        let Some(p) = cx.db.rows.get(k) else {
            continue;
        };
        items.push(crate::parts::from_row(
            cfg,
            theme.schemas(),
            &resolve_asset,
            p,
            crate::parts::Presentation::default(),
            crate::parts::FillOpts {
                view: Some(name),
                thumbs: Some(thumbs),
                ..Default::default()
            },
        )?);
    }
    crate::assemble::chain::member_faces(theme, layout, v.variant.as_deref(), &items)
        .with_context(|| format!("{}: view {name}", cx.source))
}

fn include(arg: &str, cx: &Ctx, used: &mut std::collections::BTreeSet<String>) -> Result<String> {
    let arg = arg.trim();
    if arg.contains('=') {
        bail!(
            "{}: {{% include {arg} %}} passes parameters, which are deliberately \
             unsupported — parameterless includes only",
            cx.source
        );
    }
    let Some(dir) = &cx.includes else {
        bail!(
            "{}: {{% include {arg} %}} but no includes directory is configured",
            cx.source
        );
    };
    let path = dir.join(arg);
    if cx.open_includes.contains(&path) {
        bail!(
            "{}: {{% include {arg} %}} is a cycle: {}",
            cx.source,
            chain_of(&cx.open_includes, &path)
        );
    }
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("{}: {{% include {arg} %}} -> {}", cx.source, path.display()))?;
    let mut inner = Ctx {
        source: path.display().to_string(),
        ..cx.clone()
    };
    inner.open_includes.push(path);
    expand_used(&text, &inner, used)
}

/// Open includes plus `last`, arrow separated.
fn chain_of(open: &[PathBuf], last: &Path) -> String {
    let mut parts: Vec<String> = open.iter().map(|p| p.display().to_string()).collect();
    parts.push(last.display().to_string());
    parts.join(" -> ")
}

/// Liquid's `{{ '/blog' | prepend: site.baseurl }}` form, matched as one
/// fixed shape.
fn prepend_baseurl(inner: &str, cx: &Ctx) -> Option<String> {
    let (lit, rest) = inner.split_once('|')?;
    let lit = lit.trim();
    let lit = lit.strip_prefix('\'')?.strip_suffix('\'')?;
    let rest = rest.trim();
    if rest != "prepend: site.baseurl" {
        return None;
    }
    Some(format!("{}{lit}", cx.baseurl))
}

/// Expands `body` and discards the set of widgets used. See `expand_used`.
pub fn expand(body: &str, cx: &Ctx) -> Result<String> {
    let mut used = std::collections::BTreeSet::new();
    expand_used(body, cx, &mut used)
}

/// Rewrites each `$$...$$` pair to `{% math %}...{% endmath %}` so the `math`
/// widget renders it. Lines inside a fenced code block (three backticks or
/// three tildes at line start) pass through. Errors when a pair was rewritten
/// and `has_math_widget` is false.
///
/// Only line-start fences count, so a pair inside an inline code span is still
/// rewritten. Both `$$` of a pair must sit on one line.
pub fn desugar_math(body: &str, source: &str, has_math_widget: bool) -> Result<String> {
    if !body.contains("$$") {
        return Ok(body.to_string());
    }
    let mut out = String::with_capacity(body.len() + 64);
    let mut fence: Option<char> = None;
    let mut replaced = false;
    for line in body.split_inclusive('\n') {
        let t = line.trim_start();
        let opener = t
            .starts_with("```")
            .then_some('`')
            .or_else(|| t.starts_with("~~~").then_some('~'));
        match (fence, opener) {
            (Some(c), Some(o)) if c == o => {
                fence = None;
                out.push_str(line);
            }
            (Some(_), _) => out.push_str(line),
            (None, Some(o)) => {
                fence = Some(o);
                out.push_str(line);
            }
            (None, None) => replace_math(line, &mut out, &mut replaced),
        }
    }
    if replaced && !has_math_widget {
        bail!("{source}: `$$` math needs a `math` widget: declare one under [widgets]");
    }
    Ok(out)
}

fn replace_math(text: &str, out: &mut String, replaced: &mut bool) {
    let mut rest = text;
    while let Some(open) = rest.find("$$") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("$$") else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str("{% math %}");
        out.push_str(&after[..close]);
        out.push_str("{% endmath %}");
        *replaced = true;
        rest = &after[close + 2..];
    }
    out.push_str(rest);
}

/// Expands `body`, adding the name of every widget that fired to `used`. The
/// body passes turn that set into the page's head fragments.
pub fn expand_used(
    body: &str,
    cx: &Ctx,
    used: &mut std::collections::BTreeSet<String>,
) -> Result<String> {
    // The scan holds `used`, so an include's widgets land here.
    let nested = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let out = scan::expand(
        body,
        &cx.source,
        cx.widgets,
        used,
        |name, arg| match name {
            "image" => Ok(Some(image(arg, cx)?)),
            "view" => Ok(Some(view(arg, cx)?)),
            "include" => Ok(Some(include(arg, cx, &mut nested.borrow_mut())?)),
            _ => Ok(None),
        },
        |inner| {
            if inner == "site.baseurl" {
                Some(cx.baseurl.to_string())
            } else {
                prepend_baseurl(inner, cx)
            }
        },
        |expr| eval_arg(cx, expr),
    )?;
    used.extend(nested.into_inner());
    Ok(out)
}

/// A bare widget argument is a filter-language expression over the row.
/// `content` binds empty, so an expression reading it sees no blocks. Any
/// other value type becomes the empty string.
fn eval_arg(cx: &Ctx, expr: &str) -> Result<String> {
    use grackle_db::Value;
    let (Some(cfg), Some(row)) = (cx.cfg, cx.row) else {
        bail!(
            "{}: widget argument `{expr}` is an expression, which needs a row",
            cx.source
        );
    };
    let parsed = grackle_db::FieldExpr::parse(expr, &cfg.row_expr_schema(), grackle_db::Type::Str)
        .map_err(|e| anyhow::anyhow!("{}: widget argument `{expr}`: {e}", cx.source))?;
    let bind = crate::passes::preview::FieldBind {
        row,
        content: grackle_db::Content::new(Vec::new()),
    };
    Ok(match parsed.eval(&bind) {
        Value::Str(s) => s,
        Value::Int(i) => i.to_string(),
        Value::Double(d) => d.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn ctx(db: &SiteDb) -> Ctx<'_> {
        Ctx::new(db, "", "test.md")
    }

    #[test]
    fn passes_through_plain_text() {
        let db = SiteDb::default();
        assert_eq!(expand("hello world", &ctx(&db)).unwrap(), "hello world");
    }

    #[test]
    fn expands_baseurl() {
        let db = SiteDb::default();
        let c = Ctx::new(&db, "/pre", "t");
        assert_eq!(
            expand("a {{ site.baseurl }}/x b", &c).unwrap(),
            "a /pre/x b"
        );
    }

    #[test]
    fn image_modes_map_to_classes() {
        let db = SiteDb::default();
        let c = ctx(&db);
        assert!(expand("{% image right a/b.png %}", &c)
            .unwrap()
            .contains("class='image floatright'"));
        assert!(expand("{% image left a/b.png %}", &c)
            .unwrap()
            .contains("class='image floatleft'"));
        assert!(expand("{% image a/b.png %}", &c)
            .unwrap()
            .contains("class='image standard'"));
        assert!(expand("{% image a/b.png %}", &c)
            .unwrap()
            .contains("src='/a/b.png'"));
    }

    #[test]
    fn image_uses_thumbnail_url_when_present() {
        let db = SiteDb::default();
        let mut map = HashMap::new();
        map.insert(
            Ask::thumb("a/b.png"),
            thumb("/static/deadbeef.jpg", Some((640, 480))),
        );
        let c = Ctx {
            thumbs: Some(&map),
            ..Ctx::new(&db, "", "t")
        };
        let out = expand("{% image right a/b.png %}", &c).unwrap();
        assert!(out.contains("<img src='/static/deadbeef.jpg'"), "{out}");
        assert!(out.contains("href='/a/b.png'"), "{out}");
        assert!(out.contains("width='640' height='480'"), "{out}");
    }

    fn thumb(url: &str, dims: Option<(u32, u32)>) -> crate::thumbs::Thumb {
        crate::thumbs::Thumb {
            cache_path: std::path::PathBuf::new(),
            address: url.to_string(),
            url: url.to_string(),
            dims,
            rendition: Rendition::THUMB,
        }
    }

    #[test]
    fn image_omits_dimensions_when_the_thumb_pass_could_not_measure() {
        let db = SiteDb::default();
        let mut map = HashMap::new();
        map.insert(Ask::thumb("a/b.png"), thumb("/static/deadbeef.jpg", None));
        let c = Ctx {
            thumbs: Some(&map),
            ..Ctx::new(&db, "", "t")
        };
        let out = expand("{% image a/b.png %}", &c).unwrap();
        assert!(!out.contains("width="), "{out}");
        assert!(!out.contains("height="), "{out}");
    }

    #[test]
    fn image_asks_finds_every_tag_and_strips_mode() {
        let body = "x {% image a.png %} y {% image left dir/b.jpg %} z {% image inline c.gif %}";
        assert_eq!(
            image_asks(body),
            vec![
                Ask::thumb("a.png"),
                Ask::thumb("dir/b.jpg"),
                Ask::thumb("c.gif"),
            ]
        );
    }

    #[test]
    fn an_image_tag_carries_its_ask() {
        assert_eq!(
            image_asks("{% image right cover.png width=256 %}"),
            vec![Ask::new("cover.png", Rendition::width(256))]
        );
        assert_eq!(
            image_asks("{% image a.png width=256 %} {% image a.png width=512 %}").len(),
            2
        );

        let db = SiteDb::default();
        let mut map = HashMap::new();
        map.insert(
            Ask::new("a.png", Rendition::width(256)),
            thumb("/static/small.jpg", None),
        );
        map.insert(Ask::thumb("a.png"), thumb("/static/big.jpg", None));
        let c = Ctx {
            thumbs: Some(&map),
            ..Ctx::new(&db, "", "t")
        };
        assert!(expand("{% image a.png width=256 %}", &c)
            .unwrap()
            .contains("src='/static/small.jpg'"));
        assert!(expand("{% image a.png %}", &c)
            .unwrap()
            .contains("src='/static/big.jpg'"));
    }

    #[test]
    fn an_unparseable_ask_is_an_error_naming_the_file() {
        let db = SiteDb::default();
        let c = ctx(&db);
        for (tag, want) in [
            ("{% image a.png 256 %}", "not a parameter"),
            ("{% image a.png height=90 %}", "unknown parameter"),
            ("{% image a.png width=wide %}", "not a pixel count"),
            ("{% image a.png width=0 %}", "asks for nothing"),
        ] {
            let e = expand(tag, &c).unwrap_err().to_string();
            assert!(e.contains(want), "{tag}: {e}");
            assert!(e.contains("test.md"), "{tag}: {e}");
        }
    }

    #[test]
    fn unknown_tags_survive_rather_than_vanish() {
        let db = SiteDb::default();
        let s = expand("x {% highlight ruby %} y", &ctx(&db)).unwrap();
        assert!(s.contains("{% highlight ruby %}"), "{s}");
    }

    #[test]
    fn prepend_baseurl_form_expands() {
        let db = SiteDb::default();
        let c = Ctx::new(&db, "/pre", "t");
        assert_eq!(
            expand(
                "<a href=\"{{ '/blog' | prepend: site.baseurl }}\">x</a>",
                &c
            )
            .unwrap(),
            "<a href=\"/pre/blog\">x</a>"
        );
    }

    #[test]
    fn other_filter_pipelines_are_left_alone() {
        let db = SiteDb::default();
        let s = expand("{{ page.title | escape }}", &ctx(&db)).unwrap();
        assert!(s.contains("{{ page.title | escape }}"), "{s}");
    }

    #[test]
    fn view_must_name_a_routeless_view() {
        let db = SiteDb::default();
        let e = expand("{% view nope %}", &ctx(&db))
            .unwrap_err()
            .to_string();
        assert!(e.contains("matches no routeless view"), "{e}");
        assert!(e.contains("test.md"), "{e}");
    }

    #[test]
    fn parameterised_include_is_a_hard_error() {
        let db = SiteDb::default();
        let c = ctx(&db);
        let e = expand("{% include article.html margin_html=x %}", &c)
            .unwrap_err()
            .to_string();
        assert!(e.contains("deliberately"), "{e}");
    }

    #[test]
    fn include_without_a_configured_dir_is_an_error() {
        let db = SiteDb::default();
        let e = expand("{% include social.html %}", &ctx(&db))
            .unwrap_err()
            .to_string();
        assert!(e.contains("no includes directory"), "{e}");
    }

    /// `who` keeps each test's directory apart under parallel threads.
    fn includes(who: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grackle-includes-{who}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in files {
            std::fs::write(dir.join(name), body).unwrap();
        }
        dir
    }

    /// A file including itself recursed until the stack overflowed.
    #[test]
    fn a_self_include_is_refused() {
        let dir = includes("self", &[("a.html", "{% include a.html %}")]);
        let db = SiteDb::default();
        let c = Ctx {
            includes: Some(dir),
            ..Ctx::new(&db, "", "t")
        };
        let e = expand("{% include a.html %}", &c).unwrap_err().to_string();
        assert!(e.contains("is a cycle"), "{e}");
        assert!(e.contains("a.html -> "), "{e}");
    }

    /// Two files including each other recursed the same way.
    #[test]
    fn a_mutual_include_is_refused() {
        let dir = includes(
            "mutual",
            &[
                ("a.html", "{% include b.html %}"),
                ("b.html", "{% include a.html %}"),
            ],
        );
        let db = SiteDb::default();
        let c = Ctx {
            includes: Some(dir),
            ..Ctx::new(&db, "", "t")
        };
        let e = expand("{% include a.html %}", &c).unwrap_err().to_string();
        assert!(e.contains("is a cycle"), "{e}");
        assert!(e.contains("a.html -> ") && e.contains("b.html -> "), "{e}");
    }

    /// An include's widgets were dropped, so their heads never reached the page.
    #[test]
    fn an_includes_widgets_count_as_used() {
        let dir = includes("widget", &[("w.html", "{% note %}hi{% endnote %}")]);
        let db = SiteDb::default();
        let mut w = std::collections::BTreeMap::new();
        w.insert(
            "note".to_string(),
            crate::config::WidgetDef {
                template: "<n>{body}</n>".to_string(),
                head: Some("<link rel=\"note\">".to_string()),
            },
        );
        let c = Ctx {
            includes: Some(dir),
            widgets: Some(&w),
            ..Ctx::new(&db, "", "t")
        };
        let mut used = std::collections::BTreeSet::new();
        let out = expand_used("{% include w.html %}", &c, &mut used).unwrap();
        assert!(out.contains("<n>hi</n>"), "{out}");
        assert!(used.contains("note"), "{used:?}");
    }
}

#[cfg(test)]
mod widget_tests {
    use super::*;
    use std::collections::BTreeMap;

    fn widgets() -> BTreeMap<String, crate::config::WidgetDef> {
        let mut w = BTreeMap::new();
        w.insert(
            "callout".to_string(),
            crate::config::WidgetDef {
                template: "<callout>\n<div>\n\n{body}\n\n</div>\n</callout>\n".to_string(),
                head: None,
            },
        );
        w
    }

    #[test]
    fn dollar_math_desugars_to_the_math_widget() {
        let out = desugar_math("see $$a+b$$ now", "t", true).unwrap();
        assert_eq!(out, "see {% math %}a+b{% endmath %} now");
    }

    #[test]
    fn math_inside_a_code_fence_is_left_alone() {
        let src = "before\n```\n$$x$$\n```\nafter $$y$$";
        let out = desugar_math(src, "t", true).unwrap();
        assert!(out.contains("```\n$$x$$\n```"), "{out}");
        assert!(out.contains("after {% math %}y{% endmath %}"), "{out}");
    }

    #[test]
    fn math_without_a_math_widget_is_an_error() {
        let e = desugar_math("a $$b$$ c", "post.md", false)
            .unwrap_err()
            .to_string();
        assert!(e.contains("post.md") && e.contains("widget"), "{e}");
    }

    #[test]
    fn an_unpaired_dollar_dollar_is_left_verbatim() {
        assert_eq!(desugar_math("a $$ b", "t", true).unwrap(), "a $$ b");
    }

    #[test]
    fn widget_splices_body_into_wrapper() {
        let db = SiteDb::default();
        let w = widgets();
        let cx = Ctx {
            widgets: Some(&w),
            ..Ctx::new(&db, "", "t")
        };
        let out = expand("a\n\n{% callout %}\n**bold**\n{% endcallout %}\n\nb", &cx).unwrap();
        assert_eq!(
            out,
            "a\n\n<callout>\n<div>\n\n**bold**\n\n</div>\n</callout>\n\n\nb"
        );
    }

    #[test]
    fn widget_body_is_expanded_recursively() {
        let db = SiteDb::default();
        let w = widgets();
        let cx = Ctx {
            widgets: Some(&w),
            ..Ctx::new(&db, "/b", "t")
        };
        let out = expand(
            "{% callout %}\nsee {{ site.baseurl }}/x\n{% endcallout %}",
            &cx,
        )
        .unwrap();
        assert!(out.contains("see /b/x"), "{out}");
    }

    #[test]
    fn unterminated_widget_is_an_error_naming_the_source() {
        let db = SiteDb::default();
        let w = widgets();
        let cx = Ctx {
            widgets: Some(&w),
            ..Ctx::new(&db, "", "post.md")
        };
        let e = expand("{% callout %}\nnever closed", &cx)
            .unwrap_err()
            .to_string();
        assert!(e.contains("post.md"), "{e}");
        assert!(e.contains("endcallout"), "{e}");
    }

    #[test]
    fn unregistered_paired_tag_stays_verbatim() {
        let db = SiteDb::default();
        let cx = Ctx::new(&db, "", "t");
        let src = "{% callout %}\nx\n{% endcallout %}";
        assert_eq!(expand(src, &cx).unwrap(), src);
    }
}
