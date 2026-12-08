//! Counts from the start of a mirror, reported once a second to the window title, the
//! log and the console's iPad page.

use std::time::{Duration, Instant};

use plist::Dictionary;

use crate::video::Player;
use crate::{ipad, rtsp, window};

// How often the counts are reported: often enough to see a stall, and an hour of
// mirroring logs only a few hundred KB.
const REPORT_PERIOD: Duration = Duration::from_secs(1);
// The packet type of the iPad's own report, a plist with its encoder's frame rate.
const IPAD_REPORT: u8 = 5;

/// Counts for the whole mirror.
pub struct Statistics {
    window: isize,
    // The window title without the frame rate.
    title: String,
    session: u32,
    started: Instant,
    // Frames of the periods already reported.
    frames: u64,
    // Packet types other than frames and codec settings, logged the first time each comes.
    seenKinds: [bool; 256],
    // From the iPad's latest report.
    encoderFps: Option<u64>,
    roundTripMs: Option<u64>,
    period: Period,
}

/// Counts since the last report.
struct Period {
    started: Instant,
    frames: u32,
    bytes: u64,
    // The longest the iPad kept us waiting for a packet.
    longestWait: Duration,
    // Decrypting and decoding, from the arrival of a frame's last byte; drawing happens on
    // the presenter thread.
    decodeTime: Duration,
    slowestDecode: Duration,
    otherPackets: u32,
}

impl Statistics {
    /// Start counting now.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - window (isize): The window whose title shows the frame rate.
    ///         - title (String): Its title without the frame rate.
    ///         - session (u32): The control connection, whose iPad details get the counts.
    pub fn new(window: isize, title: String, session: u32) -> Self {
        Self {
            window,
            title,
            session,
            started: Instant::now(),
            frames: 0,
            seenKinds: [false; 256],
            encoderFps: None,
            roundTripMs: None,
            period: Period::new(),
        }
    }

    /// Count a packet's header.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - waited (Duration): How long the header took to come.
    ///         - bytes (usize): Header and payload.
    pub fn packetArrived(&mut self, waited: Duration, bytes: usize) {
        let period = &mut self.period;
        period.longestWait = period.longestWait.max(waited);
        period.bytes += bytes as u64;
    }

    /// Count a decoded frame.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - decodeTime (Duration): From its last byte to the decoder taking it.
    pub fn frameDecoded(&mut self, decodeTime: Duration) {
        let period = &mut self.period;
        period.frames += 1;
        period.decodeTime += decodeTime;
        period.slowestDecode = period.slowestDecode.max(decodeTime);
    }

    /// Note the codec settings the iPad sent.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - config (&[u8]): The avcC record; byte 1 is the profile, byte 3 ten times
    ///           the level.
    pub fn codecArrived(&mut self, config: &[u8]) {
        let (Some(&profile), Some(&level)) = (config.get(1), config.get(3)) else {
            return;
        };
        let profileName = match profile {
            66 => "Baseline".into(),
            77 => "Main".into(),
            100 => "High".into(),
            other => format!("profile {other}"),
        };
        let codec = format!("H.264 {profileName} · level {:.1}", f64::from(level) / 10.0);
        detail!("{codec}");

        ipad::update(self.session, |ipad| {
            if let Some(stream) = &mut ipad.stream {
                stream.codec = codec;
            }
        });
    }

    /// Count a packet that is neither a frame nor codec settings, logging the first of
    /// each type and reading the iPad's reports.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - kind (u8): The packet type.
    ///         - packet (&[u8]): Its payload.
    pub fn otherArrived(&mut self, kind: u8, packet: &[u8]) {
        self.period.otherPackets += 1;
        let isSeen = &mut self.seenKinds[usize::from(kind)];
        if !*isSeen {
            *isSeen = true;
            detail!(
                "Type {kind} packet (only counted from now on): {}",
                rtsp::describeBody(packet)
            );
        }
        if kind != IPAD_REPORT {
            return;
        }

        let Ok(report) = plist::from_bytes::<Dictionary>(packet) else {
            return;
        };
        let number = |key: &str| {
            let value = report.get(key)?;
            value
                .as_unsigned_integer()
                .or_else(|| value.as_real().map(|real| real.round() as u64))
        };
        self.encoderFps = number("encoderCurrentFPS").or(self.encoderFps);
        self.roundTripMs = number("rttAvg").or(self.roundTripMs);
    }

