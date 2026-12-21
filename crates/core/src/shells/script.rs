use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;

use crate::pipeline::bodies;
use crate::pipeline::types::PageBody;
use grackle_assemble::render::{self, Site};
use grackle_markup::markdown::Doc;
use grackle_model::SiteDb;

#[allow(clippy::too_many_arguments)]
pub(crate) fn one(
    db: &SiteDb,
    site: &Site<'_>,
    bodies: &HashMap<grackle_db::Key, Doc>,
    page_bodies: &HashMap<String, PageBody>,
    root: &Path,
    r: &grackle_model::Route,
    view: &str,
    shell: &str,
    command: &str,
) -> Result<Vec<u8>> {
    let rows: Vec<serde_json::Value> = r
        .members
        .iter()
        .filter_map(|k| db.rows.get(k))
        .map(|p| {
            let fields: serde_json::Map<String, serde_json::Value> = p
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), field_json(v)))
                .collect();
            serde_json::json!({
                "url": p.url,
                "title": p.title,
                "date": p.as_date("date").map(render::xmlschema),
                "fields": fields,
                "html": bodies::row_body_html(p, bodies, page_bodies).unwrap_or(""),
            })
        })
        .collect();
    let payload = serde_json::json!({
        "schema": "grackle-shell/0",
        "shell": shell,
        "view": view,
        "route": r.url,
        "site": { "url": site.base(), "title": site.title, "author": site.author },
        "rows": rows,
    });
    run(root, command, &payload)
        .with_context(|| format!("view {view}: script shell {shell:?} ({command})"))
}

fn field_json(v: &grackle_db::filter::Value) -> serde_json::Value {
    use grackle_db::filter::Value as V;
    match v {
        V::Str(s) => serde_json::json!(s),
        V::Int(i) => serde_json::json!(i),
        V::Double(d) => serde_json::json!(d),
        V::Bool(b) => serde_json::json!(b),
        V::List(items) => serde_json::json!(items),
        V::Content(_) | V::Outline(_) | V::Embedding(_) | V::Rank { .. } | V::Map(_) | V::Null => {
            serde_json::Value::Null
        }
    }
}

fn run(root: &Path, command: &str, payload: &serde_json::Value) -> Result<Vec<u8>> {
    use std::io::Write;
    use std::process::{Command as Proc, Stdio};
    let mut child = Proc::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("spawn failed")?;
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let data = serde_json::to_vec(payload)?;
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output()?;
    let _ = writer.join();
    if !out.status.success() {
        anyhow::bail!(
            "exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}
