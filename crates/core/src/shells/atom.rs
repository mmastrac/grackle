use std::collections::HashMap;
use std::fmt::Write as _;

use crate::pipeline::bodies;
use crate::pipeline::types::PageBody;
use grackle_assemble::render::{self, Site};
use grackle_markup::markdown::Doc;
use grackle_model::{Row, SiteDb};

fn expand_urls(html: &str, url: &str) -> String {
    let re = regex::Regex::new(r#"(\s+(?:href|src)\s*=\s*["'])(/[^/>][^"'>]*)"#).unwrap();
    re.replace_all(html, |c: &regex::Captures| {
        format!("{}{}{}", &c[1], url, &c[2])
    })
    .into_owned()
}

fn feed_images(html: &str) -> String {
    let dims = regex::Regex::new(r#"\s*(?:width|height)='[^']*'"#).unwrap();
    let inject = |html: String, class: &str, align: &str| -> String {
        let re = regex::Regex::new(&format!(
            r#"(<a class='image {class}'[^>]*><img )([^>]*?)>"#
        ))
        .unwrap();
        re.replace_all(&html, |c: &regex::Captures| {
            format!(
                r#"{}{} align="{align}" width="200">"#,
                &c[1],
                dims.replace_all(&c[2], "").trim_end()
            )
        })
        .into_owned()
    };
    let s = inject(html.to_string(), "floatright", "right");
    inject(s, "floatleft", "left")
}

fn cdata_escape(s: &str) -> String {
    s.replace("]]>", "]]]]><![CDATA[>")
}

pub(crate) fn xml(site: &Site, self_path: &str, updated: &str, entries: &[(&Row, &str)]) -> String {
    let mut s = String::with_capacity(64 * 1024);
    s.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    s.push_str("\t<feed xmlns=\"http://www.w3.org/2005/Atom\">\n");
    let _ = writeln!(
        s,
        "\t<title><![CDATA[{}]]></title>",
        cdata_escape(site.title)
    );
    let _ = writeln!(
        s,
        "\t<link href=\"{}\" rel=\"self\"/>",
        site.absolute(self_path)
    );
    let _ = writeln!(s, "\t<link href=\"{u}/\"/>", u = site.base());
    if !site.icon.is_empty() {
        let _ = writeln!(s, "\t<icon>{u}{i}</icon>", u = site.url, i = site.icon);
        let _ = writeln!(s, "\t<logo>{u}{i}</logo>", u = site.url, i = site.icon);
    }
    let _ = writeln!(s, "\t<updated>{updated}</updated>");
    let _ = writeln!(s, "\t<id>{u}/</id>", u = site.base());
    s.push_str("\t<author>\n");
    let _ = writeln!(s, "\t\t<name><![CDATA[{}]]></name>", site.author);
    if let Some(email) = site.email {
        let _ = writeln!(s, "\t\t<email><![CDATA[{email}]]></email>");
    }
    s.push_str("\t</author>\n");
    s.push_str("\t<generator uri=\"http://jekyllrb.com/\">Jekyll</generator>\n");
    for (p, body) in entries {
        let content = cdata_escape(&feed_images(&expand_urls(body, site.url)));
        let updated = super::modified::of(p)
            .map(render::xmlschema)
            .unwrap_or_default();
        s.push_str("\t<entry>\n");
        let _ = writeln!(
            s,
            "\t\t<title type=\"html\"><![CDATA[{}]]></title>",
            cdata_escape(p.title.as_deref().unwrap_or_default())
        );
        let _ = writeln!(s, "\t\t<link href=\"{}\"/>", site.absolute(&p.url));
        let _ = writeln!(s, "\t\t<updated>{updated}</updated>");
        let _ = writeln!(
            s,
            "\t\t<id>{}</id>",
            site.absolute(&p.url).trim_end_matches('/')
        );
        let _ = writeln!(
            s,
            "\t\t<content type=\"html\"><![CDATA[{content}]]></content>"
        );
        s.push_str("\t</entry>\n");
    }
    s.push_str("</feed>\n");
    s
}

pub(crate) fn one(
    db: &SiteDb,
    site: &Site<'_>,
    bodies: &HashMap<grackle_db::Key, Doc>,
    page_bodies: &HashMap<String, PageBody>,
    r: &grackle_model::Route,
) -> Vec<u8> {
    let entries: Vec<(&Row, &str)> = r
        .members
        .iter()
        .filter_map(|k| db.rows.get(k))
        .map(|p| {
            (
                p,
                bodies::row_body_html(p, bodies, page_bodies).unwrap_or(""),
            )
        })
        .collect();
    let updated = super::modified::latest(entries.iter().map(|(p, _)| *p))
        .map(render::xmlschema)
        .unwrap_or_else(build_time);
    xml(site, &r.url, &updated, &entries).into_bytes()
}

fn build_time() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string()
}

#[cfg(test)]
mod atom_test;
