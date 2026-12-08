//! The settings page: every setting with its value. Enter opens a setting's choices or
//! asks for text, ← → step through the choices in place, and every change is saved at
//! once.

use std::iter::once;

use super::{Action, Context, Page};
use crate::console::keys::{BACKSPACE, ENTER, ESCAPE, Key, LEFT, RIGHT, SPACE};
use crate::console::list::List;
use crate::console::render::{Prompt, Row, View};
use crate::receiver::Receiver;
use crate::settings::{
    self, BUFFERS, FRAME_RATES, MAX_NAME_BYTES, Quality, SIZES, Scaling, Settings,
};
use crate::system;

// The longest text accepted while typing; the name's real limit is checked on Enter.
const MAX_TYPED_CHARS: usize = 64;

/// One line of the page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Size,
    MaxFps,
    Gpu,
    Quality,
    Buffer,
    Scaling,
    FullScreen,
    OnTop,
    Reset,
}

const FIELDS: [Field; 10] = [
    Field::Name,
    Field::Size,
    Field::MaxFps,
    Field::Gpu,
    Field::Quality,
    Field::Buffer,
    Field::Scaling,
    Field::FullScreen,
    Field::OnTop,
    Field::Reset,
];

/// What picking a choice sets.
#[derive(Clone, PartialEq)]
enum Value {
    Size(Option<(u32, u32)>),
    // Asks for a size to be typed.
    CustomSize,
    MaxFps(u32),
    Gpu(String),
    Quality(Quality),
    Buffer(u32),
    Scaling(Scaling),
}

/// One choice of a setting.
struct Choice {
    text: String,
    // A few words beside it, e.g. "lowest delay".
    note: String,
    value: Value,
}

/// What the page is doing.
#[derive(Default)]
enum Mode {
    #[default]
    Browse,
    // Picking one of a setting's choices.
    Choose(Field, List),
    // Typing a setting's text; the last refusal's reason, if any.
    Type(Field, String, String),
}

/// The settings page.
#[derive(Default)]
pub struct SettingsPage {
    list: List,
    mode: Mode,
}

impl Page for SettingsPage {
    fn view(&mut self, context: &Context) -> View {
        let current = settings::current();
        let receiver = &context.receiver;
        let browse = |hint: &str| View {
            status: "Changes are saved to settings.ini at once.".into(),
            ..View::new("Settings", fieldRows(&current, receiver), hint)
        };

        match &self.mode {
            Mode::Browse => browse("↑↓ select   Enter change   ←→ switch   Esc back"),
            Mode::Choose(field, _) => {
                let selected = currentChoice(*field, &current, receiver);
                let rows = choices(*field, receiver)
                    .into_iter()
                    .enumerate()
                    .map(|(index, choice)| {
                        let mark = if Some(index) == selected { "x" } else { " " };
                        Row::new(
                            format!("[{mark}] {}", choice.text),
                            choice.note,
                            detail(*field, receiver),
                        )
                    })
                    .collect();
                View::new(
                    format!("Settings › {}", label(*field)),
                    rows,
                    "↑↓ select   Enter confirm   Esc back",
                )
            }
            Mode::Type(field, text, problem) => View {
                prompt: Some(Prompt {
                    label: promptLabel(*field).into(),
                    text: text.clone(),
                    problem: problem.clone(),
                }),
                ..browse("Enter save   Esc cancel   Backspace delete")
            },
        }
    }

    fn list(&mut self) -> &mut List {
        match &mut self.mode {
            Mode::Choose(_, list) => list,
            Mode::Browse | Mode::Type(..) => &mut self.list,
        }
    }

