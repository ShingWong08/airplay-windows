//! SETUP and TEARDOWN: the session key, the iPad's details, the mirror stream's port, and
//! stopping the mirror again.

use std::net::{TcpListener, UdpSocket};
use std::sync::PoisonError;
use std::thread;

use plist::{Dictionary, Value};

use super::message::{Reply, dictionary};
use super::pairing::sha512Prefix;
use super::{PORT, Session};
use crate::ipad::{self, Ipad};
use crate::{Result, mirror};

// Stream types in SETUP: 110 is the mirrored screen, 96 its sound.
const VIDEO_STREAM: u64 = 110;
const AUDIO_STREAM: u64 = 96;

impl Session {
    /// SETUP: first the session keys ("ekey"), then each stream ("streams").
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - body (&[u8]): A binary plist.
    /// Returns:
    ///     Reply: Ports for timing and events, or one entry per stream with its ports.
    /// Errors:
    ///     A malformed plist, or a key that cannot be unwrapped (no fp-setup before it).
    pub(super) fn setup(&mut self, body: &[u8]) -> Result<Reply> {
        let request: Dictionary = plist::from_bytes(body)?;
        let mut answer = Dictionary::new();

        if let Some(wrappedKey) = request.get("ekey").and_then(Value::as_data) {
            let fairPlayKey = self.fairPlay.decrypt(wrappedKey.try_into()?)?;
            self.streamKey = Some(match &self.pairing {
                Some(pairing) => sha512Prefix(&[&fairPlayKey, &pairing.sharedSecret]),
                None => fairPlayKey,
            });
            let text = |key: &str| {
                request
                    .get(key)
                    .and_then(Value::as_string)
                    .unwrap_or_default()
                    .to_string()
            };
            self.deviceName = match text("name") {
                name if name.is_empty() => "iPad".into(),
                name => name,
            };
            detail!("#{} {} asks to mirror", self.number, self.deviceName);
            ipad::arrive(Ipad {
                session: self.number,
                name: self.deviceName.clone(),
                model: text("model"),
                osVersion: text("osVersion"),
                osBuild: text("osBuildVersion"),
                airPlayVersion: text("sourceVersion"),
                address: self.peerAddress.clone(),
                stream: None,
                lastMirror: None,
                leftAt: None,
            });
            // iOS may open an event connection; this port answers it like any other.
            answer.insert("eventPort".into(), u64::from(PORT).into());
            answer.insert("timingPort".into(), self.bindUdp()?.into());
        }

        if let Some(streams) = request.get("streams").and_then(Value::as_array) {
            let mut answered = Vec::new();
            for eachStream in streams {
                let stream = eachStream
                    .as_dictionary()
                    .ok_or("Malformed streams in SETUP")?;
                let kind = stream
                    .get("type")
                    .and_then(Value::as_unsigned_integer)
                    .ok_or("A stream in SETUP has no type")?;
                let ports = match kind {
                    VIDEO_STREAM => dictionary([
                        ("type", kind.into()),
                        (
                            "dataPort",
                            self.startMirror(streamConnectionId(stream)?)?.into(),
                        ),
                    ]),
                    AUDIO_STREAM => dictionary([
                        ("type", kind.into()),
                        ("dataPort", self.bindUdp()?.into()),
                        ("controlPort", self.bindUdp()?.into()),
                    ]),
                    other => return Err(format!("Unknown stream type {other}").into()),
                };
                answered.push(Value::Dictionary(ports));
            }
            answer.insert("streams".into(), Value::Array(answered));
        }

        Reply::plist(answer)
    }

    /// TEARDOWN: stop the mirror unless only the sound stream is being ended.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - body (&[u8]): Empty (end everything) or a plist listing streams.
    /// Errors:
    ///     A body that is not a plist.
    pub(super) fn teardown(&mut self, body: &[u8]) -> Result<Reply> {
        let request: Dictionary = if body.is_empty() {
            Dictionary::new()
        } else {
            plist::from_bytes(body)?
        };
        let endsVideo = match request.get("streams").and_then(Value::as_array) {
            None => true,
            Some(streams) => streams.iter().any(|each| {
                each.as_dictionary()
                    .and_then(|stream| stream.get("type"))
                    .and_then(Value::as_unsigned_integer)
                    == Some(VIDEO_STREAM)
            }),
        };
        if endsVideo {
            self.stopMirror("iPad asked to stop");
        }

        Ok(Reply::empty())
    }

