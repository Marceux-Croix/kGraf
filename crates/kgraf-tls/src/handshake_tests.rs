use super::*;

#[test]
fn an_https_url_gives_its_host_and_port() {
    assert_eq!(
        https_authority("https://api.anthropic.com/v1"),
        Some(("api.anthropic.com".into(), 443))
    );
    assert_eq!(
        https_authority("https://Example.test:8443?x=1"),
        Some(("example.test".into(), 8443))
    );
    assert_eq!(
        https_authority("https://res.openai.azure.com#deployment"),
        Some(("res.openai.azure.com".into(), 443))
    );
    assert_eq!(
        https_authority("https://[::1]:9443/v1"),
        Some(("::1".into(), 9443))
    );
}

#[test]
fn a_url_that_is_not_https_or_has_a_placeholder_gives_none() {
    assert_eq!(https_authority("http://localhost:11434/v1"), None);
    assert_eq!(
        https_authority("https://bedrock-runtime.{region}.amazonaws.com"),
        None
    );
    assert_eq!(https_authority("https://"), None);
    assert_eq!(https_authority("https://host:notaport/"), None);
}

#[test]
fn a_hybrid_group_is_post_quantum_and_x25519_is_not() {
    let mut n = Negotiated {
        version: ProtocolVersion::TLSv1_3,
        cipher_suite: CipherSuite::TLS13_AES_256_GCM_SHA384,
        group: NamedGroup::X25519MLKEM768,
    };
    assert!(n.is_post_quantum());
    n.group = NamedGroup::X25519;
    assert!(!n.is_post_quantum());
}