    fn key(&mut self, key: Key, context: &Context) -> Action {
        let receiver = &context.receiver;
        match &mut self.mode {
            Mode::Browse => self.browseKey(key, receiver),
            Mode::Choose(field, list) => {
                let field = *field;
                match key.code {
                    ENTER | SPACE => {
                        let picked = choices(field, receiver)
                            .into_iter()
                            .nth(list.selected)
                            .map(|choice| choice.value);
                        self.mode = match picked {
                            Some(Value::CustomSize) => typing(Field::Size, &settings::current()),
                            Some(value) => {
                                save(|settings| apply(value, settings));
                                Mode::Browse
                            }
                            None => Mode::Browse,
                        };
                        Action::Done
                    }
                    ESCAPE | LEFT | BACKSPACE => {
                        self.mode = Mode::Browse;
                        Action::Done
                    }
                    _ => Action::Ignored,
                }
            }
            Mode::Type(field, text, problem) => {
                match key.code {
                    ENTER => match submit(*field, text) {
                        Ok(()) => self.mode = Mode::Browse,
                        Err(reason) => *problem = reason.into(),
                    },
                    ESCAPE => self.mode = Mode::Browse,
                    BACKSPACE => {
                        text.pop();
                    }
                    _ => {
                        if let Some(character) = key.character
                            && text.chars().count() < MAX_TYPED_CHARS
                        {
                            text.push(character);
                        }
                    }
                }
                // Every key belongs to the text, so none moves the list.
                Action::Done
            }
        }
    }
}

impl SettingsPage {
    /// Keys on the list of settings.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - key (Key): The key pressed.
    ///         - receiver (&Receiver): For the screen size and the PC's name.
    /// Returns:
    ///     Action: Done for Enter, Space and ← →; Ignored for the rest.
    fn browseKey(&mut self, key: Key, receiver: &Receiver) -> Action {
        let field = FIELDS[self.list.selected.min(FIELDS.len() - 1)];
        let current = settings::current();

        match (key.code, field) {
            (ENTER | SPACE, Field::Name) => self.mode = typing(Field::Name, &current),
            (ENTER | SPACE | LEFT | RIGHT, Field::FullScreen) => {
                save(|settings| settings.fullScreen = !settings.fullScreen);
            }
            (ENTER | SPACE | LEFT | RIGHT, Field::OnTop) => {
                save(|settings| settings.onTop = !settings.onTop);
            }
            (ENTER | SPACE, Field::Reset) => save(|settings| *settings = Settings::DEFAULT),
            (ENTER | SPACE, _) => {
                let list = List::at(currentChoice(field, &current, receiver).unwrap_or(0));
                self.mode = Mode::Choose(field, list);
            }
            (LEFT | RIGHT, _) => {
                let steps: Vec<Value> = choices(field, receiver)
                    .into_iter()
                    .map(|choice| choice.value)
                    .filter(|value| *value != Value::CustomSize)
                    .collect();
                if steps.is_empty() {
                    return Action::Done;
                }
                let position = currentChoice(field, &current, receiver)
                    .filter(|index| *index < steps.len())
                    .unwrap_or(0);
                let next = if key.code == RIGHT {
                    (position + 1) % steps.len()
                } else {
                    (position + steps.len() - 1) % steps.len()
                };
                let value = steps[next].clone();
                save(|settings| apply(value, settings));
            }
            _ => return Action::Ignored,
        }

        Action::Done
    }
}

/// The page's list: each setting and its value.
///
/// Parameters:
///     Mandatory:
///         - settings (&Settings): The settings now.
///         - receiver (&Receiver): For the screen size and names.
/// Returns:
///     Vec<Row>: One row per FIELDS entry.
fn fieldRows(settings: &Settings, receiver: &Receiver) -> Vec<Row> {
    FIELDS
        .iter()
        .map(|field| {
            Row::new(
                label(*field),
                valueText(*field, settings, receiver),
                detail(*field, receiver),
            )
        })
        .collect()
}

/// A setting's name on the page.
fn label(field: Field) -> &'static str {
    match field {
        Field::Name => "Receiver name",
        Field::Size => "Display size",
        Field::MaxFps => "Max frame rate",
        Field::Gpu => "GPU",
        Field::Quality => "Scaling quality",
        Field::Buffer => "Frame buffer",
        Field::Scaling => "Scaling mode",
        Field::FullScreen => "Start full screen",
        Field::OnTop => "Always on top",
        Field::Reset => "Restore defaults",
    }
}

