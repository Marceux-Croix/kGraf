//! The adapter's HTTP client offers the hybrid post-quantum key exchange first,
//! read from the ClientHello it sends.

use super::*;
use kgraf_tls::POST_QUANTUM_GROUP;
use kgraf_tls::hello_capture::HelloCapture;

#[tokio::test]
async fn the_adapter_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let config = ProviderConfig::new(
        ADAPTER,
        capture.url().trim_end_matches('/'),
        "unused",
        vec!["model-a".into()],
        Protocol::Additive,
    )
    .expect("config");
    let auth = AwsAuth {
        access_key_id: "AKIAIOSFODNN7EXAMPLE".into(),
        secret_access_key: "test-secret".into(),
        session_token: None,
        region: "us-east-1".into(),
        bearer_token: None,
    };
    let adapter = BedrockAdapter::with_auth(config, auth).expect("adapter");
    let _ = adapter.http.get(capture.url()).send().await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
