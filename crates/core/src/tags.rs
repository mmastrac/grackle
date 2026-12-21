use anyhow::{bail, Context, Result};
use grackle_assemble::render::Site;
use grackle_markup::scan;
use grackle_model::SiteDb;
use grackle_model::{Ask, Rendition};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Ctx<'a> {
    pub db: &'a SiteDb,
    pub baseurl: &'a str,
    pub source: String,
    pub includes: Option<PathBuf>,
    pub site: Option<&'a Site<'a>>,
    pub thumbs: Option<&'a grackle_media::thumbs::Renditions>,
    pub theme: Option<&'a grackle_assemble::theme::Theme>,
    pub widgets: Option<&'a std::collections::BTreeMap<String, grackle_source::config::WidgetDef>>,
    pub cfg: Option<&'a grackle_source::config::Config>,
    pub row: Option<&'a grackle_model::Row>,
    pub links: Option<&'a grackle_graph::links::LinkSpace>,
    pub open_includes: Vec<PathBuf>,
    pub embed: Option<(&'a str, &'a str)>,
}

impl<'a> Ctx<'a> {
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

use grackle_model::ImageTag;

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

pub(crate) fn image_asks(body: &str) -> Vec<Ask> {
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
    let dims = match thumb.and_then(|t| t.dims) {
        Some((w, h)) => format!(" width='{w}' height='{h}'"),
        None => String::new(),
    };
    Ok(format!(
        "<a class='image {mode}' href='{full}'><img src='{img_src}' alt=''{dims}></a>"
    ))
}

fn view(name: &str, cx: &Ctx) -> Result<String> {
    let html = view_inner(name, cx)?;
    Ok(format!("<!--grackle:view-->{html}<!--/grackle:view-->"))
}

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
    let none = grackle_media::thumbs::Renditions::new();
    let thumbs = cx.thumbs.unwrap_or(&none);
    let Some(cfg) = cx.cfg else {
        bail!(
            "{}: {{% view {name} %}} needs a config context for member fill",
            cx.source
        );
    };
    let resolve_asset = |src: &str| -> String {
        grackle_media::thumbs::default_of(thumbs, src)
            .map(|t| t.url.clone())
            .unwrap_or_else(|| grackle_assemble::assets::asset_url(cx.baseurl, src))
    };
    if layout == "tree" {
        let rows: Vec<&grackle_model::Row> =
            v.members.iter().filter_map(|k| cx.db.rows.get(k)).collect();
        let proto = cfg.views.get(name);
        return grackle_assemble::chain::tree_faces(
            grackle_assemble::chain::TreeSpec {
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
        items.push(grackle_assemble::parts::from_row(
            cfg,
            theme.schemas(),
            &resolve_asset,
            p,
            grackle_assemble::parts::Presentation::default(),
            grackle_assemble::parts::FillOpts {
                view: Some(name),
                thumbs: Some(thumbs),
                ..Default::default()
            },
        )?);
    }
    grackle_assemble::chain::member_faces(theme, layout, v.variant.as_deref(), &items)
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

fn chain_of(open: &[PathBuf], last: &Path) -> String {
    let mut parts: Vec<String> = open.iter().map(|p| p.display().to_string()).collect();
    parts.push(last.display().to_string());
    parts.join(" -> ")
}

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

pub fn expand(body: &str, cx: &Ctx) -> Result<String> {
    let mut used = std::collections::BTreeSet::new();
    expand_used(body, cx, &mut used)
}

pub(crate) fn desugar_math(body: &str, source: &str, has_math_widget: bool) -> Result<String> {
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

pub(crate) fn expand_used(
    body: &str,
    cx: &Ctx,
    used: &mut std::collections::BTreeSet<String>,
) -> Result<String> {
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
    let bind = grackle_assemble::parts::FieldBind {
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
mod tags_test;

#[cfg(test)]
mod widget_test;
