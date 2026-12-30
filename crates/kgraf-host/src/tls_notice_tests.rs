use super::*;
use kgraf_tls::{CipherSuite, NamedGroup};

fn negotiated(group: NamedGroup) -> Negotiated {
    Negotiated {
        version: ProtocolVersion::TLSv1_3,
        cipher_suite: CipherSuite::TLS13_AES_256_GCM_SHA384,
        group,
    }
}

fn routes(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn a_hybrid_session_is_recorded_with_version_suite_and_group() {
    let (standing, s) = notice_for(
        "api.example.test",
        &routes(&["openai"]),
        &Ok(negotiated(NamedGroup::X25519MLKEM768)),
    );
    assert_eq!(standing, Standing::PostQuantum);
    assert!(
        s.contains("TLS 1.3")
            && s.contains("TLS13_AES_256_GCM_SHA384")
            && s.contains("X25519MLKEM768")
            && s.contains("route `openai`"),
        "{s}"
    );
}

#[test]
fn a_classical_session_is_a_warning_that_names_the_group() {
    let (standing, s) = notice_for(
        "bedrock.example.test",
        &routes(&["bedrock", "bedrock-claude"]),
        &Ok(negotiated(NamedGroup::X25519)),
    );
    assert_eq!(standing, Standing::Weak);
    assert!(
        s.starts_with("Warning:")
            && s.contains("X25519, a classical key exchange only")
            && s.contains("routes `bedrock`, `bedrock-claude`")
            && s.contains("The run goes on"),
        "{s}"
    );
}

#[test]
fn a_p384_session_is_classical_too() {
    let (standing, _) = notice_for("h", &routes(&["r"]), &Ok(negotiated(NamedGroup::secp384r1)));
    assert_eq!(standing, Standing::Weak);
}

#[test]
fn a_server_without_tls13_is_a_warning_that_says_calls_will_fail() {
    let (standing, s) = notice_for(
        "old.example.test",
        &routes(&["r"]),
        &Err(HandshakeError::NoTls13 {
            host: "old.example.test".into(),
        }),
    );
    assert_eq!(standing, Standing::Weak);
    assert!(
        s.starts_with("Warning:")
            && s.contains("does not support TLS 1.3")
            && s.contains("will fail"),
        "{s}"
    );
}

#[test]
fn a_timeout_is_unchecked_and_the_run_goes_on() {
    let (standing, s) = notice_for(
        "slow.example.test",
        &routes(&["r"]),
        &Err(HandshakeError::Timeout {
            host: "slow.example.test".into(),
            secs: 5,
        }),
    );
    assert_eq!(standing, Standing::Unchecked);
    assert!(
        s.contains("was not checked") && s.contains("within 5 s") && s.contains("The run goes on"),
        "{s}"
    );
}

#[test]
fn an_unfinished_check_names_its_host_and_routes() {
    let s = unfinished("h.example.test", &routes(&["a", "b"]));
    assert!(
        s.contains("h.example.test") && s.contains("routes `a`, `b`") && s.contains("run ended"),
        "{s}"
    );
}

/// The run says each notice through the persist scrubber; no part of a real
/// notice may read as a secret and be redacted.
#[test]
fn every_notice_passes_the_persist_scrubber_unchanged() {
    let who = routes(&["anthropic", "bedrock"]);
    let results = [
        Ok(negotiated(NamedGroup::X25519MLKEM768)),
        Ok(negotiated(NamedGroup::X25519)),
        Err(HandshakeError::NoTls13 {
            host: "api.anthropic.com".into(),
        }),
        Err(HandshakeError::Timeout {
            host: "api.anthropic.com".into(),
            secs: 5,
        }),
    ];
    for result in &results {
        let (_, s) = notice_for("api.anthropic.com", &who, result);
        assert_eq!(kgraf_secrets::scrub_persist_owned(s.clone()), s);
    }
    let s = unfinished("bedrock-runtime.us-east-1.amazonaws.com", &who);
    assert_eq!(kgraf_secrets::scrub_persist_owned(s.clone()), s);
}
