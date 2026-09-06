use super::*;
use crate::shape::{Law, Shape};

fn cfg(views: &str) -> Config {
    let c = cfg_raw(views);
    c.check_pairing_axis().expect("i18n axis ok");
    c.validate().expect("test config should validate");
    c
}

// `Config::from_toml` would validate every declared profile on the way in.
// This ladder stops short of that so `cfg_err` reaches `validate`'s own
// profile checks.
fn cfg_raw(views: &str) -> Config {
    let mut c: Config = toml::from_str(&cfg_source(views)).expect("test config should parse");
    c.merge_collections()
        .expect("test collections should resolve");
    c.merge_queries()
        .expect("test config sections should merge");
    c
}

// A bare key or a `[[collections.rules]]` table at the head of `views`
// belongs to the `blog` collection. `TRAIL_CHAIN` relies on that.
fn cfg_source(views: &str) -> String {
    format!(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n{views}"
    )
}

fn projected(views: &str, profile: &str) -> Result<Config> {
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

fn cfg_err(views: &str) -> String {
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
fn an_arbitrary_schema_field_is_accepted() {
    let c = cfg("[schema.fields]\nblurb = 'truncate_chars(content, 50)'\n");
    assert!(c.schema_fields().contains_key("blurb"));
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
fn a_collection_takes_its_name_from_its_source_directory() {
    let c = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
             [[collections]]\nname = \"recipes\"\nsource = \"recipes\"\n",
    )
    .unwrap();
    let names: Vec<&str> = c.collections.keys().map(String::as_str).collect();
    assert_eq!(names, vec!["posts", "recipes"]);
}

#[test]
fn a_root_collection_is_named_entries() {
    let c = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"entries\"\nsource = \".\"\n",
    )
    .unwrap();
    assert!(
        c.collections.contains_key("entries"),
        "{:?}",
        c.collections.keys()
    );
}

#[test]
fn an_explicit_name_overrides_the_directory() {
    let c = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"notes\"\nsource = \"_posts\"\n",
    )
    .unwrap();
    assert!(c.collections.contains_key("notes"));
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

/// A layout names a theme fragment. Themes load in grackle-core at build,
/// so the config loader has nothing to check the name against.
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
fn the_flag_family_is_queryable_on_pages() {
    let c = cfg("[views.pages]\nfrom = \"blog\"\nwhere = \"!draft && !hidden && !noindex\"\n");
    let q = c.query("pages").unwrap();
    let mut schema = grackle_model::row_schema();
    for f in ["draft", "hidden", "noindex"] {
        schema.insert(f, grackle_db::filter::Type::Bool);
    }
    grackle_db::filter::Filter::parse(&q.predicate().unwrap(), &schema)
        .expect("!draft && !hidden should type-check against a page");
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
fn links_keys_merge_one_at_a_time() {
    let m = merged(
        "[links]\npolicy = \"loose\"\nreach = \"site\"\n",
        "[links]\npolicy = \"strict\"\n",
    );
    let links = m["links"].as_table().expect("links is a table");
    assert_eq!(
        links.get("policy").and_then(toml::Value::as_str),
        Some("strict"),
        "the nearer writer wins the key: {links:?}"
    );
    assert_eq!(
        links.get("reach").and_then(toml::Value::as_str),
        Some("site"),
        "a key the site never wrote was dropped: {links:?}"
    );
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
fn a_path_scope_conjoins_along_the_chain() {
    let c = cfg(
        "[views.recipes]\nfrom = \"blog\"\nwhere = 'glob(path, \"recipes/**\")'\n\
             [views.desserts]\nfrom = \"recipes\"\n\
             where = 'glob(path, \"**/sweet/**\") && !draft'\n",
    );
    assert_eq!(
        c.query("desserts").unwrap().predicate().unwrap(),
        "(glob(path, \"recipes/**\")) && (glob(path, \"**/sweet/**\") && !draft)"
    );
    assert_eq!(
        c.query("recipes").unwrap().predicate().unwrap(),
        "glob(path, \"recipes/**\")"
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
fn a_trail_naming_no_view_is_a_load_error() {
    let e = cfg_err(&TRAIL_CHAIN.replace("monthly_archive\"\n", "montly_archive\"\n"));
    assert!(e.contains("is not a declared view"), "{e}");
    assert!(e.contains("monthly_archive"), "the knowns are listed: {e}");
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

/// The field names serde accepts for `T`, read out of its own
/// unknown-field error. The wording is serde's, so a release that rewords
/// it fails every shape test below.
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

/// `every_config_field_is_listed` in types.rs makes a new `Config` field a
/// compile error until it is listed there. This test catches one missing
/// from `shape()`.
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

/// A definition has no described fields and merges whole under a map key.
/// Under a struct field its own law is `Descend(1)`, and `merge_to_depth`
/// would patch it key by key.
#[test]
fn a_definition_never_sits_under_an_engine_name() {
    for (fields, engine_named) in config_structs() {
        assert!(
            !engine_named || !fields.is_empty(),
            "an undescribed struct sits under an engine-chosen name: {fields:?}"
        );
    }
}

/// A struct's law is `Descend` to its deepest field. `merge_to_depth`
/// returns a non-table whole at any depth, so a scalar beside a deeper
/// sibling is safe. A table-spelled atom or a shallower struct is still a
/// table when depth remains, and would merge key by key.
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

/// The top level is exempt: `merge_table` reads a law per `Config` key.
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

/// A stray view key lands in `route_fields` and fails at validate. Every
/// other table is `deny_unknown_fields` at parse.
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

const PROFILE_VIEWS: &str = "[schema]\nhidden = { type = \"bool\" }\n\
         [views.published]\nfrom = \"blog\"\nwhere = \"!hidden\"\n\
         [views.blog_index]\npath = \"/blog/\"\nfrom = \"published\"\nlayout = \"card\"\n";

#[test]
fn the_fence_refuses_what_a_profile_may_not_write() {
    let ok = format!(
        "{PROFILE_VIEWS}[profiles.p.site]\nurl = \"https://drafts.example.com\"\n\
             [profiles.p.axes.look]\nfield = \"look\"\nvalues = [\"plain\"]\n\
             [profiles.p.widgets]\nnote = \"<aside>{{body}}</aside>\"\n"
    );
    let c = projected(&ok, "p").expect("site, axes and widgets are projectable");
    assert_eq!(c.site.url, "https://drafts.example.com");
    assert!(c.axes.contains_key("look") && c.widgets.contains_key("note"));

    let e = cfg_err(&format!(
        "{PROFILE_VIEWS}[[profiles.p.collections]]\nname = \"x\"\n"
    ));
    assert!(e.contains("[profiles.p.collections]"), "{e}");
    assert!(e.contains("never changes what loads"), "{e}");
    assert!(e.contains("identical under every profile"), "{e}");
    assert!(e.contains("site, html, views"), "the knowns: {e}");
    for key in ["schema", "markers", "extends", "root", "links"] {
        let e = cfg_err(&format!("{PROFILE_VIEWS}[profiles.p]\n{key} = \"x\"\n"));
        assert!(e.contains("never changes what loads"), "{key}: {e}");
    }

    let e = cfg_err(&format!(
        "{PROFILE_VIEWS}[profiles.p.profiles.q.site]\nurl = \"u\"\n"
    ));
    assert!(e.contains("never contains profiles"), "{e}");

    let e = cfg_err(&format!("{PROFILE_VIEWS}[profiles.p]\nnosuch = 1\n"));
    assert!(e.contains("names no config key"), "{e}");
}

#[test]
fn the_fence_classifies_every_top_level_key() {
    let shape = Config::shape();
    let keys: Vec<&str> = shape.fields().iter().map(|(k, _)| *k).collect();
    for k in &keys {
        let projectable = PROJECTABLE.contains(k);
        assert!(
            projectable != NOT_PROJECTABLE.contains(k),
            "{k} is on both sides of the fence, or on neither"
        );
    }
    for k in PROJECTABLE.iter().chain(NOT_PROJECTABLE) {
        assert!(
            keys.contains(k),
            "the fence names {k}, which is no config key"
        );
    }
    assert!(!keys.contains(&FORCE));
}

#[test]
fn a_bag_patches_per_key_and_a_definition_replaces_whole() {
    let views = "[schema]\nhidden = { type = \"bool\" }\n\
             [views.published]\nfrom = \"blog\"\nwhere = \"!hidden\"\norder_by = \"-date\"\n";
    let c = projected(
        &format!("{views}[profiles.p.site]\nurl = \"https://drafts.example.com\"\n"),
        "p",
    )
    .expect("a bag patches");
    assert_eq!(c.site.url, "https://drafts.example.com");
    assert_eq!(c.site.title, "t", "the rest of the bag stands");

    let c = projected(
        &format!("{views}[profiles.p.views.published]\nfrom = \"blog\"\nwhere = \"true\"\n"),
        "p",
    )
    .expect("a restatement is a whole definition");
    assert_eq!(c.views["published"].filter.as_deref(), Some("true"));
    assert_eq!(
        c.views["published"].order_by, None,
        "the site's `order_by` is not half-inherited: the definition is the atom"
    );
}

#[test]
fn the_old_profile_spellings_name_the_new_ones() {
    for old in ["noindex = true", "noindex = false"] {
        let e = cfg_err(&format!(
            "[schema]\nnoindex = {{ type = \"bool\" }}\n[profiles.drafts]\n{old}\n"
        ));
        assert!(e.contains("no longer a profile key"), "{e}");
        assert!(e.contains("[profiles.drafts.force]"), "{e}");
        assert!(e.contains("noindex = true"), "the new spelling: {e}");
    }
    let e = cfg_err("[profiles.drafts]\nurl = \"https://drafts.example.com\"\n");
    assert!(e.contains("no longer a profile key of its own"), "{e}");
    assert!(e.contains("[profiles.drafts.site]"), "{e}");
    assert!(e.contains("url = "), "the new spelling: {e}");
}

const BASE_LEANING: &str = "root = \".\"\n[site]\nurl = \"u\"\n";

/// `from_toml_profile` re-parses the site's own text for an error with a
/// span, and keeps it only when its message matches the merged parse. This
/// site takes `title` and `author` from the base, so the re-parse fails on
/// `missing field` instead.
#[test]
fn a_re_parse_that_changes_the_subject_does_not_speak() {
    let e = Config::from_toml_profile(
        // A stray view key fails at validate, past the re-parse. A `[site]`
        // key fails in the deserializer.
        &format!("{BASE_LEANING}[profiles.q.site]\nnosuch = 1\n"),
        Some("q"),
    )
    .expect_err("unknown site key")
    .to_string();
    assert!(e.contains("unknown field `nosuch`"), "the real error: {e}");
    assert!(
        !e.contains("missing field"),
        "the site's own text is short of base-supplied keys; that is not an error: {e}"
    );
}

#[test]
fn a_genuine_error_in_the_sites_own_text_keeps_its_span() {
    let e = Config::from_toml(&format!("{BASE_LEANING}nope = 1\n"))
        .expect_err("`nope` is not a `[site]` key")
        .to_string();
    assert!(e.contains("unknown field `nope`"), "{e}");
    assert!(e.contains("line 4"), "the span is the point: {e}");
}

#[test]
fn a_site_that_leans_on_the_base_for_site_keys_loads() {
    let text = format!("{BASE_LEANING}[profiles.q.site]\ntitle = \"drafts\"\n");
    let plain = Config::from_toml(&text).expect("the base supplies title and author");
    assert_eq!(plain.site.title, "A grackle site");
    assert_eq!(plain.site.author, "");
    let projected =
        Config::from_toml_profile(&text, Some("q")).expect("and the overlay patches one key");
    assert_eq!(projected.site.title, "drafts");
    assert_eq!(projected.site.author, "");
}

#[test]
fn a_profile_filter_may_mix_builtins_and_declared_fields() {
    let c = projected(
        &format!(
            "{PROFILE_VIEWS}[profiles.p.views.published]\nfrom = \"blog\"\n\
                 where = 'title != \"\" && !hidden'\n"
        ),
        "p",
    )
    .expect("one vocabulary, not two");
    assert_eq!(
        c.views["published"].filter.as_deref(),
        Some("title != \"\" && !hidden")
    );
    assert_eq!(c.views["published"].filter_profile.as_deref(), Some("p"));
}

#[test]
fn a_profile_filter_takes_the_patched_views_own_vocabulary() {
    let c = cfg_raw(&format!(
        "{PROFILE_VIEWS}\
             [[collections]]\nname = \"pics\"\n\
             [views.gallery]\nfrom = \"pics\"\n\
             [views.sitemap]\npath = \"/sitemap.xml\"\nshell = \"sitemap\"\n"
    ));
    let rows = c.view_filter_schema("published");
    assert!(rows.contains_key("title") && rows.contains_key("hidden"));
    assert!(!rows.contains_key("rows"), "a row has no member count");

    let routes = c.view_filter_schema("sitemap");
    assert!(routes.contains_key("rows") && routes.contains_key("hidden"));
    assert!(!routes.contains_key("title"), "a route has no title");

    let objects = c.view_filter_schema("gallery");
    assert!(
        objects.contains_key("image.width"),
        "an object has dimensions"
    );
    assert!(objects.contains_key("hidden"), "and the declared fields");

    use grackle_db::filter::Type;
    // `dir` is the row's directory on a row and a directory flag on a route.
    assert_eq!(rows.get("dir"), Some(&Type::Str));
    assert_eq!(routes.get("dir"), Some(&Type::Bool));

    projected(
        &format!(
            "{PROFILE_VIEWS}[views.sitemap]\npath = \"/sitemap.xml\"\n\
                 shell = \"sitemap\"\n\
                 [profiles.p.views.sitemap]\npath = \"/sitemap.xml\"\n\
                 shell = \"sitemap\"\nwhere = 'collection == \"posts\" && !hidden'\n"
        ),
        "p",
    )
    .expect("an all-outputs fold reads routes");
}

#[test]
fn an_unknown_name_in_a_profile_filter_is_deferred_not_rejected() {
    let c = projected(
        &format!(
            "{PROFILE_VIEWS}[profiles.p.views.published]\nfrom = \"blog\"\nwhere = \"!cover\"\n"
        ),
        "p",
    )
    .expect("`cover` may yet be a positional declaration");
    assert_eq!(c.views["published"].filter.as_deref(), Some("!cover"));
}

#[test]
fn a_profile_filter_that_does_not_type_check_is_caught_at_load() {
    let e = format!(
        "{:#}",
        projected(
            &format!(
                "{PROFILE_VIEWS}[profiles.p.views.published]\nfrom = \"blog\"\n\
                     where = 'title > 3'\n"
            ),
            "p",
        )
        .expect_err("a string is not an int")
    );
    assert!(e.contains("profile p"), "names the profile: {e}");
    assert!(e.contains("view published"), "names the view: {e}");
}

#[test]
fn a_misplaced_profile_entry_collides_in_the_one_namespace() {
    let ok = projected(
        &format!(
            "{PROFILE_VIEWS}[profiles.p.views.published]\nfrom = \"blog\"\nwhere = \"!hidden\"\n\
                 [profiles.p.views.blog_index]\npath = \"/blog/\"\nfrom = \"published\"\n\
                 layout = \"card\"\nwhere = 'title != \"\"'\n"
        ),
        "p",
    )
    .expect("both are where they belong");
    assert_eq!(ok.views["published"].filter.as_deref(), Some("!hidden"));
    assert_eq!(
        ok.views["blog_index"].filter.as_deref(),
        Some("title != \"\"")
    );
}

#[test]
fn a_broken_overlay_fails_a_load_that_never_applies_it() {
    let e = format!(
        "{:#}",
        Config::from_toml(&cfg_source(&format!(
            "{PROFILE_VIEWS}[profiles.staging.views.publised]\nwhere = \"!hidden\"\n"
        )))
        .expect_err("a set with no `from` is not a set")
    );
    assert!(e.contains("profile staging"), "names the profile: {e}");
    assert!(e.contains("checked at every load"), "and why: {e}");
    assert!(e.contains("no `from`"), "{e}");

    let c = projected(
        &format!(
            "{PROFILE_VIEWS}[profiles.staging.views.drafts_only]\nfrom = \"blog\"\n\
                 where = \"hidden\"\n"
        ),
        "staging",
    )
    .expect("a profile may add a set");
    assert_eq!(c.views["drafts_only"].filter.as_deref(), Some("hidden"));
    assert!(!c.views["drafts_only"].inherited);
}

#[test]
fn checking_every_profile_leaves_the_correct_ones_alone() {
    let plain = Config::from_toml(&cfg_source(PROFILE_VIEWS)).expect("no profiles, no checks");
    assert!(plain.profiles.is_empty());

    let declared = format!(
        "{PROFILE_VIEWS}[profiles.drafts.force]\nhidden = false\n\
             [profiles.drafts.views.published]\nfrom = \"blog\"\nwhere = \"true\"\n"
    );
    let both = Config::from_toml(&cfg_source(&declared)).expect("declared, not applied");
    assert_eq!(
        both.views["published"].filter.as_deref(),
        Some("!hidden"),
        "the default projection is the config exactly as written"
    );
    assert!(both.forced.is_empty(), "nothing is forced until applied");
    let applied = projected(&declared, "drafts").expect("as declared");
    assert_eq!(applied.views["published"].filter.as_deref(), Some("true"));
    assert_eq!(applied.forced["hidden"], toml::Value::Boolean(false));

    let dev = projected(&declared, "dev").expect("dev is implicit");
    assert!(!dev.profiles.contains_key("dev"));
    assert_eq!(dev.profile.as_deref(), Some("dev"));
    assert_eq!(dev.views["published"].filter.as_deref(), Some("!hidden"));
    assert!(dev.views["published"].filter_profile.is_none());

    let e = format!(
        "{:#}",
        Config::from_toml_profile(&cfg_source(&declared), Some("stagin"))
            .expect_err("a typo is not a projection")
    );
    assert!(e.contains("unknown profile \"stagin\""), "{e}");
    assert!(e.contains("declared: dev, drafts"), "{e}");
}

/// A config whose `default_content` path was cleared, as `resolve_default_content`
/// does when the offered file exists without a `{% view %}` tag, still routes.
#[test]
fn a_declined_default_content_route_is_still_a_route() {
    let mut c = cfg_raw(
        "[views.home]\npath = \"/\"\nfrom = \"blog\"\nlayout = \"card\"\n\
             default_content = \"index.md\"\n",
    );
    let v = c.views.get_mut("home").expect("declared");
    v.route = None;
    v.routes.clear();
    assert!(!v.is_materialized());
    assert!(
        !c.views["home"].declared_query_only,
        "a route with no path left is still a route"
    );
}

/// Regression: a profile-level `noindex` key once replaced
/// `[html.head.meta] robots` with a constant, and the site's own expression
/// was lost.
#[test]
fn a_forced_field_leaves_the_sites_robots_expression_alone() {
    let site = "[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n";
    let inherited = Config::from_toml_profile(
        &format!("root = \".\"\n{site}[profiles.drafts.force]\nnoindex = true\n"),
        Some("drafts"),
    )
    .expect("a base-inheriting config");
    assert_eq!(
        inherited.html.head.meta["robots"], "noindex ? \"noindex,follow\" : \"\"",
        "the base's expression, untouched: it evaluates the forced field"
    );

    let own = Config::from_toml_profile(
        &format!(
            "root = \".\"\n{site}[profiles.drafts.force]\nnoindex = true\n\
                 [html.head.meta]\nrobots = 'noindex ? \"noindex,nofollow\" : \"index,follow\"'\n"
        ),
        Some("drafts"),
    )
    .expect("a site may write its own robots expression");
    assert_eq!(
        own.html.head.meta["robots"], "noindex ? \"noindex,nofollow\" : \"index,follow\"",
        "an editorial policy its author spelled out is not a profile's to \
             replace: it answers the forced fact its own way"
    );
    assert_eq!(own.forced["noindex"], toml::Value::Boolean(true));
}

#[test]
fn a_forced_field_is_declared_and_typed_for_every_profile() {
    const S: &str = "[schema]\nnoindex = { type = \"bool\" }\n";

    let e = cfg_err(&format!(
        "{S}[profiles.staging.force]\nnosuchfield = true\n"
    ));
    assert!(e.contains("profile staging"), "names the profile: {e}");
    assert!(e.contains("[profiles.staging.force] nosuchfield"), "{e}");
    assert!(e.contains("declared in the site's own [schema]"), "{e}");
    assert!(e.contains("declared fields: noindex"), "the knowns: {e}");

    let e = cfg_err(&format!("{S}[profiles.staging.force]\nnoindex = \"yes\"\n"));
    assert!(e.contains("[profiles.staging.force]"), "{e}");
    assert!(e.contains("declared bool"), "{e}");

    let e = cfg_err(&format!("{S}[profiles.staging]\nforce = 3\n"));
    assert!(e.contains("[profiles.staging.force] is a table"), "{e}");

    let ok = cfg(&format!("{S}[profiles.staging.force]\nnoindex = true\n"));
    assert!(ok.forced.is_empty(), "nothing is forced until applied");
}

#[test]
fn unknown_from_is_an_error() {
    let c = cfg("[views.latest]\nfrom = \"pubished\"\nlimit = 3\n");
    let e = c.query("latest").unwrap_err().to_string();
    assert!(
        e.contains("neither a collection nor a view"),
        "unexpected error: {e}"
    );
    // `whose_from` adds these notes for an inherited view or one reached
    // through another view's `from`. A site's own view gets neither.
    assert!(!e.contains("inherited from the base config"), "{e}");
    assert!(!e.contains("reached from"), "{e}");
}

#[test]
fn cyclic_chain_terminates() {
    let c = cfg("[views.a]\nfrom = \"b\"\n\n[views.b]\nfrom = \"a\"\n");
    let e = c.query("a").unwrap_err().to_string();
    assert!(e.contains("cyclic"), "unexpected error: {e}");
    assert_eq!(c.from_cycle("a"), Some("a"));
    assert_eq!(c.from_cycle("blog"), None);
}

/// `grouped_chain` walked the cycle forever, so `Config::load` never returned.
#[test]
fn a_cyclic_trail_is_refused() {
    let e = cfg_err("trail = \"a\"\n[views.a]\nfrom = \"b\"\n[views.b]\nfrom = \"a\"\n");
    assert!(e.contains("cyclic `from` chain at \"a\""), "{e}");
}

/// `[i18n] axis` defaults to "locale" in serde, so the axis pairs under
/// `extends = "none"` with no `[i18n]` table.
#[test]
fn a_locale_axis_is_the_pairing_axis_by_default() {
    let c = cfg("[axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n");
    assert_eq!(c.pairing_canonical(), Some("en"));
    let (name, axis) = c.pairing_axis().expect("locale axis");
    assert_eq!(name, "locale");
    assert_eq!(axis.values, ["en", "fr"]);

    let off = cfg("");
    assert_eq!(off.pairing_canonical(), None);
    assert!(off.pairing_axis().is_none());
}

#[test]
fn i18n_axis_need_not_be_named_locale() {
    let c = cfg(
        "[i18n]\naxis = \"lang\"\n\n[axes.lang]\nvalues = [\"en\", \"fr\"]\nfield = \"lang\"\n",
    );
    let (name, axis) = c.pairing_axis().expect("lang axis");
    assert_eq!(name, "lang");
    assert_eq!(axis.field, "lang");
    assert_eq!(c.pairing_canonical(), Some("en"));
    assert_eq!(axis.values, ["en", "fr"]);
}

#[test]
fn string_hierarchy_resolves() {
    let c = cfg("[views.a]\nfrom = \"posts\"\ntitle = \"@kitchen\"\n\n\
             [views.b]\nfrom = \"posts\"\ntitle = \"Inline wins\"\ncrumb = \"@@literal-at\"\n\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\n\
             [i18n.strings]\nkitchen = { en = \"Kitchen\", fr = \"Cuisine\" }\n\
             home = { en = \"Home\", fr = \"Accueil\" }\n");
    let t = c.views["a"].title.as_ref().unwrap();
    assert_eq!(c.i18n_text(t, "en"), "Kitchen");
    assert_eq!(c.i18n_text(t, "fr"), "Cuisine");
    let t = c.views["b"].title.as_ref().unwrap();
    assert_eq!(c.i18n_text(t, "fr"), "Inline wins");
    let t = c.views["b"].crumb.as_ref().unwrap();
    assert_eq!(c.i18n_text(t, "en"), "@literal-at");
    assert_eq!(c.i18n_string("home", "fr"), "Accueil");
    assert_eq!(c.i18n_string("related", "fr"), "");
}

#[test]
fn i18n_tables_resolve_and_merge() {
    let c = Config::from_toml(
        "[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n",
    )
    .unwrap();
    c.validate().unwrap();
    assert_eq!(c.i18n_table("months", "1", "en"), "January");
    assert_eq!(c.i18n_table("months", "7", "en"), "July");
    assert_eq!(c.i18n_table("months", "13", "en"), "");
    assert_eq!(c.i18n_string("home", "en"), "Home");

    let c = Config::from_toml(
        "[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
         [i18n.tables.months]\n7 = { en = \"July\", fr = \"juillet\" }\n",
    )
    .unwrap();
    c.validate().unwrap();
    assert_eq!(c.i18n_table("months", "1", "en"), "");
    assert_eq!(c.i18n_table("months", "7", "fr"), "juillet");
    assert_eq!(c.i18n_table("months", "7", "en"), "July");
}

#[test]
fn render_localized_resolves_table_refs() {
    let c = Config::from_toml(
        "[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
         [i18n.tables.months]\n7 = { en = \"July\", fr = \"juillet\" }\n",
    )
    .unwrap();
    let get = |tok: &str| match tok {
        "month" => Some("07".into()),
        "year" => Some("2022".into()),
        _ => None,
    };
    let crumb = LocalizedStr::One("@months[{month}]".into());
    assert_eq!(c.render_localized(&crumb, "fr", &get).unwrap(), "juillet");
    let title = LocalizedStr::One("{year} @months[{month}]".into());
    assert_eq!(c.render_localized(&title, "en", &get).unwrap(), "2022 July");
    let lit = LocalizedStr::One("@@months[{month}]".into());
    assert_eq!(c.render_localized(&lit, "en", &get).unwrap(), "@months[07]");
}

#[test]
fn format_date_expands_medium_date_template() {
    let c = Config::from_toml(
        "[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n",
    )
    .unwrap();
    let d = chrono::NaiveDate::from_ymd_opt(2022, 3, 16).unwrap();
    assert_eq!(c.format_date(d, "medium_date", "en"), "16 March 2022");
    assert_eq!(c.format_date(d, "short_date", "en"), "16 Mar 2022");
    assert_eq!(c.format_date(d, "long_date", "en"), "March 16, 2022");
    let c = Config::from_toml(
        "[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
         [i18n.strings]\nmedium_date = \"{day} @months[{month}] {year}\"\n\
         [i18n.tables.months]\n3 = { en = \"March\", fr = \"mars\" }\n",
    )
    .unwrap();
    assert_eq!(c.format_date(d, "medium_date", "fr"), "16 mars 2022");
}

#[test]
fn unknown_i18n_table_ref_is_a_load_error() {
    let e = cfg_err(
        "[axes.locale]\nvalues = [\"en\"]\nfield = \"locale\"\n\
         [views.x]\npath = \"/x/\"\nfrom = \"blog\"\n\
         group_by = \"date.month\"\ncrumb = \"@nope[{month}]\"\n",
    );
    assert!(e.contains("@nope"), "{e}");
    assert!(
        e.contains("names no table") || e.contains("no table"),
        "{e}"
    );
}

#[test]
fn i18n_table_member_maps_are_checked() {
    let e = cfg_err(
        "[axes.locale]\nvalues = [\"en\"]\nfield = \"locale\"\n\
         [i18n.tables.months]\n1 = { en = \"January\", fr = \"janvier\" }\n",
    );
    assert!(e.contains("i18n.tables.months.1"), "{e}");
    assert!(e.contains("fr"), "{e}");
}

#[test]
fn extends_none_has_no_i18n_vocabulary() {
    let c = cfg("");
    assert_eq!(c.i18n_string("home", "en"), "");
    assert_eq!(c.i18n_table("months", "1", "en"), "");
}

#[test]
fn string_hierarchy_fails_loud() {
    let e = cfg_err("[views.a]\nfrom = \"posts\"\ntitle = \"@nope\"\n");
    assert!(e.contains("names no string"), "{e}");
    let e = cfg_err("[i18n.strings]\nhom = \"Home\"\n");
    assert!(e.contains("unused string"), "{e}");
    let e = cfg_err(
        "[views.a]\nfrom = \"posts\"\ntitle = \"@x\"\n\n[i18n.strings]\nx = \"@y\"\ny = \"z\"\n",
    );
    assert!(e.contains("no chains"), "{e}");
}

/// Both names read by code were called unused, so neither could be labelled.
#[test]
fn a_view_or_relation_name_is_a_string_key() {
    let c = cfg("[views.notes]\nfrom = \"blog\"\n\n[i18n.strings]\nnotes = \"Notes\"\n");
    assert_eq!(c.i18n_string("notes", ""), "Notes");
    let c = cfg("[collections.relations.seealso]\nfrom = \"blog\"\n\n\
         [i18n.strings]\nseealso = \"See also\"\n");
    assert_eq!(c.i18n_string("seealso", ""), "See also");
}

#[test]
fn an_i18n_name_must_name_a_declared_locale() {
    let c = cfg(
        "[axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\n\
             [i18n.names]\nen = \"English\"\nfr = \"Français\"\n",
    );
    assert_eq!(c.i18n.name_of("fr"), "Français");
    assert_eq!(c.i18n.name_of("en"), "English");
    let e =
            cfg_err("[axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\n[i18n.names]\nfr_CA = \"Français canadien\"\n");
    assert!(e.contains("fr_CA"), "{e}");
    assert!(e.contains("\"en\""), "the default is named: {e}");
    assert!(e.contains("\"fr\""), "the knowns are named: {e}");
    let e = cfg_err("[i18n.names]\nfr = \"Français\"\n");
    assert!(e.contains("\"fr\""), "{e}");
    assert!(e.contains("[]"), "no axis means no known members: {e}");
}

#[test]
fn records_default_to_id() {
    let c = cfg(
            "[records.tags.contes]\nslug = \"fairy-tales\"\nname = { en = \"Fairy tales\", fr = \"Contes\" }\n\n\
             [records.course.dinner]\nintro = \"Sure to please!\"\n\n[axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n",
        );
    assert_eq!(c.record_slug("tags", "contes"), "fairy-tales");
    assert_eq!(c.record_slug("tags", "rust"), "rust");
    assert_eq!(c.record_name("tags", "contes", "fr"), "Contes");
    assert_eq!(c.record_name("tags", "contes", "en"), "Fairy tales");
    assert_eq!(c.record_name("tags", "contes", "de"), "Fairy tales");
    assert_eq!(c.record_name("tags", "rust", "fr"), "rust");
    assert_eq!(c.record_slug("course", "dinner"), "dinner");
    assert_eq!(c.record_name("course", "dinner", "fr"), "dinner");
    let i = c
        .record("course", "dinner")
        .unwrap()
        .intro
        .as_ref()
        .unwrap();
    assert_eq!(c.i18n_text(i, "en"), "Sure to please!");
}

#[test]
fn an_archive_route_may_consume_an_axis() {
    let c = cfg(
        "[[collections.rules]]\nmatch = \"**\"\nroute = \"/{slug}/\"\n\
             [schema]\ntags = { type = \"list\" }\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [views.tag_index]\n\
             paths = [\"/{axis:locale}/blog/tags/{key}/\", \"/blog/tags/{key}/\"]\n\
             from = \"blog\"\ngroup_by = \"tags\"\nlayout = \"card\"\n",
    );
    assert_eq!(
        c.archive_url("tags", "rust", "fr").as_deref(),
        Some("/fr/blog/tags/rust/")
    );
    assert_eq!(
        c.archive_url("tags", "rust", "en").as_deref(),
        Some("/blog/tags/rust/")
    );
}

fn effective(site: &str) -> String {
    let printed =
        Config::effective_toml(site, "test", None).expect("the effective config should print");
    printed
        .lines()
        .skip_while(|l| l.starts_with('#') || l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn provenance_of(printed: &str, key: &str) -> String {
    printed
        .lines()
        .find(|l| l.trim_start().starts_with(key))
        .unwrap_or_else(|| panic!("no line for {key} in:\n{printed}"))
        .to_string()
}

#[test]
fn a_shadowed_registry_entry_reads_as_one_atom_from_the_site() {
    let out = effective(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [views.feed]\npath=\"/feed.xml\"\nfrom=\"published\"\nshell=\"atom\"\n",
    );
    assert!(
        provenance_of(&out, "[views.feed]").contains("# site over base, whole"),
        "{out}"
    );
    assert!(
        !out.contains("limit = 20"),
        "the base's feed entry survived the shadow:\n{out}"
    );
    assert_eq!(
        provenance_of(&out, "path = \"/feed.xml\""),
        "path = \"/feed.xml\""
    );
    assert!(
        provenance_of(&out, "[views.home]").contains("# base, whole"),
        "{out}"
    );
}

#[test]
fn a_merged_bag_shows_its_sources_key_by_key() {
    let out = effective("[site]\ntitle = \"Mine\"\nemail = \"me@example.com\"\n");
    assert!(
        provenance_of(&out, "title =").contains("# site over base"),
        "{out}"
    );
    assert!(provenance_of(&out, "email =").contains("# site"), "{out}");
    assert!(provenance_of(&out, "url =").ends_with("# base"), "{out}");
    assert!(
        provenance_of(&out, "author =").ends_with("# base"),
        "the base's empty author is still the base's:\n{out}"
    );
}

#[test]
fn an_untouched_table_is_all_base() {
    let out = effective("[site]\ntitle = \"Mine\"\n");
    for m in ["\".draft\"", "\".hidden\"", "\".noindex\""] {
        assert!(
            provenance_of(&out, m).contains("# base, whole"),
            "{m} in:\n{out}"
        );
    }
    assert!(
        provenance_of(&out, "[views.blog_index]").contains("# base, whole"),
        "{out}"
    );
    assert!(
        provenance_of(&out, "root =").ends_with("# default"),
        "{out}"
    );
}

#[test]
fn prepended_rules_carry_provenance_per_rule() {
    let out = effective(
        "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
             [[collections.rules]]\nmatch = \"drafts/**\"\nroute = \"/d/{slug}/\"\n",
    );
    let posts = out
        .split("\n[[collections]]")
        .find(|c| c.contains("source = \"_posts\""))
        .unwrap_or_else(|| panic!("no posts collection in:\n{out}"));
    let rules: Vec<&str> = posts
        .lines()
        .filter(|l| l.starts_with("[[collections.rules]]"))
        .collect();
    assert_eq!(rules.len(), 4, "site rule + the base's three:\n{out}");
    assert!(rules[0].contains("# site, whole"), "{out}");
    assert!(rules[1].contains("# base, whole"), "{out}");
    assert!(
        out.contains("match = \"drafts/**\""),
        "the site's rule is first:\n{out}"
    );
}

#[test]
fn an_uninheriting_site_owns_every_key() {
    let out = effective(
        "extends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [views.mine]\nfrom = \"posts\"\nwhere = \"!draft\"\norder_by = \"-date\"\n\
             [markers]\n\".x\" = { draft = true }\n",
    );
    for (key, want) in [
        ("extends =", "# site"),
        ("url =", "# site"),
        ("[views.mine]", "# site, whole"),
        ("\".x\"", "# site, whole"),
    ] {
        assert!(provenance_of(&out, key).contains(want), "{key} in:\n{out}");
    }
    assert!(!out.contains("# base"), "nothing was inherited:\n{out}");
}

#[test]
fn printing_the_merged_config_loses_nothing() {
    for site in [
        "",
        "[site]\ntitle = \"Mine\"\n",
        "extends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n",
        "root = \"..\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
             [collections.schema]\ncover = { type = \"image\" }\n\
             [[collections.rules]]\nmatch = \"**\"\ndefaults = { layout = \"post\" }\n\
             [collections.relations.related]\nfrom = \"published\"\nlimit = 3\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [html.head.meta]\n\"apple-title\" = 'site.title'\n\
             [i18n.strings]\nhome = { en = \"Home\", fr = \"Accueil\" }\n\
             [records.course.dinner]\nname = { en = \"Dinner\", fr = \"Dîner\" }\n\
             [widgets]\nnote = \"<aside>{body}</aside>\"\n",
    ] {
        let printed = Config::effective_toml(site, "test", None).expect("prints");
        let back: toml::Value = toml::from_str(&printed)
            .unwrap_or_else(|e| panic!("the printed config is not TOML: {e}\n{printed}"));

        let value: toml::Value = toml::from_str(site).unwrap();
        let mut want = match Config::extends_of(&value).unwrap() {
            true => merge_base(value).unwrap(),
            false => value,
        };
        let t = want.as_table_mut().unwrap();
        for (k, v) in engine_defaults() {
            if !t.contains_key(k) {
                t.insert(k.to_string(), v);
            }
        }
        assert_eq!(back, want, "printed:\n{printed}");
    }
}

#[test]
fn a_quoted_key_stays_quoted_in_a_table_header() {
    let site = "[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n[markers]\n\
                    \".archive\" = { noindex = true, hidden = true, draft = true, layout = \"post\" }\n";
    let out = effective(site);
    assert!(out.contains("[markers.\".archive\"]"), "{out}");
    toml::from_str::<toml::Value>(&Config::effective_toml(site, "t", None).unwrap())
        .expect("a quoted header must parse");
}

#[test]
fn a_map_shell_on_a_view_is_an_arity_error() {
    for map in crate::shell::MAP {
        let e = cfg_err(&format!(
            "[views.feed]\npath = \"/f.xml\"\nfrom = \"blog\"\nshell = \"{map}\"\n"
        ));
        assert!(e.contains("is a map shell"), "{map}: {e}");
        assert!(e.contains("wraps ONE output"), "{map}: {e}");
        assert!(e.contains("atom, sitemap, search"), "{map}: {e}");
    }
    for fold in crate::shell::FOLD {
        cfg_raw(&format!(
            "[views.feed]\npath = \"/f.xml\"\nfrom = \"blog\"\nshell = \"{fold}\"\n"
        ))
        .validate()
        .unwrap_or_else(|e| panic!("{fold} is a fold shell: {e:#}"));
    }
    cfg_raw(
        "[shells.llms]\ncommand = \"c\"\n\
             [views.feed]\npath = \"/f.txt\"\nfrom = \"blog\"\nshell = \"llms\"\n",
    )
    .validate()
    .expect("a registered script shell is a fold");
    for stale in ["none", "light"] {
        let e = cfg_err(&format!(
            "[views.feed]\npath = \"/f.xml\"\nfrom = \"blog\"\nshell = \"{stale}\"\n"
        ));
        assert!(e.contains("unknown shell"), "{stale}: {e}");
    }
}

#[test]
fn an_axis_over_shell_takes_map_shells_only() {
    let e = cfg_err("[axes.serialization]\nvalues = [\"html\", \"atom\"]\nfield = \"shell\"\n");
    assert!(e.contains("spends the `shell` field"), "{e}");
    assert!(e.contains("fold shell"), "{e}");
    let e = cfg_err("[axes.s]\nvalues = [\"html\", \"light\"]\nfield = \"shell\"\n");
    assert!(e.contains("not a map shell"), "{e}");
    cfg_raw("[axes.s]\nvalues = [\"html\", \"light_html\"]\nfield = \"shell\"\n")
        .validate()
        .expect("map shells are what a member leaves through");
    cfg_raw("[axes.t]\nvalues = [\"default\", \"ledger:dark\"]\nfield = \"theme\"\n")
        .validate()
        .expect("a theme axis is not a shell axis");
}

#[test]
fn a_script_shell_may_not_take_a_builtins_name() {
    for taken in ["atom", "sitemap", "search", "raw", "html", "light_html"] {
        let e = cfg_err(&format!("[shells.{taken}]\ncommand = \"c\"\n"));
        assert!(e.contains("is a built-in shell"), "{taken}: {e}");
    }
    cfg_raw("[shells.llms]\ncommand = \"c\"\n")
        .validate()
        .expect("a name of its own is fine");
}

#[test]
fn the_load_path_records_nothing() {
    let mut off = Trace::off();
    let site: toml::Value = toml::from_str("[site]\ntitle = \"Mine\"\n").unwrap();
    merge_base_traced(site, &mut off).unwrap();
    assert_eq!(off.len(), 0);
}