/// A setting's value as shown on the page.
///
/// Parameters:
///     Mandatory:
///         - field (Field): The setting.
///         - settings (&Settings): The settings now.
///         - receiver (&Receiver): For the screen size and the name in use.
/// Returns:
///     String: e.g. "1920 × 1080", "[x]".
fn valueText(field: Field, settings: &Settings, receiver: &Receiver) -> String {
    let check = |on: bool| if on { "[x]" } else { "[ ]" }.to_string();

    match field {
        Field::Name => {
            let (wanted, text) = if settings.name.is_empty() {
                (
                    &receiver.hostName,
                    format!("{} (PC name)", receiver.hostName),
                )
            } else {
                (&settings.name, settings.name.clone())
            };
            if *wanted == receiver.name {
                text
            } else {
                format!("{text} (after a restart)")
            }
        }
        Field::Size => sizeText(settings, receiver),
        Field::MaxFps => format!("{} fps", settings.maxFps),
        Field::Gpu => gpuText(settings),
        Field::Quality => qualityText(settings.quality).into(),
        Field::Buffer => framesText(settings.buffer),
        Field::Scaling => scalingText(settings.scaling).into(),
        Field::FullScreen => check(settings.fullScreen),
        Field::OnTop => check(settings.onTop),
        Field::Reset => String::new(),
    }
}

/// What a setting does and when a change applies, shown under the list.
///
/// Parameters:
///     Mandatory:
///         - field (Field): The setting.
///         - receiver (&Receiver): For the PC's name.
/// Returns:
///     String: One or two sentences.
fn detail(field: Field, receiver: &Receiver) -> String {
    match field {
        Field::Name => format!(
            "The name in the iPad's Screen Mirroring list. Leave it empty to use the PC name \"{}\". Applies after a restart.",
            receiver.hostName
        ),
        Field::Size => "How big this side's display is, as told to the iPad. The iPad encodes within this size at its own aspect ratio: larger is sharper but needs more Wi-Fi bandwidth and decode time. Applies the next time the iPad connects.".into(),
        Field::MaxFps => "The most frames per second the iPad may send. iPadOS 26 mirrors at 60 fps at most, so 120 still gives 60; 30 halves the bandwidth. Applies the next time the iPad connects.".into(),
        Field::Gpu => "Which GPU decodes and draws. Auto is the Windows default. A GPU with no screen attached copies every frame once more to the one with the screen. Applies at the next mirror.".into(),
        Field::Quality => "How the GPU scales the picture to the window. Speed has the lowest delay; quality asks the GPU for better scaling, depending on its driver. Applies at the next mirror.".into(),
        Field::Buffer => "How many decoded frames may wait for the screen. Wi-Fi often delivers two frames at once: more frames skip less, but each adds a frame of delay. With 60 fps arriving in pairs, 1 frame drew about 43 fps, 2 about 54, 3 about 57. Applies at the next mirror.".into(),
        Field::Scaling => "Fit: the whole picture in the window, with black bars. Fill: covers the window and crops what spills over. Stretch: covers the window and distorts the picture. Applies at the next mirror.".into(),
        Field::FullScreen => "Go full screen as soon as mirroring starts. F11 or a double-click switches at any time; Esc leaves full screen. Applies at the next mirror.".into(),
        Field::OnTop => "Keep the mirror window above other windows. Applies at the next mirror.".into(),
        Field::Reset => "Set every setting above back to its default.".into(),
    }
}

