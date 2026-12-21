use super::config_test::*;
use super::*;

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

#[test]
fn a_re_parse_that_changes_the_subject_does_not_speak() {
    let e = Config::from_toml_profile(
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

#[test]
fn a_cyclic_trail_is_refused() {
    let e = cfg_err("trail = \"a\"\n[views.a]\nfrom = \"b\"\n[views.b]\nfrom = \"a\"\n");
    assert!(e.contains("cyclic `from` chain at \"a\""), "{e}");
}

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
