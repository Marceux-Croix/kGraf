//! The run-start key exchange check against loopback TLS servers that offer
//! chosen groups, and with probers that stand for slow or unreachable hosts.
//! How to run: `cargo test -p kgraf-host tls_check`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use kgraf_tls::tls_listener::{TLS13_ONLY, TlsListener, kx_group, trusting_client_config};
use kgraf_tls::{HandshakeError, Negotiated};

use super::*;

fn spec(route: &str) -> RouteSpec {
    RouteSpec {
        route: route.to_owned(),
        model: "m".to_owned(),
    }
}

/// The shipped profile, accepting the loopback listener's certificate.
struct LoopbackListenerProber;

impl KeyExchangeProber for LoopbackListenerProber {
    fn probe(&self, host: &str, port: u16, wait: Duration) -> Result<Negotiated, HandshakeError> {
        let config = Arc::new(trusting_client_config()?);
        kgraf_tls::handshake(host, port, config, wait)
    }
}

/// A prober from a closure.
struct FnProber<F>(F);

impl<F> KeyExchangeProber for FnProber<F>
where
    F: Fn(&str, u16, Duration) -> Result<Negotiated, HandshakeError> + Send + Sync,
{
    fn probe(&self, host: &str, port: u16, wait: Duration) -> Result<Negotiated, HandshakeError> {
        (self.0)(host, port, wait)
    }
}

/// The notices posted to `late` within `limit`, once `count` have arrived.
pub(crate) fn wait_for(late: &LateNotices, count: usize, limit: Duration) -> Vec<String> {
    let deadline = Instant::now() + limit;
    let mut got = Vec::new();
    while got.len() < count && Instant::now() < deadline {
        got.extend(late.take_arrived());
        std::thread::sleep(Duration::from_millis(20));
    }
    got
}

#[test]
fn a_server_that_offers_only_x25519_gets_a_classical_warning() {
    let listener = TlsListener::start(TLS13_ONLY, vec![kx_group::X25519]).expect("listener");
    let url = listener.url();
    let late = LateNotices::new();
    spawn(
        &[spec("bedrock")],
        &|_| Ok(Some(url.clone())),
        Arc::new(LoopbackListenerProber),
        PROBE_WAIT,
        &late,
    );
    let said = wait_for(&late, 1, Duration::from_secs(10));
    assert!(
        matches!(&said[..], [s] if s.starts_with("Warning:")
            && s.contains("X25519, a classical key exchange only")
            && s.contains("TLS 1.3")
            && s.contains("route `bedrock`")),
        "{said:?}"
    );
}

#[test]
fn a_server_that_offers_ml_kem_is_recorded_as_post_quantum() {
    let listener = TlsListener::start(TLS13_ONLY, vec![kx_group::X25519MLKEM768, kx_group::X25519])
        .expect("listener");
    let url = listener.url();
    let late = LateNotices::new();
    spawn(
        &[spec("anthropic")],
        &|_| Ok(Some(url.clone())),
        Arc::new(LoopbackListenerProber),
        PROBE_WAIT,
        &late,
    );
    let said = wait_for(&late, 1, Duration::from_secs(10));
    assert!(
        matches!(&said[..], [s] if s.contains("X25519MLKEM768") && s.contains("post-quantum")),
        "{said:?}"
    );
}

#[test]
fn routes_on_one_host_are_checked_once_and_named_together() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let prober = FnProber(move |host: &str, _: u16, _: Duration| {
        counted.fetch_add(1, Ordering::SeqCst);
        Err(HandshakeError::Connect {
            host: host.to_owned(),
            detail: "refused".to_owned(),
        })
    });
    let late = LateNotices::new();
    let started = spawn(
        &[spec("kimi"), spec("kimi-anthropic"), spec("kimi")],
        &|_| Ok(Some("https://one.example.test/v1".to_owned())),
        Arc::new(prober),
        PROBE_WAIT,
        &late,
    );
    assert_eq!(started, 1);
    let said = wait_for(&late, 1, Duration::from_secs(5));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(
        matches!(&said[..], [s] if s.contains("routes `kimi`, `kimi-anthropic`")),
        "{said:?}"
    );
}

