//! The Media Foundation H.264 decoder, decoding on the GPU into NV12 textures.

use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::Interface;

use crate::Result;

/// Create the decoder, decoding on the given GPU.
///
/// Parameters:
///     Mandatory:
///         - device (&ID3D11Device): The GPU to decode on.
///         - waitingFrames (usize): Decoded frames the presenter may hold besides the one
///           it draws; the decoder keeps that many surfaces spare.
/// Returns:
///     (IMFTransform, IMFDXGIDeviceManager): The decoder and the manager it uses.
/// Errors:
///     The decoder is missing or the GPU has no H.264 decoding.
pub fn create(
    device: &ID3D11Device,
    waitingFrames: usize,
) -> Result<(IMFTransform, IMFDXGIDeviceManager)> {
    let mut resetToken = 0;
    let mut deviceManager = None;
    unsafe { MFCreateDXGIDeviceManager(&mut resetToken, &mut deviceManager)? };
    let deviceManager = deviceManager.ok_or("MFCreateDXGIDeviceManager returned nothing")?;
    unsafe { deviceManager.ResetDevice(device, resetToken)? };

    let decoder: IMFTransform =
        unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)? };
    // Hand out each frame as soon as it is decoded instead of buffering for reordering.
    unsafe { decoder.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1)? };
    unsafe { decoder.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, deviceManager.as_raw() as usize) }
        .map_err(|error| format!("The GPU cannot decode H.264 in hardware: {error}"))?;
    // The presenter holds the waiting frames and the one being drawn at once.
    unsafe {
        decoder
            .GetOutputStreamAttributes(0)?
            .SetUINT32(&MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT, waitingFrames as u32 + 1)?
    };

    let inputType = unsafe { MFCreateMediaType()? };
    unsafe {
        inputType.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        inputType.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        decoder.SetInputType(0, &inputType, 0)?;
    }
    setOutputType(&decoder)?;
    unsafe {
        decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
    }

    Ok((decoder, deviceManager))
}

/// Pick NV12, the format the video processor reads, as the decoder's output.
///
/// Parameters:
///     Mandatory:
///         - decoder (&IMFTransform): After its input type is set.
/// Errors:
///     The decoder offers no NV12 output.
pub fn setOutputType(decoder: &IMFTransform) -> Result<()> {
    let mut index = 0;
    loop {
        let outputType = unsafe { decoder.GetOutputAvailableType(0, index) }
            .map_err(|_| "The H.264 decoder has no NV12 output")?;
        if unsafe { outputType.GetGUID(&MF_MT_SUBTYPE)? } == MFVideoFormat_NV12 {
            unsafe { decoder.SetOutputType(0, &outputType, 0)? };
            return Ok(());
        }
        index += 1;
    }
}
