//! The System-One client offers the hybrid post-quantum key exchange first when
//! its server is reached over TLS, read from the ClientHello it sends.

use super::*;
use kgraf_tls::POST_QUANTUM_GROUP;
use kgraf_tls::hello_capture::HelloCapture;

#[tokio::test]
async fn the_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let client = SystemOneClient::new(capture.url(), 1_000).expect("client");
    let _ = client.http.get(capture.url()).send().await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
