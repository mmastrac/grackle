use super::*;

#[test]
fn defines_and_reads_scan_css() {
    let css = ":root{--bg: #fff; --fg-muted:red} a{color:var(--bg)} b{x:var(--gone, 1px)}";
    let d = css_defines(css);
    assert!(d.contains("--bg") && d.contains("--fg-muted"), "{d:?}");
    let r = css_reads(css);
    assert!(r.contains("--bg") && r.contains("--gone"), "{r:?}");
    assert!(!d.contains("--gone"));
}
