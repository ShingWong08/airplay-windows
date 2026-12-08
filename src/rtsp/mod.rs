//! The AirPlay control connection: an RTSP-style text protocol that carries the
//! receiver's details, pairing, the FairPlay key exchange and stream setup.
//!
//! This file accepts connections and routes requests; `message` reads and writes them,
//! `info` answers /info, `pairing` does pair-setup, pair-verify and fp-setup, `setup`
//! handles SETUP and TEARDOWN, and `keepalive` finds a vanished iPad.

mod info;
mod keepalive;
mod message;
mod pairing;
mod setup;

use std::io::BufReader;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use aes::Aes128;
use ctr::Ctr128BE;
use fairplay::FairPlay;

pub use keepalive::keepAlive;
pub use message::describeBody;
use message::{Reply, Request, readRequest, writeReply};
use pairing::Pairing;

use crate::receiver::Receiver;
use crate::{Result, ipad, mirror};

pub type Aes128Ctr = Ctr128BE<Aes128>;
/// The mirror connection, shared so the session can close it when it ends.
pub type MirrorSlot = Arc<Mutex<Option<Arc<mirror::Connection>>>>;

// iOS tries this port first; Bonjour also announces it.
pub const PORT: u16 = 7000;
// Requests that need nothing but a 200 reply.
const ACKNOWLEDGED: [&str; 5] = [
    "/feedback",
    "RECORD",
    "SET_PARAMETER",
    "FLUSH",
    "/audioMode",
];

// Numbers connections in the log, so each line can be traced to one connection.
static CONNECTIONS: AtomicU32 = AtomicU32::new(0);

/// State of one control connection, from /info to TEARDOWN.
struct Session {
    // The connection's number in the log.
    number: u32,
    receiver: Arc<Receiver>,
    // The iPad's address, e.g. "10.0.0.23", for the console.
    peerAddress: String,
    // Where the iPad reached us, port 0; IPv6 link-local needs its scope kept.
    localAddress: SocketAddr,
    fairPlay: FairPlay,
    // None when iOS skips pair-verify, which it does while FEATURES has pairing off.
    pairing: Option<Pairing>,
    // The FairPlay key, hashed with the pair-verify secret if there was one; the mirror
    // keys derive from it.
    streamKey: Option<[u8; 16]>,
    deviceName: String,
    mirrorStream: MirrorSlot,
    // Timing and audio ports promised to iOS; kept open so it can send, never read.
    udpSockets: Vec<UdpSocket>,
}

/// Accept control connections on all IPv4 and IPv6 addresses.
///
/// Parameters:
///     Mandatory:
///         - receiver (Arc<Receiver>): Shared receiver details.
/// Errors:
///     The IPv4 port is in use. IPv6 failing only logs, since iOS also uses IPv4.
pub fn listen(receiver: Arc<Receiver>) -> Result<()> {
    let ipv4 = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).map_err(|error| {
        format!("TCP port {PORT} is not available (another AirPlay program?): {error}")
    })?;
    spawnAcceptLoop(ipv4, receiver.clone());
    match TcpListener::bind((Ipv6Addr::UNSPECIFIED, PORT)) {
        Ok(ipv6) => spawnAcceptLoop(ipv6, receiver),
        Err(error) => warning!("IPv6 is not available, using IPv4 only: {error}"),
    }

    Ok(())
}

/// Serve every connection a listener accepts, each on its own thread, and log how each
/// one ends.
///
/// Parameters:
///     Mandatory:
///         - listener (TcpListener): A bound RTSP listener.
///         - receiver (Arc<Receiver>): Shared receiver details.
fn spawnAcceptLoop(listener: TcpListener, receiver: Arc<Receiver>) {
    thread::spawn(move || {
        for eachConnection in listener.incoming() {
            let stream = match eachConnection {
                Ok(stream) => stream,
                Err(error) => {
                    warning!("Accepting a connection failed: {error}");
                    continue;
                }
            };
            let number = CONNECTIONS.fetch_add(1, Ordering::Relaxed) + 1;
            let receiver = receiver.clone();
            thread::spawn(move || {
                let peer = stream
                    .peer_addr()
                    .map_or_else(|_| "?".into(), |address| address.to_string());
                let opened = Instant::now();
                detail!("#{number} {peer} connected");
                let seconds = || opened.elapsed().as_secs();
                match serve(stream, receiver, number) {
                    Ok(()) => detail!("#{number} {peer} closed the connection ({} s)", seconds()),
                    Err(error) => {
                        warning!(
                            "#{number} {peer} connection lost ({} s): {error}",
                            seconds()
                        )
                    }
                }
            });
        }
    });
}

