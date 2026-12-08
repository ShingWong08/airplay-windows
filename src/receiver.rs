//! Who this receiver is: the name in the iPad's list, the IDs iOS remembers it by and its
//! pairing key.

use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha512};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
use windows::core::PWSTR;

use crate::Result;

/// The receiver's identity, shared by every connection.
pub struct Receiver {
    pub name: String,
    pub hostName: String,
    pub deviceId: String,
    pub pairingId: String,
    pub signingKey: SigningKey,
    // The primary screen in physical pixels, offered to iOS unless a size is set.
    pub screenWidth: u32,
    pub screenHeight: u32,
    pub window: isize,
}

impl Receiver {
    /// Build the identity from this PC's name, so the iPad recognises it on every run.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - name (&str): The name for the iPad's list; empty means the PC's name.
    ///         - window (isize): The mirror window, from `window::create`.
    /// Errors:
    ///     Windows cannot report the PC's name, or has no random source for the key.
    pub fn new(name: &str, window: isize) -> Result<Self> {
        let hostName = dnsHostName()?;
        let identity = Sha512::digest(hostName.as_bytes());

        Ok(Self {
            name: if name.is_empty() {
                hostName.clone()
            } else {
                name.into()
            },
            deviceId: deviceId(&identity[..6]),
            pairingId: uuid(&identity[6..22]),
            hostName,
            signingKey: SigningKey::from_bytes(&randomBytes()?),
            screenWidth: unsafe { GetSystemMetrics(SM_CXSCREEN) } as u32,
            screenHeight: unsafe { GetSystemMetrics(SM_CYSCREEN) } as u32,
            window,
        })
    }
}

/// Random bytes from the operating system.
///
/// Returns:
///     [u8; N]: Fresh random bytes, used for keys.
/// Errors:
///     The system random source is unavailable.
pub fn randomBytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok()? };

    Ok(bytes)
}

/// This PC's DNS host name, which Windows already answers for as `<name>.local`.
///
/// Returns:
///     String: The host name, e.g. "DESKTOP-4K2Q9".
/// Errors:
///     Windows cannot report the name.
fn dnsHostName() -> Result<String> {
    // DNS host names are at most 63 characters.
    let mut buffer = [0u16; 256];
    let mut length = buffer.len() as u32;
    unsafe {
        GetComputerNameExW(
            ComputerNameDnsHostname,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )?
    };

    Ok(String::from_utf16(&buffer[..length as usize])?)
}

/// A MAC-style device ID, stable per PC so the iPad keeps recognising it.
///
/// Parameters:
///     Mandatory:
///         - bytes (&[u8]): Six bytes from a hash of the host name.
/// Returns:
///     String: e.g. "4A:1F:09:C2:7E:55", marked locally administered so it never equals
///     a real network card's address.
fn deviceId(bytes: &[u8]) -> String {
    let mut address = bytes.to_vec();
    address[0] = (address[0] & 0xFC) | 0x02;

    address
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Format 16 bytes as a UUID string.
///
/// Parameters:
///     Mandatory:
///         - bytes (&[u8]): Sixteen bytes.
/// Returns:
///     String: e.g. "1c9e3a40-5b2d-4e7f-8a61-0d3c5e7f9b21".
fn uuid(bytes: &[u8]) -> String {
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();

    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deviceIdIsLocallyAdministered() {
        assert_eq!(
            deviceId(&[0xFF, 1, 2, 3, 4, 5]),
            "FE:01:02:03:04:05".to_string()
        );
    }

    #[test]
    fn uuidHasFiveGroups() {
        assert_eq!(
            uuid(&[0x11; 16]),
            "11111111-1111-1111-1111-111111111111".to_string()
        );
    }
}
