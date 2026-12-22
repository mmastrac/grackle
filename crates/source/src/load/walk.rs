use super::row::RowBuilder;
use super::*;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

pub(crate) struct Declarations<'a> {
    pub markers: &'a Markers,
    pub sidecars: &'a Sidecars,
    pub schemas: &'a Schemas,
    pub dirs: &'a [filename::FilePattern],
    pub not_content: &'a grackle_config::NotContent,
}

pub(crate) fn walk_site(
    cfg: &Config,
    scopes: &[Scope],
    declared: Declarations<'_>,
    warnings: &mut Vec<String>,
) -> Result<(Vec<Row>, Vec<PathBuf>)> {
    let embeds = cfg.embeds.compiled()?;
    check_sources(scopes, declared.not_content)?;
    let mut files = content_files(cfg, scopes, &declared)?;

    let picture_globs: Vec<&GlobMatcher> = scopes
        .iter()
        .filter(|s| s.is_objects())
        .flat_map(|s| s.rules.iter().map(|r| &r.matcher))
        .collect();
    let is_picture = |rel: &Path| picture_globs.iter().any(|m| m.is_match(rel));
    files.par_iter_mut().for_each(|f| {
        if !is_picture(&f.rel) {
            f.has_front_matter = store::peek_front_matter(&f.path);
        }
    });

    let mut builder = RowBuilder::new(cfg, scopes, declared, embeds)?;
    let mut rows: Vec<Row> = Vec::new();
    let mut pictures: Vec<PathBuf> = Vec::new();
    for f in files {
        let picture = is_picture(&f.rel);
        if picture {
            pictures.push(f.rel.clone());
        }
        rows.extend(builder.build(f, picture, warnings)?);
    }

    for (path, view) in &cfg.content_claims() {
        if !rows.iter().any(|p| p.claimed && p.logical == *path) {
            bail!("view {view}: content {path:?} names no row in the tree");
        }
    }
    rows.par_iter_mut()
        .filter(|r| is_picture(&r.rel))
        .for_each(|r| {
            if let Ok((w, h)) = image::image_dimensions(&r.path) {
                r.width = Some(w);
                r.height = Some(h);
            }
        });

    for s in scopes {
        warnings.extend(dead_rules(s.name, &s.rules, s.found.get()));
        warnings.extend(empty_source(s));
    }
    Ok((rows, pictures))
}

fn check_sources(scopes: &[Scope], not_content: &grackle_config::NotContent) -> Result<()> {
    for s in scopes {
        let Some(src) = s.owned() else { continue };
        if !not_content.keeps_dir(src) {
            bail!(
                "collection {}: `source = {:?}` declares that directory to be \
                 content, and `[files]` exclude takes it back out of the \
                 walk — so this scope would load nothing. There is one walk \
                 now: a declared source is content, and the dot/underscore \
                 skip already keeps it out of the tree. Delete the `exclude` \
                 entry that names it.",
                s.name,
                src.display()
            );
        }
    }
    Ok(())
}

fn content_files(
    cfg: &Config,
    scopes: &[Scope],
    declared: &Declarations,
) -> Result<Vec<store::TreeFile>> {
    let not_content = declared.not_content;
    let sources: Vec<PathBuf> = scopes
        .iter()
        .filter_map(|s| s.owned())
        .map(Path::to_path_buf)
        .collect();
    let mut files = store::walk_tree(&cfg.root(), not_content, cfg.files.gitignore(), &sources)?;
    let templates: Vec<&Path> = cfg
        .views
        .values()
        .filter_map(|v| v.template.as_ref())
        .map(Path::new)
        .collect();
    let is_config = |path: &Path| std::fs::canonicalize(path).is_ok_and(|p| p == cfg.config_file);
    files.retain(|f| {
        !templates.contains(&f.rel.as_path())
            && !declared.markers.is_marker(&f.path)
            && !declared.sidecars.is_sidecar(&f.rel)
            && !is_config(&f.path)
            && (not_content.included(&f.rel) || !under_themes(&f.rel))
    });
    Ok(files)
}

pub(crate) fn read_front_matter(path: &Path) -> Result<(store::FrontMatter, usize)> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let (fmt, block, body) = store::split_front_matter(&text);
    if fmt.is_none() && store::opens_front_matter(&text) {
        anyhow::bail!(
            "{}: front matter opens with a fence that no later line closes",
            path.display()
        );
    }
    let fm = if block.trim().is_empty() {
        store::FrontMatter::default()
    } else {
        match fmt {
            Some(store::FmFmt::Toml) => toml::from_str(block)
                .with_context(|| format!("front matter of {}", path.display()))?,
            _ => serde_yaml_ng::from_str(block)
                .with_context(|| format!("front matter of {}", path.display()))?,
        }
    };
    Ok((fm, body.len()))
}

pub(crate) fn resolve_image_fields(db: &SiteDb, schemas: &Schemas) -> Result<()> {
    for row in db.rows.iter() {
        let logical = Path::new(&row.logical);
        let dir = logical.parent().unwrap_or(Path::new("")).to_path_buf();
        let declared = schemas.resolve(&row.collection, &dir);
        for (name, ty) in &declared {
            if *ty != grackle_config::schema::FieldType::Image {
                continue;
            }
            let Some(grackle_db::Value::Str(target)) = row.fields.get(*name) else {
                continue;
            };
            if target.contains("://") || target.starts_with("//") {
                continue;
            }
            if db
                .rows
                .get(&grackle_db::Key::new(target.as_str()))
                .is_none()
            {
                anyhow::bail!(
                    "{}: field `{name}` names {target:?}, which is not a file this site \
                     loads. An image field is a reference to a row — check the path, and \
                     that an objects collection claims that extension.",
                    row.rel.display()
                );
            }
        }
    }
    Ok(())
}
