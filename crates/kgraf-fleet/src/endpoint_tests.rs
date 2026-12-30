use super::*;
use crate::entry;

fn map(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |k| {
        pairs
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| (*v).to_owned())
    }
}

#[test]
fn a_fixed_catalog_url_is_returned_as_is() {
    let url = connect_endpoint(entry("anthropic").expect("entry"), map(&[]), "m").expect("url");
    assert_eq!(url, "https://api.anthropic.com/v1");
}

#[test]
fn the_bedrock_region_is_filled_from_the_aws_settings() {
    let url = connect_endpoint(
        entry("bedrock").expect("entry"),
        map(&[("AWS_REGION", "eu-west-3")]),
        "m",
    )
    .expect("url");
    assert_eq!(url, "https://bedrock-runtime.eu-west-3.amazonaws.com");
}

#[test]
fn a_bedrock_route_with_no_region_is_an_error_not_a_placeholder() {
    let err = connect_endpoint(
        entry("bedrock").expect("entry"),
        map(&[("AWS_CONFIG_FILE", "/nonexistent/kgraf-test")]),
        "m",
    )
    .expect_err("no region");
    assert!(
        matches!(err, FleetError::CredentialUnusable { ref id, .. } if id == "bedrock"),
        "{err:?}"
    );
}
