//! The mirrored screen: an H.264 stream on its own TCP connection.
//!
//! Each packet is a 128-byte header and a payload. The header starts with the payload size
//! (u32, little endian) and the type in byte 4; byte 5 is 0x10 on key frames.
//! Type 0 is a frame: NAL units with 4-byte length prefixes, AES-128-CTR encrypted as one
//! continuous stream across packets. Type 1 is the codec configuration, an unencrypted
//! avcC record with the SPS and PPS. Type 5 is the iPad's own report, a plist. Other types
//! are heartbeats.
//!
//! `annexb` turns frames into what the decoder reads; `statistics` counts and reports.

mod annexb;
mod statistics;

use std::convert::Infallible;
use std::io::{self, ErrorKind, Read};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::windows::io::AsRawSocket;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use ctr::cipher::{KeyIvInit, StreamCipher};
use windows::Win32::Networking::WinSock::{
    POLLRDNORM, SOCKET, WSAPOLL_EVENT_FLAGS, WSAPOLLFD, WSAPoll,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use annexb::{parameterSets, toAnnexB};
use statistics::Statistics;

use crate::ipad;
use crate::rtsp::{self, Aes128Ctr, MirrorSlot};
use crate::video::Player;
use crate::{Result, log, settings, window};

const HEADER_SIZE: usize = 128;
// iOS connects right after the SETUP reply; 10 s of nothing means it is not coming.
const ACCEPT_TIMEOUT_MS: i32 = 10_000;
// A 4K key frame is a few MB; a larger size means the stream is out of step.
const MAX_PAYLOAD_SIZE: usize = 16 << 20;
// Packet types in header byte 4. Every frame must be decrypted, key frames included,
// or the cipher falls out of step with the stream.
const FRAME: u8 = 0;
const CODEC_CONFIG: u8 = 1;

// The connection drawn in the window, so closing the window can end it.
static SHOWN: Mutex<Option<Arc<Connection>>> = Mutex::new(None);

/// A mirror's connection, shared with its session and the window so either can end the
/// mirror and say why.
pub struct Connection {
    stream: TcpStream,
    // The first reason given; the end of the mirror is logged with it.
    stopReason: OnceLock<&'static str>,
}

/// What a mirror needs from its session.
pub struct Stream {
    // AES key and counter start of the stream.
    pub key: [u8; 16],
    pub iv: [u8; 16],
    // The window handle to draw into.
    pub window: isize,
    // e.g. "Shing's iPad"
    pub deviceName: String,
    // The control connection's number, so the console's iPad details stay its own.
    pub session: u32,
}

/// Wait for the iPad on the data port, then show its screen until the stream ends.
/// A stop asked for by the iPad, the session or the window is logged as an end, a lost
/// connection as a warning, and anything else is returned as an error. The settings are
/// read once here, so a change applies from the next mirror.
///
/// Parameters:
///     Mandatory:
///         - listener (TcpListener): The data port given to iOS in SETUP.
///         - slot (&MirrorSlot): Where the session finds the connection to close it.
///         - stream (&Stream): Keys, window and who the iPad is.
/// Errors:
///     The iPad never connects, the GPU cannot decode, or the stream is malformed.
pub fn run(listener: TcpListener, slot: &MirrorSlot, stream: &Stream) -> Result<()> {
    let socket = acceptWithin(&listener, ACCEPT_TIMEOUT_MS)?;
    rtsp::keepAlive(&socket)?;
    detail!("Video stream connected from {}", socket.peer_addr()?);
    let connection = Arc::new(Connection {
        stream: socket,
        stopReason: OnceLock::new(),
    });
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(connection.clone());
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let settings = settings::current();
    let deviceName = &stream.deviceName;

    // Touch the window only once the player owns it: a second iPad fails here and must
    // not hide the first one's mirror.
    let result = Player::new(stream.window, &settings).and_then(|mut player| {
        *SHOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(connection.clone());
        let title = format!("{deviceName} — AirPlay Screen Mirroring");
        window::show(stream.window, &title, settings.fullScreen, settings.onTop);
        info!("Mirroring started: {deviceName} ({})", player.gpuName());
        log::setStatus(&format!("Mirroring: {deviceName}"));
        ipad::update(stream.session, |ipad| {
            ipad.stream = Some(ipad::Stream::new(player.gpuName().into()));
        });

        let mut statistics = Statistics::new(stream.window, title, stream.session);
        let cipher = Aes128Ctr::new(&stream.key.into(), &stream.iv.into());
        let Err(error) = play(&connection.stream, &mut player, cipher, &mut statistics);
        window::hide(stream.window);
        SHOWN.lock().unwrap_or_else(PoisonError::into_inner).take();
        log::setStatus("Waiting for an iPad");
        let summary = statistics.summary();
        // Closing the connection on purpose fails the read in progress, with an end of
        // stream or a Windows abort (10053) depending on timing.
        let (ending, result) = if let Some(reason) = connection.stopReason.get() {
            let ending = format!("Mirroring ended ({reason}): {summary}");
            info!("{ending}");
            (ending, Ok(()))
        } else if let Some(lost) = error.downcast_ref::<io::Error>() {
            // Every io::Error comes from reading the connection; anything else is a fault.
            let ending = format!("Mirroring lost ({}): {summary}", describeLoss(lost));
            warning!("{ending}");
            (ending, Ok(()))
        } else {
            let fault = format!("{error} ({summary})");
            (format!("Mirroring failed: {fault}"), Err(fault.into()))
        };
        ipad::update(stream.session, |ipad| {
            ipad.stream = None;
            ipad.lastMirror = Some(ending);
        });
        result
    });
    // The player and every COM object it held are gone by now.
    unsafe { CoUninitialize() };
    // Nothing is left for the session to stop; the connection closes with the last copy.
    slot.lock().unwrap_or_else(PoisonError::into_inner).take();

    result
}

/// End the mirror shown in the window. Called when the user closes the window; the
/// receiver keeps running and the iPad can connect again.
pub fn stopShown() {
    let shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(connection) = shown {
        connection.stop("mirror window closed");
    }
}

impl Connection {
    /// End the mirror by closing its connection, which fails the mirror thread's read.
    /// Only the first call does anything, so its reason is the one logged.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - reason (&'static str): Why, e.g. "iPad asked to stop".
    pub fn stop(&self, reason: &'static str) {
        if self.stopReason.set(reason).is_err() {
            return;
        }

        detail!("Stopping the mirror: {reason}");
        // Fails only when the iPad has already closed it, which ends the mirror too.
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Accept one connection, or give up after a timeout instead of blocking forever.
///
/// Parameters:
///     Mandatory:
///         - listener (&TcpListener): A bound listener.
///         - timeoutMs (i32): How long to wait.
/// Errors:
///     Nothing connected in time, or the socket failed.
fn acceptWithin(listener: &TcpListener, timeoutMs: i32) -> Result<TcpStream> {
    let mut poll = WSAPOLLFD {
        fd: SOCKET(listener.as_raw_socket() as usize),
        events: POLLRDNORM,
        revents: WSAPOLL_EVENT_FLAGS(0),
    };
    match unsafe { WSAPoll(&mut poll, 1, timeoutMs) } {
        0 => return Err("The iPad never connected to the video stream port".into()),
        ready if ready < 0 => return Err(io::Error::last_os_error().into()),
        _ => {}
    }
    let (stream, _) = listener.accept()?;

    Ok(stream)
}

/// Read packets, decrypt frames and hand them to the GPU decoder, counting as it goes,
/// until something fails; even a stop on purpose ends here as a failed read.
///
/// Parameters:
///     Mandatory:
///         - stream (&TcpStream): The connected data port.
///         - player (&mut Player): Decodes and draws.
///         - cipher (Aes128Ctr): The stream's cipher, not yet used.
///         - statistics (&mut Statistics): Counts, reported every second.
/// Errors:
///     Always: an io::Error when the connection was closed or broke, otherwise the GPU
///     cannot decode or a packet is malformed (often a wrong key).
fn play(
    mut stream: &TcpStream,
    player: &mut Player,
    mut cipher: Aes128Ctr,
    statistics: &mut Statistics,
) -> Result<Infallible> {
    let mut header = [0u8; HEADER_SIZE];
    // Codec settings and other packets are read into this, reused.
    let mut packet = Vec::new();

    loop {
        let waitStarted = Instant::now();
        stream.read_exact(&mut header)?;
        let size = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let kind = header[4];
        if size > MAX_PAYLOAD_SIZE {
            return Err(
                format!("Packet size {size} makes no sense; the stream is out of step").into(),
            );
        }
        statistics.packetArrived(waitStarted.elapsed(), HEADER_SIZE + size);

        match kind {
            FRAME => {
                let mut arrived = Instant::now();
                player.decode(size, |payload| {
                    stream.read_exact(payload)?;
                    arrived = Instant::now();
                    cipher.apply_keystream(payload);
                    toAnnexB(payload)
                })?;
                statistics.frameDecoded(arrived.elapsed());
            }
            CODEC_CONFIG => {
                packet.resize(size, 0);
                stream.read_exact(&mut packet)?;
                let parameterSets = parameterSets(&packet)?;
                statistics.codecArrived(&packet);
                player.decode(parameterSets.len(), |bytes| {
                    bytes.copy_from_slice(&parameterSets);
                    Ok(())
                })?;
            }
            other => {
                packet.resize(size, 0);
                stream.read_exact(&mut packet)?;
                statistics.otherArrived(other, &packet);
            }
        }
        statistics.reportIfDue(player);
    }
}

/// Say how the connection was lost when nobody asked for the mirror to stop.
///
/// Parameters:
///     Mandatory:
///         - error (&io::Error): From reading the stream.
/// Returns:
///     String: e.g. "iPad closed the video stream".
fn describeLoss(error: &io::Error) -> String {
    match error.kind() {
        ErrorKind::UnexpectedEof => "iPad closed the video stream".into(),
        ErrorKind::ConnectionReset => "iPad reset the connection".into(),
        // Keepalive found the iPad gone, or Windows gave up on the connection.
        _ => format!("connection lost: {error}"),
    }
}
