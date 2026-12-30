//! The approved TLS profile every outbound client uses: TLS 1.3 only, one
//! AES-256 cipher suite, and the hybrid post-quantum key exchange first
//! (decision 0103).

use rustls::crypto::{SupportedKxGroup, aws_lc_rs};
use rustls::{CipherSuite, NamedGroup, SupportedCipherSuite, SupportedProtocolVersion};

/// The protocol versions a client offers: TLS 1.3 only. TLS 1.2 has no
/// post-quantum key exchange, so a server that cannot do TLS 1.3 is refused
/// with a named error instead of being reached over TLS 1.2.
pub static PROTOCOL_VERSIONS: &[&SupportedProtocolVersion] = &[&rustls::version::TLS13];

/// The cipher suite a client offers first. AES-256 keeps 128-bit strength
/// against Grover's algorithm; AES-128 keeps 64.
pub const FIRST_CIPHER_SUITE: CipherSuite = CipherSuite::TLS13_AES_256_GCM_SHA384;

/// The cipher suites a client offers, in order. Every provider host measured
/// accepts AES-256-GCM-SHA384 alone, so no other suite is offered.
pub(crate) fn cipher_suites() -> Vec<SupportedCipherSuite> {
    vec![aws_lc_rs::cipher_suite::TLS13_AES_256_GCM_SHA384]
}

/// The key exchange groups a client may offer. Any other group in a provider
/// is refused (secp256r1 among them).
pub const APPROVED_GROUPS: &[NamedGroup] = &[
    NamedGroup::X25519MLKEM768,
    NamedGroup::secp384r1,
    NamedGroup::X25519,
];

/// The groups a client offers, in order.
///
/// - X25519MLKEM768 first: a server that supports it selects it. rustls also
///   sends its X25519 half as a second key share, so a server that selects
///   X25519 needs no second round trip.
/// - secp384r1 next: the classical group that meets CNSA 1.0, used by a
///   server that supports it and not the hybrid group.
/// - X25519 last, as a named exception for servers that select neither (a
///   provider host measured to answer X25519). Each such session is reported
///   as classical when the route opens.
pub(crate) fn offered_groups() -> Vec<&'static dyn SupportedKxGroup> {
    vec![
        aws_lc_rs::kx_group::X25519MLKEM768,
        aws_lc_rs::kx_group::SECP384R1,
        aws_lc_rs::kx_group::X25519,
    ]
}

/// Whether `group` carries an ML-KEM share, alone or in a hybrid. A session
/// that negotiated any other group is classical only.
pub fn is_post_quantum(group: NamedGroup) -> bool {
    matches!(
        group,
        NamedGroup::X25519MLKEM768
            | NamedGroup::secp256r1MLKEM768
            | NamedGroup::MLKEM512
            | NamedGroup::MLKEM768
            | NamedGroup::MLKEM1024
    )
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
