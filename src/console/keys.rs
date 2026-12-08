//! Key presses from the console, read on their own thread.

use std::sync::mpsc::Sender;
use std::thread;

use windows::Win32::System::Console::{
    GetStdHandle, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW, STD_INPUT_HANDLE,
    WINDOW_BUFFER_SIZE_EVENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_UP,
};

use super::Event;
use crate::Result;

// Virtual-key codes as plain numbers, so they can be matched on.
pub const UP: u16 = VK_UP.0;
pub const DOWN: u16 = VK_DOWN.0;
pub const LEFT: u16 = VK_LEFT.0;
pub const RIGHT: u16 = VK_RIGHT.0;
pub const HOME: u16 = VK_HOME.0;
pub const END: u16 = VK_END.0;
pub const PAGE_UP: u16 = VK_PRIOR.0;
pub const PAGE_DOWN: u16 = VK_NEXT.0;
pub const ENTER: u16 = VK_RETURN.0;
pub const ESCAPE: u16 = VK_ESCAPE.0;
pub const SPACE: u16 = VK_SPACE.0;
pub const BACKSPACE: u16 = VK_BACK.0;
// Console input records read at once; a held key or pasted text arrives as many.
const RECORDS_PER_READ: usize = 32;

/// One key press.
#[derive(Clone, Copy)]
pub struct Key {
    // Windows virtual-key code, e.g. UP.
    pub code: u16,
    // The character it types, if any; also what an input method sends.
    pub character: Option<char>,
}

/// Read key presses and console resizes on a new thread and pass them on as events.
///
/// Parameters:
///     Mandatory:
///         - events (Sender<Event>): The console thread's events.
pub fn spawn(events: Sender<Event>) {
    thread::spawn(move || {
        if let Err(error) = readKeys(&events) {
            warning!("Cannot read the keyboard, so the menu does not respond: {error}");
        }
    });
}

/// Block on the console's input until it fails or the console thread is gone.
///
/// Parameters:
///     Mandatory:
///         - events (&Sender<Event>): Where key presses go.
/// Errors:
///     The console input cannot be read.
fn readKeys(events: &Sender<Event>) -> Result<()> {
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE)? };
    let mut records = [INPUT_RECORD::default(); RECORDS_PER_READ];

    loop {
        let mut count = 0;
        unsafe { ReadConsoleInputW(input, &mut records, &mut count)? };
        for eachRecord in &records[..count as usize] {
            let kind = u32::from(eachRecord.EventType);
            if kind == WINDOW_BUFFER_SIZE_EVENT {
                if events.send(Event::Changed).is_err() {
                    return Ok(());
                }
                continue;
            }
            if kind != KEY_EVENT {
                continue;
            }
            // The record holds a key event, as its type says.
            let record = unsafe { eachRecord.Event.KeyEvent };
            if !record.bKeyDown.as_bool() {
                continue;
            }
            let unit = unsafe { record.uChar.UnicodeChar };
            let key = Key {
                code: record.wVirtualKeyCode,
                character: char::from_u32(u32::from(unit)).filter(|each| *each >= ' '),
            };
            for _ in 0..record.wRepeatCount.max(1) {
                if events.send(Event::Key(key)).is_err() {
                    return Ok(());
                }
            }
        }
    }
}
