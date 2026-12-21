use super::*;

pub(crate) struct CompiledRule<'a> {
    pub(crate) matcher: GlobMatcher,
    route: &'a [String],
    front_matter: Option<bool>,
    pub(crate) fields: &'a BTreeMap<String, toml::Value>,
    partial: bool,
    publish: Option<bool>,
    on_demand: bool,
    embed: bool,
    pattern: &'a str,
    formats: Vec<filename::FilePattern>,
    defaults: &'a BTreeMap<String, toml::Value>,
    pub(crate) inherited: bool,
    governed: Cell<bool>,
}

pub(crate) fn compile_rules<'a>(
    c: &'a Collection,
    axes: &filename::AxisValues<'_>,
    profile: Option<&str>,
) -> Result<Vec<CompiledRule<'a>>> {
    c.rules
        .iter()
        .filter(|r| r.active(profile))
        .map(|r| {
            Ok(CompiledRule {
                matcher: GlobBuilder::new(&r.pattern)
                    .case_insensitive(true)
                    .build()
                    .with_context(|| format!("bad rule glob {:?}", r.pattern))?
                    .compile_matcher(),
                route: &r.route,
                front_matter: r.front_matter,
                fields: &r.fields,
                partial: r.partial,
                publish: r.publish,
                on_demand: r.on_demand.unwrap_or(false),
                embed: r.embed.unwrap_or(false),
                pattern: r.pattern.as_str(),
                formats: compile_formats(&r.file, axes)?,
                defaults: &r.defaults,
                inherited: r.inherited,
                governed: Cell::new(false),
            })
        })
        .collect()
}

pub(crate) fn compile_formats(
    formats: &[String],
    axes: &filename::AxisValues<'_>,
) -> Result<Vec<filename::FilePattern>> {
    formats
        .iter()
        .map(|f| filename::FilePattern::compile(f, axes))
        .collect()
}

pub(crate) fn dead_rules(collection: &str, rules: &[CompiledRule], found: usize) -> Vec<String> {
    if found == 0 {
        return Vec::new();
    }
    rules
        .iter()
        .filter(|r| !r.inherited && !r.governed.get())
        .map(|r| {
            format!(
                "collection {collection}: the rule `match = {:?}` governs no rows \
                 — nothing in the site matches it. Fix the glob or delete the rule.",
                r.pattern
            )
        })
        .collect()
}

pub(crate) fn empty_source(scope: &Scope) -> Option<String> {
    let source = scope.owned()?;
    if scope.offered.get() == 0 || scope.found.get() > 0 {
        return None;
    }
    let globs = scope
        .rules
        .iter()
        .map(|r| format!("`{}`", r.pattern))
        .collect::<Vec<_>>()
        .join(", ");
    let n = scope.offered.get();
    Some(format!(
        "collection {}: `source = {:?}` offered {n} file{} and no rule of this \
         scope claimed one — the collection is empty, and because a scope owns \
         its source those files are not content and ship nowhere. \
         The globs asked: {globs}. Fix a glob, or move the files out of {}.",
        scope.name,
        source,
        match n {
            1 => "",
            _ => "s",
        },
        source.display()
    ))
}

pub(crate) fn implied_title(slug: &str) -> String {
    slug.replace('-', " ")
}

pub(crate) fn degenerate_warning(rel: &Path, shell: &str, title: &str) -> String {
    format!(
        "{}: no front-matter block, but a rule sends it through the \
         `{shell}` shell — so it renders as a degenerate row whose \
         title is implied from its slug: {title:?}. Add a `---` block to give \
         it identity, or route it `shell = \"raw\"` to ship it as bytes.",
        rel.display()
    )
}

pub(crate) struct Routing<'a> {
    pub(crate) claimed: Option<&'a str>,
    pub(crate) published: bool,
    pub(crate) templates: &'a [String],
    pub(crate) pattern: &'a str,
    pub(crate) formats: &'a [filename::FilePattern],
    pub(crate) embed: bool,
    pub(crate) on_demand: bool,
    on_demand_cover: Vec<&'a str>,
    pub(crate) defaults: BTreeMap<&'a str, &'a toml::Value>,
}

