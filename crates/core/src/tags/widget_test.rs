use super::*;

#[test]
fn math_skips_code() {
    let src = "before\n```\n$$x$$\n```\nafter $$y$$";
    let out = desugar_math(src, "t", true).unwrap();
    assert!(out.contains("```\n$$x$$\n```"), "{out}");
    assert!(out.contains("after {% math %}y{% endmath %}"), "{out}");
}
