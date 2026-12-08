//! The receiver's settings: what it tells the iPad, which GPU decodes and how the picture
//! and window behave. They live in settings.ini next to the exe, which the console's
//! settings page writes and a person may also edit by hand.

use std::fs;
use std::path::PathBuf;
use std::sync::{PoisonError, RwLock};

use crate::Result;

const FILE_NAME: &str = "settings.ini";
// Frame rates the iPad may be offered. iPadOS 26 mirrors at 60 at most; 30 halves the data.
pub const FRAME_RATES: [u32; 3] = [30, 60, 120];
// Display sizes offered besides this PC's screen; the iPad fits its own shape inside.
pub const SIZES: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)];
// Decoded frames that may wait for the screen (see `video`): 1 is the least delay, 3 rides
// out the most Wi-Fi bunching.
pub const BUFFERS: [u32; 3] = [1, 2, 3];
// Limits for a size typed by hand: below this nothing is readable, above it is past 8K.
const MIN_SIDE: u32 = 320;
const MAX_SIDE: u32 = 8192;
// The longest receiver name: a Bonjour instance name is at most 63 bytes of UTF-8.
pub const MAX_NAME_BYTES: usize = 63;

static CURRENT: RwLock<Settings> = RwLock::new(Settings::DEFAULT);

/// Every setting. Each is read when it is needed, so a change applies from then on.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    // The name in the iPad's list; empty means this PC's name. Read once, at start.
    pub name: String,
    // The display size told to the iPad; None means this PC's screen. Read per connection.
    pub size: Option<(u32, u32)>,
    // The most frames per second the iPad is offered. Read per connection.
    pub maxFps: u32,
    // The GPU's name as Windows reports it; empty means Windows' default. Read per mirror,
    // like everything below.
    pub gpu: String,
    pub quality: Quality,
    pub buffer: u32,
    pub scaling: Scaling,
    pub fullScreen: bool,
    pub onTop: bool,
}

/// How the GPU scales the picture to the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Fast,
    Best,
}

/// How the picture fills the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scaling {
    // All of the picture, with black bars where the shapes differ.
    Fit,
    // The whole window, cutting off what does not fit.
    Fill,
    // The whole window, distorting the picture.
    Stretch,
}

impl Settings {
    pub const DEFAULT: Self = Self {
        name: String::new(),
        size: None,
        maxFps: 120,
        gpu: String::new(),
        quality: Quality::Fast,
        buffer: 2,
        scaling: Scaling::Fit,
        fullScreen: false,
        onTop: false,
    };
}

/// Read settings.ini into the current settings, logging anything it cannot use. A
/// missing file is written with the defaults, so it can be found and edited.
///
/// Returns:
///     Settings: What is now in effect.
pub fn load() -> Settings {
    let path = match path() {
        Ok(path) => path,
        Err(error) => {
            warning!("Cannot locate the settings file; using defaults: {error}");
            return current();
        }
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) if !path.exists() => {
            if let Err(error) = fs::write(&path, format(&Settings::DEFAULT)) {
                warning!(
                    "Cannot create the settings file {}: {error}",
                    path.display()
                );
            }
            return current();
        }
        Err(error) => {
            warning!("Cannot read {}; using defaults: {error}", path.display());
            return current();
        }
    };

    let (settings, problems) = parse(&text);
    for eachProblem in problems {
        warning!("{}: {eachProblem}", path.display());
    }
    detail!("Settings: {settings:?}");
    *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = settings.clone();

    settings
}

