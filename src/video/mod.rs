//! H.264 decoding with the Media Foundation decoder on the GPU, and drawing with the
//! Direct3D 11 video processor. Frames stay in GPU memory from decoder to screen.
//!
//! The mirror thread only decodes, as fast as frames arrive. A presenter thread draws the
//! decoded frames in order, one each time the screen can take one. Only a few may wait
//! (the buffer setting): a screen slower than the iPad drops the oldest instead of holding
//! the stream back and letting the picture fall behind.
//!
//! `device` picks the GPU, `decoder` sets up decoding, `presenter` owns the swap chain,
//! `processor` scales frames and `placement` works out where they go.

mod decoder;
mod device;
mod placement;
mod presenter;
mod processor;

use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::RECT;
use windows::Win32::Media::MediaFoundation::*;

use presenter::Presenter;

use crate::Result;
use crate::settings::Settings;

/// The GPU decoder, fed on the mirror thread, and the presenter thread it hands frames to.
pub struct Player {
    decoder: IMFTransform,
    // The decoder allocates its frames through this; it must outlive the decoder's use.
    _deviceManager: IMFDXGIDeviceManager,
    // Read from the decoder again when its output changes, e.g. when the iPad rotates.
    format: Option<Format>,
    handoff: Arc<Handoff>,
    presenter: Option<JoinHandle<Result<()>>>,
    gpuName: String,
}

/// Where the decoder leaves frames for the presenter.
struct Handoff {
    waiting: Mutex<Waiting>,
    changed: Condvar,
    // Frames drawn since the statistics last asked.
    shown: AtomicU32,
    // Frames that may wait; a newer one pushes out the oldest.
    capacity: usize,
}

/// Frames not drawn yet, oldest first, and whether the presenter should stop.
#[derive(Default)]
struct Waiting {
    pictures: VecDeque<Picture>,
    isStopping: bool,
}

/// A decoded frame and the format it was decoded in.
struct Picture {
    sample: IMFSample,
    format: Format,
}

// Media Foundation samples are free-threaded; windows-rs only lacks the marker.
unsafe impl Send for Picture {}

/// The size of decoded frames and the picture inside them.
#[derive(Clone, Copy, PartialEq)]
struct Format {
    width: u32,
    height: u32,
    // Frames are padded to whole 16-pixel blocks (1080 becomes 1088); this is the picture.
    visible: RECT,
}

impl Player {
    /// Set up the GPU decoder, a swap chain on the window and the presenter thread.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - window (isize): Where frames are drawn, from `window::create`.
    ///         - settings (&Settings): GPU, buffer, scaling and its quality.
    /// Errors:
    ///     No Direct3D 11 GPU, or it cannot decode H.264.
    pub fn new(window: isize, settings: &Settings) -> Result<Self> {
        let gpu = device::create(&settings.gpu)?;
        detail!("Decoding on {}", gpu.name);
        let capacity = settings.buffer as usize;
        let (decoder, deviceManager) = decoder::create(&gpu.device, capacity)?;
        let presenter = Presenter::new(window, &gpu, settings)?;
        let handoff = Arc::new(Handoff {
            waiting: Mutex::default(),
            changed: Condvar::new(),
            shown: AtomicU32::new(0),
            capacity,
        });
        let presenterHandoff = handoff.clone();

        Ok(Self {
            decoder,
            _deviceManager: deviceManager,
            format: None,
            handoff,
            presenter: Some(thread::spawn(move || presenter.run(&presenterHandoff))),
            gpuName: gpu.name,
        })
    }

    /// Decode one chunk of Annex B H.264 and hand every frame that comes out to the
    /// presenter.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - size (usize): Bytes in the chunk.
    ///         - fill (FnOnce(&mut [u8]) -> Result<()>): Writes the chunk straight into
    ///           the decoder's input buffer, so it is not copied again.
    /// Errors:
    ///     `fill` fails, the decoder reports an error, or the presenter stopped on one.
    pub fn decode(
        &mut self,
        size: usize,
        fill: impl FnOnce(&mut [u8]) -> Result<()>,
    ) -> Result<()> {
        if size == 0 {
            return Ok(());
        }
        // The presenter only stops early on an error, which ends the mirror here.
        if self.presenter.as_ref().is_some_and(JoinHandle::is_finished) {
            return self.stopPresenter();
        }

        let buffer = unsafe { MFCreateMemoryBuffer(size as u32)? };
        let mut data = std::ptr::null_mut();
        unsafe { buffer.Lock(&mut data, None, None)? };
        // Lock gave `size` writable bytes that stay valid until Unlock.
        let filled = fill(unsafe { std::slice::from_raw_parts_mut(data, size) });
        unsafe { buffer.Unlock()? };
        filled?;
        unsafe { buffer.SetCurrentLength(size as u32)? };
        let sample = unsafe { MFCreateSample()? };
        unsafe { sample.AddBuffer(&buffer)? };

        if let Err(error) = unsafe { self.decoder.ProcessInput(0, &sample, 0) } {
            if error.code() != MF_E_NOTACCEPTING {
                return Err(error.into());
            }
            // Finished frames are still waiting; taking them out frees the input.
            self.drain()?;
            unsafe { self.decoder.ProcessInput(0, &sample, 0)? };
        }

        self.drain()
    }

