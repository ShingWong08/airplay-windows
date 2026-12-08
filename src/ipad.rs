//! What the console shows about the iPad: who it is, from its SETUP request, and how the
//! mirror is going, updated once a second by the mirror thread.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::console;

static CURRENT: Mutex<Option<Ipad>> = Mutex::new(None);

/// The iPad that last asked to mirror.
pub struct Ipad {
    // The control connection it came on, so another device's connection cannot change it.
    pub session: u32,
    pub name: String,
    pub model: String,
    pub osVersion: String,
    pub osBuild: String,
    pub airPlayVersion: String,
    pub address: String,
    pub stream: Option<Stream>,
    // How the last mirror ended, e.g. "Mirroring ended (iPad asked to stop): lasted 2 min 5 s".
    pub lastMirror: Option<String>,
    // When the control connection closed, e.g. "01:20:47"; None while it is open.
    pub leftAt: Option<String>,
}

/// The mirror while it runs.
pub struct Stream {
    pub started: Instant,
    pub gpu: String,
    pub width: u32,
    pub height: u32,
    // e.g. "H.264 High · level 4.2"; empty until the iPad sends its codec settings.
    pub codec: String,
    pub receivedFps: f64,
    pub shownFps: f64,
    pub megabits: f64,
    pub decodeAverageMs: f64,
    pub decodeSlowestMs: f64,
    pub longestWaitMs: f64,
    // From the iPad's own report: the rate its encoder runs at and the network round trip.
    pub encoderFps: Option<u64>,
    pub roundTripMs: Option<u64>,
}

/// Record an iPad that asked to mirror, replacing the one before.
///
/// Parameters:
///     Mandatory:
///         - ipad (Ipad): Its details from SETUP.
pub fn arrive(ipad: Ipad) {
    *lock() = Some(ipad);
    console::changed();
}

/// Change the iPad's details, if it is still the one from this connection.
///
/// Parameters:
///     Mandatory:
///         - session (u32): The control connection's number.
///         - edit (FnOnce(&mut Ipad)): Makes the change.
pub fn update(session: u32, edit: impl FnOnce(&mut Ipad)) {
    let mut current = lock();
    let Some(ipad) = current.as_mut().filter(|each| each.session == session) else {
        return;
    };
    edit(ipad);
    drop(current);

    console::changed();
}

/// Note that the iPad's control connection closed, if it is still the current iPad.
///
/// Parameters:
///     Mandatory:
///         - session (u32): The control connection's number.
pub fn leave(session: u32) {
    let now = unsafe { GetLocalTime() };
    let time = format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond);

    update(session, |ipad| ipad.leftAt = Some(time));
}

/// Read the iPad's details without copying them.
///
/// Parameters:
///     Mandatory:
///         - visit (FnOnce(Option<&Ipad>) -> T): Reads them; None when no iPad came yet.
/// Returns:
///     T: What `visit` returns.
pub fn read<T>(visit: impl FnOnce(Option<&Ipad>) -> T) -> T {
    visit(lock().as_ref())
}

impl Stream {
    /// A mirror starting now, before any frame.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - gpu (String): The GPU that decodes it.
    pub fn new(gpu: String) -> Self {
        Self {
            started: Instant::now(),
            gpu,
            width: 0,
            height: 0,
            codec: String::new(),
            receivedFps: 0.0,
            shownFps: 0.0,
            megabits: 0.0,
            decodeAverageMs: 0.0,
            decodeSlowestMs: 0.0,
            longestWaitMs: 0.0,
            encoderFps: None,
            roundTripMs: None,
        }
    }
}

/// The current iPad, also after a thread panicked while holding it.
fn lock() -> MutexGuard<'static, Option<Ipad>> {
    CURRENT.lock().unwrap_or_else(PoisonError::into_inner)
}
