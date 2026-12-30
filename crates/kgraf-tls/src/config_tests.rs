use super::*;
use crate::provider::{POST_QUANTUM_GROUP, group_names};

fn check(trust: Trust) {
    let config = client_config(trust).expect("config");
    assert_eq!(
        group_names(config.crypto_provider()).first(),
        Some(&POST_QUANTUM_GROUP),
        "{trust:?}"
    );
    assert_eq!(config.alpn_protocols, vec![b"http/1.1".to_vec()]);
}

#[test]
fn the_bundled_roots_config_is_on_the_post_quantum_provider() {
    check(Trust::BundledRoots);
}

#[test]
fn the_platform_config_is_on_the_post_quantum_provider() {
    check(Trust::Platform);
}
