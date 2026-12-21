use super::*;
use crate::shape::{Law, Shape};

pub(crate) fn cfg(views: &str) -> Config {
    let c = cfg_raw(views);
    c.check_pairing_axis().expect("i18n axis ok");
    c.validate().expect("test config should validate");
    c
}

pub(crate) fn cfg_raw(views: &str) -> Config {
    let mut c: Config = toml::from_str(&cfg_source(views)).expect("test config should parse");
    c.merge_collections()
        .expect("test collections should resolve");
    c.merge_queries()
        .expect("test config sections should merge");
    c
}

pub(crate) fn cfg_source(views: &str) -> String {
    format!(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n{views}"
    )
}

pub(crate) fn projected(views: &str, profile: &str) -> Result<Config> {
    let c = Config::from_toml_profile(&cfg_source(views), Some(profile))?;
    c.validate()?;
    Ok(c)
}

fn merge_err(views: &str) -> String {
    format!(
        "{:#}",
        Config::from_toml(&cfg_source(views)).expect_err("sections should fail to merge")
    )
}

pub(crate) fn cfg_err(views: &str) -> String {
    let c = cfg_raw(views);
    format!(
        "{:#}",
        c.validate().expect_err("config should fail validation")
    )
}

#[test]
fn chain_flattens_and_conjoins_filters() {
    let c = cfg(r#"
            [views.published]
            from = "blog"
            where = "!draft && !hidden"

            [views.latest]
            from = "published"
            where = "!noindex"
            limit = 3
        "#);
    let q = c.query("latest").unwrap();
    assert_eq!(q.base, ["blog"]);
    assert_eq!(q.predicate().unwrap(), "(!draft && !hidden) && (!noindex)");
}

#[test]
fn schema_fields_union_into_a_view() {
    let c = cfg("[views.recent]\nfrom = \"blog\"\n\
         [schema.fields]\nhero = 'images(content)[0]'\n");
    assert!(c.schema_fields().contains_key("hero"));
    assert!(
        c.fields_for("recent").contains_key("hero"),
        "the bag reaches a view with no fields table"
    );
}

#[test]
fn a_malformed_schema_field_is_a_load_error() {
    let e = cfg_err("[schema.fields]\nbogus = 'as_html(4)'\n");
    assert!(e.contains("[schema.fields]"), "{e}");
    assert!(e.contains("bogus"), "{e}");
}

#[test]
fn a_schema_field_literal_is_a_load_error() {
    let e = cfg_err("[schema.fields]\nhero = 42\n");
    assert!(e.contains("must be an expression"), "{e}");
}

#[test]
fn the_embedding_field_is_found_by_type() {
    let c = cfg("[schema.fields]\nvec = 'embed(\"t: \" + title)'\n");
    let (name, _) = c.embedding_field().expect("declared an embedding");
    assert_eq!(name, "vec");
    assert!(cfg("").embedding_field().is_none(), "none declared");
}

#[test]
fn two_embedding_fields_are_a_load_error() {
    let e = cfg_err("[schema.fields]\na = 'embed(title)'\nb = 'embed(title)'\n");
    assert!(e.contains("2 embedding fields"), "{e}");
    assert!(e.contains("a, b"), "{e}");
}

#[test]
fn a_view_embedding_field_is_a_load_error() {
    let e =
        cfg_err("[views.recent]\nfrom = \"blog\"\n[views.recent.fields]\nvec = 'embed(title)'\n");
    assert!(e.contains("site-wide"), "{e}");
    assert!(e.contains("[schema.fields]"), "{e}");
}

#[test]
fn a_rank_typed_field_is_a_load_error() {
    let e = cfg_err("[schema.fields]\nord = 'rank(title)'\n");
    assert!(e.contains("only a relation's `rank`"), "{e}");
    let e =
        cfg_err("[views.recent]\nfrom = \"blog\"\n[views.recent.fields]\nord = 'rank(title)'\n");
    assert!(e.contains("only a relation's `rank`"), "{e}");
}

#[test]
fn a_search_expression_is_checked_at_load() {
    let e = cfg_err("[schema.search.index]\nbogus = 'nope'\n");
    assert!(e.contains("[schema.search.index] bogus"), "{e}");
    assert!(e.contains("unknown field"), "{e}");
    let e = cfg_err("[schema.search.store]\nbogus = 'nope'\n");
    assert!(e.contains("[schema.search.store] bogus"), "{e}");
}

#[test]
fn a_zero_boost_stream_is_a_load_error() {
    let e = cfg_err("[schema.search.index]\nt = { text = 'title', boost = 0 }\n");
    assert!(e.contains("boost = 0"), "{e}");
}

#[test]
fn an_index_entry_spells_bare_or_boosted() {
    let c = cfg("[schema.search.index]\nbody = 'plain(content)'\n\
         t = { text = 'title', boost = 5 }\n");
    assert_eq!(c.schema.search.index["body"].boost, 1);
    assert_eq!(c.schema.search.index["t"].boost, 5);
}

#[test]
fn single_filter_is_not_parenthesised() {
    let c = cfg("[views.published]\nfrom = \"blog\"\nwhere = \"!draft\"\n");
    assert_eq!(c.query("published").unwrap().predicate().unwrap(), "!draft");
}

#[test]
fn unfiltered_chain_has_no_predicate() {
    let c = cfg("[views.all]\nfrom = \"blog\"\n");
    assert!(c.query("all").unwrap().predicate().is_none());
}

#[test]
fn composing_over_a_materialized_view_is_an_error() {
    let c = cfg(r#"
            [views.blog_index]
            from = "blog"
            where = "!draft"
            paginate = 5
            paths = ["/blog/"]

            [views.latest]
            from = "blog_index"
            limit = 3
        "#);
    let e = c.query("latest").unwrap_err().to_string();
    assert!(
        e.contains("neither a set nor a grouped route"),
        "unexpected error: {e}"
    );
}

#[test]
fn grouped_over_grouped_is_subdivision() {
    let c = cfg(r#"
            [views.yearly]
            from = "blog"
            where = "!draft"
            group_by = "date.year"
            path = "/blog/{year}/"

            [views.monthly]
            from = "yearly"
            group_by = "date.month"
            path = "/blog/{year}/{month:02}/"
        "#);
    let q = c.query("monthly").unwrap();
    assert_eq!(q.base, ["blog"]);
    assert_eq!(q.predicate().unwrap(), "!draft");
}

#[test]
fn non_grouped_over_grouped_is_an_error() {
    let c = cfg(r#"
            [views.yearly]
            from = "blog"
            group_by = "date.year"
            path = "/blog/{year}/"

            [views.latest]
            from = "yearly"
            limit = 3
        "#);
    let e = c.query("latest").unwrap_err().to_string();
    assert!(e.contains("subdividing"), "unexpected error: {e}");
}

#[test]
fn subdividing_a_paginated_view_is_unimplemented() {
    let c = cfg(r#"
            [views.yearly]
            from = "blog"
            group_by = "date.year"
            paginate = 10
            path = "/blog/{year}/"

            [views.monthly]
            from = "yearly"
            group_by = "date.month"
            path = "/blog/{year}/{month:02}/"
        "#);
    let e = c.query("monthly").unwrap_err().to_string();
    assert!(e.contains("unimplemented"), "unexpected error: {e}");
}

#[test]
fn fields_inherit_along_over_nearest_wins() {
    let c = cfg(r#"
            [views.published]
            from = "blog"
            [views.published.fields]
            summary = 'truncate_blocks(content, 4)'

            [views.blog_index]
            from = "published"
            paginate = 5
            paths = ["/blog/"]

            [views.tag_index]
            from = "published"
            group_by = "tags"
            path = "/blog/tags/{key}/"
            [views.tag_index.fields]
            summary = 'truncate_blocks(content, 1)'
        "#);
    let inherited = c.fields_for("blog_index");
    assert_eq!(
        inherited["summary"].as_expr(),
        Some("truncate_blocks(content, 4)")
    );
    let overridden = c.fields_for("tag_index");
    assert_eq!(
        overridden["summary"].as_expr(),
        Some("truncate_blocks(content, 1)")
    );
}

#[test]
fn a_sourceless_collection_must_be_named() {
    let e = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\n",
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("declares no `name`"), "{e}");
}

#[test]
fn two_collections_may_not_resolve_to_one_name() {
    let e = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
             [[collections]]\nname = \"posts\"\nsource = \"posts\"\n",
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("resolve to the name"), "{e}");
}

#[test]
fn an_unknown_layout_name_is_accepted_at_config_time() {
    let c = cfg("[views.x]\npath = \"/x/\"\nfrom = \"blog\"\nlayout = \"tag_index\"\n");
    assert_eq!(c.views["x"].layout.as_deref(), Some("tag_index"));
}

#[test]
fn a_set_may_not_declare_a_theme() {
    let e = cfg_err(
        "[views.latest]\nfrom = \"blog\"\nlimit = 3\n\
             layout = \"link\"\ntheme = \"loud\"\n",
    );
    assert!(e.contains("[views.latest] declares a theme"), "{e}");
    assert!(e.contains("never lands"), "{e}");

    let c = cfg("[views.blog_index]\npath = \"/blog/\"\nfrom = \"blog\"\n\
             layout = \"card\"\ntheme = \"loud\"\n\
             [views.latest]\nfrom = \"blog\"\nlimit = 3\n\
             layout = \"link\"\nvariant = \"compact\"\n");
    assert_eq!(c.views["blog_index"].theme.as_deref(), Some("loud"));
    assert_eq!(c.views["latest"].layout.as_deref(), Some("link"));
    assert_eq!(c.views["latest"].variant.as_deref(), Some("compact"));
}

#[test]
fn a_set_may_not_wear_a_fold_shell() {
    for src in [
        "[views.everything]\nshell = \"sitemap\"\n",
        "[views.everything]\nfrom = \"blog\"\nshell = \"atom\"\n",
        "[shells.llms]\ncommand = \"cat\"\n\
             [views.everything]\nfrom = \"blog\"\nshell = \"llms\"\n",
    ] {
        let e = cfg_err(src);
        assert!(e.contains("[views.everything] wears shell ="), "{e}");
        assert!(e.contains("declares no `path`"), "{e}");
        assert!(e.contains("[views.everything]"), "{e}");
    }
    let c = cfg(
        "[views.everything]\npath = \"/sitemap.xml\"\nshell = \"sitemap\"\n\
             [views.latest]\nfrom = \"blog\"\nlimit = 3\n",
    );
    assert_eq!(c.views["everything"].shell.as_deref(), Some("sitemap"));
    assert!(c.views["latest"].shell.is_none());
    let e = cfg_err("[views.latest]\nfrom = \"blog\"\nshell = \"html\"\n");
    assert!(e.contains("is a map shell"), "{e}");
}

#[test]
fn noindex_is_a_view_declaration_defaulting_to_indexed() {
    let head =
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
                    [schema]\nnoindex = { type = \"bool\" }\n\
                    [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
                    file = [\"{slug}\"]\n";
    let c = Config::from_toml(&format!(
        "{head}[views.blog_index]\npath = \"/blog/\"\nfrom = \"posts\"\nlayout = \"card\"\n\
             [views.tag_index]\npath = \"/t/\"\nfrom = \"posts\"\nlayout = \"card\"\n\
             noindex = true\n"
    ))
    .unwrap();
    c.validate().unwrap();
    assert!(!c.views["blog_index"].route_fields.contains_key("noindex"));
    assert_eq!(
        c.views["tag_index"].route_fields.get("noindex"),
        Some(&toml::Value::Boolean(true))
    );
}

#[test]
fn a_route_noindex_without_schema_is_a_load_error() {
    let e = cfg_err(
        "[views.tag_index]\npath = \"/t/\"\nfrom = \"blog\"\nlayout = \"card\"\n\
             noindex = true\n",
    );
    assert!(e.contains("unknown field `noindex`"), "{e}");
    assert!(e.contains("schema fields"), "{e}");
}

#[test]
fn a_sites_rules_prepend_to_the_inherited_ones() {
    let c = Config::from_toml(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nsource=\"_posts\"\n\
             [[collections.rules]]\nmatch=\"**\"\nroute=\"/writing/{slug}/\"\n",
    )
    .unwrap();
    let rules = &c.collections["posts"].rules;
    assert_eq!(rules[0].route, vec!["/writing/{slug}/"]);
    assert_eq!(
        rules.len(),
        4,
        "the base's own rules (draft pair + post rule) still there, below"
    );
    assert_eq!(
        c.collections["posts"].file,
        vec!["{date.year}-{date.month}-{date.day}-{slug}".to_string()]
    );
}

#[test]
fn a_renamed_collection_replaces_the_inherited_one_over_the_same_source() {
    let c = Config::from_toml(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname=\"notes\"\nsource=\"_posts\"\n",
    )
    .unwrap();
    assert!(c.collections.contains_key("notes"));
    assert!(
        !c.collections.contains_key("posts"),
        "`_posts` would be read twice: {:?}",
        c.collections.keys()
    );
}

#[test]
fn a_named_route_shadows_the_inherited_one_entire() {
    let c = Config::from_toml(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [views.feed]\npath=\"/feed.xml\"\nfrom=\"published\"\nshell=\"atom\"\n",
    )
    .unwrap();
    let feed = &c.views["feed"];
    assert_eq!(feed.route.as_deref(), Some("/feed.xml"));
    assert_eq!(feed.limit, None, "the base's limit = 20 must not leak in");
    assert!(c.views.contains_key("blog_index"));
}

#[test]
fn site_keys_merge_one_at_a_time() {
    let c = Config::from_toml("[site]\ntitle = \"Mine\"\n").unwrap();
    assert_eq!(c.site.title, "Mine");
    assert_eq!(c.site.url, "http://localhost:8080", "inherited");
}

fn merged(base: &str, site: &str) -> toml::Table {
    let b = toml::from_str(base).expect("test base should parse");
    let s = toml::from_str(site).expect("test site should parse");
    match merge_table(b, s, &Config::shape(), &mut Vec::new(), &mut Trace::off()) {
        toml::Value::Table(t) => t,
        v => panic!("merging two tables should give a table: {v:?}"),
    }
}

#[test]
fn a_base_declared_axis_survives_a_site_declaring_a_different_one() {
    let m = merged(
        "[axes.theme]\nvalues = [\"ledger\", \"atlas\"]\nfield = \"theme\"\n",
        "[axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n",
    );
    let axes = m["axes"].as_table().expect("axes is a table");
    assert!(
        axes.contains_key("theme"),
        "the inherited axis was swept away: {axes:?}"
    );
    assert!(axes.contains_key("locale"), "{axes:?}");
}

#[test]
fn a_redeclared_axis_shadows_the_inherited_one_entire() {
    let m = merged(
        "[axes.theme]\nvalues = [\"ledger\", \"atlas\"]\nfield = \"theme\"\n",
        "[axes.theme]\nvalues = [\"ledger\"]\n",
    );
    let theme = m["axes"]["theme"].as_table().expect("the axis is a table");
    assert_eq!(
        theme["values"].as_array().map(Vec::len),
        Some(1),
        "the site's values: {theme:?}"
    );
    assert!(
        !theme.contains_key("field"),
        "the base's `field` leaked into the site's axis: {theme:?}"
    );
}

#[test]
fn a_redeclared_marker_replaces_the_payload_whole() {
    let c = Config::from_toml(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [markers]\n\".noindex\" = { hidden = true }\n",
    )
    .unwrap();
    let payload = &c.markers[".noindex"].0;
    let keys: Vec<&str> = payload.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["hidden"],
        "the base's `noindex = true` composed itself into the site's \
             marker: {payload:?}"
    );
    assert!(c.markers.contains_key(".draft"), "{:?}", c.markers.keys());
}

#[test]
fn declared_views_are_told_apart_from_inherited_ones() {
    let c = Config::from_toml(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [views.feed]\npath=\"/feed.xml\"\nfrom=\"published\"\nshell=\"atom\"\n",
    )
    .unwrap();
    assert!(!c.views["feed"].inherited, "the site wrote this one");
    assert!(c.views["blog_index"].inherited);
}

#[test]
fn an_unknown_extends_names_the_two_that_exist() {
    let e =
        Config::from_toml("extends = \"ledger\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n")
            .unwrap_err()
            .to_string();
    assert!(e.contains("\"default\"") && e.contains("\"none\""), "{e}");
}

#[test]
fn brace_alternatives_expand_in_order() {
    assert_eq!(
        brace_alternatives("index.{md,html}"),
        ["index.md", "index.html"]
    );
    assert_eq!(brace_alternatives("index.md"), ["index.md"]);
}

#[test]
fn content_and_default_content_are_exclusive() {
    let e = Config::from_toml(
        "extends=\"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname=\"entries\"\nsource=\".\"\n\
             [views.r]\npath=\"/r/\"\nfrom=\"entries\"\ncontent=\"a.md\"\n\
             default_content=\"b.md\"\n",
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("Pick which"), "{e}");
}

#[test]
fn a_config_with_no_collections_says_so() {
    let src = "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n";
    let c = Config::from_toml(src).unwrap();
    let e = c.validate().unwrap_err().to_string();
    assert!(e.contains("no collections declared"), "{e}");
    assert!(
        e.contains("[[collections]]"),
        "the error should show the shape: {e}"
    );
}

#[test]
fn order_by_inherits_nearest_wins() {
    let c = cfg("[views.books]\nfrom = \"blog\"\norder_by = \"-month\"\n\
             [views.by_title]\nfrom = \"books\"\norder_by = \"title\"\n\
             [views.newest]\nfrom = \"books\"\nlimit = 1\n");
    assert_eq!(
        c.query("by_title").unwrap().order_by.as_deref(),
        Some("title")
    );
    assert_eq!(
        c.query("newest").unwrap().order_by.as_deref(),
        Some("-month")
    );
}

#[test]
fn a_name_may_not_be_both_a_collection_and_a_query() {
    let e = merge_err("[views.blog]\nfrom = \"blog\"\n");
    assert!(e.contains("one namespace"), "{e}");
}

const TRAIL_CHAIN: &str = "trail = \"monthly_archive\"\n\
         [i18n.tables.months]\n\
         1 = \"January\"\n\
         [views.yearly_archive]\n\
         path = \"/blog/{year}/\"\n\
         from = \"blog\"\n\
         group_by = \"date.year\"\n\
         layout = \"card\"\n\
         title = \"{year}\"\n\
         [views.monthly_archive]\n\
         path = \"/blog/{year}/{month:02}/\"\n\
         from = \"yearly_archive\"\n\
         group_by = \"date.month\"\n\
         layout = \"card\"\n\
         crumb = \"@months[{month}]\"\n";

#[test]
fn a_grouped_routed_trail_validates() {
    cfg(TRAIL_CHAIN);
}

#[test]
fn a_trail_over_nothing_grouped_is_a_load_error() {
    let e = cfg_err(
        "trail = \"flat\"\n\
             [views.flat]\npath = \"/flat/\"\nfrom = \"blog\"\nlayout = \"card\"\ntitle = \"F\"\n",
    );
    assert!(e.contains("subdivision chain"), "{e}");
    assert!(e.contains("Grouped views: "), "the knowns are listed: {e}");
}

#[test]
fn a_trail_level_that_lands_nowhere_is_a_load_error() {
    let e = cfg_err(&TRAIL_CHAIN.replace("path = \"/blog/{year}/\"\n", ""));
    assert!(e.contains("lands at no single `path`"), "{e}");
    assert!(e.contains("yearly_archive > monthly_archive"), "{e}");
}

#[test]
fn a_trail_level_with_no_label_is_a_load_error() {
    let e = cfg_err(&TRAIL_CHAIN.replace("title = \"{year}\"\n", ""));
    assert!(e.contains("neither `crumb` nor `title`"), "{e}");
}

fn serde_keys<T: serde::de::DeserializeOwned>() -> Vec<String> {
    let e = toml::from_str::<T>("no_such_key = 1")
        .err()
        .expect("deny_unknown_fields should reject an invented key")
        .to_string();
    let listed = e
        .split_once("expected ")
        .expect("the error names the fields it knows")
        .1
        .lines()
        .next()
        .expect("the list is on one line");
    let mut keys: Vec<String> = listed
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect();
    keys.sort();
    assert!(!keys.is_empty(), "no fields parsed out of: {e}");
    keys
}

#[test]
fn the_shape_covers_the_config_surface() {
    for (what, shape, serde) in [
        ("Config", Config::shape(), serde_keys::<Config>()),
        (
            "Collection",
            Collection::shape(),
            serde_keys::<Collection>(),
        ),
        ("Site", Site::shape(), serde_keys::<Site>()),
        ("HtmlCfg", HtmlCfg::shape(), serde_keys::<HtmlCfg>()),
        ("HeadCfg", HeadCfg::shape(), serde_keys::<HeadCfg>()),
        ("AttrCfg", AttrCfg::shape(), serde_keys::<AttrCfg>()),
        ("I18nCfg", I18nCfg::shape(), serde_keys::<I18nCfg>()),
        ("LinksCfg", LinksCfg::shape(), serde_keys::<LinksCfg>()),
    ] {
        let mut named: Vec<String> = shape.fields().iter().map(|(k, _)| k.to_string()).collect();
        named.sort();
        assert_eq!(named, serde, "{what}'s shape and its serde keys drifted");
    }
}

#[test]
fn only_the_annotated_keys_have_a_hand_written_law() {
    let hand_written = |shape: &Shape| -> Vec<(String, Law)> {
        shape
            .fields()
            .iter()
            .filter(|(_, s)| matches!(s, Shape::Annotated(..)))
            .map(|(k, s)| (k.to_string(), s.law()))
            .collect()
    };
    assert_eq!(
        hand_written(&Config::shape()),
        [("collections".to_string(), Law::Collections)],
        "a config key merges by a hand-written law"
    );
    assert_eq!(
        hand_written(&Collection::shape()),
        [("rules".to_string(), Law::Prepend)],
        "a collection key merges by a hand-written law"
    );
}

#[test]
fn merge_depths_fall_out_of_the_types() {
    let law = |key: &str| law_of(&Config::shape(), key);
    let collection_law = |key: &str| law_of(&Collection::shape(), key);
    assert_eq!(law("site"), Law::Descend(1));
    assert_eq!(law("axes"), Law::Descend(1));
    assert_eq!(law("links"), Law::Descend(1));
    assert_eq!(law("schema"), Law::Descend(2));
    assert_eq!(law("records"), Law::Descend(2));
    assert_eq!(law("i18n"), Law::Descend(2));
    assert_eq!(law("html"), Law::Descend(3));
    assert_eq!(law("markers"), Law::Descend(1));
    assert_eq!(law("extends"), Law::Atom);
    assert_eq!(law("collections"), Law::Collections);
    assert_eq!(collection_law("rules"), Law::Prepend);
    assert_eq!(
        collection_law("relations"),
        Law::Descend(1),
        "a named relation is a definition"
    );
}

#[derive(Debug)]
struct Field {
    name: &'static str,
    depth: usize,
    table_atom: bool,
}

fn each_struct(shape: &Shape, engine_named: bool, seen: &mut Vec<(Vec<Field>, bool)>) {
    match shape {
        Shape::Atom | Shape::TableAtom => {}
        Shape::Annotated(_, inner) => each_struct(inner, engine_named, seen),
        Shape::Struct(fields) => {
            seen.push((
                fields
                    .iter()
                    .map(|(k, s)| Field {
                        name: k,
                        depth: s.depth(),
                        table_atom: s.is_table_atom(),
                    })
                    .collect(),
                engine_named,
            ));
            for (_, s) in fields {
                each_struct(s, true, seen);
            }
        }
        Shape::Map(value) => each_struct(value, false, seen),
    }
}

fn config_structs() -> Vec<(Vec<Field>, bool)> {
    let mut seen = Vec::new();
    each_struct(&Config::shape(), true, &mut seen);
    each_struct(&Collection::shape(), true, &mut seen);
    seen
}

#[test]
fn a_definition_never_sits_under_an_engine_name() {
    for (fields, engine_named) in config_structs() {
        assert!(
            !engine_named || !fields.is_empty(),
            "an undescribed struct sits under an engine-chosen name: {fields:?}"
        );
    }
}

fn an_atom_a_deeper_sibling_would_split(structs: &[(Vec<Field>, bool)]) -> Option<String> {
    for (fields, _) in structs {
        let deepest = fields.iter().map(|f| f.depth).max().unwrap_or(0);
        for Field {
            name,
            depth,
            table_atom,
        } in fields
        {
            if *depth == deepest {
                continue;
            }
            if *table_atom {
                return Some(format!(
                    "`{name}` is an atom spelled as a TABLE at depth {depth}, beside a \
                         field at {deepest}: `Descend({deepest})` would merge \
                         into it — the atom is the whole value"
                ));
            }
            if *depth != 0 {
                return Some(format!(
                    "`{name}` sits at depth {depth} beside a field at {deepest}: \
                         one `Descend(n)` cannot serve both"
                ));
            }
        }
    }
    None
}

#[test]
fn a_nested_struct_ends_at_one_depth() {
    let mut nested = Vec::new();
    for (_, s) in Config::shape().fields() {
        each_struct(s, true, &mut nested);
    }
    for (_, s) in Collection::shape().fields() {
        each_struct(s, true, &mut nested);
    }
    assert_eq!(an_atom_a_deeper_sibling_would_split(&nested), None);
}

#[test]
fn a_localized_string_beside_a_map_would_be_split() {
    let i18n_with_a_title = Shape::Struct(vec![
        ("default", Shape::Atom),
        ("locales", Shape::Atom),
        ("names", Shape::Map(Box::new(Shape::Atom))),
        ("title", LocalizedStr::shape()),
        ("strings", Shape::Map(Box::new(LocalizedStr::shape()))),
    ]);
    assert_eq!(
        i18n_with_a_title.law(),
        Law::Descend(2),
        "the sibling's law"
    );

    let mut nested = Vec::new();
    each_struct(&i18n_with_a_title, true, &mut nested);
    let msg = an_atom_a_deeper_sibling_would_split(&nested)
        .expect("a table-spelled atom beside a map must trip the invariant");
    assert!(msg.contains("`title`"), "{msg}");

    let base = toml::from_str::<toml::Value>("title = { en = \"Home\" }\n").unwrap();
    let site = toml::from_str::<toml::Value>("title = { fr = \"Accueil\" }\n").unwrap();
    let merged = merge_to_depth(base, site, 2, &mut Vec::new(), &mut Trace::off());
    let title = merged["title"].as_table().expect("a localized string");
    assert_eq!(
        title.keys().collect::<Vec<_>>(),
        ["en", "fr"],
        "the merge composed a LocalizedStr out of two writers"
    );
}

#[test]
fn an_unknown_config_key_is_a_parse_error() {
    for stale in [
        "[sets.published]\nfrom = \"blog\"\n",
        "[routes.blog_index]\nfrom = \"blog\"\npath = \"/blog/\"\n",
        "gitignore = false\n",
        "[collections.relations.related]\nover = \"published\"\n",
        "[collections.relations.related]\nmatch = \"recipes/**\"\n",
        "extensions = [\"png\"]\n",
        "[i18n]\nlocale = \"fr\"\n",
        "[links]\nstrict = true\n",
        "[shells.x]\ncommand = \"c\"\nargs = []\n",
    ] {
        let src = format!(
            "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
                 [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n{stale}"
        );
        let e = Config::from_toml(&src)
            .expect_err("stale spelling should not parse")
            .to_string();
        assert!(e.contains("unknown field"), "{stale} -> {e}");
    }
    for stale in [
        "[views.s]\nover = \"blog\"\n",
        "[views.s]\nfrom = \"blog\"\nfilter = \"!draft\"\n",
        "[views.r]\nfrom = \"blog\"\npath = \"/r/\"\nroute = \"/also/\"\n",
        "[views.s]\nfrom = \"blog\"\nmatch = \"recipes/**\"\n",
    ] {
        let e = cfg_err(stale);
        assert!(e.contains("unknown field"), "{stale} -> {e}");
    }
}

#[test]
fn an_unknown_site_key_is_a_parse_error() {
    for (stale, expected) in [
        ("them = \"ledger\"\n", "unknown field `them`"),
        ("noindex = true\n", "unknown field `noindex`"),
    ] {
        let e = Config::from_toml(&format!(
            "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n{stale}"
        ))
        .expect_err("a stale [site] key should not parse")
        .to_string();
        assert!(e.contains(expected), "{stale} -> {e}");
    }
}
