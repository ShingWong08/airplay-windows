//! The iPad page: who the iPad is and, while it mirrors, the picture, codec, frame rate,
//! data rate and timings, refreshed every second.

use super::{Action, Context, Page, spoken};
use crate::console::keys::Key;
use crate::console::list::List;
use crate::console::render::{Row, View};
use crate::ipad::{self, Ipad, Stream};

/// The iPad page.
#[derive(Default)]
pub struct IpadPage {
    list: List,
}

impl Page for IpadPage {
    fn view(&mut self, context: &Context) -> View {
        let rows = ipad::read(|ipad| match ipad {
            Some(ipad) => rows(ipad),
            None => vec![Row::new(
                "State",
                "Not connected",
                format!(
                    "On the iPad, open Control Center → Screen Mirroring → \"{}\".",
                    context.receiver.name
                ),
            )],
        });

        View::new("iPad", rows, "↑↓ select   Esc back")
    }

    fn list(&mut self) -> &mut List {
        &mut self.list
    }

    fn key(&mut self, _key: Key, _context: &Context) -> Action {
        Action::Ignored
    }
}

/// The rows for an iPad, with the mirror's when it runs.
///
/// Parameters:
///     Mandatory:
///         - ipad (&Ipad): The iPad.
/// Returns:
///     Vec<Row>: Who it is, its state, then the stream's numbers.
fn rows(ipad: &Ipad) -> Vec<Row> {
    // iOS calls itself "iPhone OS" in SETUP, iPads included.
    let system = if ipad.model.starts_with("iPad") {
        "iPadOS"
    } else {
        "iOS"
    };
    let state = match (&ipad.stream, &ipad.leftAt) {
        (Some(stream), _) => format!("Mirroring for {}", spoken(stream.started.elapsed())),
        (None, Some(leftAt)) => format!("Left at {leftAt}"),
        (None, None) => "Connected, not mirroring yet".into(),
    };
    let mut rows = vec![
        Row::new(
            "Name",
            &ipad.name,
            "The iPad's name in Settings → General → About.",
        ),
        Row::new("Model", &ipad.model, "Apple's model identifier."),
        Row::new(
            "System",
            format!("{system} {} ({})", ipad.osVersion, ipad.osBuild),
            "System version and build number.",
        ),
        Row::new(
            "AirPlay",
            &ipad.airPlayVersion,
            "The iPad's AirPlay version.",
        ),
        Row::new(
            "Address",
            &ipad.address,
            "The network address the iPad connected from.",
        ),
        Row::new(
            "State",
            state,
            ipad.lastMirror
                .as_ref()
                .map_or_else(String::new, |last| format!("Last time: {last}")),
        ),
    ];
    if let Some(stream) = &ipad.stream {
        rows.extend(streamRows(stream));
    }

    rows
}

/// The numbers of a running mirror.
///
/// Parameters:
///     Mandatory:
///         - stream (&Stream): Updated each second by the mirror thread.
/// Returns:
///     Vec<Row>: Picture, codec, frame rate, data rate, decoding and network.
fn streamRows(stream: &Stream) -> Vec<Row> {
    let size = if stream.width == 0 {
        "Waiting for the first frame".into()
    } else {
        format!("{} × {}", stream.width, stream.height)
    };
    let encoder = stream
        .encoderFps
        .map_or_else(String::new, |fps| format!(" · iPad encodes {fps}"));
    let roundTrip = stream
        .roundTripMs
        .map_or_else(String::new, |ms| format!(" · round trip {ms} ms"));

    vec![
        Row::new(
            "Picture",
            size,
            "The iPad picks the encoded size from Settings → Display size and its own aspect ratio; it changes when the iPad rotates.",
        ),
        Row::new(
            "Codec",
            if stream.codec.is_empty() {
                "Waiting for the iPad"
            } else {
                stream.codec.as_str()
            },
            "The video format the iPad sends.",
        ),
        Row::new(
            "Frame rate",
            format!(
                "received {:.0} · shown {:.0}{encoder} fps",
                stream.receivedFps, stream.shownFps
            ),
            "Received: frames the iPad sends each second, fewer while the picture is still. Shown: frames drawn on screen each second, at most the screen's refresh rate. iPad encodes: the rate the iPad's encoder reports.",
        ),
        Row::new(
            "Bitrate",
            format!("{:.1} Mbit/s", stream.megabits),
            "Data received each second. The iPad adjusts it to the Wi-Fi and how much the picture changes; the receiver cannot set it.",
        ),
        Row::new(
            "Decoding",
            format!(
                "average {:.1} ms · slowest {:.1} ms",
                stream.decodeAverageMs, stream.decodeSlowestMs
            ),
            format!("How long each frame takes to decode on {}.", stream.gpu),
        ),
        Row::new(
            "Network",
            format!("longest wait {:.0} ms{roundTrip}", stream.longestWaitMs),
            "Longest wait: the longest gap between two packets within a second; it grows when the Wi-Fi is unsteady. Round trip: the network round-trip time the iPad reports.",
        ),
    ]
}