    /// How many frames were drawn since the last call.
    ///
    /// Returns:
    ///     u32: At most the screen's refresh rate per second.
    pub fn takeShownCount(&self) -> u32 {
        self.handoff.shown.swap(0, Ordering::Relaxed)
    }

    /// The GPU that decodes and draws.
    ///
    /// Returns:
    ///     &str: e.g. "NVIDIA GeForce GTX 1650 Ti".
    pub fn gpuName(&self) -> &str {
        &self.gpuName
    }

    /// The size of the picture the iPad sends, without the decoder's padding.
    ///
    /// Returns:
    ///     Option<(u32, u32)>: e.g. (1440, 1080); None before the first frame.
    pub fn pictureSize(&self) -> Option<(u32, u32)> {
        let visible = self.format?.visible;

        Some((
            (visible.right - visible.left) as u32,
            (visible.bottom - visible.top) as u32,
        ))
    }

    /// Take every finished frame out of the decoder and hand it to the presenter.
    ///
    /// Errors:
    ///     The decoder reports an error.
    fn drain(&mut self) -> Result<()> {
        loop {
            let mut output = [MFT_OUTPUT_DATA_BUFFER::default()];
            let mut status = 0;
            let result = unsafe { self.decoder.ProcessOutput(0, &mut output, &mut status) };
            // The decoder allocated the sample and events; owning them releases them.
            let sample = unsafe { ManuallyDrop::take(&mut output[0].pSample) };
            unsafe { ManuallyDrop::drop(&mut output[0].pEvents) };

            match result {
                Ok(()) => {
                    let Some(sample) = sample else { continue };
                    let format = match self.format {
                        Some(format) => format,
                        None => *self.format.insert(Format::of(&self.decoder)?),
                    };
                    let mut waiting = self.handoff.lock();
                    if waiting.pictures.len() == self.handoff.capacity {
                        waiting.pictures.pop_front();
                    }
                    waiting.pictures.push_back(Picture { sample, format });
                    drop(waiting);
                    self.handoff.changed.notify_one();
                }
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    decoder::setOutputType(&self.decoder)?;
                    self.format = None;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Stop the presenter thread and wait for it.
    ///
    /// Errors:
    ///     The presenter stopped on an error, or panicked.
    fn stopPresenter(&mut self) -> Result<()> {
        self.handoff.lock().isStopping = true;
        self.handoff.changed.notify_one();
        let Some(presenter) = self.presenter.take() else {
            return Ok(());
        };

        presenter
            .join()
            .unwrap_or_else(|_| Err("The presenter thread panicked".into()))
    }
}

impl Drop for Player {
    /// Stop the presenter and release the decoder's frames before the decoder goes.
    fn drop(&mut self) {
        if let Err(error) = self.stopPresenter() {
            warning!("Drawing failed: {error}");
        }
        self.handoff.lock().pictures.clear();
    }
}

impl Handoff {
    /// The waiting frames, also after a thread panicked while holding them.
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Format {
    /// Read the decoder's current output format.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - decoder (&IMFTransform): After its output type is set.
    /// Errors:
    ///     The decoder has no output type or no frame size.
    fn of(decoder: &IMFTransform) -> Result<Self> {
        let outputType = unsafe { decoder.GetOutputCurrentType(0)? };
        let packedSize = unsafe { outputType.GetUINT64(&MF_MT_FRAME_SIZE)? };
        let (width, height) = ((packedSize >> 32) as u32, packedSize as u32);
        let mut aperture = MFVideoArea::default();
        let apertureBytes = unsafe {
            std::slice::from_raw_parts_mut(
                (&raw mut aperture).cast::<u8>(),
                size_of::<MFVideoArea>(),
            )
        };
        let visible = match unsafe {
            outputType.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, apertureBytes, None)
        } {
            Ok(()) => RECT {
                left: i32::from(aperture.OffsetX.value),
                top: i32::from(aperture.OffsetY.value),
                right: i32::from(aperture.OffsetX.value) + aperture.Area.cx,
                bottom: i32::from(aperture.OffsetY.value) + aperture.Area.cy,
            },
            // No aperture: the picture fills the whole frame.
            Err(_) => RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            },
        };
        detail!(
            "Picture {} × {} (decoded {width} × {height})",
            visible.right - visible.left,
            visible.bottom - visible.top
        );

        Ok(Self {
            width,
            height,
            visible,
        })
    }
}
