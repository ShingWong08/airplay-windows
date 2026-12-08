//! What the receiver reports: every line in a log file per run, and all but the details in
//! the console's list of events.
//!
//! The file also keeps every request and the mirror's statistics, so a dropped connection
//! can be traced afterwards. A file line is written before the caller goes on, so a crash
//! loses none. Callers never write to the console themselves: a Windows console stops
//! every writer while someone selects text in it, and a connection thread stopped that
//! way drops the iPad. The console's own thread draws the lines instead.

/// Log a line to the file only, formatted like `format!`.
#[macro_export]
macro_rules! detail {
    ($($argument:tt)*) => {
        $crate::log::write($crate::log::Level::Detail, format_args!($($argument)*))
    };
}

/// Log a line to the console and the file.
#[macro_export]
macro_rules! info {
    ($($argument:tt)*) => {
        $crate::log::write($crate::log::Level::Info, format_args!($($argument)*))
    };
}

/// Log a problem the receiver gets past, shown in yellow.
#[macro_export]
macro_rules! warning {
    ($($argument:tt)*) => {
        $crate::log::write($crate::log::Level::Warning, format_args!($($argument)*))
    };
}

/// Log a failure, shown in red.
#[macro_export]
macro_rules! error {
    ($($argument:tt)*) => {
        $crate::log::write($crate::log::Level::Error, format_args!($($argument)*))
    };
}

use std::collections::VecDeque;
use std::fmt::Arguments;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::{BOOL, HMODULE, SYSTEMTIME};
use windows::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, GetConsoleProcessList, SetConsoleCtrlHandler,
    SetConsoleTitleW,
};
use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{HSTRING, PCWSTR};

use crate::{Result, console};

// Lines kept for the console's event list; an all-day session keeps the latest.
const RECENT_LINES: usize = 500;

/// How much a line matters. Detail lines go to the file only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Detail,
    Info,
    Warning,
    Error,
}

/// A line for the console.
pub struct Line {
    // Counts from 1 over the whole run, so a reader can tell which lines are new.
    pub number: u64,
    // e.g. "01:18:26"
    pub time: String,
    pub level: Level,
    pub text: String,
}

/// Where lines go.
struct Outputs {
    file: Option<File>,
    recent: VecDeque<Line>,
    count: u64,
}

static OUTPUTS: Mutex<Outputs> = Mutex::new(Outputs {
    file: None,
    recent: VecDeque::new(),
    count: 0,
});

/// Open the log file. Panics, crashes and the console being closed are logged too, so
/// every log says how the program ended.
///
/// Returns:
///     PathBuf: The log file, in a "logs" folder next to the exe and named by the start
///     time, e.g. "logs\2026-12-09_00-31-02.log".
/// Errors:
///     The folder or the file cannot be created. The console works either way.
pub fn start() -> Result<PathBuf> {
    // A panic ends only its own thread, so without this nobody would know it happened.
    std::panic::set_hook(Box::new(|panic| {
        error!("Program error: {}", panic.to_string().replace('\n', " "));
    }));
    // A crash outside Rust, such as in a graphics driver, never reaches the panic hook.
    unsafe { SetUnhandledExceptionFilter(Some(Some(onCrash))) };
    // Failing costs only the last line of a log whose console was closed.
    let _ = unsafe { SetConsoleCtrlHandler(Some(Some(onConsoleEvent)), true) };

    let folder = std::env::current_exe()?
        .parent()
        .ok_or("Cannot find the program's folder")?
        .join("logs");
    fs::create_dir_all(&folder)?;
    let now = unsafe { GetLocalTime() };
    let path = folder.join(format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.log",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    ));
    lock().file = Some(File::create(&path)?);

    Ok(path)
}

/// Write one line: always to the file, and to the console unless it is a detail.
///
/// Parameters:
///     Mandatory:
///         - level (Level): How much the line matters.
///         - message (Arguments): From the logging macros.
pub fn write(level: Level, message: Arguments) {
    let now = unsafe { GetLocalTime() };
    // Formatted before locking, so a message that fails to format cannot hold the lock.
    let text = message.to_string();

    let mut outputs = lock();
    if let Some(file) = &mut outputs.file {
        let line = format!("{} {} {text}\r\n", fileTime(&now), level.tag());
        // A full disk must not stop the receiver; the console still shows the line.
        let _ = file.write_all(line.as_bytes());
    }
    if level == Level::Detail {
        return;
    }
    let time = format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond);
    // Before the menu is up only the starting thread logs, so printing cannot stall a
    // connection.
    if !console::isRunning() {
        eprintln!("  {time}  {}{text}", level.prefix());
    }
    outputs.count += 1;
    let number = outputs.count;
    if outputs.recent.len() == RECENT_LINES {
        outputs.recent.pop_front();
    }
    outputs.recent.push_back(Line {
        number,
        time,
        level,
        text,
    });
    drop(outputs);

    console::changed();
}