/// The start path never waits: a host whose handshake hangs costs the
/// caller no more than a check with nothing to probe, and its notice still
/// arrives when the handshake gives up.
#[test]
fn a_hanging_handshake_does_not_delay_the_start_and_its_notice_still_arrives() {
    let hang = FnProber(|host: &str, _: u16, _: Duration| {
        std::thread::sleep(Duration::from_secs(2));
        Err(HandshakeError::Timeout {
            host: host.to_owned(),
            secs: 2,
        })
    });
    let late = LateNotices::new();
    let off = Instant::now();
    spawn(
        &[],
        &|_| Ok(None),
        Arc::new(LiveProberUnused),
        PROBE_WAIT,
        &LateNotices::new(),
    );
    let off = off.elapsed();
    let on = Instant::now();
    spawn(
        &[spec("openai")],
        &|_| Ok(Some("https://hang.example.test".to_owned())),
        Arc::new(hang),
        PROBE_WAIT,
        &late,
    );
    let on = on.elapsed();
    assert!(
        on < off + Duration::from_millis(200),
        "the start waited: on {on:?}, off {off:?}"
    );
    assert_eq!(late.pending(), 1, "the check is still running");
    let said = wait_for(&late, 1, Duration::from_secs(5));
    assert!(
        matches!(&said[..], [s] if s.contains("was not checked") && s.contains("within 2 s")),
        "{said:?}"
    );
}

/// Never called: the "off" side of the latency comparison probes nothing.
struct LiveProberUnused;

impl KeyExchangeProber for LiveProberUnused {
    fn probe(&self, host: &str, _: u16, _: Duration) -> Result<Negotiated, HandshakeError> {
        Err(HandshakeError::Failed {
            host: host.to_owned(),
            detail: "not called".to_owned(),
        })
    }
}

#[test]
fn a_silent_server_ends_in_a_timeout_notice() {
    let listener = TlsListener::silent().expect("listener");
    let url = listener.url();
    let late = LateNotices::new();
    let started = Instant::now();
    spawn(
        &[spec("openai")],
        &|_| Ok(Some(url.clone())),
        Arc::new(LoopbackListenerProber),
        Duration::from_secs(1),
        &late,
    );
    assert!(started.elapsed() < Duration::from_millis(200));
    let said = wait_for(&late, 1, Duration::from_secs(5));
    assert!(
        matches!(&said[..], [s] if s.contains("did not complete a TLS handshake")),
        "{said:?}"
    );
}

#[test]
fn a_run_that_ends_first_says_the_host_was_not_checked() {
    let hang = FnProber(|host: &str, _: u16, _: Duration| {
        std::thread::sleep(Duration::from_millis(500));
        Err(HandshakeError::Timeout {
            host: host.to_owned(),
            secs: 1,
        })
    });
    let late = LateNotices::new();
    spawn(
        &[spec("openai")],
        &|_| Ok(Some("https://slow.example.test".to_owned())),
        Arc::new(hang),
        PROBE_WAIT,
        &late,
    );
    let said = late.close();
    assert!(
        matches!(&said[..], [s] if s.contains("slow.example.test") && s.contains("run ended")),
        "{said:?}"
    );
    std::thread::sleep(Duration::from_millis(700));
    assert!(late.take_arrived().is_empty(), "the late result is dropped");
}

#[test]
fn plain_http_and_uncataloged_routes_are_skipped_and_an_unresolved_one_is_said_at_once() {
    let late = LateNotices::new();
    let started = spawn(
        &[spec("ollama"), spec("fake"), spec("bedrock")],
        &|r| match r.route.as_str() {
            "ollama" => Ok(Some("http://localhost:11434/v1".to_owned())),
            "fake" => Ok(None),
            _ => Err("no AWS region".to_owned()),
        },
        Arc::new(LiveProberUnused),
        PROBE_WAIT,
        &late,
    );
    assert_eq!(started, 0);
    let said = late.take_arrived();
    assert!(
        matches!(&said[..], [s] if s.contains("route `bedrock`") && s.contains("no AWS region")),
        "{said:?}"
    );
}

#[test]
fn the_catalog_endpoint_skips_in_process_and_unknown_routes() {
    let none = |_: &str| None;
    assert_eq!(catalog_endpoint(&spec("anthropic"), true, &none), Ok(None));
    assert_eq!(
        catalog_endpoint(&spec("no-such-route"), false, &none),
        Ok(None)
    );
    assert_eq!(
        catalog_endpoint(&spec("anthropic"), false, &none),
        Ok(Some("https://api.anthropic.com/v1".to_owned()))
    );
}
