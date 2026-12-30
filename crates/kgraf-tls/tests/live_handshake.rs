//! A TLS handshake, and nothing else, against each model provider host and one
//! host known to support the hybrid post-quantum group. No HTTP request is sent,
//! so no API call is made and nothing is billed.
//!
//! Ignored by default because it needs the network:
//!
//! ```text
//! cargo test -p kgraf-tls --test live_handshake -- --ignored --nocapture --test-threads 1
//! ```
//!
//! `each_provider_host_completes_a_handshake_and_reports_its_group` uses the
//! shipped profile (TLS 1.3 only, TLS13_AES_256_GCM_SHA384 only,
//! X25519MLKEM768 then secp384r1 then X25519) and prints one line per host:
//! protocol version, cipher suite, key exchange group. A provider host that
//! answers with a classical group is a fact about that server, not a failure;
//! the test fails when a handshake cannot complete under the profile, or when
//! the known post-quantum host does not select the hybrid group.
//!
//! `which_hosts_accept_ml_kem_1024` offers MLKEM1024 alone and prints whether
//! each host accepts it. It never fails on a refusal: it records whether
//! offering that group would change anything.

use std::sync::Arc;
use std::time::Duration;

use kgraf_tls::{
    HandshakeError, NamedGroup, POST_QUANTUM_GROUP, PROTOCOL_VERSIONS, handshake,
    post_quantum_provider, probe,
};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::{ClientConfig, RootCertStore};

const PROVIDER_HOSTS: &[&str] = &[
    "api.anthropic.com",
    "api.openai.com",
    "generativelanguage.googleapis.com",
    "api.moonshot.ai",
    "bedrock-runtime.us-east-1.amazonaws.com",
];

/// Cloudflare's research host, which selects X25519MLKEM768 when offered.
const KNOWN_POST_QUANTUM_HOST: &str = "pq.cloudflareresearch.com";

const TIMEOUT: Duration = Duration::from_secs(15);

fn hosts() -> impl Iterator<Item = &'static str> {
    PROVIDER_HOSTS
        .iter()
        .copied()
        .chain([KNOWN_POST_QUANTUM_HOST])
}

#[test]
#[ignore = "needs the network; a handshake only, no API call"]
fn each_provider_host_completes_a_handshake_and_reports_its_group() {
    let mut failures = Vec::new();
    for host in hosts() {
        match probe(host, 443, TIMEOUT) {
            Ok(n) => {
                println!(
                    "{host}\t{:?}\t{:?}\t{:?}\t{}",
                    n.version,
                    n.cipher_suite,
                    n.group,
                    if n.is_post_quantum() {
                        "post-quantum"
                    } else {
                        "classical"
                    }
                );
                if host == KNOWN_POST_QUANTUM_HOST && n.group != POST_QUANTUM_GROUP {
                    failures.push(format!("{host} selected {:?}", n.group));
                }
            }
            Err(e) => {
                println!("{host}\tFAILED\t{e}");
                failures.push(e.to_string());
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "needs the network; a handshake only, no API call"]
fn which_hosts_accept_ml_kem_1024() {
    let base = post_quantum_provider().expect("provider");
    let provider = CryptoProvider {
        kx_groups: vec![aws_lc_rs::kx_group::MLKEM1024],
        ..(*base).clone()
    };
    let roots: RootCertStore = webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect();
    let config = Arc::new(
        ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(PROTOCOL_VERSIONS)
            .expect("versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    for host in hosts() {
        match handshake(host, 443, Arc::clone(&config), TIMEOUT) {
            Ok(n) => {
                assert_eq!(n.group, NamedGroup::MLKEM1024);
                println!("{host}\tMLKEM1024 accepted\t{:?}", n.cipher_suite);
            }
            Err(HandshakeError::NoCommonProfile { .. }) => {
                println!("{host}\tMLKEM1024 refused (handshake_failure)");
            }
            Err(e) => println!("{host}\tMLKEM1024 refused\t{e}"),
        }
    }
}
