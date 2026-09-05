//! The date a row was last changed. The sitemap's `<lastmod>` and the feed's
//! `<updated>` both read it here, so the two agree. Both sources are build
//! inputs, so the same tree gives the same date on every build.

use chrono::NaiveDate;
use grackle_db::filter::{Row as _, Value};

use crate::model::{parse_date_str, Row};

/// Git's committer date is the last edit and `date` is the publication date,
/// so git wins. The loader stamps `git.lastmod` when the site config has
/// `metadata = ["git"]`. It lands in `Row::metadata`, so `field` is the
/// getter that reads it.
pub(crate) fn of(p: &Row) -> Option<NaiveDate> {
    if let Value::Str(s) = p.field("git.lastmod") {
        if let Some(d) = parse_date_str(&s) {
            return Some(d);
        }
    }
    p.as_date("date")
}

pub(crate) fn latest<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Option<NaiveDate> {
    rows.into_iter().filter_map(of).max()
}
