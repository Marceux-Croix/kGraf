use super::*;
use rustls::CipherSuite;
use rustls::crypto::{SupportedKxGroup, aws_lc_rs, ring};

fn with_groups(groups: Vec<&'static dyn SupportedKxGroup>) -> CryptoProvider {
    CryptoProvider {
        kx_groups: groups,
        cipher_suites: crate::profile::cipher_suites(),
        ..aws_lc_rs::default_provider()
    }
}

fn approved_groups() -> Vec<&'static dyn SupportedKxGroup> {
    crate::profile::offered_groups()
}

#[test]
fn the_provider_offers_the_hybrid_group_then_p384_then_x25519() {
    let provider = post_quantum_provider().expect("provider");
    assert_eq!(
        group_names(&provider),
        vec![
            NamedGroup::X25519MLKEM768,
            NamedGroup::secp384r1,
            NamedGroup::X25519,
        ]
    );
}

#[test]
fn the_provider_offers_only_aes_256_gcm_on_tls13() {
    let provider = post_quantum_provider().expect("provider");
    let suites: Vec<CipherSuite> = provider.cipher_suites.iter().map(|s| s.suite()).collect();
    assert_eq!(suites, vec![CipherSuite::TLS13_AES_256_GCM_SHA384]);
}

#[test]
// rustls deprecates the ring provider because it has no post-quantum
// group; this test builds it on purpose to show it is refused.
#[allow(deprecated)]
fn the_ring_provider_reqwest_used_before_is_refused() {
    let provider = ring::default_provider();
    // The order of ring's classical groups changes between rustls releases;
    // the refusal names whichever one is first.
    let first = format!("{:?}", provider.kx_groups[0].name());
    let err = require_post_quantum_first(&provider).expect_err("ring refused");
    assert_eq!(err, TlsError::NotPostQuantum { first });
}

#[test]
fn a_provider_that_offers_the_hybrid_group_second_is_refused() {
    let provider = with_groups(vec![
        aws_lc_rs::kx_group::X25519,
        aws_lc_rs::kx_group::X25519MLKEM768,
    ]);
    assert!(matches!(
        require_post_quantum_first(&provider),
        Err(TlsError::NotPostQuantum { first }) if first == "X25519"
    ));
}

#[test]
fn a_provider_that_puts_p256_first_is_refused() {
    let provider = with_groups(vec![
        aws_lc_rs::kx_group::SECP256R1,
        aws_lc_rs::kx_group::X25519MLKEM768,
    ]);
    assert!(matches!(
        require_post_quantum_first(&provider),
        Err(TlsError::NotPostQuantum { first }) if first == "secp256r1"
    ));
}

#[test]
fn a_provider_that_offers_p256_anywhere_is_refused() {
    let mut groups = approved_groups();
    groups.push(aws_lc_rs::kx_group::SECP256R1);
    assert_eq!(
        require_post_quantum_first(&with_groups(groups)),
        Err(TlsError::GroupNotApproved {
            group: "secp256r1".to_owned()
        })
    );
}

#[test]
fn a_provider_with_a_tls12_cipher_suite_is_refused() {
    let mut provider = with_groups(approved_groups());
    provider
        .cipher_suites
        .push(aws_lc_rs::cipher_suite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384);
    assert_eq!(
        require_post_quantum_first(&provider),
        Err(TlsError::Tls12Enabled {
            suite: "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384".to_owned()
        })
    );
}

#[test]
fn a_provider_that_offers_aes_128_first_is_refused() {
    let mut provider = with_groups(approved_groups());
    provider.cipher_suites = vec![
        aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256,
        aws_lc_rs::cipher_suite::TLS13_AES_256_GCM_SHA384,
    ];
    assert_eq!(
        require_post_quantum_first(&provider),
        Err(TlsError::CipherSuiteNotApproved {
            first: "TLS13_AES_128_GCM_SHA256".to_owned()
        })
    );
}

#[test]
fn a_provider_with_no_groups_is_refused() {
    assert_eq!(
        require_post_quantum_first(&with_groups(Vec::new())),
        Err(TlsError::NotPostQuantum {
            first: "none".to_owned()
        })
    );
}

#[test]
fn a_pure_ml_kem_group_first_is_not_the_hybrid_and_is_refused() {
    // MLKEM768 alone drops the classical half; the policy is the hybrid.
    let provider = with_groups(vec![aws_lc_rs::kx_group::MLKEM768]);
    assert!(require_post_quantum_first(&provider).is_err());
}

/// Libraries that build their own connector from `aws_lc_rs::default_provider()`
/// (gcp_auth) get the hybrid group first only through rustls's
/// `prefer-post-quantum` feature, which this crate turns on for the process.
/// The rest of that provider is rustls's default (TLS 1.2 suites, secp256r1),
/// so the profile check refuses it: those connectors are a recorded exception,
/// not a client this crate builds.
#[test]
fn the_aws_lc_rs_default_provider_prefers_the_hybrid_group_but_is_not_the_profile() {
    let provider = aws_lc_rs::default_provider();
    assert_eq!(group_names(&provider).first(), Some(&POST_QUANTUM_GROUP));
    assert!(matches!(
        require_post_quantum_first(&provider),
        Err(TlsError::GroupNotApproved { .. } | TlsError::Tls12Enabled { .. })
    ));
}
