use anyhow::{bail, Context, Result};
use std::io::ErrorKind;
use std::path::Path;

/// The folder `build` writes when none is named.
pub const DEFAULT_OUT: &str = "_site-grackle";

const MARKER: &str = ".grackle-output";

/// Fails if `out` holds files that no build wrote.
pub(crate) fn check(out: &Path) -> Result<()> {
    let mut entries = match std::fs::read_dir(out) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", out.display())),
    };
    let ours = out.join(MARKER).is_file() || out == Path::new(DEFAULT_OUT);
    if ours || entries.next().is_none() {
        return Ok(());
    }
    bail!(
        "{} holds files that grackle did not write, and a build replaces the \
         whole folder. Name a new or empty folder with --out. If this is an old \
         build, delete it first.",
        out.display()
    )
}

/// Empties `out` and marks it as written by a build.
pub(crate) fn reset(out: &Path) -> Result<()> {
    check(out)?;
    if out.exists() {
        std::fs::remove_dir_all(out).with_context(|| format!("clearing {}", out.display()))?;
    }
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    super::write(&out.join(MARKER), b"Written by grackle build.\n")
}
