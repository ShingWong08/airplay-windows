//! AirPlay screen-mirroring receiver for Windows: an iPad finds this PC over Bonjour and
//! mirrors its screen into a window, decoded and drawn on the GPU.
//!
//! main.rs starts it. The parts live in this library so a test harness can drive the
//! mirror path the same way.
// The project writes functions and variables in camelCase.
#![allow(non_snake_case)]

#[macro_use]
pub mod log;
pub mod bonjour;
pub mod console;
pub mod ipad;
pub mod mirror;
pub mod receiver;
pub mod rtsp;
pub mod settings;
pub mod system;
pub mod video;
pub mod window;

/// Errors travel from connection threads to the log, so they must be `Send + Sync`.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
