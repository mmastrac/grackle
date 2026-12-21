use crate::filter::Filter;

#[derive(Debug, Clone)]
pub struct Order {
    pub column: String,
    pub desc: bool,
}

impl Order {
    pub fn asc(column: impl Into<String>) -> Order {
        Order {
            column: column.into(),
            desc: false,
        }
    }

    pub fn desc(column: impl Into<String>) -> Order {
        Order {
            column: column.into(),
            desc: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct View {
    pub filter: Filter,
    pub order_by: Vec<Order>,
    pub limit: Option<usize>,
}

impl View {
    pub fn all() -> View {
        View {
            filter: Filter::always(),
            order_by: Vec::new(),
            limit: None,
        }
    }

    pub fn filter(mut self, f: Filter) -> View {
        self.filter = f;
        self
    }

    pub fn order(mut self, order: Vec<Order>) -> View {
        self.order_by = order;
        self
    }

    pub fn limit(mut self, n: Option<usize>) -> View {
        self.limit = n;
        self
    }
}

#[cfg(test)]
mod view_test;
