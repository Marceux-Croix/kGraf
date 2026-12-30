//! A TLS handshake and nothing else: what a server negotiates with the
//! approved profile. No HTTP request is sent, so no API call is made.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{CipherSuite, ClientConfig, ClientConnection, NamedGroup, ProtocolVersion};

use crate::config::{Trust, client_config};
use crate::handshake_error::{HandshakeError, classify, classify_tls};
use crate::profile::is_post_quantum;

/// What one handshake negotiated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Negotiated {
    pub version: ProtocolVersion,
    pub cipher_suite: CipherSuite,
    pub group: NamedGroup,
}

impl Negotiated {
    /// Whether the key exchange carried an ML-KEM share. `false` means the
    /// session is classical only and open to record-now, decrypt-later.
    pub fn is_post_quantum(&self) -> bool {
        is_post_quantum(self.group)
    }
}

/// One handshake with `host:port` using the model provider clients'
/// configuration ([`Trust::BundledRoots`]).
///
/// # Errors
///
/// A [`HandshakeError`] naming why the handshake did not complete within
/// `timeout` (connect included; name resolution is the system's and is not
/// bounded here, so a caller that must not wait runs this on its own thread).
pub fn probe(host: &str, port: u16, timeout: Duration) -> Result<Negotiated, HandshakeError> {
    let config = client_config(Trust::BundledRoots)?;
    handshake(host, port, Arc::new(config), timeout)
}

/// [`probe`] with a given client configuration.
///
/// # Errors
///
/// As [`probe`].
pub fn handshake(
    host: &str,
    port: u16,
    config: Arc<ClientConfig>,
    timeout: Duration,
) -> Result<Negotiated, HandshakeError> {
    let deadline = Instant::now() + timeout;
    let secs = timeout.as_secs().max(1);
    let timed_out = || HandshakeError::Timeout {
        host: host.to_owned(),
        secs,
    };
    let left = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(timed_out)
    };
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| HandshakeError::Resolve {
            host: host.to_owned(),
            detail: e.to_string(),
        })?
        .collect();
    let mut sock = connect(host, &addrs, &left)?;
    let name = ServerName::try_from(host.to_owned()).map_err(|e| HandshakeError::Failed {
        host: host.to_owned(),
        detail: e.to_string(),
    })?;
    let mut conn = ClientConnection::new(config, name).map_err(|e| classify_tls(host, &e))?;
    while conn.is_handshaking() {
        let wait = left()?;
        sock.set_read_timeout(Some(wait))
            .and_then(|()| sock.set_write_timeout(Some(wait)))
            .map_err(|e| classify(host, &e, secs))?;
        match conn.complete_io(&mut sock) {
            Ok((0, 0)) if conn.is_handshaking() => {
                return Err(HandshakeError::Failed {
                    host: host.to_owned(),
                    detail: "the server closed the connection during the handshake".to_owned(),
                });
            }
            Ok(_) => {}
            Err(e) => return Err(classify(host, &e, secs)),
        }
    }
    let negotiated = Negotiated {
        version: conn.protocol_version().ok_or_else(timed_out)?,
        cipher_suite: conn
            .negotiated_cipher_suite()
            .map(|s| s.suite())
            .ok_or_else(timed_out)?,
        group: conn
            .negotiated_key_exchange_group()
            .map(|g| g.name())
            .ok_or_else(timed_out)?,
    };
    conn.send_close_notify();
    let _ = conn.complete_io(&mut sock);
    Ok(negotiated)
}

fn connect(
    host: &str,
    addrs: &[SocketAddr],
    left: &dyn Fn() -> Result<Duration, HandshakeError>,
) -> Result<TcpStream, HandshakeError> {
    let mut last = format!("`{host}` resolves to no address");
    for addr in addrs {
        match TcpStream::connect_timeout(addr, left()?) {
            Ok(sock) => return Ok(sock),
            Err(e) => last = format!("{addr}: {e}"),
        }
    }
    Err(HandshakeError::Connect {
        host: host.to_owned(),
        detail: last,
    })
}

/// The host and port of an `https://` URL, or `None` for any other scheme or
/// a URL with no host. The port defaults to 443.
pub fn https_authority(url: &str) -> Option<(String, u16)> {
    let rest = url.trim().strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (host, after) = v6.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if after.is_empty() => 443,
            None => return None,
        };
        (host, port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().ok()?),
            None => (authority, 443),
        }
    };
    if host.is_empty() || host.contains(['{', '}']) {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

#[cfg(test)]
#[path = "handshake_tests.rs"]
mod tests;
