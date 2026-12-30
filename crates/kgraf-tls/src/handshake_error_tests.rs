use super::*;

fn wrapped(err: rustls::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, err)
}

#[test]
fn a_tls12_server_hello_is_named_no_tls13() {
    let err = wrapped(rustls::Error::PeerIncompatible(
        PeerIncompatible::ServerTlsVersionIsDisabledByOurConfig,
    ));
    assert_eq!(
        classify("h", &err, 5),
        HandshakeError::NoTls13 { host: "h".into() }
    );
}

#[test]
fn a_protocol_version_alert_is_named_no_tls13() {
    let err = wrapped(rustls::Error::AlertReceived(
        AlertDescription::ProtocolVersion,
    ));
    assert_eq!(
        classify("h", &err, 5),
        HandshakeError::NoTls13 { host: "h".into() }
    );
}

#[test]
fn a_handshake_failure_alert_is_named_no_common_profile() {
    let err = wrapped(rustls::Error::AlertReceived(
        AlertDescription::HandshakeFailure,
    ));
    assert_eq!(
        classify("h", &err, 5),
        HandshakeError::NoCommonProfile { host: "h".into() }
    );
}

#[test]
fn a_read_timeout_is_named_a_timeout_with_its_bound() {
    let err = io::Error::from(io::ErrorKind::WouldBlock);
    assert_eq!(
        classify("h", &err, 5),
        HandshakeError::Timeout {
            host: "h".into(),
            secs: 5
        }
    );
}

#[test]
fn any_other_error_keeps_its_text() {
    let err = io::Error::other("reset");
    assert!(matches!(
        classify("h", &err, 5),
        HandshakeError::Failed { detail, .. } if detail.contains("reset")
    ));
}

/// Every code the enum names is a glossary entry of this crate.
#[test]
fn every_handshake_error_code_is_a_glossary_entry_of_kgraf_tls() {
    assert_eq!(
        kgraf_diag::unlisted_codes(HandshakeError::DIAG_CODES, "kgraf-tls"),
        Vec::<String>::new()
    );
}

#[test]
fn a_server_without_tls13_has_its_own_code() {
    use kgraf_diag::DiagCode;
    let err = HandshakeError::NoTls13 { host: "h".into() };
    assert_eq!(err.diag_code(), "KG-2114");
}
