use comrak::nodes::{AstNode, NodeHtmlBlock, NodeValue};
use comrak::{format_html, parse_document, Arena, Options};

fn options() -> Options<'static> {
    let mut o = Options::default();

    o.extension.header_id_prefix = Some(String::new());

    o.parse.smart = true;

    o.extension.table = true;
    o.extension.strikethrough = true;
    o.extension.footnotes = true;
    o.extension.description_lists = true;

    o.render.r#unsafe = true;

    o
}

const DEFAULT_LANG: &str = "text";

fn rouge_code_blocks<'a>(root: &'a AstNode<'a>) {
    for node in root.descendants() {
        let repl = {
            let data = node.data.borrow();
            match &data.value {
                NodeValue::CodeBlock(ncb) => {
                    let lang = match ncb.info.split_whitespace().next() {
                        Some(l) if !l.is_empty() => l,
                        _ => DEFAULT_LANG,
                    };
                    Some(NodeValue::HtmlBlock(NodeHtmlBlock {
                        block_type: 6,
                        literal: format!(
                            "<div class=\"language-{lang} highlighter-rouge\"><div class=\"highlight\"><pre class=\"highlight\"><code>{}</code></pre></div></div>",
                            crate::highlight::render(lang, &ncb.literal)
                        ),
                    }))
                }
                NodeValue::Code(nc) => Some(NodeValue::HtmlInline(format!(
                    "<code class=\"language-{DEFAULT_LANG} highlighter-rouge\">{}</code>",
                    crate::highlight::escape_plain(&nc.literal)
                ))),
                _ => continue,
            }
        };
        if let Some(v) = repl {
            node.data.borrow_mut().value = v;
        }
    }
}

fn to_html<'a>(node: &'a AstNode<'a>, opts: &Options) -> String {
    let mut html = String::new();
    format_html(node, opts, &mut html).expect("writing to a String cannot fail");
    html
}

pub struct Doc {
    pub whole: String,
    pub blocks: Vec<String>,
    pub heads: Vec<String>,
}

pub fn render_doc_with(
    src: &str,
    resolve: &dyn Fn(grackle_model::Cite, &str) -> anyhow::Result<Option<String>>,
) -> anyhow::Result<Doc> {
    let arena = Arena::new();
    let opts = options();
    let root = parse_document(&arena, src, &opts);
    rouge_code_blocks(root);
    for node in root.descendants() {
        let mut data = node.data.borrow_mut();
        match data.value {
            comrak::nodes::NodeValue::Link(ref mut link) => {
                if let Some(url) = resolve(grackle_model::Cite::Link, &link.url)? {
                    link.url = url;
                }
            }
            comrak::nodes::NodeValue::Image(ref mut img) => {
                if let Some(url) = resolve(grackle_model::Cite::Embed, &img.url)? {
                    img.url = url;
                }
            }
            comrak::nodes::NodeValue::HtmlBlock(ref mut block) => {
                block.literal = crate::rewrite::resolve_links(&block.literal, resolve)?;
            }
            comrak::nodes::NodeValue::HtmlInline(ref mut html) => {
                *html = crate::rewrite::resolve_links(html, resolve)?;
            }
            _ => {}
        }
    }
    let whole = to_html(root, &opts);
    let blocks: Vec<String> = root.children().map(|c| to_html(c, &opts)).collect();
    Ok(Doc {
        whole,
        blocks,
        heads: Vec::new(),
    })
}

pub fn render_source(
    src: &str,
    markdown: bool,
    resolve: &dyn Fn(grackle_model::Cite, &str) -> anyhow::Result<Option<String>>,
) -> anyhow::Result<(String, Option<Doc>)> {
    if markdown {
        let doc = render_doc_with(src, resolve)?;
        Ok((doc.whole.clone(), Some(doc)))
    } else {
        Ok((crate::rewrite::resolve_links(src, resolve)?, None))
    }
}

pub use grackle_model::Heading;

impl Doc {
    pub fn headings(&self) -> Vec<Heading> {
        grackle_db::Content::from_html_document(&self.whole)
            .headings()
            .into_iter()
            .map(|h| Heading {
                level: h.level,
                id: h.id,
                text: h.text,
            })
            .collect()
    }
}

#[cfg(test)]
mod link_test;

#[cfg(test)]
mod markdown_test;

#[cfg(test)]
mod block_test;
