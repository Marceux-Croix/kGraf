use super::*;

fn draft(provider: &str, model: &str, kind: &str) -> RouteDraft {
    RouteDraft {
        provider: provider.into(),
        model: model.into(),
        kind: kind.into(),
        ..RouteDraft::default()
    }
}

#[test]
fn add_edit_and_remove_change_the_list() {
    let mut routes = UserRoutes::new();
    let mut d = draft("ollama", "llama3", "");
    d.commit(&mut routes).expect("add");
    assert_eq!(
        routes,
        vec![UserRoute::new("ollama", "llama3", "generative")]
    );
    assert_eq!(d, RouteDraft::default(), "the form is empty again");

    d = draft("ollama", "nomic-embed-text", "embedding");
    d.commit(&mut routes).expect("add a second kind");
    assert_eq!(routes.len(), 2);

    d.edit(&routes, 0);
    assert_eq!(d.model, "llama3");
    d.model = "llama3.1".into();
    d.commit(&mut routes).expect("save");
    assert_eq!(routes[0].model, "llama3.1");
    assert_eq!(routes.len(), 2, "an edit replaces, never adds");

    d.edit(&routes, 1);
    d.remove(&mut routes, 0);
    assert_eq!(d.editing, Some(0), "the form follows the route it edits");
    d.remove(&mut routes, 0);
    assert!(routes.is_empty());
    assert_eq!(
        d,
        RouteDraft::default(),
        "removing the edited route closes the form"
    );
}

#[test]
fn an_invalid_or_repeated_route_is_refused_with_a_reason_and_the_list_is_kept() {
    let mut routes = vec![UserRoute::new("ollama", "m", "generative")];
    for (mut d, needle) in [
        (draft("", "m", ""), "unknown"),
        (draft("ollama", "", ""), "model"),
        (draft("ollama", "m", "rerank"), "does not serve"),
        (draft("ollama", "m", "generative"), "already in the list"),
    ] {
        let e = d.commit(&mut routes).expect_err("refused");
        assert!(e.contains(needle), "{needle}: {e}");
        assert_eq!(d.error.as_deref(), Some(e.as_str()), "shown under the form");
        assert_eq!(routes.len(), 1);
    }
}

#[test]
fn the_key_row_names_the_variable_and_never_reads_its_value() {
    let route = UserRoute::new("kimi", "m", "generative");
    assert_eq!(
        key_state(&route, |_| None),
        KeyState::Missing("KGRAF_KIMI_API_KEY".into())
    );
    assert_eq!(
        key_state(&route, |_| Some("  ".into())),
        KeyState::Missing("KGRAF_KIMI_API_KEY".into())
    );
    assert_eq!(
        key_state(&route, |_| Some("sk-secret".into())),
        KeyState::Set("KGRAF_KIMI_API_KEY".into())
    );
    assert_eq!(
        key_state(&UserRoute::new("ollama", "m", "generative"), |_| None),
        KeyState::NotNeeded
    );
}
