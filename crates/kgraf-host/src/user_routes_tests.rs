use super::*;
use crate::limits::UserLimits;
use std::path::PathBuf;

fn build(routes: &[UserRoute]) -> Result<RunConfig> {
    run_config(
        &PathBuf::from("/p"),
        routes,
        &PathBuf::from("/p/.kgraf/prices.json"),
        &UserLimits::default(),
    )
}

#[test]
fn generative_routes_become_workers_and_other_kinds_model_routes() {
    let config = build(&[
        UserRoute::new("ollama", "llama3", "generative"),
        UserRoute::new("ollama", "nomic-embed-text", "embedding"),
    ])
    .expect("config");
    assert_eq!(config.routes, vec!["ollama:llama3".to_owned()]);
    assert_eq!(
        config.model_routes,
        vec!["embedding=ollama:nomic-embed-text".to_owned()]
    );
    config.model_route_specs().expect("the host parses them");
}

#[test]
fn the_settings_limits_apply_to_a_settings_built_config() {
    let user = UserLimits {
        rounds: Some(7),
        ..UserLimits::default()
    };
    let config = run_config(
        &PathBuf::from("/p"),
        &[UserRoute::new("ollama", "m", "generative")],
        &PathBuf::from("/p/prices.json"),
        &user,
    )
    .expect("config");
    assert_eq!(config.steps, 7);
}

#[test]
fn no_route_raises_and_names_where_to_add_one() {
    let err = build(&[]).expect_err("no routes");
    assert!(err.to_string().contains("Settings"), "{err}");
}

#[test]
fn only_a_non_generative_route_raises() {
    let err = build(&[UserRoute::new("ollama", "e", "embedding")]).expect_err("no worker");
    assert!(err.to_string().contains("no generative route"), "{err}");
}

#[test]
fn an_unknown_provider_a_wrong_kind_and_a_repeat_raise() {
    for (route, needle) in [
        (UserRoute::new("nope", "m", "generative"), "nope"),
        (UserRoute::new("ollama", "m", "world"), "unknown model kind"),
        (UserRoute::new("ollama", "", "generative"), "model"),
        (UserRoute::new("ollama", "a b", "generative"), "model"),
        (UserRoute::new("ollama", "m", "rerank"), "does not serve"),
    ] {
        let err = build(&[route]).expect_err("invalid");
        assert!(err.to_string().contains(needle), "{needle}: {err}");
    }
    let twice = UserRoute::new("ollama", "m", "generative");
    let err = build(&[twice.clone(), twice]).expect_err("repeat");
    assert!(err.to_string().contains("twice"), "{err}");
}

#[test]
fn the_key_variable_is_named_for_a_keyed_provider_and_absent_for_a_local_one() {
    assert_eq!(
        UserRoute::new("kimi", "m", "generative")
            .key_variable()
            .as_deref(),
        Some("KGRAF_KIMI_API_KEY")
    );
    assert_eq!(
        UserRoute::new("ollama", "m", "generative").key_variable(),
        None
    );
}

#[test]
fn a_route_never_carries_a_key_field() {
    let err = toml::from_str::<UserRoute>("provider = \"kimi\"\nmodel = \"m\"\napi_key = \"x\"")
        .expect_err("unknown field");
    assert!(err.to_string().contains("api_key"), "{err}");
}
