//! The GPU that decodes and draws: the one named in the settings, or Windows' default.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1,
};
use windows::core::Interface;

use crate::Result;

/// A Direct3D 11 device and the GPU it runs on.
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub adapter: IDXGIAdapter,
    // e.g. "NVIDIA GeForce GTX 1650 Ti"
    pub name: String,
}

/// Create a device that can decode video, on the named GPU or Windows' default.
///
/// Parameters:
///     Mandatory:
///         - gpuName (&str): The GPU's name from the settings; empty for the default. A
///           name that is no longer there is logged and the default used.
/// Returns:
///     Gpu: The device, its immediate context, its adapter and the adapter's name.
/// Errors:
///     No GPU supports Direct3D 11 video.
pub fn create(gpuName: &str) -> Result<Gpu> {
    let chosen = if gpuName.is_empty() {
        None
    } else {
        let found = findAdapter(gpuName)?;
        if found.is_none() {
            warning!(
                "GPU \"{gpuName}\" from the settings was not found; using the Windows default"
            );
        }
        found
    };
    // A given adapter needs the "unknown" driver type; the hardware type picks the default.
    let driverType = if chosen.is_some() {
        D3D_DRIVER_TYPE_UNKNOWN
    } else {
        D3D_DRIVER_TYPE_HARDWARE
    };
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            chosen.as_ref(),
            driverType,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?
    };
    let device: ID3D11Device = device.ok_or("D3D11CreateDevice returned no device")?;
    let context = context.ok_or("D3D11CreateDevice returned no context")?;
    // The decoder and the presenter use the device from different threads. Returns the
    // previous setting, not success.
    let _ = unsafe {
        device
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true)
    };
    let adapter = unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()? };
    let name = crate::system::wideText(&unsafe { adapter.GetDesc()? }.Description);

    Ok(Gpu {
        device,
        context,
        adapter,
        name,
    })
}

/// Find a GPU by the name Windows gives it.
///
/// Parameters:
///     Mandatory:
///         - name (&str): e.g. "Intel(R) UHD Graphics 630".
/// Returns:
///     Option<IDXGIAdapter>: None when no GPU has that name.
/// Errors:
///     DXGI is unavailable.
fn findAdapter(name: &str) -> Result<Option<IDXGIAdapter>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut index = 0;

    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let description = unsafe { adapter.GetDesc1()? };
        if crate::system::wideText(&description.Description) == name {
            return Ok(Some(adapter.cast()?));
        }
    }

    Ok(None)
}
