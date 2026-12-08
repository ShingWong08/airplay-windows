//! Plays an MP4 through the receiver's mirror path as if an iPad sent it: avcC config,
//! then AVCC frames AES-CTR encrypted as one stream, over TCP into mirror::run. FairPlay
//! and RTSP are skipped.
//!
//! mirrortest <file.mp4> [paced|fast|pairs|<fps>|close|teardown|minimize] [setting=value ...]
//! The settings are written to this exe's settings.ini first, e.g. gpu=Intel buffer=1.
// The project writes functions and variables in camelCase.
#![allow(non_snake_case)]

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use airplay_windows::{Result, log, mirror, rtsp, settings, window};
use ctr::cipher::{KeyIvInit, StreamCipher};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{
    InternalGetWindowText, IsWindow, IsWindowVisible, PostMessageW, SW_MINIMIZE, SW_RESTORE,
    ShowWindow, WM_CLOSE, WM_QUIT,
};
use windows::core::HSTRING;

// Any key works: both sides of the test use it.
const KEY: [u8; 16] = [0x11; 16];
const IV: [u8; 16] = [0x22; 16];
// Frame at which the close and teardown modes stop the mirror: late enough that frames are
// flowing, early enough that plenty are still to come.
const STOP_FRAME: u32 = 30;
// Frames at which the minimize mode minimises and restores the window: 2 s and 6 s at 60 fps.
const MINIMIZE_FRAME: u32 = 120;
const RESTORE_FRAME: u32 = 360;
// Frame at which the window title is printed, after the first statistics second.
const TITLE_FRAME: u32 = 70;
// Interval of the default paced mode, about 30 fps.
const PACED_INTERVAL: Duration = Duration::from_millis(33);
// Time for the window to hide after the mirror ends, before checking it.
const HIDE_DELAY: Duration = Duration::from_millis(200);
// The type and flag the iPad puts in a packet header: codec settings, a heartbeat, and
// byte 5 = 0x10 on key frames.
const CODEC_CONFIG: u16 = 1;
const HEARTBEAT: u16 = 2;
const KEY_FRAME: u16 = 0x1000;
const HEADER_SIZE: usize = 128;

fn main() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let path = arguments
        .next()
        .ok_or("usage: mirrortest <file.mp4> [mode] [setting=value ...]")?;
    let mode = arguments.next().unwrap_or_else(|| "paced".into());
    let settingLines: Vec<String> = arguments.collect();
    println!("log file: {}", log::start()?.display());
    // Always written, so a run never inherits the previous run's settings.
    fs::write(settings::path()?, settingLines.join("\r\n"))?;
    println!("settings: {:?}", settings::load());
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE)? };
    let window = window::create()?;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let slot: rtsp::MirrorSlot = Arc::default();
    let senderSlot = slot.clone();
    let receiverSide = thread::spawn(move || {
        let stream = mirror::Stream {
            key: KEY,
            iv: IV,
            window,
            deviceName: "mirrortest".into(),
            session: 1,
        };
        let result = mirror::run(listener, &slot, &stream);
        println!("mirror::run returned {result:?}");
        // The session's copy would keep the socket open; the sender waits for it to close.
        drop(slot.lock().unwrap().take());
        thread::sleep(HIDE_DELAY);
        let handle = window::handle(window);
        let (exists, visible) = unsafe {
            (
                IsWindow(Some(handle)).as_bool(),
                IsWindowVisible(handle).as_bool(),
            )
        };
        println!("after the mirror: window exists={exists} visible={visible}");
        unsafe { PostMessageW(Some(handle), WM_QUIT, WPARAM(0), LPARAM(0)).ok() };
        result.is_ok() && exists && !visible
    });
    let senderSide = thread::spawn(move || {
        let result = send(&path, port, &mode, window, &senderSlot);
        println!("sender returned {result:?}");
    });

    window::runMessageLoop();
    senderSide.join().ok();
    let passed = receiverSide.join().unwrap_or(false);
    println!("PASSED={passed}");

    Ok(())
}

