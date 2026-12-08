//! The home page: what the receiver is doing, one row per page with a summary, and the
//! latest events under them.

use super::settings::sizeText;
use super::{Action, Context, Page, PageId, levelColor};
use crate::console::keys::{ENTER, ESCAPE, Key, SPACE};
use crate::console::list::List;
use crate::console::render::{GREY, Row, View};
use crate::ipad::{self, Ipad};
use crate::{log, settings, system};

// The rows, in order; Enter on each opens the page beside it or ends the program.
const ROWS: [Option<PageId>; 5] = [
    Some(PageId::Ipad),
    Some(PageId::System),
    Some(PageId::Settings),
    Some(PageId::Events),
    None,
];
const QUIT_ROW: usize = 4;
// Latest events under the menu: enough to see a connection come and go.
const FOOTER_LINES: usize = 5;

/// The home page.
#[derive(Default)]
pub struct Home {
    list: List,
}

impl Page for Home {
    fn view(&mut self, context: &Context) -> View {
        let receiver = &context.receiver;
        let (ipadSummary, status) = ipad::read(|ipad| summarize(ipad, &receiver.name));
        let systemSummary = match system::get() {
            Some(system) => [
                receiver.hostName.as_str(),
                system
                    .addresses
                    .first()
                    .map_or("no network", String::as_str),
                system
                    .gpus
                    .first()
                    .map_or("no GPU", |gpu| gpu.name.as_str()),
            ]
            .join(" · "),
            None => "Reading...".into(),
        };
        let current = settings::current();
        let gpu = if current.gpu.is_empty() {
            "GPU auto"
        } else {
            current.gpu.as_str()
        };
        let settingsSummary = format!(
            "{} · up to {} fps · {gpu}",
            sizeText(&current, receiver),
            current.maxFps
        );
        let (lastLine, mut footer) = log::recent(|lines| {
            let last = lines
                .back()
                .map_or_else(String::new, |line| line.text.clone());
            let latest: Vec<Row> = lines
                .iter()
                .skip(lines.len().saturating_sub(FOOTER_LINES))
                .map(|line| Row {
                    label: line.time.clone(),
                    value: format!("{}{}", line.level.prefix(), line.text),
                    detail: String::new(),
                    color: levelColor(line.level),
                })
                .collect();
            (last, latest)
        });
        footer.insert(
            0,
            Row {
                color: GREY,
                ..Row::new("", "Latest", "")
            },
        );

        View {
            title: format!(
                "AirPlay Screen Mirroring receiver {}",
                env!("CARGO_PKG_VERSION")
            ),
            status,
            rows: vec![
                Row::new(
                    "iPad",
                    ipadSummary,
                    "The iPad's name, model and system; while mirroring, its picture, codec, frame rate and bitrate.\nF11 or a double-click switches full screen; closing the mirror window only ends this mirror.",
                ),
                Row::new(
                    "System",
                    systemSummary,
                    "This PC's network addresses, Windows, processor, memory, GPUs, screens and decoders.",
                ),
                Row::new(
                    "Settings",
                    settingsSummary,
                    "Display size, frame rate, GPU, scaling quality, frame buffer, scaling mode and window. Changes are saved at once.",
                ),
                Row::new(
                    "Log",
                    lastLine,
                    format!(
                        "Every message of this run. Each request and the per-second statistics are in the log file: {}",
                        context.logFile
                    ),
                ),
                Row::new(
                    "Quit",
                    "Close the receiver",
                    "End the program. The PC leaves the iPad's Screen Mirroring list.",
                ),
            ],
            footer,
            prompt: None,
            hint: if self.list.selected == QUIT_ROW {
                "Enter or Esc quit   ↑↓ select".into()
            } else {
                "↑↓ select   Enter open   Esc quit".into()
            },
        }
    }

    fn list(&mut self) -> &mut List {
        &mut self.list
    }

    fn key(&mut self, key: Key, _context: &Context) -> Action {
        match key.code {
            ENTER | SPACE => match ROWS.get(self.list.selected).copied().flatten() {
                Some(page) => Action::Open(page),
                None => Action::Quit,
            },
            // Esc first moves to "Quit", so one stray press cannot end a mirror.
            ESCAPE if self.list.selected == QUIT_ROW => Action::Quit,
            ESCAPE => {
                self.list.selected = QUIT_ROW;
                Action::Done
            }
            _ => Action::Ignored,
        }
    }
}

/// The iPad row's value and the line under the title.
///
/// Parameters:
///     Mandatory:
///         - ipad (Option<&Ipad>): The iPad that last asked to mirror.
///         - name (&str): This receiver's name in the iPad's list.
/// Returns:
///     (String, String): e.g. ("Shing's iPad · mirroring · 60 fps", "Mirroring: Shing's iPad").
fn summarize(ipad: Option<&Ipad>, name: &str) -> (String, String) {
    let waiting = format!(
        "Waiting for an iPad: on the iPad, open Control Center → Screen Mirroring → \"{name}\""
    );
    let Some(ipad) = ipad else {
        return ("Not connected".into(), waiting);
    };

    match (&ipad.stream, &ipad.leftAt) {
        (Some(stream), _) => (
            format!(
                "{} · mirroring · {:.0} fps · {} × {}",
                ipad.name, stream.receivedFps, stream.width, stream.height
            ),
            format!("Mirroring: {}", ipad.name),
        ),
        (None, Some(leftAt)) => (format!("{} · left at {leftAt}", ipad.name), waiting),
        (None, None) => (
            format!("{} · connected", ipad.name),
            format!("Connected: {}", ipad.name),
        ),
    }
}
