use super::walk::Declarations;
use super::*;

/// What the tree itself declares, read before any row.
pub(crate) struct Declared {
    pub schemas: Schemas,
    markers: Markers,
    sidecars: Sidecars,
    dirs: Vec<filename::FilePattern>,
    not_content: grackle_config::NotContent,
}

impl Declared {
    pub(crate) fn read(cfg: &Config, db: &mut SiteDb) -> Result<Declared> {
        let root = cfg.root();
        let gitignore = cfg.files.gitignore();
        let not_content = cfg.not_content()?;
        let t = std::time::Instant::now();
        let markers = Markers::scan(&root, &cfg.markers, gitignore, &not_content)?;
        db.stats.markers_ms = t.elapsed().as_secs_f64() * 1000.0;
        db.stats.markers = markers.found;

        let schemas = config_schemas(cfg)?;
        let mut declared = Declared {
            schemas,
            markers,
            sidecars: Sidecars::default(),
            dirs: filename::compile_dirs(&cfg.files.dirs)?,
            not_content,
        };
        let walker = store::walker_declarations(&root, &declared.not_content, gitignore);
        for entry in walker.build().filter_map(|e| e.ok()) {
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            if let Ok(rel) = entry.path().strip_prefix(&root) {
                declared.offer(entry.path(), rel, db)?;
            }
        }
        db.stats.sidecars = declared.sidecars.found;
        db.sections.sort();
        db.style_dirs
            .sort_by(|a, b| (a.components().count(), a).cmp(&(b.components().count(), b)));
        db.declared = declared.schemas.declared_schema();
        Ok(declared)
    }

    pub(crate) fn declarations(&self) -> Declarations<'_> {
        Declarations {
            markers: &self.markers,
            sidecars: &self.sidecars,
            schemas: &self.schemas,
            dirs: &self.dirs,
            not_content: &self.not_content,
        }
    }

    fn offer(&mut self, path: &Path, rel: &Path, db: &mut SiteDb) -> Result<()> {
        let (Some(dir), Some(name)) = (rel.parent(), rel.file_name()) else {
            return Ok(());
        };
        if name == ".section" {
            db.sections.push(dir.to_path_buf());
        } else if name == ".style.scss" {
            db.style_dirs.push(dir.to_path_buf());
        } else if name == ".schema.toml" {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            match self.dirs.is_empty() {
                true => self.schemas.add(dir, &text, rel)?,
                false => {
                    let logical = filename::logical_dir(&self.dirs, dir).0;
                    self.schemas.add(&logical, &text, rel)?
                }
            }
        } else {
            self.sidecars.offer(path, rel)?;
        }
        Ok(())
    }
}

fn config_schemas(cfg: &Config) -> Result<Schemas> {
    let mut schemas = Schemas::new();
    schemas.set_site(cfg.schema.decls.clone(), "grackle.toml [schema]")?;
    for (name, c) in &cfg.collections {
        schemas.add_collection(
            name,
            c.schema.clone(),
            &format!("grackle.toml [collections.{name}.schema]"),
        )?;
    }
    Ok(schemas)
}
