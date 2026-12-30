//! Why a TLS client configuration could not be built.

/// A refusal to build a TLS client configuration.
///
/// Every variant means no client is built: a caller never falls back to a
/// configuration outside the approved profile (decision 0103).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TlsError {
    /// The provider does not offer the hybrid post-quantum group first, or it
    /// cannot use that group for TLS 1.3.
    #[error(
        "the TLS provider does not offer X25519MLKEM768 first (first offered: {first}); \
         refusing to build a client that would use classical key exchange only"
    )]
    NotPostQuantum {
        /// The group the provider would offer first, or "none".
        first: String,
    },
    /// The provider offers a key exchange group outside the approved profile.
    #[error(
        "the TLS provider offers {group}, which is not an approved key exchange group \
         (X25519MLKEM768, secp384r1, X25519); refusing to build the client"
    )]
    GroupNotApproved {
        /// The first group outside the profile.
        group: String,
    },
    /// The provider carries a TLS 1.2 cipher suite, so TLS 1.2 could be
    /// negotiated.
    #[error(
        "the TLS provider enables the TLS 1.2 cipher suite {suite}; only TLS 1.3 is \
         allowed, so the client is not built"
    )]
    Tls12Enabled {
        /// The first TLS 1.2 suite found.
        suite: String,
    },
    /// The provider does not offer TLS13_AES_256_GCM_SHA384 first.
    #[error(
        "the TLS provider offers {first} first, not TLS13_AES_256_GCM_SHA384; refusing to \
         build the client"
    )]
    CipherSuiteNotApproved {
        /// The suite the provider would offer first, or "none".
        first: String,
    },
    /// rustls rejected the provider or the protocol versions.
    #[error("the TLS client configuration could not be built: {0}")]
    Config(String),
    /// The operating system's certificate verifier could not be set up.
    #[error("the operating system certificate verifier could not be set up: {0}")]
    PlatformVerifier(String),
}

kgraf_diag::impl_diag_code!(TlsError, "kgraf-tls", {
    NotPostQuantum => "KG-2101",
    GroupNotApproved => "KG-2102",
    Tls12Enabled => "KG-2103",
    CipherSuiteNotApproved => "KG-2104",
    Config => "KG-2105",
    PlatformVerifier => "KG-2106",
});

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
