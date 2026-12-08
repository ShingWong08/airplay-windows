//! Windows version, processor and memory, from the registry and the memory status.

use windows::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::core::{HSTRING, PCWSTR};

const WINDOWS_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const PROCESSOR_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
// Windows 11 kept "Windows 10" in ProductName; its builds start here.
const FIRST_WINDOWS_11_BUILD: u32 = 22000;

/// The Windows edition, release and build.
///
/// Returns:
///     String: e.g. "Windows 11 IoT Enterprise LTSC 2024 24H2 (26100.4946)", or
///     "Windows" when the registry says nothing.
pub fn windowsVersion() -> String {
    let name = readText(WINDOWS_KEY, "ProductName").unwrap_or_else(|| "Windows".into());
    let build = readText(WINDOWS_KEY, "CurrentBuildNumber").unwrap_or_default();
    let release = readText(WINDOWS_KEY, "DisplayVersion").unwrap_or_default();
    let update = readNumber(WINDOWS_KEY, "UBR");
    let isWindows11 = build
        .parse::<u32>()
        .is_ok_and(|number| number >= FIRST_WINDOWS_11_BUILD);
    let name = if isWindows11 {
        name.replacen("Windows 10", "Windows 11", 1)
    } else {
        name
    };
    let fullBuild = match update {
        Some(update) => format!("{build}.{update}"),
        None => build,
    };

    let build = if fullBuild.is_empty() {
        String::new()
    } else {
        format!("({fullBuild})")
    };

    [name, release, build]
        .into_iter()
        .filter(|each| !each.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The processor's marketing name.
///
/// Returns:
///     String: e.g. "Intel(R) Core(TM) i5-9300H CPU @ 2.40GHz", or "unknown".
pub fn processorName() -> String {
    readText(PROCESSOR_KEY, "ProcessorNameString")
        .map(|name| name.trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

/// The installed memory Windows can use.
///
/// Returns:
///     f64: Gigabytes, e.g. 7.8; 0 when Windows does not say.
pub fn memoryGb() -> f64 {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return 0.0;
    }

    status.ullTotalPhys as f64 / f64::from(1u32 << 30)
}

/// A text value under HKEY_LOCAL_MACHINE.
///
/// Parameters:
///     Mandatory:
///         - key (&str): e.g. WINDOWS_KEY.
///         - name (&str): e.g. "ProductName".
/// Returns:
///     Option<String>: None when it is missing or not text.
fn readText(key: &str, name: &str) -> Option<String> {
    // Every value read here is a short name; longer is cut off, not an error.
    let mut buffer = [0u16; 256];
    let mut size = (buffer.len() * 2) as u32;
    read(
        key,
        name,
        RRF_RT_REG_SZ,
        buffer.as_mut_ptr().cast(),
        &mut size,
    )?;
    let length = (size as usize / 2).saturating_sub(1);

    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// A number value under HKEY_LOCAL_MACHINE.
///
/// Parameters:
///     Mandatory:
///         - key (&str): e.g. WINDOWS_KEY.
///         - name (&str): e.g. "UBR".
/// Returns:
///     Option<u32>: None when it is missing or not a number.
fn readNumber(key: &str, name: &str) -> Option<u32> {
    let mut number = 0u32;
    let mut size = 4;
    read(
        key,
        name,
        RRF_RT_REG_DWORD,
        (&raw mut number).cast(),
        &mut size,
    )?;

    Some(number)
}

/// Read one registry value into a buffer.
///
/// Parameters:
///     Mandatory:
///         - key (&str): The key under HKEY_LOCAL_MACHINE.
///         - name (&str): The value's name.
///         - kind (REG_ROUTINE_FLAGS): The type expected.
///         - data (*mut c_void): The buffer.
///         - size (&mut u32): The buffer's size in bytes; set to the bytes read.
/// Returns:
///     Option<()>: None when the value is missing, of another type or too long.
fn read(
    key: &str,
    name: &str,
    kind: REG_ROUTINE_FLAGS,
    data: *mut core::ffi::c_void,
    size: &mut u32,
) -> Option<()> {
    let key = HSTRING::from(key);
    let name = HSTRING::from(name);
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            kind,
            None,
            Some(data),
            Some(size),
        )
    };

    status.ok().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thisWindowsHasANameAndBuild() {
        let version = windowsVersion();
        assert!(version.starts_with("Windows"), "{version}");
        assert!(version.ends_with(')'), "{version}");
    }
}