/// The settings now in effect.
///
/// Returns:
///     Settings: A copy; later changes do not alter it.
pub fn current() -> Settings {
    CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Change the settings and save them.
///
/// Parameters:
///     Mandatory:
///         - edit (FnOnce(&mut Settings)): Makes the change.
/// Errors:
///     settings.ini cannot be written; the change still applies to this run.
pub fn change(edit: impl FnOnce(&mut Settings)) -> Result<()> {
    let mut settings = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
    edit(&mut settings);
    detail!("Settings changed to: {settings:?}");
    let text = format(&settings);
    drop(settings);

    fs::write(path()?, text)?;

    Ok(())
}

/// Where settings.ini is: next to the exe, like the logs folder.
///
/// Returns:
///     PathBuf: e.g. "C:\Tools\airplay-windows\settings.ini".
/// Errors:
///     Windows cannot say where the exe is.
pub fn path() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let folder = exe.parent().ok_or("Cannot find the program's folder")?;

    Ok(folder.join(FILE_NAME))
}

/// Read a size as people write it.
///
/// Parameters:
///     Mandatory:
///         - text (&str): e.g. "2560x1440", "2560 × 1440" or "2560*1440".
/// Returns:
///     Option<(u32, u32)>: Width and height, None when unreadable or out of range.
/// Example:
///     "1920 x 1080" -> Some((1920, 1080)); "100x100" -> None
pub fn parseSize(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once(['x', 'X', '×', '*'])?;
    let width: u32 = width.trim().parse().ok()?;
    let height: u32 = height.trim().parse().ok()?;
    let range = MIN_SIDE..=MAX_SIDE;

    (range.contains(&width) && range.contains(&height)).then_some((width, height))
}

/// Read settings.ini's text; an unknown key or value keeps that setting's default.
///
/// Parameters:
///     Mandatory:
///         - text (&str): The file, "key = value" lines and "#" comments.
/// Returns:
///     (Settings, Vec<String>): The settings, and one message per line not understood.
fn parse(text: &str) -> (Settings, Vec<String>) {
    let mut settings = Settings::DEFAULT;
    let mut problems = Vec::new();

    for (index, eachLine) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = eachLine.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            problems.push(format!("line {} has no \"=\": {line}", index + 1));
            continue;
        };
        let value = value.trim();
        let isKnown = match key.trim() {
            "name" => {
                settings.name = value.into();
                value.len() <= MAX_NAME_BYTES && !value.contains('.')
            }
            "size" if value == "screen" => {
                settings.size = None;
                true
            }
            "size" => parseSize(value)
                .map(|size| settings.size = Some(size))
                .is_some(),
            "maxFps" => setFrom(&mut settings.maxFps, value.parse().ok(), &FRAME_RATES),
            "gpu" => {
                settings.gpu = value.into();
                true
            }
            "quality" => match value {
                "fast" => assign(&mut settings.quality, Quality::Fast),
                "best" => assign(&mut settings.quality, Quality::Best),
                _ => false,
            },
            "buffer" => setFrom(&mut settings.buffer, value.parse().ok(), &BUFFERS),
            "scaling" => match value {
                "fit" => assign(&mut settings.scaling, Scaling::Fit),
                "fill" => assign(&mut settings.scaling, Scaling::Fill),
                "stretch" => assign(&mut settings.scaling, Scaling::Stretch),
                _ => false,
            },
            "fullScreen" => parseSwitch(value)
                .map(|on| settings.fullScreen = on)
                .is_some(),
            "onTop" => parseSwitch(value).map(|on| settings.onTop = on).is_some(),
            other => {
                problems.push(format!("line {}: unknown setting \"{other}\"", index + 1));
                continue;
            }
        };
        if !isKnown {
            problems.push(format!(
                "line {}: value not usable, the default is kept: {line}",
                index + 1
            ));
        }
    }
    if settings.name.len() > MAX_NAME_BYTES || settings.name.contains('.') {
        settings.name.clear();
    }

    (settings, problems)
}

