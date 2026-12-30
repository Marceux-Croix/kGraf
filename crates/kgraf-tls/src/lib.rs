//! The TLS client configuration for every outbound connection kGraf makes.
//!
//! Each HTTP client (model providers, MCP servers and their OAuth endpoints, the
//! update check) is built with [`client_config`]: rustls on aws-lc-rs, TLS 1.3
//! only, TLS13_AES_256_GCM_SHA384, and the hybrid post-quantum key exchange
//! X25519MLKEM768 offered first, then secp384r1, then X25519 (decision 0103).
//! Prompts and code sent to a provider could be recorded today and decrypted
//! later by a quantum computer that breaks X25519; the hybrid group stops that
//! when the server supports it.
//!
//! A server without ML-KEM support still completes the handshake with a
//! classical group. That is the server's choice; [`probe`] reads it with one
//! handshake and no request, so a caller can report it.
//!
//! A server that cannot do TLS 1.3 is not reached over TLS 1.2: the handshake
//! fails, and [`probe`] names it [`HandshakeError::NoTls13`].
//!
//! If the approved provider cannot be built, [`client_config`] returns an
//! error and no client is built.

mod config;
mod error;
mod handshake;
mod handshake_error;
mod profile;
mod provider;

#[cfg(feature = "test-support")]
pub mod hello_capture;
#[cfg(feature = "test-support")]
pub mod tls_listener;

pub use config::{Trust, client_config};
pub use error::TlsError;
pub use handshake::{Negotiated, handshake, https_authority, probe};
pub use handshake_error::HandshakeError;
pub use profile::{APPROVED_GROUPS, FIRST_CIPHER_SUITE, PROTOCOL_VERSIONS, is_post_quantum};
pub use provider::{
    POST_QUANTUM_GROUP, group_names, post_quantum_provider, require_post_quantum_first,
};
pub use rustls::{CipherSuite, NamedGroup, ProtocolVersion};
