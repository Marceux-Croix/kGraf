//! The run-start key exchange check through a real `Host`: the run does not
//! wait for it, its notice still reaches the trace, and a test `Host` never
//! reaches a public host through it. A child of `tests.rs`, for its fixtures.
//! How to run: `cargo test -p kgraf-host tls_check_host`.

use super::shortfall::{Script, Worker};
use super::*;
use crate::tls_prober::{KeyExchangeProber, refused_hosts};
use kgraf_tls::{HandshakeError, Negotiated};
use std::time::Instant;

/// A handshake that hangs for its whole duration, then gives up.
struct Hang(Duration);

impl KeyExchangeProber for Hang {
    fn probe(&self, host: &str, _: u16, _: Duration) -> Result<Negotiated, HandshakeError> {
        std::thread::sleep(self.0);
        Err(HandshakeError::Timeout {
            host: host.to_owned(),
            secs: self.0.as_secs().max(1),
        })
    }
}

/// One hosted run whose route is checked at a loopback `https://`
/// address, checked through `prober`: how long `prepare` took, and the trace.
async fn run_checked(prober: Arc<dyn KeyExchangeProber>, id: &str) -> (Duration, String) {
    let (_dir, mut config) = project();
    config.routes = vec!["mine:llama3".into()];
    let root = config.root.clone();
    let host = Host::open(config)
        .expect("open")
        .with_route_provider("mine", Script::new(Worker::Writes))
        .expect("a used route")
        .with_key_exchange_endpoint("mine", "https://127.0.0.1:9/v1")
        .with_key_exchange_prober(prober);
    let started = Instant::now();
    let prepared = host
        .prepare(RunId::new(id), None, &mut |_| {})
        .await
        .expect("prepare");
    let took = started.elapsed();
    prepared
        .run(RunStart::Instruction("copy README.md to a.txt".into()))
        .await
        .expect("run");
    let trace = std::fs::read_to_string(root.join(".kgraf/runs").join(id).join("trace.jsonl"))
        .expect("trace");
    (took, trace)
}

/// The run start takes no longer with a handshake that hangs than with one
/// that answers at once, and the host's notice still reaches the trace.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hanging_handshake_does_not_delay_the_run_start() {
    let (off, _) = run_checked(Arc::new(Hang(Duration::ZERO)), "tls-off").await;
    let (on, trace) = run_checked(Arc::new(Hang(Duration::from_secs(3))), "tls-on").await;
    assert!(
        on < off + Duration::from_millis(1500),
        "the run start waited for the handshake: on {on:?}, off {off:?}"
    );
    assert!(
        trace
            .lines()
            .any(|l| l.contains(r#""event":"notice""#) && l.contains("TLS to 127.0.0.1")),
        "the notice is traced: {trace}"
    );
}

/// A test build's `Host` checks through the loopback-only prober: hosted
/// routes are refused before their names are resolved, so no test run
/// reaches the network through this path.
#[test]
fn a_test_host_never_probes_a_public_host() {
    let (_dir, mut config) = project();
    config.routes = vec!["anthropic:claude-x".into(), "openai:gpt-x".into()];
    let host = Host::open(config).expect("open");
    let late = host.start_key_exchange_check();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut said = Vec::new();
    while said.len() < 2 && Instant::now() < deadline {
        said.extend(late.take_arrived());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(said.len(), 2, "{said:?}");
    for s in &said {
        assert!(s.contains("loopback hosts only"), "{s}");
    }
    let refused = refused_hosts();
    for host in ["api.anthropic.com", "api.openai.com"] {
        assert!(refused.iter().any(|h| h == host), "{host}: {refused:?}");
    }
}
