//! The window the mirror is drawn in. It belongs to the main thread, which only pumps its
//! messages; the mirror thread draws into it and asks it to show or hide. It is never
//! destroyed: the program ends when it is told to, from the menu or the console.

use std::cell::Cell;
use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, GetMonitorInfoW, GetStockObject, HBRUSH, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F11};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use crate::{Result, mirror};

const CLASS_NAME: windows::core::PCWSTR = w!("AirPlayMirror");
const TITLE: &str = "AirPlay Screen Mirroring";
// Asks the main thread to show the window; its flags say how. The window's own thread
// must do it, because full screen remembers the window's place in a thread-local.
const SHOW_MIRROR: u32 = WM_APP + 1;
const FULL_SCREEN: usize = 1;
const ON_TOP: usize = 2;

thread_local! {
    // Where the window was before going full screen, to put it back.
    static WINDOWED_PLACEMENT: Cell<WINDOWPLACEMENT> = Cell::new(WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    });
}

/// Create the hidden mirror window: 4:3 like an iPad, three quarters of the primary
/// screen high.
///
/// Returns:
///     isize: The window handle, as a number so it can cross threads.
/// Errors:
///     Windows refuses to register the class or create the window.
pub fn create() -> Result<isize> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(windowProc),
        hInstance: instance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0),
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        return Err(windows::core::Error::from_win32().into());
    }

    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) } * 3 / 4;
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: height * 4 / 3,
        bottom: height,
    };
    unsafe { AdjustWindowRectEx(&mut frame, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0))? };
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            &HSTRING::from(TITLE),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            frame.right - frame.left,
            frame.bottom - frame.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };

    Ok(window.0 as isize)
}

/// Pump window messages for as long as the program runs.
pub fn runMessageLoop() {
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe {
            // Only reports whether a character message was made; nothing to handle.
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Turn the number back into a window handle.
///
/// Parameters:
///     Mandatory:
///         - window (isize): From `create`.
/// Returns:
///     HWND: The handle.
pub fn handle(window: isize) -> HWND {
    HWND(window as *mut c_void)
}

/// Show the window with a title; safe to call from the mirror thread.
///
/// Parameters:
///     Mandatory:
///         - window (isize): From `create`.
///         - title (&str): e.g. "Shing's iPad — AirPlay Screen Mirroring".
///         - isFullScreen (bool): Fill the screen it is on.
///         - isOnTop (bool): Stay above other windows.
pub fn show(window: isize, title: &str, isFullScreen: bool, isOnTop: bool) {
    setTitle(window, title);
    let flags = (usize::from(isFullScreen) * FULL_SCREEN) | (usize::from(isOnTop) * ON_TOP);
    let posted =
        unsafe { PostMessageW(Some(handle(window)), SHOW_MIRROR, WPARAM(flags), LPARAM(0)) };
    if let Err(error) = posted {
        warning!("Cannot show the mirror window: {error}");
    }
}

/// Change the title; safe to call from the mirror thread.
///
/// Parameters:
///     Mandatory:
///         - window (isize): From `create`.
///         - title (&str): e.g. "Shing's iPad — AirPlay Screen Mirroring · 60 fps".
pub fn setTitle(window: isize, title: &str) {
    if let Err(error) = unsafe { SetWindowTextW(handle(window), &HSTRING::from(title)) } {
        warning!("Cannot set the window title: {error}");
    }
}

/// Hide the window when mirroring ends; safe to call from the mirror thread.
///
/// Parameters:
///     Mandatory:
///         - window (isize): From `create`.
pub fn hide(window: isize) {
    // Returns whether the window was visible before, not success.
    let _ = unsafe { ShowWindowAsync(handle(window), SW_HIDE) };
}

/// Messages: F11 or a double click toggle full screen, Esc leaves it. Closing ends the
/// mirror and hides the window; the receiver keeps waiting for the iPad.
///
/// Parameters:
///     Mandatory:
///         - window (HWND): The mirror window.
///         - message (u32): The message ID.
///         - wParam (WPARAM): Message data, e.g. the key code.
///         - lParam (LPARAM): Message data.
/// Returns:
///     LRESULT: 0 for handled messages, otherwise what Windows' default handling says.
extern "system" fn windowProc(
    window: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
) -> LRESULT {
    let isKey = |key: u16| message == WM_KEYDOWN && wParam.0 == usize::from(key);
    let togglesFullScreen = isKey(VK_F11.0)
        || message == WM_LBUTTONDBLCLK
        || (isKey(VK_ESCAPE.0) && isFullScreen(window));

    if message == SHOW_MIRROR {
        if let Err(error) = showMirror(window, wParam.0) {
            warning!("Cannot show the mirror window as set: {error}");
        }
        return LRESULT(0);
    }
    if togglesFullScreen {
        if let Err(error) = toggleFullScreen(window) {
            warning!("Cannot switch full screen: {error}");
        }
        return LRESULT(0);
    }
    if message == WM_CLOSE {
        mirror::stopShown();
        // Returns whether the window was visible before, not success.
        let _ = unsafe { ShowWindow(window, SW_HIDE) };
        return LRESULT(0);
    }

    unsafe { DefWindowProcW(window, message, wParam, lParam) }
}

/// Show the window as the settings say: above others or not, full screen or not.
///
/// Parameters:
///     Mandatory:
///         - window (HWND): The mirror window.
///         - flags (usize): FULL_SCREEN and ON_TOP bits.
/// Errors:
///     Windows refuses to move the window.
fn showMirror(window: HWND, flags: usize) -> windows::core::Result<()> {
    let layer = if flags & ON_TOP == 0 {
        HWND_NOTOPMOST
    } else {
        HWND_TOPMOST
    };
    unsafe {
        SetWindowPos(
            window,
            Some(layer),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?
    };
    if flags & FULL_SCREEN != 0 && !isFullScreen(window) {
        toggleFullScreen(window)?;
    }
    // Returns whether the window was visible before, not success.
    let _ = unsafe { ShowWindow(window, SW_SHOW) };

    Ok(())
}

/// Whether the window is in borderless full screen.
///
/// Parameters:
///     Mandatory:
///         - window (HWND): The mirror window.
/// Returns:
///     bool: true when the title bar and borders are off.
fn isFullScreen(window: HWND) -> bool {
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;

    style & WS_OVERLAPPEDWINDOW.0 == 0
}

/// Switch between a normal window and borderless full screen on its monitor.
///
/// Parameters:
///     Mandatory:
///         - window (HWND): The mirror window.
/// Errors:
///     Windows refuses to move the window or report its monitor.
fn toggleFullScreen(window: HWND) -> windows::core::Result<()> {
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;

    if isFullScreen(window) {
        unsafe {
            SetWindowLongW(window, GWL_STYLE, (style | WS_OVERLAPPEDWINDOW.0) as i32);
            SetWindowPlacement(window, &WINDOWED_PLACEMENT.get())?;
            return SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            );
        }
    }

    let mut placement = WINDOWED_PLACEMENT.get();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetWindowPlacement(window, &mut placement)?;
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY),
            &mut monitor,
        )
        .ok()?;
    }
    WINDOWED_PLACEMENT.set(placement);
    let area = monitor.rcMonitor;

    unsafe {
        SetWindowLongW(window, GWL_STYLE, (style & !WS_OVERLAPPEDWINDOW.0) as i32);
        SetWindowPos(
            window,
            Some(HWND_TOP),
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
        )
    }
}
