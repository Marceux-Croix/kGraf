//! Why a handshake-only check of a server did not complete, named from the
//! rustls or socket error.

use std::io;

use rustls::{AlertDescription, PeerIncompatible};

use crate::error::TlsError;

/// A handshake that did not complete. Each variant names the host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HandshakeError {
    /// The host name did not resolve to an address.
    #[error("`{host}` cannot be resolved: {detail}")]
    Resolve { host: String, detail: String },
    /// No TCP connection could be opened.
    #[error("`{host}` refused the connection: {detail}")]
    Connect { host: String, detail: String },
    /// The handshake did not finish in time.
    #[error("`{host}` did not complete a TLS handshake within {secs} s")]
    Timeout { host: String, secs: u64 },
    /// The server cannot do TLS 1.3. kGraf offers TLS 1.3 only, so it is never
    /// reached over TLS 1.2.
    #[error(
        "`{host}` does not support TLS 1.3; kGraf connects with TLS 1.3 only \
         (decision 0103) and does not fall back to TLS 1.2"
    )]
    NoTls13 { host: String },
    /// The server refused every cipher suite or group the profile offers.
    #[error(
        "`{host}` refused the handshake: it accepts none of the offered cipher suites or key \
         exchange groups (TLS 1.3 with AES-256-GCM; X25519MLKEM768, secp384r1, X25519)"
    )]
    NoCommonProfile { host: String },
    /// Any other handshake failure (a certificate that does not verify, say).
    #[error("the TLS handshake with `{host}` failed: {detail}")]
    Failed { host: String, detail: String },
    /// The client configuration could not be built.
    #[error(transparent)]
    Config(#[from] TlsError),
}

kgraf_diag::impl_diag_code!(HandshakeError, "kgraf-tls", {
    Resolve => "KG-2111",
    Connect => "KG-2112",
    Timeout => "KG-2113",
    NoTls13 => "KG-2114",
    NoCommonProfile => "KG-2115",
    Failed => "KG-2116",
    Config => "KG-2117",
});

/// Names the failure of a handshake step that returned `err`.
pub(crate) fn classify(host: &str, err: &io::Error, secs: u64) -> HandshakeError {
    if matches!(
        err.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) {
        return HandshakeError::Timeout {
            host: host.to_owned(),
            secs,
        };
    }
    match err
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    {
        Some(tls) => classify_tls(host, tls),
        None => HandshakeError::Failed {
            host: host.to_owned(),
            detail: err.to_string(),
        },
    }
}

/// Names a rustls error.
pub(crate) fn classify_tls(host: &str, err: &rustls::Error) -> HandshakeError {
    let host = host.to_owned();
    match err {
        rustls::Error::PeerIncompatible(
            PeerIncompatible::ServerTlsVersionIsDisabledByOurConfig
            | PeerIncompatible::ServerDoesNotSupportTls12Or13
            | PeerIncompatible::SupportedVersionsExtensionRequired,
        )
        | rustls::Error::AlertReceived(AlertDescription::ProtocolVersion) => {
            HandshakeError::NoTls13 { host }
        }
        rustls::Error::AlertReceived(
            AlertDescription::HandshakeFailure | AlertDescription::InsufficientSecurity,
        ) => HandshakeError::NoCommonProfile { host },
        other => HandshakeError::Failed {
            host,
            detail: other.to_string(),
        },
    }
}

#[cfg(test)]
#[path = "handshake_error_tests.rs"]
mod tests;
