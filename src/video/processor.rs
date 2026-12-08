//! The Direct3D 11 video processor: converts the decoder's NV12 frames to the swap chain's
//! colours and scales them, on the GPU.

use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_RATIONAL};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Media::MediaFoundation::{IMFDXGIBuffer, IMFSample};
use windows::core::Interface;

use super::Format;
use super::presenter::SWAP_CHAIN_FLAGS;
use crate::Result;

// The video processor only takes the frame rate as a hint; the iPad's top rate.
const FRAME_RATE: DXGI_RATIONAL = DXGI_RATIONAL {
    Numerator: 60,
    Denominator: 1,
};
// D3D11_VIDEO_PROCESSOR_COLOR_SPACE bits: BT.709 matrix (bit 2) and 16-235 range
// (bits 4-5 = 1), which is how iOS encodes the mirror.
const BT709_LIMITED_RANGE: u32 = (1 << 2) | (1 << 4);

/// A video processor set up for one format.
pub struct Frame {
    pub format: Format,
    pub enumerator: ID3D11VideoProcessorEnumerator,
    pub processor: ID3D11VideoProcessor,
    // One view per decoder surface, keyed by texture address and array slice. Each view
    // holds its texture, so an address cannot be reused while it is in this list.
    inputViews: Vec<((usize, u32), ID3D11VideoProcessorInputView)>,
}

/// The swap chain's back buffer as a video processor output, at the window's size.
pub struct Target {
    pub view: ID3D11VideoProcessorOutputView,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    /// Build a video processor for a format.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - format (Format): Of the frames it will draw.
    ///         - usage (D3D11_VIDEO_USAGE): Speed or quality, from the settings.
    ///         - videoDevice (&ID3D11VideoDevice): Creates the processor.
    ///         - videoContext (&ID3D11VideoContext): Configures it.
    /// Errors:
    ///     The GPU cannot process the format.
    pub fn new(
        format: Format,
        usage: D3D11_VIDEO_USAGE,
        videoDevice: &ID3D11VideoDevice,
        videoContext: &ID3D11VideoContext,
    ) -> Result<Self> {
        let description = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: FRAME_RATE,
            InputWidth: format.width,
            InputHeight: format.height,
            OutputFrameRate: FRAME_RATE,
            OutputWidth: format.width,
            OutputHeight: format.height,
            Usage: usage,
        };
        let enumerator = unsafe { videoDevice.CreateVideoProcessorEnumerator(&description)? };
        let processor = unsafe { videoDevice.CreateVideoProcessor(&enumerator, 0)? };
        unsafe {
            videoContext.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            videoContext.VideoProcessorSetStreamColorSpace(
                &processor,
                0,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: BT709_LIMITED_RANGE,
                },
            );
            videoContext.VideoProcessorSetOutputBackgroundColor(
                &processor,
                false,
                &D3D11_VIDEO_COLOR {
                    Anonymous: D3D11_VIDEO_COLOR_0 {
                        RGBA: D3D11_VIDEO_COLOR_RGBA {
                            R: 0.0,
                            G: 0.0,
                            B: 0.0,
                            A: 1.0,
                        },
                    },
                },
            );
        }

        Ok(Self {
            format,
            enumerator,
            processor,
            inputViews: Vec::new(),
        })
    }

    /// The processor input view of the decoder surface a sample lives in.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - videoDevice (&ID3D11VideoDevice): Creates views not seen before.
    ///         - sample (&IMFSample): A decoder output.
    /// Returns:
    ///     ID3D11VideoProcessorInputView: Cached per surface.
    /// Errors:
    ///     The sample is not a GPU texture, or the view cannot be made.
    pub fn inputView(
        &mut self,
        videoDevice: &ID3D11VideoDevice,
        sample: &IMFSample,
    ) -> Result<ID3D11VideoProcessorInputView> {
        let buffer: IMFDXGIBuffer = unsafe { sample.GetBufferByIndex(0)? }.cast()?;
        let mut texture: Option<ID3D11Texture2D> = None;
        unsafe { buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())? };
        let texture = texture.ok_or("The decoder's frame is not on the GPU")?;
        let slice = unsafe { buffer.GetSubresourceIndex()? };
        let key = (texture.as_raw() as usize, slice);
        if let Some((_, view)) = self.inputViews.iter().find(|(eachKey, _)| *eachKey == key) {
            return Ok(view.clone());
        }

        let description = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: slice,
                },
            },
        };
        let mut view = None;
        unsafe {
            videoDevice.CreateVideoProcessorInputView(
                &texture,
                &self.enumerator,
                &description,
                Some(&mut view),
            )?
        };
        let view = view.ok_or("CreateVideoProcessorInputView returned no view")?;
        self.inputViews.push((key, view.clone()));

        Ok(view)
    }
}

impl Target {
    /// Resize the swap chain to the window and wrap its back buffer as an output.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - swapChain (&IDXGISwapChain1): The window's swap chain.
    ///         - videoDevice (&ID3D11VideoDevice): Creates the view.
    ///         - enumerator (&ID3D11VideoProcessorEnumerator): Of the current frame.
    ///         - width (u32): Window client width in pixels.
    ///         - height (u32): Window client height in pixels.
    /// Errors:
    ///     The GPU refuses the resize or the view.
    pub fn new(
        swapChain: &IDXGISwapChain1,
        videoDevice: &ID3D11VideoDevice,
        enumerator: &ID3D11VideoProcessorEnumerator,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        unsafe {
            swapChain.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, SWAP_CHAIN_FLAGS)?
        };
        // With a flip-model swap chain, buffer 0 is always the one to draw into.
        let backBuffer: ID3D11Texture2D = unsafe { swapChain.GetBuffer(0)? };
        let description = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut view = None;
        unsafe {
            videoDevice.CreateVideoProcessorOutputView(
                &backBuffer,
                enumerator,
                &description,
                Some(&mut view),
            )?
        };

        Ok(Self {
            view: view.ok_or("CreateVideoProcessorOutputView returned no view")?,
            width,
            height,
        })
    }
}
