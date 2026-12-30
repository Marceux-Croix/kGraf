//! The post-quantum crypto provider: aws-lc-rs restricted to the approved profile.

use std::sync::Arc;

use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::{NamedGroup, ProtocolVersion};

use crate::error::TlsError;
use crate::profile::{APPROVED_GROUPS, FIRST_CIPHER_SUITE, cipher_suites, offered_groups};

/// The key exchange group every client offers first: the hybrid of X25519 and
/// ML-KEM-768 (FIPS 203). A recorded session stays confidential if either half
/// holds, so a future quantum computer that breaks X25519 alone does not open it.
pub const POST_QUANTUM_GROUP: NamedGroup = NamedGroup::X25519MLKEM768;

/// The aws-lc-rs provider with the approved groups and cipher suites.
///
/// # Errors
///
/// A [`TlsError`] from [`require_post_quantum_first`] when the provider this
/// build links cannot carry the approved profile. No weaker provider is
/// returned in its place.
pub fn post_quantum_provider() -> Result<Arc<CryptoProvider>, TlsError> {
    let provider = CryptoProvider {
        kx_groups: offered_groups(),
        cipher_suites: cipher_suites(),
        ..aws_lc_rs::default_provider()
    };
    require_post_quantum_first(&provider)?;
    Ok(Arc::new(provider))
}

/// Accepts a provider only when it carries the approved profile:
///
/// 1. its first group is [`POST_QUANTUM_GROUP`], usable for TLS 1.3;
/// 2. it offers no group outside [`APPROVED_GROUPS`] (secp256r1 is refused);
/// 3. every cipher suite is a TLS 1.3 suite, so TLS 1.2 cannot be negotiated;
/// 4. its first cipher suite is [`FIRST_CIPHER_SUITE`].
///
/// # Errors
///
/// The [`TlsError`] that names the first rule the provider breaks.
pub fn require_post_quantum_first(provider: &CryptoProvider) -> Result<(), TlsError> {
    match provider.kx_groups.first() {
        Some(group)
            if group.name() == POST_QUANTUM_GROUP
                && group.usable_for_version(ProtocolVersion::TLSv1_3) => {}
        other => {
            return Err(TlsError::NotPostQuantum {
                first: other.map_or_else(|| "none".to_owned(), |g| format!("{:?}", g.name())),
            });
        }
    }
    if let Some(group) = provider
        .kx_groups
        .iter()
        .find(|g| !APPROVED_GROUPS.contains(&g.name()))
    {
        return Err(TlsError::GroupNotApproved {
            group: format!("{:?}", group.name()),
        });
    }
    if let Some(suite) = provider.cipher_suites.iter().find(|s| s.tls13().is_none()) {
        return Err(TlsError::Tls12Enabled {
            suite: format!("{:?}", suite.suite()),
        });
    }
    match provider.cipher_suites.first() {
        Some(suite) if suite.suite() == FIRST_CIPHER_SUITE => Ok(()),
        other => Err(TlsError::CipherSuiteNotApproved {
            first: other.map_or_else(|| "none".to_owned(), |s| format!("{:?}", s.suite())),
        }),
    }
}

/// The groups `provider` offers, in order.
pub fn group_names(provider: &CryptoProvider) -> Vec<NamedGroup> {
    provider.kx_groups.iter().map(|g| g.name()).collect()
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
