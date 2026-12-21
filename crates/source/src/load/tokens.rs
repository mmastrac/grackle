use super::*;

fn path_tokens(rel: &Path, k: &str) -> Option<String> {
    let path = rel.to_string_lossy().to_string();
    match k {
        "path" => Some(path),
        "dir" => Some(
            rel.parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
        ),
        "stem" => rel.file_stem().map(|s| s.to_string_lossy().to_string()),
        "name" => rel.file_name().map(|s| s.to_string_lossy().to_string()),
        "ext" => rel.extension().map(|s| s.to_string_lossy().to_string()),
        _ => None,
    }
}

const PATH_TOKENS: &[&str] = &["path", "dir", "stem", "name", "ext"];

pub(crate) struct RouteTokens<'a> {
    pub(crate) cfg: &'a Config,
    pub(crate) rel: &'a Path,
    pub(crate) path: &'a Path,
    pub(crate) hash: std::cell::RefCell<Option<Option<String>>>,
    pub(crate) date: Option<NaiveDate>,
    pub(crate) extracted: Option<&'a filename::FileMatch>,
    pub(crate) slug: &'a str,
}

impl RouteTokens<'_> {
    fn get(&self, k: &str) -> Option<String> {
        if let Some(v) = path_tokens(self.rel, k) {
            return Some(v);
        }
        let date_part = |fmt: &str| {
            self.date
                .map(|d| d.format(fmt).to_string())
                .or_else(|| self.extracted?.date_part(k).map(str::to_owned))
        };
        match k {
            "year" => date_part("%Y"),
            "month" => date_part("%-m"),
            "day" => date_part("%-d"),
            "slug" => Some(self.slug.to_string()),
            "hash" => self.content_hash(),
            k if self.extracted.is_some_and(|m| m.captures.contains_key(k)) => {
                self.extracted.and_then(|m| m.captures.get(k).cloned())
            }
            k => {
                let (_, bare) = template::classify(k);
                self.cfg.axes.contains_key(bare).then(|| format!("{{{k}}}"))
            }
        }
    }

    fn content_hash(&self) -> Option<String> {
        if let Some(cached) = self.hash.borrow().as_ref() {
            return cached.clone();
        }
        let v = std::fs::read(self.path).ok().map(|b| {
            grackle_model::strong::address(&b, grackle_model::strong::IDENTITY, "")
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_string()
        });
        *self.hash.borrow_mut() = Some(v.clone());
        v
    }

    pub(crate) fn render_all(
        &self,
        tmpls: &[String],
        pattern: &str,
        path: &Path,
    ) -> Result<Vec<String>> {
        tmpls
            .iter()
            .map(|tmpl| {
                self.check(tmpl, pattern, path)?;
                template::render(tmpl, |k| self.get(k))
                    .map(tidy)
                    .with_context(|| format!("routing {}", path.display()))
            })
            .collect()
    }

    fn check(&self, tmpl: &str, pattern: &str, path: &Path) -> Result<()> {
        let named =
            template::tokens(tmpl).with_context(|| format!("routing {}", path.display()))?;
        let unfillable: Vec<String> = named
            .iter()
            .filter(|t| self.get(t).is_none())
            .map(|t| t.to_string())
            .collect();
        if unfillable.is_empty() {
            return Ok(());
        }
        let dated: Vec<&String> = unfillable
            .iter()
            .filter(|t| matches!(t.as_str(), "year" | "month" | "day"))
            .collect();
        if dated.len() == unfillable.len() {
            bail!(
                "{} has no date (its filename matches none of the \
                 `file` patterns in force, and it declares no `date:`), but the \
                 rule `match = {pattern:?}` routes it to {tmpl:?}, which requires \
                 {{{}}}",
                path.display(),
                dated
                    .iter()
                    .map(|t| t.as_str())
                    .collect::<Vec<_>>()
                    .join("}, {")
            );
        }
        let axes: String = match self.cfg.axes.is_empty() {
            true => String::new(),
            false => format!(
                ", and the declared axes ({})",
                self.cfg
                    .axes
                    .keys()
                    .map(|a| a.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        bail!(
            "{}: the rule `match = {pattern:?}` routes it to {tmpl:?}, which \
             spends {{{}}} — nothing supplies that token. A route may spend the \
             path tokens ({}), the row's {{slug}}, `{{hash}}` (the content \
             hash), the date tokens (year, month, day) wherever \
             `file` or a `date:` gives the row a date{axes}.",
            path.display(),
            unfillable.join("}, {"),
            PATH_TOKENS.join(", ")
        )
    }
}

pub(crate) fn tidy(url: String) -> String {
    let mut out = String::with_capacity(url.len());
    let mut prev_slash = false;
    for ch in url.chars() {
        if ch == '/' {
            if prev_slash {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        out.push(ch);
    }
    if !out.starts_with('/') {
        out.insert(0, '/');
    }
    out
}