/// Read the latest console lines without copying them.
///
/// Parameters:
///     Mandatory:
///         - visit (FnOnce(&VecDeque<Line>) -> T): Reads them, oldest first.
/// Returns:
///     T: What `visit` returns.
pub fn recent<T>(visit: impl FnOnce(&VecDeque<Line>) -> T) -> T {
    visit(&lock().recent)
}

/// Show the receiver's state in the console's title bar.
///
/// Parameters:
///     Mandatory:
///         - status (&str): A few words, e.g. "Mirroring: Shing's iPad".
pub fn setStatus(status: &str) {
    // Cosmetic: a console that keeps its old title changes nothing else.
    let _ = unsafe { SetConsoleTitleW(&HSTRING::from(format!("AirPlay receiver · {status}"))) };
}

/// Keep a console that this program opened, as when it was double-clicked, open until
/// Enter, so a start-up error can be read before the window disappears.
pub fn pauseIfOwnConsole() {
    let mut processes = [0u32; 2];
    if unsafe { GetConsoleProcessList(&mut processes) } != 1 {
        return;
    }

    eprintln!("\n  Press Enter to close this window.");
    // Enter, end of input or an error all mean the same: close.
    let _ = io::stdin().read_line(&mut String::new());
}

/// Log why the console is ending the program and give the console back, before Windows
/// ends it.
///
/// Parameters:
///     Mandatory:
///         - event (u32): CTRL_C_EVENT, CTRL_CLOSE_EVENT, a log-off or a shutdown.
/// Returns:
///     BOOL: false, so Windows goes on to end the program.
unsafe extern "system" fn onConsoleEvent(event: u32) -> BOOL {
    let cause = match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => "Ctrl+C pressed",
        CTRL_CLOSE_EVENT => "console window closed",
        _ => "Windows signing out or shutting down",
    };
    info!("Program ended ({cause})");
    console::leave();

    false.into()
}

/// Log a crash with its exception code and the file it happened in, e.g. a driver DLL.
///
/// Parameters:
///     Mandatory:
///         - exception (*const EXCEPTION_POINTERS): From Windows, never null.
/// Returns:
///     i32: 0 (EXCEPTION_CONTINUE_SEARCH), so Windows ends the program as it would have.
unsafe extern "system" fn onCrash(exception: *const EXCEPTION_POINTERS) -> i32 {
    let record = unsafe { &*(*exception).ExceptionRecord };
    let address = record.ExceptionAddress as usize;
    let mut module = HMODULE::default();
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(record.ExceptionAddress.cast()),
            &mut module,
        )
    };
    let place = if found.is_ok() {
        // MAX_PATH; a longer path is only cut short in the log.
        let mut path = [0u16; 260];
        let length = unsafe { GetModuleFileNameW(Some(module), &mut path) } as usize;
        format!(
            "{} + {:#X}",
            String::from_utf16_lossy(&path[..length]),
            address - module.0 as usize
        )
    } else {
        format!("{address:#X}")
    };
    error!(
        "Program crashed: exception {:#010X} at {place}",
        record.ExceptionCode.0 as u32
    );
    // The menu's screen goes with the program; this leaves the crash readable.
    console::leave();
    eprintln!("  The program crashed; the log file has the details.");

    0
}

impl Level {
    /// The level's word in the log file; all are six characters, so lines align.
    fn tag(self) -> &'static str {
        match self {
            Level::Detail => "DETAIL",
            Level::Info => "INFO  ",
            Level::Warning => "WARN  ",
            Level::Error => "ERROR ",
        }
    }

    /// What goes before a console line, so a problem reads as one without colours.
    pub fn prefix(self) -> &'static str {
        match self {
            Level::Warning => "Warning: ",
            Level::Error => "Error: ",
            Level::Detail | Level::Info => "",
        }
    }
}

/// The outputs, also after a thread panicked while holding them.
fn lock() -> MutexGuard<'static, Outputs> {
    OUTPUTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A log file timestamp.
///
/// Parameters:
///     Mandatory:
///         - time (&SYSTEMTIME): Local time.
/// Returns:
///     String: e.g. "2026-12-09 00:31:02.123".
fn fileTime(time: &SYSTEMTIME) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fileTimeIsZeroPadded() {
        let time = SYSTEMTIME {
            wYear: 2026,
            wMonth: 1,
            wDay: 2,
            wHour: 3,
            wMinute: 4,
            wSecond: 5,
            wMilliseconds: 6,
            ..Default::default()
        };
        assert_eq!(fileTime(&time), "2026-01-02 03:04:05.006");
    }
}