pub(crate) fn apply_rules<'a>(
    rules: &'a [CompiledRule<'a>],
    collection_formats: &'a [filename::FilePattern],
    rel: &Path,
    has_front_matter: bool,
    facts: &BTreeMap<String, toml::Value>,
) -> Routing<'a> {
    let mut claimed: Option<&str> = None;
    let mut published = true;
    let mut templates: &[String] = &[];
    let mut pattern: &str = "";
    let mut formats: Option<&[filename::FilePattern]> = None;
    let mut embed = false;
    let mut on_demand = false;
    let mut on_demand_cover: Vec<&str> = Vec::new();
    let mut defaults: BTreeMap<&str, &toml::Value> = BTreeMap::new();
    let path_key = path_key(rel);
    for rule in rules {
        if let Some(want) = rule.front_matter {
            if want != has_front_matter {
                continue;
            }
        }
        if !rule.fields.iter().all(|(k, v)| facts.get(k) == Some(v)) {
            continue;
        }
        let rule_formats = if rule.formats.is_empty() {
            collection_formats
        } else {
            rule.formats.as_slice()
        };
        let match_rel = match filename::extract(rule_formats, &path_key) {
            Some(m) => with_logical(rel, &m.logical_stem),
            None => rel.to_path_buf(),
        };
        if !rule.matcher.is_match(&match_rel) {
            continue;
        }
        rule.governed.set(true);
        if rule.on_demand && !rule.route.is_empty() {
            on_demand_cover.push(rule.pattern);
        }
        if claimed.is_none() && !rule.partial {
            claimed = Some(rule.pattern);
            pattern = rule.pattern;
            if !rule.route.is_empty() {
                templates = rule.route;
                on_demand = rule.on_demand;
            } else if rule.embed {
                embed = true;
            } else if rule.publish == Some(false) {
                published = false;
            }
        }
        if formats.is_none() && !rule.formats.is_empty() {
            formats = Some(&rule.formats);
        }
        for (k, v) in rule.defaults {
            defaults.entry(k.as_str()).or_insert(v);
        }
    }
    Routing {
        claimed,
        published,
        templates,
        pattern,
        formats: formats.unwrap_or(collection_formats),
        embed,
        on_demand,
        on_demand_cover,
        defaults,
    }
}

pub(crate) fn embed_address(
    cfg: &Config,
    subset: &Option<GlobSet>,
    f: &store::TreeFile,
    pattern: &str,
) -> Result<String> {
    let fix = "Route it with a rule (e.g. `route = \"/{path}\"`), or let the \
               embed policy address it";
    if !cfg.embeds.enabled {
        bail!(
            "{}: the rule `match = {pattern:?}` declares `embed = true`, so no \
             rule routes this asset — and `[embeds] enabled = false` turns off \
             the policy that would have given it a `/static/` address. It can \
             be reached by nothing. {fix} by re-enabling `[embeds]`.",
            f.rel.display()
        );
    }
    if let Some(g) = subset {
        if !g.is_match(&f.rel) {
            bail!(
                "{}: the rule `match = {pattern:?}` declares `embed = true`, so \
                 no rule routes this asset — and `[embeds] match` does not \
                 admit it, so the policy publishes no address for it either. \
                 It can be reached by nothing. {fix} by widening `[embeds] \
                 match` ({}).",
                f.rel.display(),
                cfg.embeds.patterns.join(", ")
            );
        }
    }
    let bytes = std::fs::read(&f.path)
        .with_context(|| format!("embed address: reading {}", f.path.display()))?;
    Ok(grackle_model::strong::address(
        &bytes,
        grackle_model::strong::IDENTITY,
        &grackle_model::strong::ext_of(&f.rel),
    ))
}

pub(crate) fn check_on_demand_cover(rel: &Path, r: &Routing) -> Result<()> {
    if r.on_demand_cover.len() > 1 {
        anyhow::bail!(
            "{}: covered by {} on-demand rules — an on-demand rule declares \
             where a class of files lives, so two of them covering one file \
             is ambiguous:\n  {}",
            rel.display(),
            r.on_demand_cover.len(),
            r.on_demand_cover.join("\n  ")
        );
    }
    Ok(())
}

pub(crate) fn merged_defaults<'a>(
    marker_defaults: &'a Defaults,
    rule_defaults: BTreeMap<&'a str, &'a toml::Value>,
) -> BTreeMap<&'a str, &'a toml::Value> {
    let mut out: BTreeMap<&str, &toml::Value> = BTreeMap::new();
    for (k, v) in marker_defaults {
        out.insert(k.as_str(), v);
    }
    for (k, v) in rule_defaults {
        out.entry(k).or_insert(v);
    }
    out
}

#[derive(Debug)]
pub(crate) struct Cascaded {
    pub(crate) theme: Option<String>,
    pub(crate) shell: Option<String>,
}

pub(crate) fn cascade(fields: &schema::Fields, whose: &Path) -> Result<Cascaded> {
    let text = |key: &str| match fields.values.get(key) {
        Some(grackle_db::Value::Str(s)) => Some(s.clone()),
        _ => None,
    };
    let shell = text("shell");
    if let Some(sh) = shell.as_deref() {
        grackle_config::shell::check_row(sh, whose)?;
    }
    Ok(Cascaded {
        theme: text("theme"),
        shell,
    })
}