/// Answer requests on one connection until the iPad closes it or stops answering.
///
/// Parameters:
///     Mandatory:
///         - stream (TcpStream): The accepted connection.
///         - receiver (Arc<Receiver>): Shared receiver details.
///         - number (u32): The connection's number in the log.
/// Errors:
///     A malformed request or a socket error, including keepalive finding the iPad gone.
fn serve(stream: TcpStream, receiver: Arc<Receiver>, number: u32) -> Result<()> {
    keepAlive(&stream)?;
    stream.set_nodelay(true)?;
    let mut writer = stream.try_clone()?;
    let mut localAddress = stream.local_addr()?;
    localAddress.set_port(0);
    let mut session = Session {
        number,
        receiver,
        peerAddress: stream.peer_addr()?.ip().to_string(),
        localAddress,
        fairPlay: FairPlay::new(),
        pairing: None,
        streamKey: None,
        deviceName: String::new(),
        mirrorStream: Arc::default(),
        udpSockets: Vec::new(),
    };
    let mut reader = BufReader::new(stream);

    while let Some(request) = readRequest(&mut reader)? {
        detail!(
            "#{number} ← {} {} | {} | {}",
            request.method,
            request.path,
            request.headers.join(" | "),
            describeBody(&request.body)
        );
        let (status, reply) = match session.handle(&request) {
            Ok(reply) => ("200 OK", reply),
            Err(error) => {
                error!(
                    "#{number} {} {} failed: {error}",
                    request.method, request.path
                );
                ("500 Internal Server Error", Reply::empty())
            }
        };
        detail!("#{number} → {status} | {}", describeBody(&reply.body));
        writeReply(&mut writer, &request, status, &reply)?;
    }

    Ok(())
}

impl Session {
    /// Route a request to its handler.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - request (&Request): The parsed request.
    /// Returns:
    ///     Reply: What to send back with "200 OK".
    /// Errors:
    ///     The handler rejected the request; the caller answers 500.
    fn handle(&mut self, request: &Request) -> Result<Reply> {
        let body = request.body.as_slice();
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/info") => self.info(body),
            ("POST", "/pair-setup") => self.pairSetup(body),
            ("POST", "/pair-verify") => self.pairVerify(body),
            ("POST", "/fp-setup") => self.fairPlaySetup(body),
            ("SETUP", _) => self.setup(body),
            ("TEARDOWN", _) => self.teardown(body),
            ("GET_PARAMETER", _) => Ok(Reply::text(b"volume: 0.000000\r\n".to_vec())),
            (method, path) => {
                if !ACKNOWLEDGED.contains(&method) && !ACKNOWLEDGED.contains(&path) {
                    warning!(
                        "#{} unhandled request {method} {path}, answered 200 anyway",
                        self.number
                    );
                }
                Ok(Reply::empty())
            }
        }
    }
}

impl Drop for Session {
    /// The control connection is gone, so its mirror must stop too.
    fn drop(&mut self) {
        self.stopMirror("control connection ended");
        ipad::leave(self.number);
    }
}

/// A session that is not attached to a socket, for the tests of each part.
#[cfg(test)]
fn testSession() -> Session {
    use ed25519_dalek::SigningKey;

    Session {
        number: 1,
        receiver: Arc::new(Receiver {
            name: "Test".into(),
            hostName: "test".into(),
            deviceId: "02:00:00:00:00:01".into(),
            pairingId: "00000000-0000-0000-0000-000000000001".into(),
            signingKey: SigningKey::from_bytes(&[7; 32]),
            screenWidth: 1920,
            screenHeight: 1080,
            window: 0,
        }),
        peerAddress: "127.0.0.1".into(),
        localAddress: (Ipv4Addr::LOCALHOST, 0).into(),
        fairPlay: FairPlay::new(),
        pairing: None,
        streamKey: None,
        deviceName: String::new(),
        mirrorStream: Arc::default(),
        udpSockets: Vec::new(),
    }
}