/// A setting's choices, in order.
///
/// Parameters:
///     Mandatory:
///         - field (Field): The setting.
///         - receiver (&Receiver): For the screen size.
/// Returns:
///     Vec<Choice>: Empty for settings that are typed, ticked or a command.
fn choices(field: Field, receiver: &Receiver) -> Vec<Choice> {
    let choice = |text: String, note: &str, value| Choice {
        text,
        note: note.into(),
        value,
    };

    match field {
        Field::Size => once(choice(
            format!(
                "Match screen ({} × {})",
                receiver.screenWidth, receiver.screenHeight
            ),
            "",
            Value::Size(None),
        ))
        .chain(SIZES.iter().map(|&(width, height)| {
            choice(
                format!("{width} × {height}"),
                "",
                Value::Size(Some((width, height))),
            )
        }))
        .chain(once(choice(
            "Custom...".into(),
            "type any size",
            Value::CustomSize,
        )))
        .collect(),
        Field::MaxFps => FRAME_RATES
            .iter()
            .map(|&fps| {
                let note = match fps {
                    30 => "half the bandwidth",
                    60 => "the iPadOS 26 mirroring limit",
                    _ => "the iPad still sends 60",
                };
                choice(format!("{fps} fps"), note, Value::MaxFps(fps))
            })
            .collect(),
        Field::Gpu => {
            let gpus = system::get().map_or(&[][..], |system| &system.gpus[..]);
            once(choice(
                "Auto".into(),
                gpus.first()
                    .map_or("Windows default", |gpu| gpu.name.as_str()),
                Value::Gpu(String::new()),
            ))
            .chain(gpus.iter().map(|gpu| {
                let note = if gpu.screens.is_empty() {
                    "no screen attached"
                } else {
                    "screen attached"
                };
                choice(gpu.name.clone(), note, Value::Gpu(gpu.name.clone()))
            }))
            .collect()
        }
        Field::Quality => vec![
            choice(
                "Speed".into(),
                "lowest delay",
                Value::Quality(Quality::Fast),
            ),
            choice(
                "Quality".into(),
                "better scaling",
                Value::Quality(Quality::Best),
            ),
        ],
        Field::Buffer => BUFFERS
            .iter()
            .map(|&frames| {
                let note = match frames {
                    1 => "lowest delay, skips frames",
                    2 => "balanced",
                    _ => "smoothest, one more frame of delay",
                };
                choice(framesText(frames), note, Value::Buffer(frames))
            })
            .collect(),
        Field::Scaling => vec![
            choice("Fit".into(), "black bars", Value::Scaling(Scaling::Fit)),
            choice(
                "Fill".into(),
                "crops what spills over",
                Value::Scaling(Scaling::Fill),
            ),
            choice(
                "Stretch".into(),
                "distorts the picture",
                Value::Scaling(Scaling::Stretch),
            ),
        ],
        Field::Name | Field::FullScreen | Field::OnTop | Field::Reset => Vec::new(),
    }
}

/// Which choice the settings hold now.
///
/// Parameters:
///     Mandatory:
///         - field (Field): The setting.
///         - settings (&Settings): The settings now.
///         - receiver (&Receiver): For the choices.
/// Returns:
///     Option<usize>: The choice's index; "Custom..." for a size not in the list; None for a
///     GPU that is no longer there.
fn currentChoice(field: Field, settings: &Settings, receiver: &Receiver) -> Option<usize> {
    let value = match field {
        Field::Size => Value::Size(settings.size),
        Field::MaxFps => Value::MaxFps(settings.maxFps),
        Field::Gpu => Value::Gpu(settings.gpu.clone()),
        Field::Quality => Value::Quality(settings.quality),
        Field::Buffer => Value::Buffer(settings.buffer),
        Field::Scaling => Value::Scaling(settings.scaling),
        Field::Name | Field::FullScreen | Field::OnTop | Field::Reset => return None,
    };
    let values: Vec<Value> = choices(field, receiver)
        .into_iter()
        .map(|choice| choice.value)
        .collect();

    values
        .iter()
        .position(|each| *each == value)
        .or_else(|| values.iter().position(|each| *each == Value::CustomSize))
}

/// Put a picked value into the settings.
///
/// Parameters:
///     Mandatory:
///         - value (Value): The choice's value; CustomSize changes nothing.
///         - settings (&mut Settings): Changed in place.
fn apply(value: Value, settings: &mut Settings) {
    match value {
        Value::Size(size) => settings.size = size,
        Value::CustomSize => {}
        Value::MaxFps(fps) => settings.maxFps = fps,
        Value::Gpu(name) => settings.gpu = name,
        Value::Quality(quality) => settings.quality = quality,
        Value::Buffer(frames) => settings.buffer = frames,
        Value::Scaling(scaling) => settings.scaling = scaling,
    }
}

