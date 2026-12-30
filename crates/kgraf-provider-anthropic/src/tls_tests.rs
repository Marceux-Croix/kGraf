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
        "test-key",
        vec!["model-a".into()],
        Protocol::Additive,
    )
    .expect("config");
    let adapter = AnthropicAdapter::new(config).expect("adapter");
    let _ = adapter.http.get(capture.url()).send().await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
