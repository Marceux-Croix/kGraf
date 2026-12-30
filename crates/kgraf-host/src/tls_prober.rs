//! How the run-start key exchange check reaches a host: the seam that keeps
//! test builds off the network.
//!
//! A production build probes with [`LiveProber`]. A test build (this crate's
//! unit tests, or any build with the `in-process-provider` or `test-support`
//! feature, which only dev-dependencies turn on) gets [`LoopbackOnlyProber`]:
//! it handshakes with a loopback address and refuses any other host before
//! resolving its name, so no test run reaches the network through this path.

use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

use kgraf_tls::{HandshakeError, Negotiated};

/// One handshake with `host:port` within `wait`.
pub trait KeyExchangeProber: Send + Sync {
    /// # Errors
    ///
    /// The [`HandshakeError`] that names why no session was negotiated.
    fn probe(&self, host: &str, port: u16, wait: Duration) -> Result<Negotiated, HandshakeError>;
}

/// The network: kgraf-tls's handshake with the provider clients' profile.
pub struct LiveProber;

impl KeyExchangeProber for LiveProber {
    fn probe(&self, host: &str, port: u16, wait: Duration) -> Result<Negotiated, HandshakeError> {
        kgraf_tls::probe(host, port, wait)
    }
}

/// Loopback only: a host that is not a loopback address or `localhost` is
/// refused without resolving its name, and recorded ([`refused_hosts`]).
pub struct LoopbackOnlyProber;

static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The hosts a [`LoopbackOnlyProber`] refused in this process, oldest first.
pub fn refused_hosts() -> Vec<String> {
    REFUSED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether `host` names this machine without a name lookup.
pub(crate) fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

impl KeyExchangeProber for LoopbackOnlyProber {
    fn probe(&self, host: &str, port: u16, wait: Duration) -> Result<Negotiated, HandshakeError> {
        if !is_loopback(host) {
            REFUSED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(host.to_owned());
            return Err(HandshakeError::Failed {
                host: host.to_owned(),
                detail: "a test build reaches loopback hosts only".to_owned(),
            });
        }
        kgraf_tls::probe(host, port, wait)
    }
}

/// The prober a new `Host` uses: [`LiveProber`] in a production build,
/// [`LoopbackOnlyProber`] in a test build.
pub(crate) fn default_prober() -> std::sync::Arc<dyn KeyExchangeProber> {
    if cfg!(any(
        test,
        feature = "in-process-provider",
        feature = "test-support"
    )) {
        std::sync::Arc::new(LoopbackOnlyProber)
    } else {
        std::sync::Arc::new(LiveProber)
    }
}

#[cfg(test)]
#[path = "tls_prober_tests.rs"]
mod tests;