/// Start typing a setting, beginning from its current text.
///
/// Parameters:
///     Mandatory:
///         - field (Field): Name or Size.
///         - settings (&Settings): The settings now.
/// Returns:
///     Mode: The typing mode.
fn typing(field: Field, settings: &Settings) -> Mode {
    let text = match (field, settings.size) {
        (Field::Name, _) => settings.name.clone(),
        (_, Some((width, height))) => format!("{width}x{height}"),
        (_, None) => String::new(),
    };

    Mode::Type(field, text, String::new())
}

/// Check typed text and save it.
///
/// Parameters:
///     Mandatory:
///         - field (Field): Name or Size.
///         - text (&str): What was typed.
/// Errors:
///     Why the text cannot be used, to show under it.
fn submit(field: Field, text: &str) -> Result<(), &'static str> {
    let text = text.trim();
    if field == Field::Size {
        let size = settings::parseSize(text)
            .ok_or("Not a size. Type a width and height from 320 to 8192, e.g. 2560x1440.")?;
        save(|settings| settings.size = Some(size));
        return Ok(());
    }
    if text.len() > MAX_NAME_BYTES || text.contains('.') {
        return Err("A name has at most 63 bytes and no \".\".");
    }

    save(|settings| settings.name = text.into());
    Ok(())
}

/// The line asking for text.
fn promptLabel(field: Field) -> &'static str {
    match field {
        Field::Size => "Width × height, e.g. 2732x2048: ",
        _ => "New name (empty for the PC name): ",
    }
}

/// A number of frames as shown to people.
///
/// Parameters:
///     Mandatory:
///         - count (u32): How many frames.
/// Returns:
///     String: e.g. "1 frame", "2 frames".
fn framesText(count: u32) -> String {
    if count == 1 {
        "1 frame".into()
    } else {
        format!("{count} frames")
    }
}

/// Change and save the settings; a file that cannot be written is logged, and the change
/// still holds for this run.
///
/// Parameters:
///     Mandatory:
///         - edit (FnOnce(&mut Settings)): Makes the change.
fn save(edit: impl FnOnce(&mut Settings)) {
    if let Err(error) = settings::change(edit) {
        warning!("Setting changed, but it could not be saved to settings.ini: {error}");
    }
}

/// The display size as shown to people.
///
/// Parameters:
///     Mandatory:
///         - settings (&Settings): The settings.
///         - receiver (&Receiver): For the screen size.
/// Returns:
///     String: e.g. "Match screen 1920 × 1080" or "2560 × 1440".
pub fn sizeText(settings: &Settings, receiver: &Receiver) -> String {
    match settings.size {
        Some((width, height)) => format!("{width} × {height}"),
        None => format!(
            "Match screen {} × {}",
            receiver.screenWidth, receiver.screenHeight
        ),
    }
}

/// The GPU setting as shown to people.
///
/// Parameters:
///     Mandatory:
///         - settings (&Settings): The settings.
/// Returns:
///     String: e.g. "Auto (NVIDIA GeForce GTX 1650 Ti)", or the name with a warning when
///     that GPU is gone.
fn gpuText(settings: &Settings) -> String {
    let gpus = system::get().map_or(&[][..], |system| &system.gpus[..]);
    if settings.gpu.is_empty() {
        return format!(
            "Auto ({})",
            gpus.first()
                .map_or("Windows default", |gpu| gpu.name.as_str())
        );
    }
    let isMissing = system::get().is_some() && !gpus.iter().any(|gpu| gpu.name == settings.gpu);

    if isMissing {
        format!("{} (not found, Auto is used)", settings.gpu)
    } else {
        settings.gpu.clone()
    }
}

/// The scaling quality as shown to people.
fn qualityText(quality: Quality) -> &'static str {
    match quality {
        Quality::Fast => "Speed",
        Quality::Best => "Quality",
    }
}

/// The scaling mode as shown to people.
fn scalingText(scaling: Scaling) -> &'static str {
    match scaling {
        Scaling::Fit => "Fit",
        Scaling::Fill => "Fill",
        Scaling::Stretch => "Stretch",
    }
}
