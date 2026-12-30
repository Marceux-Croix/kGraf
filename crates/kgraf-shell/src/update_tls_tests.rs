//! The update clients offer the hybrid post-quantum key exchange first, read from
//! the ClientHello each one sends.

use super::*;
use kgraf_tls::hello_capture::HelloCapture;
use kgraf_tls::{NamedGroup, POST_QUANTUM_GROUP};
use std::time::Duration;

async fn offered(client: &reqwest::Client) -> Vec<NamedGroup> {
    let capture = HelloCapture::start().expect("listener");
    let _ = client.get(capture.url()).send().await;
    capture.offered_groups().expect("hello recorded")
}

#[tokio::test]
async fn the_release_query_client_offers_the_hybrid_group_first() {
    let client = query_client(Duration::from_secs(10)).expect("client");
    let groups = offered(&client).await;
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[tokio::test]
async fn the_download_client_offers_the_hybrid_group_first() {
    let client = download_client(Duration::from_secs(10), Duration::from_secs(10)).expect("client");
    let groups = offered(&client).await;
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
