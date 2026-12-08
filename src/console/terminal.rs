//! The Windows console under the menu: colour output, the alternate screen and its size.

use std::io::{self, IsTerminal, Write};
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::System::Console::{
    CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    ENABLE_WINDOW_INPUT, GetConsoleMode, GetConsoleScreenBufferInfo, GetStdHandle,
    STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
};

use crate::Result;

// The alternate screen keeps the console's scrollback as it was, and a hidden cursor does
// not blink over the menu. LEAVE undoes both.
const ENTER: &str = "\x1b[?1049h\x1b[?25l";
const LEAVE: &str = "\x1b[?25h\x1b[?1049l";
// When Windows cannot say, a console's usual size.
const DEFAULT_SIZE: (usize, usize) = (80, 25);

// Whether the screen is the menu's. Held while drawing, so leaving waits for a frame in
// progress and nothing is drawn after.
static IS_SHOWN: Mutex<bool> = Mutex::new(false);

/// Whether a person is at a console: keys can be read and the screen drawn.
///
/// Returns:
///     bool: false when input or output is redirected.
pub fn isInteractive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Take over the console: colour sequences, resize events and the alternate screen.
///
/// Errors:
///     The console refuses colour sequences, as before Windows 10.
pub fn enter() -> Result<()> {
    let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE)? };
    let mut outputMode = CONSOLE_MODE::default();
    unsafe {
        GetConsoleMode(output, &mut outputMode)?;
        SetConsoleMode(output, outputMode | ENABLE_VIRTUAL_TERMINAL_PROCESSING)?;
    }
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE)? };
    let mut inputMode = CONSOLE_MODE::default();
    unsafe {
        GetConsoleMode(input, &mut inputMode)?;
        SetConsoleMode(input, inputMode | ENABLE_WINDOW_INPUT)?;
    }

    let mut isShown = lock();
    write(ENTER)?;
    *isShown = true;

    Ok(())
}

/// Give the console back as it was; safe to call more than once and from any thread.
pub fn leave() {
    let mut isShown = lock();
    if !*isShown {
        return;
    }

    *isShown = false;
    // A console that is gone has nobody to show anything to.
    let _ = write(LEAVE);
}

/// Draw a frame, unless the program is leaving.
///
/// Parameters:
///     Mandatory:
///         - frame (&str): The whole screen with its colour sequences.
pub fn draw(frame: &str) {
    let isShown = lock();
    if !*isShown {
        return;
    }

    // As in `leave`: a frame that cannot be written has nowhere to go.
    let _ = write(frame);
}

/// The visible part of the console.
///
/// Returns:
///     (usize, usize): Columns and rows.
pub fn size() -> (usize, usize) {
    let Ok(output) = (unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }) else {
        return DEFAULT_SIZE;
    };
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    if unsafe { GetConsoleScreenBufferInfo(output, &mut info) }.is_err() {
        return DEFAULT_SIZE;
    }
    let window = info.srWindow;

    (
        (window.Right - window.Left + 1).max(1) as usize,
        (window.Bottom - window.Top + 1).max(1) as usize,
    )
}

/// Write text to the console in one piece.
///
/// Parameters:
///     Mandatory:
///         - text (&str): Text with colour sequences.
/// Errors:
///     The console is gone.
fn write(text: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(text.as_bytes())?;

    stdout.flush()
}

/// The screen's owner flag, also after a thread panicked while holding it.
fn lock() -> MutexGuard<'static, bool> {
    IS_SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}