/// The mirror window's current title.
///
/// Parameters:
///     Mandatory:
///         - window (isize): From `window::create`.
/// Returns:
///     String: e.g. "mirrortest — AirPlay Screen Mirroring · 60 fps".
fn titleOf(window: isize) -> String {
    let mut text = [0u16; 256];
    let length = unsafe { InternalGetWindowText(window::handle(window), &mut text) };

    String::from_utf16_lossy(&text[..length as usize])
}

/// Read H.264 samples from the file and send them like an iPad.
///
/// Parameters:
///     Mandatory:
///         - path (&str): An MP4 with H.264 video.
///         - port (u16): Where mirror::run listens.
///         - mode (&str): paced (30 fps), fast (unpaced), pairs (60 fps arriving two at a
///           time), a number (that rate), close (closes the window mid-stream), teardown
///           (stops like a TEARDOWN mid-stream), minimize (60 fps, minimised and restored
///           on the way).
///         - window (isize): The mirror window.
///         - slot (&rtsp::MirrorSlot): The running mirror, for the teardown mode.
/// Errors:
///     The file cannot be read, sending fails before a stop, or a stop never ends sending.
fn send(path: &str, port: u16, mode: &str, window: isize, slot: &rtsp::MirrorSlot) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path), None)? };
    let videoStream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let nativeType = unsafe { reader.GetNativeMediaType(videoStream, 0)? };
    let size = unsafe { nativeType.GetUINT64(&MF_MT_FRAME_SIZE)? };
    println!("frame size {}x{}", size >> 32, size as u32);
    let headerSize = unsafe { nativeType.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)? };
    let mut header = vec![0u8; headerSize as usize];
    unsafe { nativeType.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None)? };
    let units = splitAnnexB(&header);

    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    let sps = units
        .iter()
        .find(|unit| unit[0] & 0x1F == 7)
        .ok_or("no SPS")?;
    let pps = units
        .iter()
        .find(|unit| unit[0] & 0x1F == 8)
        .ok_or("no PPS")?;
    let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xFF, 0xE1];
    avcc.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    avcc.extend_from_slice(sps);
    avcc.push(1);
    avcc.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    avcc.extend_from_slice(pps);
    sendPacket(&mut stream, CODEC_CONFIG, &avcc)?;
    sendPacket(&mut stream, HEARTBEAT, &[0u8; 20])?;

    let mut cipher = rtsp::Aes128Ctr::new(&KEY.into(), &IV.into());
    let mut frames = 0;
    let started = Instant::now();
    let mut closedAt: Option<Instant> = None;
    loop {
        let mut flags = 0u32;
        let mut sample = None;
        unsafe {
            reader.ReadSample(
                videoStream,
                0,
                None,
                Some(&mut flags),
                None,
                Some(&mut sample),
            )?
        };
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
        let Some(sample) = sample else { continue };
        let buffer = unsafe { sample.ConvertToContiguousBuffer()? };
        let mut data = std::ptr::null_mut();
        let mut length = 0;
        unsafe { buffer.Lock(&mut data, None, Some(&mut length))? };
        let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) }.to_vec();
        unsafe { buffer.Unlock()? };

        let mut payload = Vec::new();
        let mut isKeyFrame = false;
        for eachUnit in splitAnnexB(&bytes) {
            isKeyFrame |= eachUnit[0] & 0x1F == 5;
            payload.extend_from_slice(&(eachUnit.len() as u32).to_be_bytes());
            payload.extend_from_slice(eachUnit);
        }
        cipher.apply_keystream(&mut payload);
        let kind = if isKeyFrame { KEY_FRAME } else { 0 };
        if let Err(error) = sendPacket(&mut stream, kind, &payload) {
            let Some(closedAt) = closedAt else {
                return Err(error);
            };
            println!(
                "send failed {:?} after the stop, at frame {frames}: {error}",
                closedAt.elapsed()
            );
            return Ok(());
        }
        frames += 1;

        let handle = window::handle(window);
        if mode == "minimize" && frames == MINIMIZE_FRAME {
            let _ = unsafe { ShowWindow(handle, SW_MINIMIZE) };
        }
        if mode == "minimize" && frames == RESTORE_FRAME {
            let _ = unsafe { ShowWindow(handle, SW_RESTORE) };
        }
        if frames == TITLE_FRAME {
            println!("title at frame {TITLE_FRAME}: {}", titleOf(window));
        }
        if mode == "close" && frames == STOP_FRAME {
            println!("closing the window at frame {STOP_FRAME}");
            unsafe { PostMessageW(Some(handle), WM_CLOSE, WPARAM(0), LPARAM(0))? };
            closedAt = Some(Instant::now());
        }
        if mode == "teardown" && frames == STOP_FRAME {
            // What the session does on TEARDOWN, while frames are still pouring in.
            println!("stopping like a TEARDOWN at frame {STOP_FRAME}");
            if let Some(connection) = slot.lock().unwrap().take() {
                connection.stop("iPad asked to stop");
            }
            closedAt = Some(Instant::now());
        }
        pace(mode, frames, started);
    }
    println!("sent {frames} frames");
    if mode == "close" || mode == "teardown" {
        return Err("the mirror stopped but sending never failed".into());
    }
    // Wait until the receiver has decoded everything and closed its side.
    stream.shutdown(Shutdown::Write)?;
    let mut rest = Vec::new();
    let _ = stream.read_to_end(&mut rest);
    let elapsed = started.elapsed();
    println!(
        "{frames} frames decoded and shown in {elapsed:?} = {:.0} fps (title then: {})",
        f64::from(frames) / elapsed.as_secs_f64(),
        titleOf(window)
    );

    Ok(())
}

