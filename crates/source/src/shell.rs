use anyhow::{bail, Result};
use std::path::Path;

pub(crate) const MAP: &[&str] = &["raw", "html", "light_html"];

pub(crate) const FOLD: &[&str] = &["atom", "sitemap", "search"];

pub(crate) const VIEW_DEFAULT: &str = "html";

pub(crate) const DOCUMENT: &[&str] = &["html", "light_html"];

pub(crate) fn is_map(name: &str) -> bool {
    MAP.contains(&name)
}

pub(crate) fn is_document(name: &str) -> bool {
    DOCUMENT.contains(&name)
}

pub(crate) fn renders(has_block: bool, shell: Option<&str>) -> bool {
    has_block || shell.is_some_and(is_document)
}

pub fn degenerate(has_identity: bool, shell: Option<&str>) -> Option<&str> {
    shell.filter(|s| !has_identity && is_document(s))
}

pub(crate) fn is_fold(name: &str) -> bool {
    FOLD.contains(&name)
}

fn list(names: &[&str]) -> String {
    names.join(", ")
}

fn eats(name: &str) -> &'static str {
    match name {
        "atom" => "a feed's worth of entries",
        "sitemap" => "every published URL",
        "search" => "the searchable rows",
        _ => "a collection of outputs",
    }
}

pub(crate) fn check_row(name: &str, whose: &Path) -> Result<()> {
    if is_map(name) {
        return Ok(());
    }
    if is_fold(name) {
        bail!(
            "{}: shell = \"{name}\" is a fold shell — it eats {} and emits one \
             artifact, so it belongs on a view (`[views.<name>] shell = \
             \"{name}\"`). A row is ONE output and takes a map shell: {}",
            whose.display(),
            eats(name),
            list(MAP),
        );
    }
    bail!(
        "{}: shell = \"{name}\" is not a shell — a row takes {}",
        whose.display(),
        list(MAP),
    );
}

pub(crate) fn check_axis_value(name: &str, axis: &str) -> Result<()> {
    if is_map(name) {
        return Ok(());
    }
    let why = if is_fold(name) {
        format!(
            " — that is a fold shell, and it eats {} rather than one document",
            eats(name)
        )
    } else {
        String::new()
    };
    bail!(
        "axis {axis:?} spends the `shell` field, so its values are the shells \
         its members leave through: \"{name}\" is not a map shell{why}. \
         Map shells: {}",
        list(MAP),
    );
}

pub(crate) fn check_view(name: &str, view: &str, registered: &[&str]) -> Result<()> {
    if is_fold(name) || registered.contains(&name) {
        return Ok(());
    }
    let folds = format!(
        "fold shell: {}{}",
        list(FOLD),
        match registered.is_empty() {
            true => String::new(),
            false => format!("; registered script shells: {}", list(registered)),
        }
    );
    if is_map(name) {
        bail!(
            "view {view}: shell = \"{name}\" is a map shell — it wraps ONE \
             output, and a view's shell serializes the whole collection its \
             query selects. Leave it out for the HTML listing; a view takes a \
             {folds}"
        );
    }
    bail!("view {view}: unknown shell {name:?} — a view takes a {folds}");
}

pub(crate) fn check_absent_from(
    shell: Option<&str>,
    view: &str,
    registered: &[&str],
) -> Result<()> {
    if shell.is_some_and(is_fold) {
        return Ok(());
    }
    if let Some(s) = shell.filter(|s| registered.contains(s)) {
        bail!(
            "view {view}: shell = {s:?} is a script shell and has no `from`, \
             so it would be handed no rows at all. A script shell eats the row \
             projection its view selects — the payload's `rows` — and only the \
             engine's own folds ({}) read every output without a `from`. \
             Name a pool: `from = \"<collection or set>\"`.",
            list(FOLD),
        );
    }
    bail!(
        "view {view}: no `from` — a listing has to say what it lists. Only a \
         FOLD shell reads every output without one, and this one \
         leaves through {}, which wraps one output at a time. Name a pool \
         (`from = \"<collection or set>\"`), or declare a fold shell: {}",
        match shell {
            Some(s) => format!("{s:?}"),
            None => format!("the HTML listing ({VIEW_DEFAULT:?}, the default)"),
        },
        list(FOLD),
    )
}

pub(crate) fn check_registered_name(name: &str) -> Result<()> {
    if is_map(name) || is_fold(name) {
        bail!(
            "[shells.{name}]: \"{name}\" is a built-in shell (map shells: {}; \
             fold shells: {}) — a script shell needs a name of its own, or the \
             built-in answers first and the command never runs",
            list(MAP),
            list(FOLD),
        );
    }
    Ok(())
}

#[cfg(test)]
mod shell_test;
