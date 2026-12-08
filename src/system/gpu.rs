//! The GPUs: their names and memory, which codecs each decodes in hardware, and the
//! screens each one drives.

use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0,
    D3D11_DECODER_PROFILE_H264_VLD_NOFGT, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
    D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10, D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
    D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1,
};
use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
use windows::core::{GUID, Interface, PCWSTR};

use crate::Result;

// Hardware decoder profiles worth naming, as Direct3D 11 reports them.
const PROFILES: [(&str, GUID); 5] = [
    ("H.264", D3D11_DECODER_PROFILE_H264_VLD_NOFGT),
    ("HEVC", D3D11_DECODER_PROFILE_HEVC_VLD_MAIN),
    ("HEVC 10-bit", D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10),
    ("VP9", D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0),
    ("AV1", D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0),
];

/// One hardware GPU.
pub struct Gpu {
    // As Windows names it, e.g. "NVIDIA GeForce GTX 1650 Ti"; the settings store this.
    pub name: String,
    pub memoryMb: u64,
    // Codecs it decodes in hardware, e.g. ["H.264", "HEVC"].
    pub decodes: Vec<&'static str>,
    pub screens: Vec<Screen>,
}

/// A screen and its current mode.
pub struct Screen {
    // Windows' device name, e.g. "\\.\DISPLAY1".
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub hertz: u32,
    // The primary screen's top-left corner is the desktop's origin.
    pub isPrimary: bool,
}

/// Every hardware GPU, in Windows' order; the first is the one Windows uses by default.
///
/// Returns:
///     Vec<Gpu>: Without the software renderer Windows always lists.
/// Errors:
///     DXGI is unavailable.
pub fn list() -> Result<Vec<Gpu>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut gpus = Vec::new();
    let mut index = 0;

    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let description = unsafe { adapter.GetDesc1()? };
        if description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        gpus.push(Gpu {
            name: wideText(&description.Description),
            memoryMb: (description.DedicatedVideoMemory >> 20) as u64,
            decodes: decodeProfiles(&adapter),
            screens: screens(&adapter),
        });
    }

    Ok(gpus)
}

/// A fixed-size UTF-16 field as text, up to its terminating zero.
///
/// Parameters:
///     Mandatory:
///         - text (&[u16]): e.g. DXGI_ADAPTER_DESC1.Description.
/// Returns:
///     String: The text before the first zero.
pub fn wideText(text: &[u16]) -> String {
    let length = text
        .iter()
        .position(|&each| each == 0)
        .unwrap_or(text.len());

    String::from_utf16_lossy(&text[..length])
}

/// Turn the whole number Windows reports into the rate the screen is sold as.
///
/// Parameters:
///     Mandatory:
///         - hertz (u32): dmDisplayFrequency; 0 and 1 mean the hardware default.
/// Returns:
///     u32: 59.94-style rates rounded up, the default taken as 60.
/// Example:
///     59 -> 60, 119 -> 120, 144 -> 144, 0 -> 60
fn roundRefreshRate(hertz: u32) -> u32 {
    match hertz {
        0 | 1 => 60,
        rounded if rounded % 10 == 9 => rounded + 1,
        exact => exact,
    }
}

/// The codecs a GPU decodes in hardware.
///
/// Parameters:
///     Mandatory:
///         - adapter (&IDXGIAdapter1): The GPU.
/// Returns:
///     Vec<&str>: Names from PROFILES; empty when it has no video decoding.
fn decodeProfiles(adapter: &IDXGIAdapter1) -> Vec<&'static str> {
    let Ok(adapter) = adapter.cast::<IDXGIAdapter>() else {
        return Vec::new();
    };
    let mut device: Option<ID3D11Device> = None;
    let created = unsafe {
        D3D11CreateDevice(
            &adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            Default::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };
    let Some(video) = created
        .ok()
        .and(device)
        .and_then(|device| device.cast::<ID3D11VideoDevice>().ok())
    else {
        return Vec::new();
    };

    let count = unsafe { video.GetVideoDecoderProfileCount() };
    let supported: Vec<GUID> = (0..count)
        .filter_map(|index| unsafe { video.GetVideoDecoderProfile(index) }.ok())
        .collect();

    PROFILES
        .iter()
        .filter(|(_, profile)| supported.contains(profile))
        .map(|(name, _)| *name)
        .collect()
}

/// The screens a GPU drives, with their current modes.
///
/// Parameters:
///     Mandatory:
///         - adapter (&IDXGIAdapter1): The GPU.
/// Returns:
///     Vec<Screen>: Empty for a GPU with no screen attached, as in many laptops.
fn screens(adapter: &IDXGIAdapter1) -> Vec<Screen> {
    let mut screens = Vec::new();
    let mut index = 0;

    while let Ok(output) = unsafe { adapter.EnumOutputs(index) } {
        index += 1;
        let Ok(description) = (unsafe { output.GetDesc() }) else {
            continue;
        };
        let corner = description.DesktopCoordinates;
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let hasMode = unsafe {
            EnumDisplaySettingsW(
                PCWSTR(description.DeviceName.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
        }
        .as_bool();
        let (width, height) = if hasMode {
            (mode.dmPelsWidth, mode.dmPelsHeight)
        } else {
            (
                (corner.right - corner.left) as u32,
                (corner.bottom - corner.top) as u32,
            )
        };
        screens.push(Screen {
            name: wideText(&description.DeviceName),
            width,
            height,
            hertz: roundRefreshRate(if hasMode { mode.dmDisplayFrequency } else { 0 }),
            isPrimary: corner.left == 0 && corner.top == 0,
        });
    }

    screens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshRatesAreRoundedAsSold() {
        assert_eq!(roundRefreshRate(59), 60);
        assert_eq!(roundRefreshRate(119), 120);
        assert_eq!(roundRefreshRate(144), 144);
        assert_eq!(roundRefreshRate(0), 60);
    }

    #[test]
    fn wideTextStopsAtZero() {
        let text: Vec<u16> = "GPU\0junk".encode_utf16().collect();
        assert_eq!(wideText(&text), "GPU");
    }
}
