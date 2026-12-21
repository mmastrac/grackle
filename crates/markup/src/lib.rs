pub mod highlight;
pub mod markdown;
pub mod rewrite;
pub mod scan;
pub mod util;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cite {
    Link,
    Embed,
}

#[cfg(test)]
mod root_test;
