use super::*;
use crate::config::RunConfig;
use kgraf_orchestrator::consult::ConsultPoint;

fn routes(specs: &[&str]) -> Vec<ModelRouteSpec> {
    specs
        .iter()
        .map(|s| ModelRouteSpec::parse(s).expect("spec"))
        .collect()
}

#[test]
fn a_consult_names_a_declared_typed_decision_route() {
    let declared = routes(&["typed-decision=systemone:jev-latest"]);
    let specs =
        consult_specs(&["triage=systemone:jev-latest".to_owned()], &declared).expect("specs");
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].point, ConsultPoint::Triage);
    assert_eq!(specs[0].route, "systemone:jev-latest");
    assert!(consult_specs(&[], &declared).expect("none").is_empty());
}

#[test]
fn an_undeclared_route_or_another_kind_is_refused_not_rerouted() {
    let err = consult_specs(&["triage=systemone:jev-latest".to_owned()], &[]).expect_err("none");
    assert!(
        err.to_string()
            .contains("--model-route typed-decision=systemone:jev-latest"),
        "{err}"
    );
    let embedding = routes(&["embedding=ollama:nomic"]);
    let err = consult_specs(&["triage=ollama:nomic".to_owned()], &embedding).expect_err("kind");
    assert!(err.to_string().contains("typed-decision"), "{err}");
    let err = consult_specs(&["collision=ollama:nomic".to_owned()], &embedding)
        .expect_err("unknown point");
    assert!(err.to_string().contains("known points: triage"), "{err}");
}

#[test]
fn consult_loads_from_a_run_file_and_is_left_out_when_empty() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("run.json");
    std::fs::write(
        &path,
        r#"{"routes": ["ollama:llama3"], "prices": "p.json",
            "model_routes": ["typed-decision=systemone:jev-latest"],
            "consult": ["triage=systemone:jev-latest"]}"#,
    )
    .expect("write");
    let loaded = RunConfig::load("/project", &path).expect("load");
    assert_eq!(loaded.consult, vec!["triage=systemone:jev-latest"]);
    assert_eq!(loaded.consult_specs().expect("specs").len(), 1);
    let mut plain = loaded.clone();
    plain.consult.clear();
    let text = serde_json::to_string(&plain).expect("json");
    assert!(!text.contains("consult"), "{text}");
}
