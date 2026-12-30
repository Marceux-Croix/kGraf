//! Each adapter's HTTP client offers the hybrid post-quantum key exchange first,
//! read from the ClientHello it sends.

use kgraf_core::Protocol;
use kgraf_provider::ProviderConfig;
use kgraf_tls::hello_capture::HelloCapture;
use kgraf_tls::{NamedGroup, POST_QUANTUM_GROUP};

use crate::chat::{ChatCompletionsAdapter, UsageDialect};
use crate::embeddings::{OpenAiEmbeddings, OpenAiRerank};
use crate::responses::OpenAiAdapter;

fn config(url: &str) -> ProviderConfig {
    ProviderConfig::new(
        "openai",
        url.trim_end_matches('/'),
        "test-key",
        vec!["model-x".into()],
        Protocol::Inclusive,
    )
    .expect("config")
}

async fn offered(capture: HelloCapture, client: &reqwest::Client) -> Vec<NamedGroup> {
    let _ = client.get(capture.url()).send().await;
    capture.offered_groups().expect("hello recorded")
}

#[tokio::test]
async fn the_responses_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let adapter = OpenAiAdapter::new(config(&capture.url())).expect("adapter");
    let groups = offered(capture, &adapter.http).await;
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[tokio::test]
async fn the_chat_completions_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let adapter = ChatCompletionsAdapter::new(config(&capture.url()), UsageDialect::Details)
        .expect("adapter");
    let groups = offered(capture, &adapter.http).await;
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[tokio::test]
async fn the_embeddings_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let adapter = OpenAiEmbeddings::new(config(&capture.url())).expect("adapter");
    let groups = offered(capture, &adapter.poster.http).await;
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[tokio::test]
async fn the_rerank_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let adapter = OpenAiRerank::new(config(&capture.url())).expect("adapter");
    let groups = offered(capture, &adapter.poster.http).await;
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
