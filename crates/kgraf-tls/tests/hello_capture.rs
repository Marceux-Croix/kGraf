//! The groups a real rustls client sends on the wire, read by the loopback
//! listener other crates' tests use. The ring case shows the listener tells a
//! classical client from a post-quantum one.

use std::net::TcpStream;
use std::sync::Arc;

use kgraf_tls::hello_capture::HelloCapture;
use kgraf_tls::{NamedGroup, POST_QUANTUM_GROUP, Trust, client_config};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore};

/// Sends one ClientHello from `config` to a fresh listener; returns the groups.
fn offered_by(config: ClientConfig) -> Vec<NamedGroup> {
    let capture = HelloCapture::start().expect("listener");
    let mut sock = TcpStream::connect(capture.addr()).expect("connect");
    let name = ServerName::try_from("localhost").expect("name");
    let mut conn = ClientConnection::new(Arc::new(config), name).expect("connection");
    // The listener closes after the hello, so the handshake ends in an error.
    let _ = conn.complete_io(&mut sock);
    capture.offered_groups().expect("hello recorded")
}

#[test]
fn the_bundled_roots_client_sends_the_hybrid_group_first() {
    let groups = offered_by(client_config(Trust::BundledRoots).expect("config"));
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[test]
fn the_platform_client_sends_the_hybrid_group_first() {
    let groups = offered_by(client_config(Trust::Platform).expect("config"));
    assert_eq!(groups.first(), Some(&POST_QUANTUM_GROUP), "{groups:?}");
}

#[test]
// rustls deprecates the ring provider because it has no post-quantum
// group; this test builds it on purpose to show what it offers.
#[allow(deprecated)]
fn a_ring_client_is_seen_offering_classical_groups_only() {
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
    let groups = offered_by(config);
    // The order of ring's classical groups changes between rustls releases.
    assert!(!groups.is_empty(), "{groups:?}");
    assert!(!groups.contains(&POST_QUANTUM_GROUP), "{groups:?}");
}
