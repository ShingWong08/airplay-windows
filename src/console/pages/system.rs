//! The system page: this PC's addresses, Windows, processor, memory, GPUs, screens and
//! video decoders, and where the log and settings files are.

use super::{Action, Context, Page};
use crate::console::keys::Key;
use crate::console::list::List;
use crate::console::render::{Row, View};
use crate::system::{self, Decoder};
use crate::{rtsp, settings};

/// The system page.
#[derive(Default)]
pub struct SystemPage {
    list: List,
}

impl Page for SystemPage {
    fn view(&mut self, context: &Context) -> View {
        let receiver = &context.receiver;
        let Some(system) = system::get() else {
            return View::new("System", vec![Row::new("", "Reading...", "")], "Esc back");
        };

        let addresses = if system.addresses.is_empty() {
            "Not connected to a network".into()
        } else {
            format!("{}, TCP {}", system.addresses.join(", "), rtsp::PORT)
        };
        let mut rows = vec![
            Row::new(
                "PC name",
                &receiver.hostName,
                format!(
                    "The iPad's Screen Mirroring list shows \"{}\".",
                    receiver.name
                ),
            ),
            Row::new(
                "Addresses",
                addresses,
                "The iPad must be on the same network as this PC. With a VPN on, one address should be on the iPad's network.",
            ),
            Row::new("Windows", &system.os, ""),
            Row::new(
                "Processor",
                format!("{}, {} threads", system.cpu, system.threads),
                "",
            ),
            Row::new("Memory", format!("{:.1} GB", system.memoryGb), ""),
        ];
        for (index, eachGpu) in system.gpus.iter().enumerate() {
            let decodes = if eachGpu.decodes.is_empty() {
                "No hardware decoding".into()
            } else {
                format!("Hardware decodes {}", eachGpu.decodes.join(", "))
            };
            let role = if index == 0 { "Windows default. " } else { "" };
            let screens = match eachGpu.screens.len() {
                1 => "1 screen".to_string(),
                count => format!("{count} screens"),
            };
            rows.push(Row::new(
                format!("GPU {}", index + 1),
                format!("{} · {} MB", eachGpu.name, eachGpu.memoryMb),
                format!("{role}{decodes}. {screens} attached."),
            ));
        }
        let screens = system
            .gpus
            .iter()
            .flat_map(|gpu| gpu.screens.iter().map(move |screen| (gpu, screen)));
        for (index, (gpu, screen)) in screens.enumerate() {
            let primary = if screen.isPrimary {
                " · main screen"
            } else {
                ""
            };
            rows.push(Row::new(
                format!("Screen {}", index + 1),
                format!(
                    "{} × {} · {} Hz{primary}",
                    screen.width, screen.height, screen.hertz
                ),
                format!("{}, driven by {}.", screen.name, gpu.name),
            ));
        }
        rows.extend(system.decoders.iter().map(decoderRow));
        rows.push(Row::new("Log file", &context.logFile, &context.logFile));
        let settingsFile = settings::path()
            .map_or_else(|error| error.to_string(), |path| path.display().to_string());
        rows.push(Row::new("Settings file", &settingsFile, &settingsFile));

        View::new("System", rows, "↑↓ select   Esc back")
    }

    fn list(&mut self) -> &mut List {
        &mut self.list
    }

    fn key(&mut self, _key: Key, _context: &Context) -> Action {
        Action::Ignored
    }
}

/// A row saying whether Windows can decode a codec and what that means for mirroring.
///
/// Parameters:
///     Mandatory:
///         - decoder (&Decoder): A codec and whether its decoder is installed.
/// Returns:
///     Row: e.g. "HEVC decoder  Not installed".
fn decoderRow(decoder: &Decoder) -> Row {
    let meaning = match decoder.codec {
        "H.264" => {
            "The format iPad screen mirroring uses. Built into Windows and decoded on the GPU."
        }
        "HEVC" => {
            "The iPad can also mirror in HEVC, but Windows needs the HEVC Video Extensions first. This receiver takes H.264 only."
        }
        _ => "AirPlay screen mirroring does not use AV1; the iPad never sends it.",
    };

    Row::new(
        format!("{} decoder", decoder.codec),
        if decoder.isInstalled {
            "Installed"
        } else {
            "Not installed"
        },
        meaning,
    )
}
