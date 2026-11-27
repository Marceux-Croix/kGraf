//! The configuration notices at run start, through a real hosted run: a verify
//! command that cannot fail, and spend caps an old run file still sets. Each
//! reaches the notice callback and the run's trace. A child of `tests.rs`, for
//! its fixtures. How to run: `cargo test -p kgraf-host run_start_notices`.

use super::shortfall::{Script, Worker};
use super::*;

/// One hosted run with `verify` and `cap_run`, returning the notices said and
/// the trace text.
async fn run_with(verify: &str, cap_run: Option<f64>, id: &str) -> (Vec<crate::Notice>, String) {
    let (_dir, mut config) = project();
    config.routes = vec!["mine:llama3".into()];
    config.verify = verify.into();
    config.cap_run = cap_run;
    let root = config.root.clone();
    let host = Host::open(config)
        .expect("open")
        .with_route_provider("mine", Script::new(Worker::Writes))
        .expect("a used route");
    let mut said = Vec::new();
    host.prepare(RunId::new(id), None, &mut |n| said.push(n))
        .await
        .expect("prepare")
        .run(RunStart::Instruction("copy README.md to a.txt".into()))
        .await
        .expect("run");
    let trace = std::fs::read_to_string(root.join(".kgraf/runs").join(id).join("trace.jsonl"))
        .expect("trace");
    (said, trace)
}

fn traced(trace: &str, needle: &str) -> usize {
    trace
        .lines()
        .filter(|l| l.contains(r#""event":"notice""#) && l.contains(needle))
        .count()
}

/// A verify command that cannot fail is said once and traced once; the run
/// goes on. A real command says nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_vacuous_verify_is_said_and_traced_at_run_start() {
    let (said, trace) = run_with("true", None, "vv-on").await;
    let vacuous: Vec<_> = said
        .iter()
        .filter(|n| matches!(n, crate::Notice::VerifyVacuous(_)))
        .collect();
    assert_eq!(vacuous.len(), 1, "{said:?}");
    assert!(
        vacuous[0]
            .plain_text()
            .is_some_and(|s| s.contains("verifies nothing")),
        "{vacuous:?}"
    );
    assert_eq!(traced(&trace, "verifies nothing"), 1, "{trace}");
    assert!(
        !said
            .iter()
            .any(|n| matches!(n, crate::Notice::CapsIgnored(_)))
    );

    let (said, trace) = run_with("test -f a.txt", None, "vv-off").await;
    assert!(
        !said
            .iter()
            .any(|n| matches!(n, crate::Notice::VerifyVacuous(_))),
        "{said:?}"
    );
    assert_eq!(traced(&trace, "verifies nothing"), 0, "{trace}");
}

/// A config that still holds a cap says it is ignored, as data and in the
/// trace, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_old_cap_is_said_as_a_notice_and_traced() {
    let (said, trace) = run_with("test -f a.txt", Some(2.5), "cap-on").await;
    let caps: Vec<_> = said
        .iter()
        .filter_map(|n| match n {
            crate::Notice::CapsIgnored(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(caps.len(), 1, "{said:?}");
    assert!(
        caps[0].contains("cap_run") && caps[0].contains("ignored"),
        "{caps:?}"
    );
    assert_eq!(traced(&trace, "cap_run"), 1, "{trace}");
}

#[test]
fn the_caps_sentence_names_each_cap_that_is_set() {
    let (_dir, mut config) = project();
    assert_eq!(crate::run_start_notices::caps_sentence(&config), None);
    config.cap_task = Some(1.0);
    config.cap_hour = Some(2.0);
    let s = crate::run_start_notices::caps_sentence(&config).expect("set");
    assert!(
        s.contains("caps (cap_task, cap_hour)") && s.contains("they are ignored"),
        "{s}"
    );
}

#[test]
fn only_these_notices_have_plain_text() {
    assert_eq!(
        crate::Notice::CapsIgnored("a".into()).plain_text(),
        Some("a")
    );
    assert_eq!(crate::Notice::LocalServer("a".into()).plain_text(), None);
}
