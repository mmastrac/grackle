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
    resolve: &dyn Fn(crate::markup::Cite, &str) -> anyhow::Result<Option<String>>,
) -> anyhow::Result<Doc> {
    let arena = Arena::new();
    let opts = options();
    let root = parse_document(&arena, src, &opts);
    rouge_code_blocks(root);
    for node in root.descendants() {
        let mut data = node.data.borrow_mut();
        match data.value {
            comrak::nodes::NodeValue::Link(ref mut link) => {
                if let Some(url) = resolve(crate::markup::Cite::Link, &link.url)? {
                    link.url = url;
                }
            }
            comrak::nodes::NodeValue::Image(ref mut img) => {
                if let Some(url) = resolve(crate::markup::Cite::Embed, &img.url)? {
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
    resolve: &dyn Fn(crate::markup::Cite, &str) -> anyhow::Result<Option<String>>,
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
fn render_doc(src: &str) -> Doc {
    render_doc_with(src, &|_, _| Ok(None)).expect("no-op resolver cannot fail")
}

#[cfg(test)]
fn render(src: &str) -> String {
    render_doc(src).whole
}

#[cfg(test)]
mod link_tests {
    use super::*;

    #[test]
    fn resolver_rewrites_and_fails_loud() {
        let doc = render_doc_with("[a](x.md) and [b](https://e.com/)", &|_, href| {
            Ok(match href {
                "x.md" => Some("/x/".to_string()),
                _ => None,
            })
        })
        .unwrap();
        assert!(doc.whole.contains(r#"href="/x/""#), "{}", doc.whole);
        assert!(
            doc.whole.contains(r#"href="https://e.com/""#),
            "{}",
            doc.whole
        );
        let err = render_doc_with("[a](nope.md)", &|_, _| anyhow::bail!("no such source"));
        let Err(e) = err else {
            panic!("a resolver error must fail the render")
        };
        assert!(format!("{e:#}").contains("no such source"), "{e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_punctuation_matches_kramdown_defaults() {
        assert!(render("it's").contains('\u{2019}'));
        assert!(render("a -- b").contains('\u{2013}'));
    }

    #[test]
    fn raw_html_passes_through() {
        assert!(render("<div class=\"x\">hi</div>").contains(r#"<div class="x">"#));
    }

    #[test]
    fn headings_extract_in_sync_with_emitted_ids() {
        let d = render_doc("## Alpha & Beta\n\ntext\n\n### Gamma \"quoted\"\n\n## Delta");
        let hs = d.headings();
        assert_eq!(hs.len(), 3);
        assert_eq!((hs[0].level, hs[0].text.as_str()), (2, "Alpha & Beta"));
        assert_eq!((hs[1].level, hs[1].text.as_str()), (3, "Gamma “quoted”"));
        assert_eq!(hs[2].level, 2);
        for h in &hs {
            let target = format!("id=\"{}\"", h.id);
            assert!(d.whole.contains(&target), "{target} not emitted");
        }
    }

    #[test]
    fn repeated_heading_text_dedups() {
        let d = render_doc("## Notes\n\ntext\n\n## Notes\n\nmore\n");
        let ids: Vec<String> = d.headings().into_iter().map(|h| h.id).collect();
        assert_eq!(ids, ["notes", "notes-1"]);
        assert!(d.whole.contains(r#"id="notes-1""#));
    }

    #[test]
    fn non_headings_extract_nothing() {
        let d = render_doc("plain paragraph\n\n    code block\n\n<hr>");
        assert!(d.headings().is_empty());
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;

    #[test]
    fn concat_equals_whole_over_corpus() {
        let root = crate::workspace_root().join("examples/field-notes");
        let mut n = 0;
        let mut mismatched: Vec<String> = Vec::new();
        for e in walkdir::WalkDir::new(&root).into_iter().flatten() {
            if !e.file_type().is_file() || e.path().extension().is_none_or(|x| x != "md") {
                continue;
            }
            if e.path().components().any(|c| c.as_os_str() == "themes") {
                continue;
            }
            let text = std::fs::read_to_string(e.path()).unwrap();
            let (_, _, body) = crate::store::split_front_matter(&text);
            let d = render_doc(body);
            n += 1;
            let cat: String = d.blocks.concat();
            if cat != d.whole {
                mismatched.push(e.path().file_name().unwrap().to_string_lossy().into());
            }
        }
        assert!(n >= 25, "the field-notes corpus ({n} notes)");
        assert!(
            mismatched.is_empty(),
            "block concat should equal the whole render: {mismatched:?}"
        );
    }
}
