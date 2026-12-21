use crate::{Pool, RelLabel};
use grackle_db::filter;

#[derive(Debug, Clone)]
pub struct Relation {
    pub name: String,
    pub pool: Pool,
    pub scope: Option<globset::GlobMatcher>,
    pub filter: filter::Filter,
    pub rank: Option<filter::Rank>,
    pub min_rank: Option<f64>,
    pub limit: usize,
    pub label: RelLabel,
}
