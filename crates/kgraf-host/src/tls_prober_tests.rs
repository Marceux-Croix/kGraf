use super::*;

#[test]
fn loopback_names_and_addresses_are_recognized_without_a_lookup() {
    assert!(is_loopback("127.0.0.1"));
    assert!(is_loopback("::1"));
    assert!(is_loopback("[::1]"));
    assert!(is_loopback("LOCALHOST"));
    assert!(!is_loopback("api.anthropic.com"));
    assert!(!is_loopback("10.0.0.1"));
    assert!(!is_loopback("localhost.example.test"));
}

#[test]
fn the_loopback_only_prober_refuses_a_public_host_without_resolving_it() {
    // `.invalid` never resolves (RFC 6761): a lookup would end in a Resolve
    // error, not this refusal.
    let err = LoopbackOnlyProber
        .probe("refused.invalid", 443, Duration::from_secs(1))
        .expect_err("refused");
    assert!(
        matches!(&err, HandshakeError::Failed { detail, .. } if detail.contains("loopback hosts only")),
        "{err:?}"
    );
    assert!(refused_hosts().contains(&"refused.invalid".to_owned()));
}

/// A test build's `Host` never gets the network prober.
#[test]
fn a_test_build_defaults_to_the_loopback_only_prober() {
    let prober = default_prober();
    let err = prober
        .probe("default.invalid", 443, Duration::from_secs(1))
        .expect_err("refused");
    assert!(
        matches!(&err, HandshakeError::Failed { detail, .. } if detail.contains("loopback hosts only")),
        "{err:?}"
    );
}