    /// Once a period has passed: show the iPad's frame rate in the window title, log the
    /// period's counts, update the console and start the next period. Checked after every
    /// packet, frames or not.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - player (&Player): Counts the frames it drew and knows the picture size.
    pub fn reportIfDue(&mut self, player: &Player) {
        let elapsed = self.period.started.elapsed();
        if elapsed < REPORT_PERIOD {
            return;
        }

        let period = std::mem::replace(&mut self.period, Period::new());
        let seconds = elapsed.as_secs_f64();
        let receivedFps = f64::from(period.frames) / seconds;
        let shownFps = f64::from(player.takeShownCount()) / seconds;
        let megabits = period.bytes as f64 * 8.0 / seconds / 1e6;
        let decodeAverageMs = (period.decodeTime / period.frames.max(1)).as_secs_f64() * 1e3;
        let decodeSlowestMs = period.slowestDecode.as_secs_f64() * 1e3;
        let longestWaitMs = period.longestWait.as_secs_f64() * 1e3;
        window::setTitle(
            self.window,
            &format!("{} · {receivedFps:.0} fps", self.title),
        );
        detail!(
            "Received {receivedFps:.0} fps, shown {shownFps:.0} fps, {megabits:.1} Mbit/s, decode average {decodeAverageMs:.1} ms, slowest {decodeSlowestMs:.1} ms, longest wait {longestWaitMs:.0} ms, other packets {}",
            period.otherPackets
        );
        self.frames += u64::from(period.frames);

        let (width, height) = player.pictureSize().unwrap_or((0, 0));
        let (encoderFps, roundTripMs) = (self.encoderFps, self.roundTripMs);
        ipad::update(self.session, |ipad| {
            let Some(stream) = &mut ipad.stream else {
                return;
            };
            stream.width = width;
            stream.height = height;
            stream.receivedFps = receivedFps;
            stream.shownFps = shownFps;
            stream.megabits = megabits;
            stream.decodeAverageMs = decodeAverageMs;
            stream.decodeSlowestMs = decodeSlowestMs;
            stream.longestWaitMs = longestWaitMs;
            stream.encoderFps = encoderFps;
            stream.roundTripMs = roundTripMs;
        });
    }

    /// How long the mirror ran and how many frames per second the iPad sent on average.
    ///
    /// Returns:
    ///     String: e.g. "lasted 12 min 5 s, average 58 fps".
    pub fn summary(&self) -> String {
        let elapsed = self.started.elapsed();
        let frames = self.frames + u64::from(self.period.frames);
        let seconds = elapsed.as_secs();

        format!(
            "lasted {} min {} s, average {:.0} fps",
            seconds / 60,
            seconds % 60,
            frames as f64 / elapsed.as_secs_f64()
        )
    }
}

impl Period {
    /// An empty period starting now.
    fn new() -> Self {
        Self {
            started: Instant::now(),
            frames: 0,
            bytes: 0,
            longestWait: Duration::ZERO,
            decodeTime: Duration::ZERO,
            slowestDecode: Duration::ZERO,
            otherPackets: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plist::Value;

    /// The iPad's report gives its encoder's frame rate and the round trip.
    #[test]
    fn iPadReportIsRead() {
        let report = Dictionary::from_iter([
            ("encoderCurrentFPS".to_string(), Value::from(60u64)),
            ("rttAvg".to_string(), Value::from(14.4)),
        ]);
        let mut packet = Vec::new();
        plist::to_writer_binary(&mut packet, &Value::Dictionary(report)).unwrap();
        let mut statistics = Statistics::new(0, String::new(), 0);
        statistics.otherArrived(IPAD_REPORT, &packet);
        assert_eq!(statistics.encoderFps, Some(60));
        assert_eq!(statistics.roundTripMs, Some(14));
    }
}
