//! The rustls client configuration an HTTP client is built with.

use std::sync::Arc;

use rustls::crypto::CryptoProvider;
use rustls::{ClientConfig, ConfigBuilder, RootCertStore, WantsVerifier};

use crate::error::TlsError;
use crate::profile::PROTOCOL_VERSIONS;
use crate::provider::{post_quantum_provider, require_post_quantum_first};

/// Which certificates a client trusts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// The Mozilla root set compiled into the binary (`webpki-roots`). Model
    /// provider and update clients use it: a root added to the operating system
    /// does not change which hosts they accept.
    BundledRoots,
    /// The operating system's trust store and revocation checks. MCP clients use
    /// it, so a server behind an organization's own certificate authority works.
    Platform,
}

/// A client configuration on the post-quantum provider, TLS 1.3 only.
///
/// Pass it to `reqwest::ClientBuilder::use_preconfigured_tls`. ALPN offers
/// HTTP/1.1 only, as reqwest does when built without its `http2` feature.
///
/// # Errors
///
/// [`TlsError`] when the post-quantum provider, the protocol versions or the
/// platform verifier cannot be set up. No configuration outside the approved
/// profile is returned in its place.
pub fn client_config(trust: Trust) -> Result<ClientConfig, TlsError> {
    let (provider, builder) = profile_builder()?;
    let mut config = match trust {
        Trust::BundledRoots => {
            let roots: RootCertStore = webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect();
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        Trust::Platform => {
            let verifier = rustls_platform_verifier::Verifier::new(provider)
                .map_err(|e| TlsError::PlatformVerifier(e.to_string()))?;
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(verifier))
                .with_no_client_auth()
        }
    };
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    require_post_quantum_first(config.crypto_provider())?;
    Ok(config)
}

/// The approved provider and a builder on it with the approved protocol
/// versions, before the certificate verifier is chosen. The test listener's
/// client config is built from the same builder.
pub(crate) fn profile_builder() -> Result<
    (
        Arc<CryptoProvider>,
        ConfigBuilder<ClientConfig, WantsVerifier>,
    ),
    TlsError,
> {
    let provider = post_quantum_provider()?;
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(PROTOCOL_VERSIONS)
        .map_err(|e| TlsError::Config(e.to_string()))?;
    Ok((provider, builder))
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
