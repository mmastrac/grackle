use super::*;
use std::cell::RefCell;

struct Canned {
    answers: BTreeMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl Fetch for Canned {
    fn get(&self, url: &str) -> Result<Vec<u8>> {
        self.asked.borrow_mut().push(url.to_string());
        self.answers
            .get(url)
            .cloned()
            .with_context(|| format!("404 {url}"))
    }
}

fn decl(home: &Path, src: &str) -> FontDecl {
    let def: FontDef = toml::from_str(src).unwrap();
    FontDecl::parse("newsreader", def, home).unwrap()
}

fn scratch(who: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grackle-fonts-{who}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn declarations_refuse_what_no_provider_serves() {
    let err = |src: &str| {
        let def: FontDef = toml::from_str(src).unwrap();
        format!(
            "{:#}",
            FontDecl::parse("f", def, Path::new("t")).unwrap_err()
        )
    };
    assert!(err("source = \"ftp:x\"").contains("unknown scheme"));
    assert!(err("source = \"fontsource:newsreader\"").contains("pinned version"));
    assert!(err("source = \"google:X\"\nweights = \"700..400\"").contains("weights"));
    assert!(err("source = \"google:X\"\nstyles = [\"oblique\"]").contains("oblique"));
    assert!(err("source = \"google:X\"\nroles = [\"footer\"]").contains("footer"));
    assert!(
        err("source = \"file:x.woff2\"\nstyles = [\"normal\", \"italic\"]").contains("{style}")
    );

    let d = decl(Path::new("t"), "family = \"Newsreader\"\nsource = \"google:Newsreader\"\nweights = \"400..700\"\nstyles = [\"italic\", \"normal\"]");
    assert_eq!(d.weights, Weights::Range(400, 700));
    assert_eq!(d.styles, [FontStyle::Normal, FontStyle::Italic]);
    assert_eq!(
            google_css_url("PT Sans", &Weights::List(vec![700, 400]), &d.styles),
            "https://fonts.googleapis.com/css2?family=PT+Sans:ital,wght@0,400;0,700;1,400;1,700&display=swap"
        );
}

#[test]
fn provider_css_keeps_woff2_subsets() {
    let css = "/* latin */\n@font-face {\n  font-family: 'Newsreader';\n  font-style: italic;\n  font-weight: 400 700;\n  src: url(./files/n-latin.woff2) format('woff2'), url(./files/n-latin.woff) format('woff');\n  unicode-range: U+0000-00FF, U+0131;\n}\n@font-face { src: url(x.ttf) format('truetype'); }";
    let faces = parse_faces(css, "https://cdn.example/pkg@1/wght-italic.css");
    assert_eq!(
        faces,
        [SourceFace {
            style: "italic".into(),
            weight: "400 700".into(),
            unicode_range: Some("U+0000-00FF, U+0131".into()),
            url: "https://cdn.example/pkg@1/files/n-latin.woff2".into(),
        }]
    );
}

#[test]
fn a_locked_font_builds_offline_and_a_changed_file_is_refused() {
    let dir = scratch("lock");
    let (home, cache) = (dir.join("themes/t"), dir.join("_cache/fonts"));
    std::fs::create_dir_all(&home).unwrap();
    let d = decl(
        &home,
        "family = \"Newsreader\"\nsource = \"fontsource:newsreader@5.1.0\"\nweights = \"400..700\"",
    );
    let sheet = "https://cdn.jsdelivr.net/npm/@fontsource-variable/newsreader@5.1.0/wght.css";
    let file = "https://cdn.jsdelivr.net/npm/@fontsource-variable/newsreader@5.1.0/files/newsreader-latin-wght-normal.woff2";
    let license = "https://cdn.jsdelivr.net/npm/@fontsource-variable/newsreader@5.1.0/LICENSE";
    let online = Canned {
            answers: BTreeMap::from([
                (sheet.into(), b"@font-face{font-style:normal;font-weight:200 800;src:url(./files/newsreader-latin-wght-normal.woff2) format('woff2-variations');unicode-range:U+0000-00FF}".to_vec()),
                (file.into(), b"woff2 bytes".to_vec()),
                (license.into(), b"OFL".to_vec()),
            ]),
            asked: RefCell::default(),
        };
    let store = FontStore::sync(&[&d], &dir, &cache, &online).unwrap();
    assert!(check(&[&d], &dir, &cache).is_empty());
    let fonts = store.theme_fonts([&d], "/base");
    assert!(
        fonts.css.contains("font-family: \"Newsreader\""),
        "{}",
        fonts.css
    );
    assert!(
        fonts
            .css
            .contains("url(\"/base/static/fonts/newsreader-latin-wght-normal.woff2\")"),
        "{}",
        fonts.css
    );
    assert!(
        fonts.css.contains("unicode-range: U+0000-00FF;"),
        "{}",
        fonts.css
    );
    assert!(fonts
        .files
        .iter()
        .any(|(u, b)| u == "/base/static/fonts/newsreader-LICENSE" && b == b"OFL"));

    let offline = Canned {
        answers: BTreeMap::new(),
        asked: RefCell::default(),
    };
    FontStore::sync(&[&d], &dir, &cache, &offline).expect("locked and cached");
    assert!(offline.asked.borrow().is_empty());

    std::fs::remove_dir_all(&cache).unwrap();
    let tampered = Canned {
        answers: BTreeMap::from([(file.into(), b"other bytes".to_vec())]),
        asked: RefCell::default(),
    };
    let err = format!(
        "{:#}",
        FontStore::sync(&[&d], &dir, &cache, &tampered)
            .err()
            .unwrap()
    );
    assert!(err.contains("changed upstream"), "{err}");

    let mut wider = d.clone();
    wider.styles.push(FontStyle::Italic);
    assert!(check(&[&wider], &dir, &cache)[0].contains("relock"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_local_font_resolves_per_style_from_the_theme_then_the_site() {
    let dir = scratch("local");
    let home = dir.join("themes/t");
    std::fs::create_dir_all(dir.join("assets/fonts")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(dir.join("assets/fonts/n-normal.woff2"), b"n").unwrap();
    let d = decl(&home, "family = \"Newsreader\"\nsource = \"file:assets/fonts/n-{style}.woff2\"\nweights = \"400..700\"\nstyles = [\"normal\", \"italic\"]\nroles = [\"ui\", \"body\"]");
    let problems = check(&[&d], &dir, &dir);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("n-italic.woff2"), "{problems:?}");

    std::fs::write(dir.join("assets/fonts/n-italic.woff2"), b"i").unwrap();
    let store = FontStore::sync(&[&d], &dir, &dir, &Http).unwrap();
    let fonts = store.theme_fonts([&d], "");
    assert!(
        fonts
            .css
            .contains("font-style: italic;\n  font-weight: 400 700;"),
        "{}",
        fonts.css
    );
    assert_eq!(fonts.files.len(), 2);
    assert!(
            fonts.css.contains(
                ":root[data-subtheme~=\"newsreader\"] {\n  --font-body: \"Newsreader\", system-ui;\n  --font-ui: \"Newsreader\", system-ui;\n}"
            ),
            "{}",
            fonts.css
        );
    assert!(!home.join(LOCK_FILE).exists());
    let _ = std::fs::remove_dir_all(&dir);
}
