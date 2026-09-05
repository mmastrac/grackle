//! Markdown to HTML through comrak, set up to approximate Jekyll's kramdown.

use comrak::nodes::{AstNode, NodeHtmlBlock, NodeValue};
use comrak::{format_html, parse_document, Arena, Options};

/// Returns the comrak options every render here uses. They approximate
/// kramdown's defaults where comrak has a matching switch.
pub fn options() -> Options<'static> {
    let mut o = Options::default();

    // comrak writes heading ids only when this is Some. The empty prefix gives
    // `id="foo-bar"`, which is kramdown's auto_ids form. comrak also writes an
    // `<a class="anchor">` inside each heading, and has no switch for that.
    o.extension.header_id_prefix = Some(String::new());

    // kramdown converts quotes and dashes to typographic forms by default.
    o.parse.smart = true;

    o.extension.table = true;
    o.extension.strikethrough = true;
    o.extension.footnotes = true;
    o.extension.description_lists = true;

    // Raw HTML in a source passes through. rouge_code_blocks depends on this
    // too: with it off, comrak writes `<!-- raw HTML omitted -->` in place of
    // every HtmlBlock and HtmlInline literal.
    o.render.r#unsafe = true;

    o
}

const DEFAULT_LANG: &str = "text";

/// Replaces every code block and backtick span with raw HTML in the shape
/// Jekyll's rouge highlighter writes, so a stylesheet built for a Jekyll site
/// styles the output. `crate::highlight` escapes the code text and adds
/// rouge's token classes.
///
/// The node is swapped for an `HtmlBlock` because neither comrak plugin fits:
/// a codefence renderer runs only for a block with a language in its info
/// string, and the syntax highlighter adapter has no hook after comrak's own
/// `</code></pre>`, so it cannot close the two wrapper divs.
pub fn rouge_code_blocks<'a>(root: &'a AstNode<'a>) {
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
                        // comrak's formatter writes the literal and ignores
                        // block_type. 6 is CommonMark's kind for a block-level
                        // tag such as div.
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

/// Renders markdown to one HTML string. Every url stays as written.
pub fn render(src: &str) -> String {
    let arena = Arena::new();
    let opts = options();
    let root = parse_document(&arena, src, &opts);
    rouge_code_blocks(root);
    to_html(root, &opts)
}

/// A rendered markdown document.
///
/// Pages emit `whole`. Truncation and headings read `blocks`, so the two must
/// agree, and `concat_equals_whole_over_corpus` checks that they do.
pub struct Doc {
    /// The full render.
    pub whole: String,
    /// One HTML string per top-level node, each from its own formatter run.
    pub blocks: Vec<String>,
    /// Head fragments from the widgets the body used. The body pass fills this
    /// after rendering. Rendering leaves it empty.
    pub heads: Vec<String>,
}

/// Renders with a resolver that keeps every url as written.
pub fn render_doc(src: &str) -> Doc {
    render_doc_with(src, &|_, _| Ok(None)).expect("no-op resolver cannot fail")
}

/// Renders markdown with every url passed through `resolve`.
///
/// `resolve` sees each markdown link as `Cite::Link` and each image as
/// `Cite::Embed`, plus every link inside raw HTML through the HTML rewriter.
/// `Ok(Some(url))` replaces the url. `Ok(None)` keeps it. An error aborts the
/// render.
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
            // comrak keeps raw HTML as an opaque literal, so the links inside
            // it go through the same rewriter as the non-markdown path.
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

/// Renders a source body that is markdown or raw HTML, with links resolved
/// either way.
///
/// If `markdown`, the string is `Doc::whole` and the `Doc` comes with it.
/// Otherwise the string is `src` with its links resolved and there is no `Doc`.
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

impl Doc {
    /// Returns the leading blocks that fit both budgets, and whether any block
    /// was cut.
    ///
    /// The cut is at a block boundary. The character budget counts text
    /// outside tags, and the first block always stays.
    pub fn truncate(&self, max_blocks: Option<usize>, max_chars: Option<usize>) -> (String, bool) {
        let mut c = grackle_db::Content::new(self.blocks.clone());
        if let Some(n) = max_blocks {
            c = c.truncate_blocks(n).unwrap_or(c);
        }
        if let Some(n) = max_chars {
            c = c.truncate_chars(n).unwrap_or(c);
        }
        (c.html_string(), c.truncated)
    }
}

pub use grackle_model::Heading;

impl Doc {
    /// Returns the headings in `blocks`, with the ids comrak wrote.
    pub fn headings(&self) -> Vec<Heading> {
        grackle_db::Content::new(self.blocks.clone())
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
    fn headings_get_ids() {
        assert!(render("## Foo Bar").contains(r#"id="foo-bar""#));
    }

    #[test]
    fn raw_html_passes_through() {
        assert!(render("<div class=\"x\">hi</div>").contains(r#"<div class="x">"#));
    }

    /// grackle_db reads headings back out of the HTML text, so this pins its
    /// parser to comrak's output shape.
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
            assert!(
                d.blocks.iter().any(|b| b.contains(&target)),
                "{target} not emitted"
            );
        }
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
    fn truncate_by_block_budget() {
        let d = render_doc("one\n\ntwo\n\nthree");
        let (html, truncated) = d.truncate(Some(2), None);
        assert!(html.contains("two") && !html.contains("three"), "{html}");
        assert!(truncated);
    }

    #[test]
    fn truncate_by_char_budget_at_block_granularity() {
        let d = render_doc("aaaa aaaa\n\nbbbb bbbb\n\ncccc");
        // 9 visible chars per paragraph: a 12-char budget keeps one block.
        let (html, truncated) = d.truncate(None, Some(12));
        assert!(html.contains("aaaa") && !html.contains("bbbb"), "{html}");
        assert!(truncated);
    }

    #[test]
    fn char_budget_counts_text_not_markup() {
        let d = render_doc("    code\n\nnext");
        let (html, _) = d.truncate(None, Some(30));
        assert!(
            html.contains("next"),
            "markup counted against budget: {html}"
        );
    }

    #[test]
    fn first_block_survives_any_char_budget() {
        let d = render_doc("a paragraph longer than the tiny budget");
        let (html, truncated) = d.truncate(None, Some(1));
        assert_eq!(html, d.whole);
        assert!(!truncated);
    }

    #[test]
    fn no_budgets_means_no_truncation() {
        let d = render_doc("one\n\ntwo");
        let (html, truncated) = d.truncate(None, None);
        assert_eq!(html, d.whole);
        assert!(!truncated);
    }

    /// Pages emit `whole` and truncation reads `blocks`, so the two must agree.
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
