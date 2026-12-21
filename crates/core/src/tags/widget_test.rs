use super::*;

#[test]
fn math_inside_a_code_fence_is_left_alone() {
    let src = "before\n```\n$$x$$\n```\nafter $$y$$";
    let out = desugar_math(src, "t", true).unwrap();
    assert!(out.contains("```\n$$x$$\n```"), "{out}");
    assert!(out.contains("after {% math %}y{% endmath %}"), "{out}");
}
