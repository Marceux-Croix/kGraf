//! What the approved client profile negotiates with loopback TLS servers that
//! offer chosen versions and groups, read by a handshake-only check.

use std::sync::Arc;
use std::time::{Duration, Instant};

use kgraf_tls::tls_listener::{
    TLS12_ONLY, TLS13_ONLY, TlsListener, kx_group, trusting_client_config,
};
use kgraf_tls::{CipherSuite, HandshakeError, NamedGroup, Negotiated, ProtocolVersion, handshake};

const TIMEOUT: Duration = Duration::from_secs(10);

fn negotiate(listener: &TlsListener, timeout: Duration) -> Result<Negotiated, HandshakeError> {
    let config = Arc::new(trusting_client_config().expect("client config"));
    handshake("127.0.0.1", listener.addr().port(), config, timeout)
}

#[test]
fn a_server_that_offers_only_x25519_negotiates_a_classical_session() {
    let listener = TlsListener::start(TLS13_ONLY, vec![kx_group::X25519]).expect("listener");
    let n = negotiate(&listener, TIMEOUT).expect("handshake");
    assert_eq!(n.version, ProtocolVersion::TLSv1_3);
    assert_eq!(n.cipher_suite, CipherSuite::TLS13_AES_256_GCM_SHA384);
    assert_eq!(n.group, NamedGroup::X25519);
    assert!(!n.is_post_quantum());
    listener.outcome().expect("server side");
}

#[test]
fn a_server_that_offers_ml_kem_negotiates_the_hybrid_group() {
    let listener = TlsListener::start(TLS13_ONLY, vec![kx_group::X25519MLKEM768, kx_group::X25519])
        .expect("listener");
    let n = negotiate(&listener, TIMEOUT).expect("handshake");
    assert_eq!(n.group, NamedGroup::X25519MLKEM768);
    assert!(n.is_post_quantum());
    listener.outcome().expect("server side");
}

#[test]
fn a_server_that_offers_only_p384_negotiates_p384_after_a_retry() {
    let listener = TlsListener::start(TLS13_ONLY, vec![kx_group::SECP384R1]).expect("listener");
    let n = negotiate(&listener, TIMEOUT).expect("handshake");
    assert_eq!(n.group, NamedGroup::secp384r1);
    assert!(!n.is_post_quantum());
}

#[test]
fn a_server_that_offers_only_p256_is_refused() {
    let listener = TlsListener::start(TLS13_ONLY, vec![kx_group::SECP256R1]).expect("listener");
    let err = negotiate(&listener, TIMEOUT).expect_err("no common group");
    assert_eq!(
        err,
        HandshakeError::NoCommonProfile {
            host: "127.0.0.1".into()
        }
    );
}

#[test]
fn a_tls12_only_server_is_refused_with_a_named_error_not_reached_over_tls12() {
    let listener = TlsListener::start(TLS12_ONLY, vec![kx_group::X25519, kx_group::SECP384R1])
        .expect("listener");
    let err = negotiate(&listener, TIMEOUT).expect_err("TLS 1.2 refused");
    assert_eq!(
        err,
        HandshakeError::NoTls13 {
            host: "127.0.0.1".into()
        }
    );
    assert!(
        err.to_string().contains("does not support TLS 1.3"),
        "{err}"
    );
}

#[test]
fn a_server_that_never_answers_ends_in_a_timeout_within_the_bound() {
    let listener = TlsListener::silent().expect("listener");
    let started = Instant::now();
    let err = negotiate(&listener, Duration::from_secs(1)).expect_err("no answer");
    assert!(matches!(err, HandshakeError::Timeout { .. }), "{err:?}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}