/// Sleep until the next frame is due for the mode.
///
/// Parameters:
///     Mandatory:
///         - mode (&str): As for `send`.
///         - frames (u32): Frames sent so far.
///         - started (Instant): When the first frame was sent.
fn pace(mode: &str, frames: u32, started: Instant) {
    let waitUntil = |rate: u32| {
        let due = started + Duration::from_secs(1) * frames / rate;
        thread::sleep(due.saturating_duration_since(Instant::now()));
    };

    match mode {
        // Wi-Fi bunching: 60 fps on average, but frames land two at a time.
        "pairs" if frames.is_multiple_of(2) => waitUntil(60),
        "pairs" | "fast" | "teardown" => {}
        "minimize" => waitUntil(60),
        other => match other.parse::<u32>() {
            Ok(rate) if rate > 0 => waitUntil(rate),
            _ => thread::sleep(PACED_INTERVAL),
        },
    }
}

/// Send one packet the way the iPad frames it.
///
/// Parameters:
///     Mandatory:
///         - stream (&mut TcpStream): The connection to mirror::run.
///         - kind (u16): Header bytes 4–5: the type, and 0x10 in byte 5 for a key frame.
///         - payload (&[u8]): The packet's body.
/// Errors:
///     The connection is closed.
fn sendPacket(stream: &mut TcpStream, kind: u16, payload: &[u8]) -> Result<()> {
    let mut header = [0u8; HEADER_SIZE];
    header[..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    header[4..6].copy_from_slice(&kind.to_le_bytes());
    stream.write_all(&header)?;
    stream.write_all(payload)?;

    Ok(())
}

/// Split Annex B data into NAL units.
///
/// Parameters:
///     Mandatory:
///         - data (&[u8]): NAL units behind 3- or 4-byte start codes.
/// Returns:
///     Vec<&[u8]>: Each unit without its start code or trailing zeros.
fn splitAnnexB(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut index = 0;
    while index + 3 <= data.len() {
        if data[index] == 0 && data[index + 1] == 0 && data[index + 2] == 1 {
            starts.push(index + 3);
            index += 3;
        } else {
            index += 1;
        }
    }

    let mut units = Vec::new();
    for (position, start) in starts.iter().enumerate() {
        let mut end = starts.get(position + 1).map_or(data.len(), |next| next - 3);
        while end > *start && data[end - 1] == 0 {
            end -= 1;
        }
        units.push(&data[*start..end]);
    }

    units
}
