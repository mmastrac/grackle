use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AxisMember {
    pub axis: String,
    pub value: String,
    pub field: String,
    pub canonical: bool,
}
