use super::*;
use grackle_source::config::Config;

fn declared() -> grackle_db::filter::Schema {
    let mut s = grackle_db::filter::Schema::new();
    s.insert("noindex", grackle_db::filter::Type::Bool);
    s.insert("shell", grackle_db::filter::Type::Str);
    s
}

fn row(noindex: bool) -> grackle_model::Row {
    let mut r = grackle_model::Row::default();
    if noindex {
        r.fields
            .insert("noindex".into(), grackle_db::filter::Value::Bool(true));
    }
    r
}

fn site() -> Site<'static> {
    Site {
        url: "https://e.com",
        baseurl: "",
        title: "T",
        author: "Ada",
        email: None,
        icon: "",
    }
}

#[test]
fn baseurl_rides_absolute_urls_exactly_once() {
    let c = Config::from_toml(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\ncanonical = 'url'\n\
             [html.head.property]\n\"og:site\" = 'site.url + \"/\"'\n",
    )
    .unwrap();
    let m = compile_metas(&c, &declared()).unwrap();
    let site = Site {
        baseurl: "/sub",
        ..site()
    };
    let got: Vec<(String, String)> = eval_metas(&m, &row(false), &site, "Hello", "/u/")
        .into_iter()
        .map(|m| (m.key, m.value))
        .collect();
    assert!(
        got.contains(&("canonical".into(), "https://e.com/sub/u/".into())),
        "{got:?}"
    );
    assert!(
        got.contains(&("og:site".into(), "https://e.com/sub/".into())),
        "{got:?}"
    );
}
