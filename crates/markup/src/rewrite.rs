use anyhow::Result;
use lol_html::{element, rewrite_str, RewriteStrSettings};

use crate::util::encode_url;

pub fn resolve_links(
    html: &str,
    resolve: &dyn Fn(grackle_model::Cite, &str) -> Result<Option<String>>,
) -> Result<String> {
    let failure: std::cell::RefCell<Option<anyhow::Error>> = std::cell::RefCell::new(None);
    let one = |el: &mut lol_html::html_content::Element, attr: &str, form: grackle_model::Cite| {
        let Some(v) = el.get_attribute(attr) else {
            return;
        };
        match resolve(form, &v) {
            Ok(resolved) => {
                let url = encode_url(resolved.as_deref().unwrap_or(&v));
                if url == v {
                    return;
                }
                let _ = el.set_attribute(attr, &url);
            }
            Err(e) => {
                failure.borrow_mut().get_or_insert(e);
            }
        }
    };

    let cited = [
        ("a[href]", "href", grackle_model::Cite::Link),
        (
            "img[src], iframe[src], video[src], audio[src], source[src]",
            "src",
            grackle_model::Cite::Embed,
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
mod rewrite_test;
