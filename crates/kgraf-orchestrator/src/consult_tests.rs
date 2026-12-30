//! The consult's configuration, question, comparison and call, the call
//! against a `/v1/systemone` stub server started in each test (a real HTTP
//! exchange through the real client and the ledger).

use super::*;
use crate::model_kinds::ModelKindCalls;
use kgraf_core::Protocol;
use kgraf_decide::{Confidence, Decider, SystemOneClient};
use kgraf_provider::{Ledger, ModelRoute, ModelRoutes, Settlement};
use kgraf_tools::ModelCalls;
use serde_json::json;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ROUTE: &str = "systemone:jev-latest";

fn kinds(ledger: Arc<Ledger>, uri: &str) -> ModelKindCalls {
    let decider: Arc<dyn Decider> = Arc::new(SystemOneClient::new(uri, 8192).expect("client"));
    let route = ModelRoute::new(
        ROUTE,
        kgraf_decide::KIND,
        kgraf_decide::systemone::BACKEND,
        Protocol::Inclusive,
        "jev-latest",
        decider,
    );
    ModelKindCalls::new(
        ModelCalls::new(ledger, Arc::new(ModelRoutes::new(vec![route]))),
        "r1",
    )
}

fn choice_reply(choice: &str, p_one: f64) -> serde_json::Value {
    json!({
        "model": "jev-latest",
        "answers": {TRIAGE_QUESTION: {
            "type": "choice",
            "choice": choice,
            "confidence": 0.7,
            "probabilities": {OPTION_ONE: p_one, OPTION_PLAN: 1.0 - p_one}
        }},
        "usage": {"input_tokens": 40, "output_tokens": 1}
    })
}

#[test]
fn a_consult_entry_names_a_point_and_a_route() {
    assert_eq!(
        ConsultSpec::parse("triage=systemone:jev-latest").expect("parse"),
        ConsultSpec {
            point: ConsultPoint::Triage,
            route: ROUTE.to_owned(),
        }
    );
    for bad in [
        "triage",
        "triage=systemone",
        "=systemone:m",
        "triage=:m",
        "triage=a:b=c",
    ] {
        assert!(
            matches!(ConsultSpec::parse(bad), Err(ConsultError::Malformed { .. })),
            "{bad}"
        );
    }
    let err = ConsultSpec::parse("collision=systemone:m").expect_err("unknown");
    assert!(matches!(err, ConsultError::UnknownPoint { ref known, .. } if known == "triage"));
    let twice = ConsultSpec::parse_all(&[
        "triage=systemone:a".to_owned(),
        "triage=systemone:b".to_owned(),
    ]);
    assert_eq!(twice, Err(ConsultError::Twice { point: "triage" }));
}

#[test]
fn the_triage_question_is_a_two_option_choice_over_the_request_and_its_files() {
    let (state, questions) = triage_question("Fix the parser", &["src/p.rs".to_owned()]);
    assert!(state.body.contains("Fix the parser"));
    assert!(state.body.contains("- src/p.rs"));
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].id, TRIAGE_QUESTION);
    assert_eq!(
        questions[0].space,
        AnswerSpace::Choice {
            options: vec![OPTION_ONE.to_owned(), OPTION_PLAN.to_owned()]
        }
    );
    let (bare, _) = triage_question("Fix it", &[]);
    assert!(!bare.body.contains("Files the request names"));
}

#[test]
fn the_deadline_is_the_triage_deadline_capped() {
    assert_eq!(consult_deadline(800), Duration::from_millis(800));
    assert_eq!(
        consult_deadline(30_000),
        Duration::from_millis(CONSULT_MAX_MS)
    );
}

#[test]
fn a_choice_reads_as_a_size_and_anything_else_is_refused() {
    let one = [Answer::Choice {
        index: 0,
        probabilities: vec![0.8, 0.2],
        confidence: Confidence::new(0.6),
    }];
    assert_eq!(read_answer(&one), Ok((true, Some(0.8), 0.6)));
    let noul = [Answer::Noul {
        p_yes: 0.9,
        confidence: None,
    }];
    assert!(read_answer(&noul).is_err());
    assert!(read_answer(&[]).is_err());
}

#[test]
fn agreement_is_counted_per_outcome_and_a_stop_is_not_a_failure() {
    let answered = |one| ConsultOutcome::Answered {
        route: ROUTE.into(),
        one,
        p_one: None,
        confidence: 0.5,
        ms: 1,
    };
    let failed = ConsultOutcome::Failed {
        route: ROUTE.into(),
        why: "down".into(),
        ms: 1,
    };
    let stopped = ConsultOutcome::Stopped {
        route: ROUTE.into(),
        after_ms: 1,
    };
    assert_eq!(
        compare(&answered(true), Some(AnswerSize::One)),
        Agreement::Agreed
    );
    assert_eq!(
        compare(&answered(true), Some(AnswerSize::Split)),
        Agreement::Disagreed
    );
    assert_eq!(compare(&answered(false), None), Agreement::Uncompared);
    assert_eq!(compare(&failed, Some(AnswerSize::One)), Agreement::Failed);
    let mut tally = ConsultTally::default();
    for (o, t) in [
        (answered(true), Some(AnswerSize::One)),
        (answered(true), Some(AnswerSize::Split)),
        (answered(false), None),
        (failed.clone(), Some(AnswerSize::One)),
        (stopped.clone(), Some(AnswerSize::One)),
    ] {
        tally.count(compare(&o, t), &o);
    }
    assert_eq!(
        tally,
        ConsultTally {
            agreed: 1,
            disagreed: 1,
            failed: 1
        }
    );
    assert!(
        failed
            .failure()
            .is_some_and(|n| n.contains("triage call decides"))
    );
    assert!(stopped.failure().is_none(), "a stopped run is not a fault");
    assert!(answered(true).failure().is_none());
}

