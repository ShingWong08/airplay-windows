//! The presenter thread: draws waiting frames into the window's swap chain, one each time
//! the screen can take one.

use std::mem::ManuallyDrop;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE, D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
    D3D11_VIDEO_USAGE_OPTIMAL_SPEED, ID3D11VideoContext, ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2, IDXGISwapChain1,
    IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::core::Interface;

use super::device::Gpu;
use super::placement::place;
use super::processor::{Frame, Target};
use super::{Handoff, Picture};
use crate::settings::{Quality, Scaling, Settings};
use crate::{Result, window};

// The swap chain signals when the screen has taken the last frame. Drawing before that
// would make the GPU wait for the screen, and the decoder behind it.
pub const SWAP_CHAIN_FLAGS: DXGI_SWAP_CHAIN_FLAG =
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
// A refresh takes 17 ms at 60 Hz. A screen that takes no frame for 100 ms is not drawing
// this window at all, e.g. while it is minimised.
const SCREEN_WAIT_MS: u32 = 100;

/// The presenter thread's swap chain and video processor.
pub struct Presenter {
    window: isize,
    videoDevice: ID3D11VideoDevice,
    videoContext: ID3D11VideoContext,
    swapChain: IDXGISwapChain1,
    scaling: Scaling,
    usage: D3D11_VIDEO_USAGE,
    // Rebuilt when the format changes.
    frame: Option<Frame>,
    // Rebuilt when the window's size changes or the frame is rebuilt.
    target: Option<Target>,
}

impl Presenter {
    /// Set up drawing into the window on a GPU.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - window (isize): The mirror window.
    ///         - gpu (&Gpu): The device the decoder uses too.
    ///         - settings (&Settings): Scaling mode and quality.
    /// Errors:
    ///     The GPU has no video processor, or the window already has a swap chain.
    pub fn new(window: isize, gpu: &Gpu, settings: &Settings) -> Result<Self> {
        Ok(Self {
            window,
            videoDevice: gpu.device.cast()?,
            videoContext: gpu.context.cast()?,
            swapChain: createSwapChain(gpu, window)?,
            scaling: settings.scaling,
            usage: match settings.quality {
                Quality::Fast => D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
                Quality::Best => D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
            },
            frame: None,
            target: None,
        })
    }

    /// Draw the waiting frames in order, one each time the screen can take one, until the
    /// player stops.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - handoff (&Handoff): Where the decoder leaves frames.
    /// Errors:
    ///     The GPU reports an error, e.g. after a driver reset.
    pub fn run(mut self, handoff: &Handoff) -> Result<()> {
        let swapChain: IDXGISwapChain2 = self.swapChain.cast()?;
        unsafe { swapChain.SetMaximumFrameLatency(1)? };
        // Owned, so it is closed however this ends.
        let screenReady =
            unsafe { OwnedHandle::from_raw_handle(swapChain.GetFrameLatencyWaitableObject().0) };

        loop {
            // A timeout only means Present may wait for the screen this once.
            let _ =
                unsafe { WaitForSingleObject(HANDLE(screenReady.as_raw_handle()), SCREEN_WAIT_MS) };
            let mut waiting = handoff
                .changed
                .wait_while(handoff.lock(), |each| {
                    each.pictures.is_empty() && !each.isStopping
                })
                .unwrap_or_else(PoisonError::into_inner);
            if waiting.isStopping {
                return Ok(());
            }
            let picture = waiting.pictures.pop_front();
            drop(waiting);

            if let Some(picture) = picture {
                self.present(&picture)?;
                handoff.shown.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Scale one decoded frame into the window as the scaling setting says, and show it.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - picture (&Picture): A decoder output backed by a GPU texture.
    /// Errors:
    ///     The GPU reports an error.
    fn present(&mut self, picture: &Picture) -> Result<()> {
        let mut client = RECT::default();
        unsafe { GetClientRect(window::handle(self.window), &mut client)? };
        let (width, height) = (client.right as u32, client.bottom as u32);
        if width == 0 || height == 0 {
            return Ok(());
        }

        let mut frame = match self.frame.take() {
            Some(frame) if frame.format == picture.format => frame,
            _ => {
                // The output view belongs to the old processor's enumerator.
                self.target = None;
                Frame::new(
                    picture.format,
                    self.usage,
                    &self.videoDevice,
                    &self.videoContext,
                )?
            }
        };
        let target = match self.target.take() {
            Some(target) if (target.width, target.height) == (width, height) => target,
            stale => {
                // ResizeBuffers fails while any view of the old back buffer is alive.
                drop(stale);
                Target::new(
                    &self.swapChain,
                    &self.videoDevice,
                    &frame.enumerator,
                    width,
                    height,
                )?
            }
        };

        let inputView = frame.inputView(&self.videoDevice, &picture.sample)?;
        let (source, destination) = place(self.scaling, frame.format.visible, width, height);
        let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(Some(inputView)),
            ..Default::default()
        }];
        unsafe {
            self.videoContext.VideoProcessorSetStreamSourceRect(
                &frame.processor,
                0,
                true,
                Some(&source),
            );
            self.videoContext.VideoProcessorSetStreamDestRect(
                &frame.processor,
                0,
                true,
                Some(&destination),
            );
        }
        let blitted = unsafe {
            self.videoContext
                .VideoProcessorBlt(&frame.processor, &target.view, 0, &streams)
        };
        unsafe { ManuallyDrop::drop(&mut streams[0].pInputSurface) };
        blitted?;
        // Interval 1: shown at the next refresh for at least one refresh. With interval 0 a
        // newer frame presented before that refresh would replace it unseen. The wait for the
        // swap chain above keeps this from blocking.
        unsafe { self.swapChain.Present(1, DXGI_PRESENT(0)).ok()? };

        self.frame = Some(frame);
        self.target = Some(target);

        Ok(())
    }
}

/// Create a flip-model swap chain on the window, sized to it.
///
/// Parameters:
///     Mandatory:
///         - gpu (&Gpu): The GPU that draws.
///         - window (isize): The mirror window.
/// Errors:
///     The window already has a swap chain (another mirror is running) or DXGI fails.
fn createSwapChain(gpu: &Gpu, window: isize) -> Result<IDXGISwapChain1> {
    let factory: IDXGIFactory2 = unsafe { gpu.adapter.GetParent()? };
    let description = DXGI_SWAP_CHAIN_DESC1 {
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        // One on screen and one to draw into; a third would only queue a frame more.
        BufferCount: 2,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        Scaling: DXGI_SCALING_STRETCH,
        Flags: SWAP_CHAIN_FLAGS.0 as u32,
        ..Default::default()
    };
    let swapChain = unsafe {
        factory.CreateSwapChainForHwnd(
            &gpu.device,
            window::handle(window),
            &description,
            None,
            None,
        )
    }
    .map_err(|error| {
        format!("Cannot create a swap chain on the window (is another mirror running?): {error}")
    })?;
    // F11 makes a borderless full screen; DXGI's own Alt+Enter mode would fight it.
    unsafe { factory.MakeWindowAssociation(window::handle(window), DXGI_MWA_NO_ALT_ENTER)? };

    Ok(swapChain)
}
