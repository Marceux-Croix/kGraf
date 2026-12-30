//! A loopback TLS server whose versions and key exchange groups a test chooses,
//! for checking what a client negotiates with it.
//!
//! The server's certificate is placeholder bytes with a freshly generated
//! P-384 key; [`trusting_client_config`] builds the approved client profile
//! with a verifier that accepts it. Both exist only under the `test-support`
//! feature, so no shipped binary carries a verifier that accepts any server.

use std::io;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, SupportedKxGroup, aws_lc_rs};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use rustls::{
    ClientConfig, DigitallySignedStruct, ServerConfig, ServerConnection, SignatureScheme,
    SupportedProtocolVersion,
};

use crate::config::profile_builder;
use crate::error::TlsError;

/// The groups a test listener can offer.
pub use rustls::crypto::aws_lc_rs::kx_group;

/// A listener that speaks TLS 1.3 only.
pub static TLS13_ONLY: &[&SupportedProtocolVersion] = &[&rustls::version::TLS13];

/// A listener that speaks TLS 1.2 only.
pub static TLS12_ONLY: &[&SupportedProtocolVersion] = &[&rustls::version::TLS12];

/// How long a listener waits for its client.
const WAIT: Duration = Duration::from_secs(20);

/// One loopback server for one connection.
pub struct TlsListener {
    addr: SocketAddr,
    done: mpsc::Receiver<Result<(), String>>,
}

impl TlsListener {
    /// A server that speaks `versions` and selects among `groups`, in the
    /// server's order of preference, for one handshake.
    ///
    /// # Errors
    ///
    /// The bind error, or a server configuration rustls refuses.
    pub fn start(
        versions: &'static [&'static SupportedProtocolVersion],
        groups: Vec<&'static dyn SupportedKxGroup>,
    ) -> io::Result<Self> {
        let config = Arc::new(server_config(versions, groups)?);
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let (tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(serve_one(&listener, config));
        });
        Ok(Self { addr, done })
    }

    /// A server that accepts one connection and never answers, so a
    /// client's handshake waits until its own deadline.
    ///
    /// # Errors
    ///
    /// The bind error.
    pub fn silent() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let (tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let held = listener.accept();
            std::thread::sleep(WAIT);
            drop(held);
            let _ = tx.send(Ok(()));
        });
        Ok(Self { addr, done })
    }

    /// The address this listener is bound to.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// An `https://` URL that reaches this listener.
    pub fn url(&self) -> String {
        format!("https://127.0.0.1:{}/v1", self.addr.port())
    }

    /// The server's own result for the connection: `Err` when its side of
    /// the handshake failed.
    ///
    /// # Errors
    ///
    /// The server's description of the failure, or that no client came.
    pub fn outcome(self) -> Result<(), String> {
        self.done
            .recv_timeout(WAIT + Duration::from_secs(5))
            .map_err(|e| format!("the listener did not finish: {e}"))?
    }
}

fn server_config(
    versions: &'static [&'static SupportedProtocolVersion],
    groups: Vec<&'static dyn SupportedKxGroup>,
) -> io::Result<ServerConfig> {
    let provider = Arc::new(CryptoProvider {
        kx_groups: groups,
        ..aws_lc_rs::default_provider()
    });
    let rng = ::aws_lc_rs::rand::SystemRandom::new();
    let pkcs8 = ::aws_lc_rs::signature::EcdsaKeyPair::generate_pkcs8(
        &::aws_lc_rs::signature::ECDSA_P384_SHA384_ASN1_SIGNING,
        &rng,
    )
    .map_err(|e| io::Error::other(format!("key generation: {e}")))?;
    let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8.as_ref().to_vec()));
    let key = provider
        .key_provider
        .load_private_key(der)
        .map_err(io::Error::other)?;
    let placeholder = CertificateDer::from(b"kgraf loopback test certificate".to_vec());
    let certified = CertifiedKey::new(vec![placeholder], key);
    Ok(ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(certified))))
}

fn serve_one(listener: &TcpListener, config: Arc<ServerConfig>) -> Result<(), String> {
    let (mut sock, _) = listener.accept().map_err(|e| e.to_string())?;
    sock.set_read_timeout(Some(WAIT))
        .map_err(|e| e.to_string())?;
    let mut conn = ServerConnection::new(config).map_err(|e| e.to_string())?;
    while conn.is_handshaking() {
        match conn.complete_io(&mut sock) {
            Ok((0, 0)) if conn.is_handshaking() => {
                return Err("the client closed during the handshake".to_owned());
            }
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    conn.send_close_notify();
    let _ = conn.complete_io(&mut sock);
    Ok(())
}

/// The approved client profile, from the same builder as
/// [`crate::client_config`], with a verifier that accepts the listener's
/// placeholder certificate.
///
/// # Errors
///
/// The [`TlsError`] when the approved provider cannot be built.
pub fn trusting_client_config() -> Result<ClientConfig, TlsError> {
    let (provider, builder) = profile_builder()?;
    let verifier = Arc::new(AcceptListener(provider));
    Ok(builder
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth())
}

/// Accepts the loopback listener's certificate and signature without checking
/// them: the tests read the negotiated version and group, not the server's
/// identity.
#[derive(Debug)]
struct AcceptListener(Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptListener {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