    /// Close the mirror connection, which ends its thread and hides the window.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - reason (&'static str): Why, for the log, e.g. "iPad asked to stop".
    pub(super) fn stopMirror(&self, reason: &'static str) {
        let connection = self
            .mirrorStream
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(connection) = connection {
            connection.stop(reason);
        }
    }

    /// Open a TCP port for the mirror stream and decode it on a new thread.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - connectionId (u64): The stream's "streamConnectionID", part of its key.
    /// Returns:
    ///     u64: The data port to give iOS.
    /// Errors:
    ///     No session key yet, or no port could be opened.
    fn startMirror(&mut self, connectionId: u64) -> Result<u64> {
        let streamKey = self
            .streamKey
            .ok_or("No ekey received, so the video cannot be decrypted")?;
        let listener = TcpListener::bind(self.localAddress)?;
        let port = listener.local_addr()?.port();
        let stream = mirror::Stream {
            key: sha512Prefix(&[
                format!("AirPlayStreamKey{connectionId}").as_bytes(),
                &streamKey,
            ]),
            iv: sha512Prefix(&[
                format!("AirPlayStreamIV{connectionId}").as_bytes(),
                &streamKey,
            ]),
            window: self.receiver.window,
            deviceName: self.deviceName.clone(),
            session: self.number,
        };
        let slot = self.mirrorStream.clone();
        detail!(
            "#{} video stream {connectionId} waits for the iPad on TCP {port}",
            self.number
        );

        thread::spawn(move || {
            if let Err(error) = mirror::run(listener, &slot, &stream) {
                error!("Mirroring failed: {error}");
            }
        });

        Ok(u64::from(port))
    }

    /// Open a UDP port iOS may send to; it stays open for the session and is never read.
    ///
    /// Returns:
    ///     u64: The port number.
    /// Errors:
    ///     No port could be opened.
    fn bindUdp(&mut self) -> Result<u64> {
        let socket = UdpSocket::bind(self.localAddress)?;
        let port = socket.local_addr()?.port();
        self.udpSockets.push(socket);

        Ok(u64::from(port))
    }
}

/// The "streamConnectionID" of a stream, read as unsigned like iOS writes it.
///
/// Parameters:
///     Mandatory:
///         - stream (&Dictionary): One entry of SETUP's "streams".
/// Returns:
///     u64: The ID; a negative plist integer keeps its 64-bit pattern.
/// Errors:
///     The key is missing or not an integer.
fn streamConnectionId(stream: &Dictionary) -> Result<u64> {
    let id = stream
        .get("streamConnectionID")
        .ok_or("SETUP has no streamConnectionID")?;

    id.as_unsigned_integer()
        .or_else(|| id.as_signed_integer().map(|signed| signed as u64))
        .ok_or_else(|| "streamConnectionID is not an integer".into())
}

#[cfg(test)]
mod tests {
    use super::super::testSession;
    use super::*;

    /// SETUP without pair-verify, as iOS sends it while pairing is off, keeps the
    /// FairPlay key itself as the stream key.
    #[test]
    fn setupWithoutPairVerifyUsesTheFairPlayKey() {
        let mut session = testSession();
        let mut keyMessage = [0; 164];
        keyMessage[4] = 3;
        session.fairPlaySetup(&keyMessage).unwrap();
        let wrappedKey = [5; 72];
        let mut request = Vec::new();
        let ekey = dictionary([("ekey", Value::Data(wrappedKey.to_vec()))]);
        plist::to_writer_binary(&mut request, &Value::Dictionary(ekey)).unwrap();

        let reply: Dictionary = plist::from_bytes(&session.setup(&request).unwrap().body).unwrap();

        let fairPlayKey = session.fairPlay.decrypt(&wrappedKey).unwrap();
        assert_eq!(session.streamKey, Some(fairPlayKey));
        assert!(reply.contains_key("timingPort"));
        assert_eq!(session.deviceName, "iPad");
    }

    /// A negative plist integer keeps its bit pattern, like iOS's unsigned IDs.
    #[test]
    fn streamConnectionIdIsUnsigned() {
        let stream = dictionary([("streamConnectionID", Value::from(-2i64))]);
        assert_eq!(streamConnectionId(&stream).unwrap(), u64::MAX - 1);
    }
}
