//! The Gemini client and the service-account token client offer the hybrid
//! post-quantum key exchange first, read from the ClientHello each one sends.
//!
//! The token client is gcp_auth's own connector, not one kGraf builds, so this
//! also checks that gcp_auth is built on aws-lc-rs with the hybrid group first.

use std::time::Duration;

use kgraf_core::Protocol;
use kgraf_provider::ProviderConfig;
use kgraf_provider_anthropic::BearerSource;
use kgraf_tls::POST_QUANTUM_GROUP;
use kgraf_tls::hello_capture::HelloCapture;

use crate::auth::{CredentialSource, GoogleAuth};
use crate::gemini::{GEMINI_ADAPTER, GeminiAdapter};

#[tokio::test]
async fn the_gemini_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let config = ProviderConfig::new(
        GEMINI_ADAPTER,
        capture.url().trim_end_matches('/'),
        "test-key",
        vec!["gemini-2.5-flash".into()],
        Protocol::Inclusive,
    )
    .expect("config");
    let adapter = GeminiAdapter::api_key(config).expect("adapter");
    let _ = adapter.http.get(capture.url()).send().await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

/// An RSA key generated for this test, PKCS#8 in PEM, as a key file carries it.
fn generated_rsa_pem() -> String {
    use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
    use aws_lc_rs::rsa::{KeyPair, KeySize};
    use base64::Engine as _;
    let key = KeyPair::generate(KeySize::Rsa2048).expect("rsa key");
    let der: Pkcs8V1Der<'static> = key.as_der().expect("pkcs8");
    let b64 = base64::engine::general_purpose::STANDARD.encode(der.as_ref());
    let lines: Vec<&str> = b64
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).expect("ascii"))
        .collect();
    let label = "PRIVATE KEY";
    format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
        lines.join("\n")
    )
}

#[tokio::test]
async fn the_service_account_token_client_offers_the_hybrid_group_first() {
    let capture = HelloCapture::start().expect("listener");
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("key.json");
    let key = serde_json::json!({
        "type": "service_account",
        "project_id": "test-project",
        "private_key": generated_rsa_pem(),
        "client_email": "test@test-project.iam.gserviceaccount.com",
        "token_uri": format!("{}token", capture.url()),
    });
    std::fs::write(&path, key.to_string()).expect("key file");
    let auth = GoogleAuth::new(
        GEMINI_ADAPTER,
        CredentialSource::ServiceAccountFile(path),
        Duration::from_secs(10),
    )
    .expect("auth");
    let _ = auth.bearer().await;
    let groups = capture.offered_groups().expect("hello recorded");
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}
