use super::*;

fn cfg(views: &str) -> Config {
    let src = format!(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"objects\"\n{views}"
    );
    Config::from_toml(&src).expect("test config parses")
}

#[test]
fn an_object_view_scopes_itself_with_a_path_glob() {
    let c = cfg("[views.g]\nfrom = \"objects\"\n\
             where = 'glob(path, \"photos/**\")'\n\
             order_by = \"name\"\npath = \"/p/\"\nlayout = \"card\"\n");
    build_views(&c, &mut SiteDb::default(), &Schemas::new())
        .expect("a path glob is object vocabulary");
}
