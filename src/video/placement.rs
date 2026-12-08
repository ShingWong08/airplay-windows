//! Where a frame goes in the window for each scaling mode: which part of the picture is
//! drawn, and where.

use windows::Win32::Foundation::RECT;

use crate::settings::Scaling;

/// The part of the picture to draw and where it goes in the window.
///
/// Parameters:
///     Mandatory:
///         - scaling (Scaling): Fit, Fill or Stretch.
///         - visible (RECT): The picture inside the decoded frame.
///         - width (u32): Window client width.
///         - height (u32): Window client height.
/// Returns:
///     (RECT, RECT): Source in the frame, destination in the window. Fit leaves the rest
///     of the window black; Fill crops the picture's sides or top and bottom.
/// Example:
///     Fit, 1440×1080 in 1920×1080 -> (whole picture, 240..1680 × 0..1080)
pub fn place(scaling: Scaling, visible: RECT, width: u32, height: u32) -> (RECT, RECT) {
    let pictureWidth = (visible.right - visible.left) as u32;
    let pictureHeight = (visible.bottom - visible.top) as u32;
    let window = rect(0, 0, width, height);

    match scaling {
        Scaling::Fit => (visible, fit(pictureWidth, pictureHeight, width, height)),
        Scaling::Stretch => (visible, window),
        Scaling::Fill => {
            // The window's shape, as large as fits in the picture, centred on it.
            let crop = fit(width, height, pictureWidth, pictureHeight);
            let source = RECT {
                left: visible.left + crop.left,
                top: visible.top + crop.top,
                right: visible.left + crop.right,
                bottom: visible.top + crop.bottom,
            };
            (source, window)
        }
    }
}

/// The largest rectangle of one shape that fits in another, centred.
///
/// Parameters:
///     Mandatory:
///         - innerWidth (u32): Width of the shape to fit.
///         - innerHeight (u32): Its height.
///         - width (u32): Width of the space.
///         - height (u32): Its height.
/// Returns:
///     RECT: The rectangle, in the space's coordinates.
/// Example:
///     1440×1080 in 1920×1080 -> left 240, top 0, right 1680, bottom 1080
fn fit(innerWidth: u32, innerHeight: u32, width: u32, height: u32) -> RECT {
    let (innerWidth, innerHeight) = (u64::from(innerWidth.max(1)), u64::from(innerHeight.max(1)));
    let (outerWidth, outerHeight) = (u64::from(width), u64::from(height));
    let (scaledWidth, scaledHeight) = if innerWidth * outerHeight > outerWidth * innerHeight {
        (outerWidth, innerHeight * outerWidth / innerWidth)
    } else {
        (innerWidth * outerHeight / innerHeight, outerHeight)
    };
    let left = (outerWidth - scaledWidth) / 2;
    let top = (outerHeight - scaledHeight) / 2;

    rect(
        left as u32,
        top as u32,
        scaledWidth as u32,
        scaledHeight as u32,
    )
}

/// A rectangle from its corner and size.
fn rect(left: u32, top: u32, width: u32, height: u32) -> RECT {
    RECT {
        left: left as i32,
        top: top as i32,
        right: (left + width) as i32,
        bottom: (top + height) as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corners(area: RECT) -> (i32, i32, i32, i32) {
        (area.left, area.top, area.right, area.bottom)
    }

    #[test]
    fn fitKeepsTheShape() {
        assert_eq!(corners(fit(1440, 1080, 1920, 1080)), (240, 0, 1680, 1080));
        assert_eq!(corners(fit(1920, 1080, 1000, 1000)), (0, 219, 1000, 781));
    }

    #[test]
    fn fillCropsThePicture() {
        let picture = rect(0, 0, 1440, 1080);
        let (source, destination) = place(Scaling::Fill, picture, 1920, 1080);
        assert_eq!(corners(source), (0, 135, 1440, 945));
        assert_eq!(corners(destination), (0, 0, 1920, 1080));
    }

    #[test]
    fn stretchUsesEverything() {
        let picture = rect(0, 0, 1440, 1080);
        let (source, destination) = place(Scaling::Stretch, picture, 800, 200);
        assert_eq!(corners(source), (0, 0, 1440, 1080));
        assert_eq!(corners(destination), (0, 0, 800, 200));
    }
}
