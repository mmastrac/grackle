use super::decode_url;

#[test]
fn an_encoded_url_decodes_to_the_route_spelling() {
    assert_eq!(
        decode_url("/tags/MD%20Simulations/"),
        "/tags/MD Simulations/"
    );
    assert_eq!(decode_url("/tags/Ci%C3%AAncia/"), "/tags/Ci\u{ea}ncia/");
}
