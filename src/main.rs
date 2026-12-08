//! Start the receiver: log, settings, window, network, then the console menu.
// The project writes functions and variables in camelCase.
#![allow(non_snake_case)]

use std::process::ExitCode;
use std::sync::Arc;

use airplay_windows::receiver::Receiver;
use airplay_windows::{Result, bonjour, console, error, info, log, rtsp, settings, system};
use airplay_windows::{warning, window};
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_LITE, MFStartup};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

fn main() -> ExitCode {
    if let Err(error) = run() {
        error!("Cannot start: {error}");
        log::pauseIfOwnConsole();
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

/// Start the receiver and keep it running until it is told to end.
///
/// Errors:
///     The port is taken, Bonjour registration fails, or the window cannot be made.
fn run() -> Result<()> {
    let logFile = match log::start() {
        Ok(path) => path.display().to_string(),
        Err(error) => {
            warning!("Cannot create the log file; messages show here only: {error}");
            "(none)".into()
        }
    };
    // Physical pixels everywhere: the screen size iOS encodes for and the window size.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
    // Never shut down: mirror threads may still hold Media Foundation objects at exit.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE)? };

    let settings = settings::load();
    let receiver = Arc::new(Receiver::new(&settings.name, window::create()?)?);
    system::gatherInBackground(receiver.hostName.clone());
    rtsp::listen(receiver.clone())?;
    bonjour::advertise(&receiver, rtsp::PORT)?;
    info!("Waiting for an iPad to connect");
    log::setStatus("Waiting for an iPad");
    console::start(receiver, logFile);

    window::runMessageLoop();

    Ok(())
}
