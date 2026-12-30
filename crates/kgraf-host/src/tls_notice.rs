//! The run notice for what one host negotiated: the key exchange group and
//! protocol version, a warning when the session is classical only.

use kgraf_tls::{HandshakeError, Negotiated, ProtocolVersion};

/// How a key exchange notice reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// A post-quantum group: the record.
    PostQuantum,
    /// A classical group, or a server outside the profile: a warning.
    Weak,
    /// No result: the host was not checked.
    Unchecked,
}

/// The routes that reach one host, as the notice names them.
pub(crate) fn route_list(routes: &[String]) -> String {
    let named: Vec<String> = routes.iter().map(|r| format!("`{r}`")).collect();
    match named.len() {
        1 => format!("route {}", named[0]),
        _ => format!("routes {}", named.join(", ")),
    }
}

fn version_name(v: ProtocolVersion) -> String {
    match v {
        ProtocolVersion::TLSv1_3 => "TLS 1.3".to_owned(),
        ProtocolVersion::TLSv1_2 => "TLS 1.2".to_owned(),
        other => format!("{other:?}"),
    }
}

/// The sentence for `host`, reached by `routes`, from its handshake result.
/// A weak result starts with "Warning:".
pub(crate) fn notice_for(
    host: &str,
    routes: &[String],
    result: &Result<Negotiated, HandshakeError>,
) -> (Standing, String) {
    let who = route_list(routes);
    match result {
        Ok(n) if n.is_post_quantum() => (
            Standing::PostQuantum,
            format!(
                "TLS to {host} ({who}): {}, {:?}, key exchange {:?} (post-quantum hybrid).",
                version_name(n.version),
                n.cipher_suite,
                n.group,
            ),
        ),
        Ok(n) => (
            Standing::Weak,
            format!(
                "Warning: TLS to {host} ({who}) negotiated {:?}, a classical key exchange only \
                 ({}, {:?}): the server did not select X25519MLKEM768, so the prompts and code \
                 this run sends there could be recorded now and decrypted later by a quantum \
                 computer. The run goes on.",
                n.group,
                version_name(n.version),
                n.cipher_suite,
            ),
        ),
        Err(e @ (HandshakeError::NoTls13 { .. } | HandshakeError::NoCommonProfile { .. })) => (
            Standing::Weak,
            format!("Warning: TLS to {host} ({who}): {e}. Calls to this host will fail."),
        ),
        Err(e) => (
            Standing::Unchecked,
            format!("TLS to {host} ({who}) was not checked: {e}. The run goes on."),
        ),
    }
}

/// The sentence for a host whose handshake had not finished when the run
/// ended.
pub(crate) fn unfinished(host: &str, routes: &[String]) -> String {
    format!(
        "TLS to {host} ({}) was not checked: the run ended before the handshake finished.",
        route_list(routes)
    )
}

#[cfg(test)]
#[path = "tls_notice_tests.rs"]
mod tests;