/// Write the settings as settings.ini, with a comment for each line.
///
/// Parameters:
///     Mandatory:
///         - settings (&Settings): What to write.
/// Returns:
///     String: The file's text, Windows line ends.
fn format(settings: &Settings) -> String {
    let size = match settings.size {
        Some((width, height)) => format!("{width}x{height}"),
        None => "screen".into(),
    };
    let quality = match settings.quality {
        Quality::Fast => "fast",
        Quality::Best => "best",
    };
    let scaling = match settings.scaling {
        Scaling::Fit => "fit",
        Scaling::Fill => "fill",
        Scaling::Stretch => "stretch",
    };
    let switch = |on: bool| if on { "on" } else { "off" };

    [
        "# AirPlay Screen Mirroring receiver settings. Change them on the program's Settings page, or edit this file and restart the program.".into(),
        "# name: the name in the iPad's list; empty uses the PC name.".into(),
        format!("name = {}", settings.name),
        "# size: the display size told to the iPad. screen follows this PC's screen, or write e.g. 1920x1080.".into(),
        format!("size = {size}"),
        "# maxFps: 30, 60 or 120.".into(),
        format!("maxFps = {}", settings.maxFps),
        "# gpu: the GPU that decodes and draws, by name; empty lets Windows choose.".into(),
        format!("gpu = {}", settings.gpu),
        "# quality: scaling quality, fast (speed first) or best (quality first).".into(),
        format!("quality = {quality}"),
        "# buffer: frame buffer, 1, 2 or 3 frames.".into(),
        format!("buffer = {}", settings.buffer),
        "# scaling: fit (keep aspect ratio), fill (crop to fill) or stretch.".into(),
        format!("scaling = {scaling}"),
        "# fullScreen: go full screen when mirroring starts; onTop: keep the mirror window on top. on or off.".into(),
        format!("fullScreen = {}", switch(settings.fullScreen)),
        format!("onTop = {}", switch(settings.onTop)),
        String::new(),
    ]
    .join("\r\n")
}

/// Set a number if it is one of the allowed values.
///
/// Parameters:
///     Mandatory:
///         - target (&mut u32): The setting.
///         - value (Option<u32>): The number read, if any.
///         - allowed (&[u32]): The values the setting takes.
/// Returns:
///     bool: Whether it was set.
fn setFrom(target: &mut u32, value: Option<u32>, allowed: &[u32]) -> bool {
    let Some(value) = value.filter(|each| allowed.contains(each)) else {
        return false;
    };
    *target = value;

    true
}

/// Set a value; a match arm's way of saying the value was understood.
///
/// Parameters:
///     Mandatory:
///         - target (&mut T): The setting.
///         - value (T): Its new value.
/// Returns:
///     bool: Always true.
fn assign<T>(target: &mut T, value: T) -> bool {
    *target = value;

    true
}

/// Read on/off as written in settings.ini.
///
/// Parameters:
///     Mandatory:
///         - value (&str): "on", "off", "true" or "false".
/// Returns:
///     Option<bool>: None for anything else.
fn parseSwitch(value: &str) -> Option<bool> {
    match value {
        "on" | "true" => Some(true),
        "off" | "false" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writtenSettingsReadBackTheSame() {
        let settings = Settings {
            name: "Living room PC".into(),
            size: Some((2560, 1440)),
            maxFps: 60,
            gpu: "Intel(R) UHD Graphics 630".into(),
            quality: Quality::Best,
            buffer: 3,
            scaling: Scaling::Fill,
            fullScreen: true,
            onTop: true,
        };
        let (read, problems) = parse(&format(&settings));
        assert_eq!(read, settings);
        assert!(problems.is_empty());
    }

    #[test]
    fn badLinesKeepTheirDefaults() {
        let (read, problems) = parse("\u{feff}maxFps = 75\nbuffer=2\ncolour = red\nscaling\n");
        assert_eq!(read, Settings::DEFAULT);
        assert_eq!(problems.len(), 3);
    }

    #[test]
    fn sizesAreReadAsWritten() {
        assert_eq!(parseSize("1920 x 1080"), Some((1920, 1080)));
        assert_eq!(parseSize("2732×2048"), Some((2732, 2048)));
        assert_eq!(parseSize("100x100"), None);
        assert_eq!(parseSize("1920"), None);
    }
}
