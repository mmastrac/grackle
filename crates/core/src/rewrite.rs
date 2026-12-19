//! Link resolution for raw HTML.
//!
//! Markdown links are resolved on the comrak AST in `crate::markdown`. Raw
//! HTML inside a markdown document and whole `.html` sources come here with
//! the same `resolve` closure.

use anyhow::Result;
use lol_html::{element, rewrite_str, RewriteStrSettings};

use crate::util::encode_url;

/// Rewrites `href` on `<a>` and `src` on `<img>`, `<iframe>`, `<video>`,
/// `<audio>` and `<source>` through `resolve`.
///
/// The first `Err` from `resolve` is returned after the whole string has been
/// rewritten. Untouched markup comes back byte for byte.
pub fn resolve_links(
    html: &str,
    resolve: &dyn Fn(crate::links::Cite, &str) -> Result<Option<String>>,
) -> Result<String> {
    // lol_html boxes a handler error. Storing the anyhow error here returns
    // it intact.
    let failure: std::cell::RefCell<Option<anyhow::Error>> = std::cell::RefCell::new(None);
    let one = |el: &mut lol_html::html_content::Element, attr: &str, form: crate::links::Cite| {
        let Some(v) = el.get_attribute(attr) else {
            return;
        };
        match resolve(form, &v) {
            Ok(resolved) => {
                let url = encode_url(resolved.as_deref().unwrap_or(&v));
                if url == v {
                    return;
                }
                // set_attribute fails only on a bad attribute name. `attr` is
                // a literal here.
                let _ = el.set_attribute(attr, &url);
            }
            Err(e) => {
                failure.borrow_mut().get_or_insert(e);
            }
        }
    };

    let cited = [
        ("a[href]", "href", crate::links::Cite::Link),
        (
            "img[src], iframe[src], video[src], audio[src], source[src]",
            "src",
            crate::links::Cite::Embed,
        ),
    ];
    let mut settings = RewriteStrSettings::new();
    for (selector, attr, form) in cited {
        settings = settings.append_element_content_handler(element!(selector, move |el| {
            one(el, attr, form);
            Ok(())
        }));
    }

    let out = rewrite_str(html, settings)?;

    if let Some(e) = failure.borrow_mut().take() {
        return Err(e);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_a_resolved_href_and_leaves_the_rest() {
        let html = r#"<p><a href="foo.md">x</a> <a href="https://e.com/">y</a></p>"#;
        let out = resolve_links(html, &|_, h| {
            Ok((h == "foo.md").then(|| "/blog/foo/".to_string()))
        })
        .unwrap();
        assert!(out.contains(r#"href="/blog/foo/""#), "{out}");
        assert!(out.contains(r#"href="https://e.com/""#), "{out}");
    }

    #[test]
    fn a_resolver_error_fails_the_build() {
        let html = r#"<a href="gone.md">x</a>"#;
        let e = resolve_links(html, &|_, _| anyhow::bail!("dangling")).unwrap_err();
        assert!(e.to_string().contains("dangling"), "{e}");
    }

    #[test]
    fn leaves_a_bare_fragment_otherwise_untouched() {
        let html = r#"<div class="x"><img src='/static/a.png' alt=''><br></div>"#;
        let out = resolve_links(html, &|_, _| Ok(None)).unwrap();
        assert_eq!(out, html);
    }
}
