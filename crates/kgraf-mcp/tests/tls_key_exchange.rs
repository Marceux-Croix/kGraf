//! The MCP clients offer the hybrid post-quantum key exchange first, read from
//! the ClientHello each one sends: the Streamable HTTP base client, and the OAuth
//! client driven through `rmcp`'s own token refresh.

mod common;

use std::time::Duration;

use common::refresh_through;
use kgraf_mcp::base_http_client_builder;
use kgraf_mcp::oauth::BoundedOAuthHttpClient;
use kgraf_tls::POST_QUANTUM_GROUP;
use kgraf_tls::hello_capture::HelloCapture;

#[tokio::test]
async fn the_streamable_http_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let client = base_http_client_builder(Duration::from_secs(10))
        .expect("tls")
        .build()
        .expect("client");
    let _ = client.get(capture.url()).send().await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[tokio::test]
async fn the_oauth_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let client = BoundedOAuthHttpClient::new(None).expect("client");
    let _ = refresh_through(client, &format!("{}token", capture.url())).await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
