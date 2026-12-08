//! Which video decoders Windows has installed as Media Foundation transforms, the kind
//! this receiver decodes with. A GPU that decodes HEVC is no use without one.

use windows::Win32::Media::MediaFoundation::{
    IMFActivate, MFMediaType_Video, MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_ALL,
    MFT_REGISTER_TYPE_INFO, MFTEnumEx, MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_HEVC,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::GUID;

// The codecs an iPad can mirror in (H.264, HEVC) and the newest one people ask about.
const CODECS: [(&str, GUID); 3] = [
    ("H.264", MFVideoFormat_H264),
    ("HEVC", MFVideoFormat_HEVC),
    ("AV1", MFVideoFormat_AV1),
];

/// Whether Windows can decode one codec.
pub struct Decoder {
    pub codec: &'static str,
    pub isInstalled: bool,
}

/// Look up a decoder for each codec in CODECS.
///
/// Returns:
///     Vec<Decoder>: One per codec, in CODECS order.
pub fn list() -> Vec<Decoder> {
    CODECS
        .iter()
        .map(|(codec, subtype)| Decoder {
            codec,
            isInstalled: count(*subtype) > 0,
        })
        .collect()
}

/// How many decoders Windows has for one codec, hardware and software.
///
/// Parameters:
///     Mandatory:
///         - subtype (GUID): The codec, e.g. MFVideoFormat_HEVC.
/// Returns:
///     u32: 0 when there is none or Media Foundation cannot say.
fn count(subtype: GUID) -> u32 {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    let found = unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG_ALL,
            Some(&input),
            None,
            &mut activates,
            &mut count,
        )
    };
    if found.is_err() || activates.is_null() {
        return 0;
    }

    // Each entry holds a reference; taking and dropping it releases it before the array.
    for index in 0..count as usize {
        drop(unsafe { (*activates.add(index)).take() });
    }
    unsafe { CoTaskMemFree(Some(activates.cast())) };

    count
}