#[test]
fn the_detail_names_both_answers_the_verdict_and_that_nothing_acted_on_it() {
    let outcome = ConsultOutcome::Answered {
        route: ROUTE.into(),
        one: true,
        p_one: Some(0.82),
        confidence: 0.71,
        ms: 40,
    };
    let tally = ConsultTally {
        agreed: 3,
        disagreed: 1,
        failed: 0,
    };
    let text = detail(
        &outcome,
        Some(AnswerSize::Split),
        Agreement::Disagreed,
        &tally,
    );
    for part in [
        "decider systemone:jev-latest chose one worker",
        "p 0.820",
        "confidence 0.710",
        "in 40 ms",
        "the triage call answered split",
        "disagree",
        "shadow, not acted on",
        "3 agreed, 1 disagreed, 0 failed",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(tally_key(ROUTE), "triage/consult/systemone:jev-latest");
}

/// One real exchange: the stub answers, the consult reads it, and the call
/// is one ledger row of kind `decide`, attributed to the orchestrator,
/// counted with the server's usage, and logged for the run's spend.
#[tokio::test]
async fn a_consult_is_one_accounted_decide_call_over_the_wire() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/systemone"))
        .respond_with(ResponseTemplate::new(200).set_body_json(choice_reply(OPTION_PLAN, 0.3)))
        .expect(1)
        .mount(&server)
        .await;
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let calls = kinds(ledger.clone(), &server.uri());
    let outcome = consult_triage(
        &calls,
        ROUTE,
        "Fix the parser",
        &["src/p.rs".to_owned()],
        Duration::from_secs(5),
    )
    .await;
    assert!(
        matches!(
            outcome,
            ConsultOutcome::Answered { one: false, p_one: Some(p), .. } if (p - 0.3).abs() < 1e-9
        ),
        "{outcome:?}"
    );
    let sent = server.received_requests().await.expect("requests");
    let body: serde_json::Value = serde_json::from_slice(&sent[0].body).expect("json");
    assert!(
        body["state"]
            .as_str()
            .is_some_and(|s| s.contains("Fix the parser"))
    );
    assert_eq!(body["questions"][TRIAGE_QUESTION]["type"], json!("choice"));
    let rows = ledger.calls().expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].settlement, Settlement::Counted);
    assert_eq!(rows[0].usage.uncached_input, 40);
    assert_eq!(rows[0].agent_id, "orchestrator:r1");
    assert_eq!(rows[0].trace.kind.as_deref(), Some("decide"));
    assert_eq!(rows[0].trace.role.as_deref(), Some("orchestrator"));
    assert_eq!(
        calls.take_calls(),
        vec![rows[0].id.clone()],
        "logged for spend"
    );
}

/// A server error is a failed consult with the reason; the row is closed.
#[tokio::test]
async fn a_failing_decider_is_a_failed_consult_not_an_answer() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("model not loaded"))
        .mount(&server)
        .await;
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let calls = kinds(ledger.clone(), &server.uri());
    let outcome = consult_triage(&calls, ROUTE, "Fix it", &[], Duration::from_secs(5)).await;
    assert!(
        matches!(outcome, ConsultOutcome::Failed { .. }),
        "{outcome:?}"
    );
    assert!(outcome.failure().is_some());
    assert_eq!(ledger.calls().expect("rows").len(), 1);
}

/// A decider slower than the deadline is cancelled: the outcome says so and
/// its row settles cancelled, not unreconciled.
#[tokio::test]
async fn a_slow_decider_is_cut_at_the_deadline_and_its_row_settles_cancelled() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(choice_reply(OPTION_ONE, 0.9))
                .set_delay(Duration::from_secs(10)),
        )
        .mount(&server)
        .await;
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let calls = kinds(ledger.clone(), &server.uri());
    let started = std::time::Instant::now();
    let outcome = consult_triage(&calls, ROUTE, "Fix it", &[], Duration::from_millis(200)).await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "cut at the deadline"
    );
    assert!(
        matches!(outcome, ConsultOutcome::TimedOut { .. }),
        "{outcome:?}"
    );
    let rows = ledger.calls().expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].settlement, Settlement::Cancelled);
}

/// The run's stop cancels a consult in flight; it is not counted a fault.
#[tokio::test]
async fn the_runs_stop_cancels_a_consult_in_flight() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(choice_reply(OPTION_ONE, 0.9))
                .set_delay(Duration::from_secs(10)),
        )
        .mount(&server)
        .await;
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let run_stop = kgraf_tools::CancellationToken::new();
    let calls = kinds(ledger.clone(), &server.uri()).with_cancel(run_stop.clone());
    let stop = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        run_stop.cancel();
    };
    let (outcome, ()) = tokio::join!(
        consult_triage(&calls, ROUTE, "Fix it", &[], Duration::from_secs(5)),
        stop
    );
    assert!(
        matches!(outcome, ConsultOutcome::Stopped { .. }),
        "{outcome:?}"
    );
    assert_eq!(
        ledger.calls().expect("rows")[0].settlement,
        Settlement::Cancelled
    );
}

/// A route the run does not hold is a failed consult before any request.
#[tokio::test]
async fn an_undeclared_route_fails_before_anything_is_sent() {
    let server = MockServer::start().await;
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let calls = kinds(ledger.clone(), &server.uri());
    let outcome = consult_triage(
        &calls,
        "systemone:other",
        "Fix it",
        &[],
        Duration::from_secs(5),
    )
    .await;
    assert!(
        matches!(outcome, ConsultOutcome::Failed { .. }),
        "{outcome:?}"
    );
    assert!(server.received_requests().await.expect("r").is_empty());
    assert!(ledger.calls().expect("rows").is_empty());
}
