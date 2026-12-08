//! Facts about this PC for the console: addresses, Windows, processor, memory, GPUs with
//! their screens, and which video decoders Windows has. Gathered once on a background
//! thread, because asking each GPU takes a moment and the menu should not wait for it.

mod decoders;
mod gpu;
mod machine;
mod network;

use std::sync::OnceLock;
use std::thread;

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

pub use decoders::Decoder;
pub use gpu::{Gpu, Screen, wideText};

use crate::console;

static INFO: OnceLock<System> = OnceLock::new();

/// This PC as the receiver sees it.
pub struct System {
    pub addresses: Vec<String>,
    // e.g. "Windows 11 IoT Enterprise LTSC 2024 24H2 (26100.4946)"
    pub os: String,
    // e.g. "Intel(R) Core(TM) i5-9300H CPU @ 2.40GHz"
    pub cpu: String,
    pub threads: usize,
    pub memoryGb: f64,
    // Hardware GPUs, in Windows' order: the first is the default.
    pub gpus: Vec<Gpu>,
    pub decoders: Vec<Decoder>,
}

/// Gather the facts on a new thread and redraw the console when they are in.
///
/// Parameters:
///     Mandatory:
///         - hostName (String): This PC's name, which resolves to its own addresses.
pub fn gatherInBackground(hostName: String) {
    thread::spawn(move || {
        // Media Foundation's decoder list needs COM on this thread; without it the list
        // is only empty.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let gpus = gpu::list().unwrap_or_else(|error| {
            warning!("Cannot list the GPUs: {error}");
            Vec::new()
        });
        let system = System {
            addresses: network::addresses(&hostName),
            os: machine::windowsVersion(),
            cpu: machine::processorName(),
            threads: thread::available_parallelism().map_or(0, usize::from),
            memoryGb: machine::memoryGb(),
            gpus,
            decoders: decoders::list(),
        };
        detail!(
            "System: {}; {}, {} threads, {:.1} GB; GPUs {}; decoders {}",
            system.os,
            system.cpu,
            system.threads,
            system.memoryGb,
            system
                .gpus
                .iter()
                .map(|each| format!("{} ({})", each.name, each.decodes.join(", ")))
                .collect::<Vec<_>>()
                .join(", "),
            system
                .decoders
                .iter()
                .map(|each| format!("{} {}", each.codec, each.isInstalled))
                .collect::<Vec<_>>()
                .join(", ")
        );
        // Set once; a second call would only find it taken.
        let _ = INFO.set(system);
        console::changed();
    });
}

/// The facts, once they are in.
///
/// Returns:
///     Option<&System>: None while they are still being gathered.
pub fn get() -> Option<&'static System> {
    INFO.get()
}
