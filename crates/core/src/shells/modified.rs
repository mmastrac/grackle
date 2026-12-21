use chrono::NaiveDate;
use grackle_db::filter::{Row as _, Value};

use grackle_model::{parse_date_str, Row};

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
