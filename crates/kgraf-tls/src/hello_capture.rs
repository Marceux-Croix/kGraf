//! A loopback listener that records the key exchange groups a TLS client offers.
//!
//! It reads one ClientHello, records its `supported_groups` in order, and closes
//! the connection without answering. The client's request then fails; a test
//! ignores that failure and reads the recorded groups. No certificate is needed,
//! because the groups are sent before the server says anything.

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rustls::NamedGroup;
use rustls::server::Acceptor;

/// How long the listener waits for a client to connect and send its hello.
const WAIT: Duration = Duration::from_secs(20);

/// One listener for one ClientHello.
pub struct HelloCapture {
    addr: SocketAddr,
    groups: mpsc::Receiver<Result<Vec<NamedGroup>, String>>,
}

impl HelloCapture {
    /// Binds a free port on 127.0.0.1 and waits for one connection on a thread.
    ///
    /// # Errors
    ///
    /// The bind error.
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let (tx, groups) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read_one(&listener));
        });
        Ok(Self { addr, groups })
    }

    /// An `https://` URL that reaches this listener.
    pub fn url(&self) -> String {
        format!("https://127.0.0.1:{}/", self.addr.port())
    }

    /// The address this listener is bound to.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The groups the client offered, in its order.
    ///
    /// # Errors
    ///
    /// A description when no client connected in time or the bytes were not a
    /// ClientHello.
    pub fn offered_groups(self) -> Result<Vec<NamedGroup>, String> {
        self.groups
            .recv_timeout(WAIT + Duration::from_secs(5))
            .map_err(|e| format!("no ClientHello was recorded: {e}"))?
    }
}

fn read_one(listener: &TcpListener) -> Result<Vec<NamedGroup>, String> {
    let mut stream = accept_before(listener, Instant::now() + WAIT)?;
    stream
        .set_read_timeout(Some(WAIT))
        .map_err(|e| e.to_string())?;
    let mut acceptor = Acceptor::default();
    loop {
        let read = acceptor
            .read_tls(&mut stream)
            .map_err(|e| format!("reading the ClientHello: {e}"))?;
        match acceptor.accept() {
            Ok(Some(accepted)) => {
                let hello = accepted.client_hello();
                return Ok(hello.named_groups().unwrap_or_default().to_vec());
            }
            Ok(None) if read == 0 => {
                return Err("the client closed before sending a whole ClientHello".to_owned());
            }
            Ok(None) => {}
            Err((e, _)) => return Err(format!("not a ClientHello: {e}")),
        }
    }
}

fn accept_before(listener: &TcpListener, deadline: Instant) -> Result<TcpStream, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).map_err(|e| e.to_string())?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("no client connected".to_owned());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}
