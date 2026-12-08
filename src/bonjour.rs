//! Bonjour advertising through the DNS-SD service built into Windows, so no second
//! mDNS responder competes with the system one for UDP port 5353.
//!
//! There is no deregistration: when the process exits, however it exits, Windows
//! withdraws the services and sends goodbye packets, so the iPad drops this PC at once.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use windows::Win32::Foundation::{DNS_REQUEST_PENDING, HANDLE};
use windows::Win32::NetworkManagement::Dns::{
    DNS_QUERY_REQUEST_VERSION1, DNS_SERVICE_INSTANCE, DNS_SERVICE_REGISTER_REQUEST,
    DnsServiceConstructInstance, DnsServiceFreeInstance, DnsServiceRegister,
};
use windows::core::{HSTRING, PCWSTR};

use crate::Result;
use crate::receiver::Receiver;

// Feature bits iOS reads to decide what it may send. Screen mirroring with FairPlay,
// H.264 only; bit 27 (legacy pairing) is off, so iOS skips pair-setup and pair-verify.
pub const FEATURES: u64 = 0x527F_FEE6;
// The model and AirPlay version iOS expects from a receiver that mirrors this way.
pub const MODEL: &str = "AppleTV3,2";
pub const SOURCE_VERSION: &str = "220.68";
// The DNS-SD service answers within milliseconds; seconds mean it is not running.
const REGISTER_TIMEOUT: Duration = Duration::from_secs(5);

// Completion statuses from the DNS-SD callback, which cannot carry Rust state.
static REGISTER_RESULTS: OnceLock<Sender<u32>> = OnceLock::new();

/// Announce the receiver as `_airplay._tcp` (screen mirroring) and `_raop._tcp`, for as
/// long as the process runs.
///
/// Parameters:
///     Mandatory:
///         - receiver (&Receiver): Name, IDs and key to announce.
///         - port (u16): The RTSP port iOS connects to.
/// Errors:
///     The DNS-SD service refuses the registration or does not answer.
pub fn advertise(receiver: &Receiver, port: u16) -> Result<()> {
    let (sender, results) = mpsc::channel();
    REGISTER_RESULTS
        .set(sender)
        .map_err(|_| "Bonjour can advertise only once")?;

    let hostName = format!("{}.local", receiver.hostName);
    let services = [
        (
            format!("{}._airplay._tcp.local", receiver.name),
            airPlayRecords(receiver),
        ),
        (
            format!(
                "{}@{}._raop._tcp.local",
                receiver.deviceId.replace(':', ""),
                receiver.name
            ),
            raopRecords(receiver),
        ),
    ];
    for (serviceName, records) in services {
        let instance = register(&serviceName, &hostName, port, &records)?;
        let status = results
            .recv_timeout(REGISTER_TIMEOUT)
            .map_err(|_| "The Windows DNS-SD service did not answer")?;
        unsafe { DnsServiceFreeInstance(instance) };
        if status != 0 {
            return Err(format!("Bonjour registration of {serviceName} failed ({status})").into());
        }
        let text: Vec<String> = records
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        detail!("Advertised {serviceName}: {}", text.join(" "));
    }

    Ok(())
}

/// The TXT records of the `_airplay._tcp` service.
///
/// Parameters:
///     Mandatory:
///         - receiver (&Receiver): Where the IDs and key come from.
/// Returns:
///     Vec<(&str, String)>: Key and value pairs, e.g. ("model", "AppleTV3,2").
pub fn airPlayRecords(receiver: &Receiver) -> Vec<(&'static str, String)> {
    vec![
        ("deviceid", receiver.deviceId.clone()),
        ("features", format!("{FEATURES:#X}")),
        ("flags", "0x4".into()),
        ("model", MODEL.into()),
        ("pk", publicKeyHex(receiver)),
        ("pi", receiver.pairingId.clone()),
        ("srcvers", SOURCE_VERSION.into()),
        ("vv", "2".into()),
    ]
}

/// The TXT records of the `_raop._tcp` service, which iOS pairs with the AirPlay one.
///
/// Parameters:
///     Mandatory:
///         - receiver (&Receiver): Where the key comes from.
/// Returns:
///     Vec<(&str, String)>: Key and value pairs.
pub fn raopRecords(receiver: &Receiver) -> Vec<(&'static str, String)> {
    vec![
        ("ch", "2".into()),
        ("cn", "0,1,2,3".into()),
        ("da", "true".into()),
        ("et", "0,3,5".into()),
        ("ft", format!("{FEATURES:#X}")),
        ("am", MODEL.into()),
        ("md", "0,1,2".into()),
        ("pk", publicKeyHex(receiver)),
        ("sf", "0x4".into()),
        ("sr", "44100".into()),
        ("ss", "16".into()),
        ("sv", "false".into()),
        ("tp", "UDP".into()),
        ("txtvers", "1".into()),
        ("vn", "65537".into()),
        ("vs", SOURCE_VERSION.into()),
        ("vv", "2".into()),
    ]
}

/// Encode TXT records in DNS wire format, as `/info` returns them on request.
///
/// Parameters:
///     Mandatory:
///         - records (&[(&str, String)]): Key and value pairs.
/// Returns:
///     Vec<u8>: Each record as a length byte and "key=value".
pub fn encodeRecords(records: &[(&str, String)]) -> Vec<u8> {
    let mut encoded = Vec::new();
    for (key, value) in records {
        let record = format!("{key}={value}");
        encoded.push(record.len() as u8);
        encoded.extend_from_slice(record.as_bytes());
    }

    encoded
}

/// The receiver's Ed25519 public key in lowercase hex.
///
/// Parameters:
///     Mandatory:
///         - receiver (&Receiver): Holds the signing key.
/// Returns:
///     String: 64 hex characters.
fn publicKeyHex(receiver: &Receiver) -> String {
    let publicKey = receiver.signingKey.verifying_key().to_bytes();

    publicKey.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Ask the DNS-SD service to register one service; the result arrives in the callback.
///
/// Parameters:
///     Mandatory:
///         - serviceName (&str): e.g. "DESKTOP-4K2Q9._airplay._tcp.local".
///         - hostName (&str): e.g. "DESKTOP-4K2Q9.local".
///         - port (u16): The TCP port of the service.
///         - records (&[(&str, String)]): TXT records.
/// Returns:
///     *mut DNS_SERVICE_INSTANCE: Free it once the callback has answered.
/// Errors:
///     The service instance cannot be built or the request is refused.
fn register(
    serviceName: &str,
    hostName: &str,
    port: u16,
    records: &[(&str, String)],
) -> Result<*mut DNS_SERVICE_INSTANCE> {
    let keys: Vec<HSTRING> = records.iter().map(|(key, _)| HSTRING::from(*key)).collect();
    let values: Vec<HSTRING> = records
        .iter()
        .map(|(_, value)| HSTRING::from(value.as_str()))
        .collect();
    let keyPointers: Vec<PCWSTR> = keys.iter().map(|key| PCWSTR(key.as_ptr())).collect();
    let valuePointers: Vec<PCWSTR> = values.iter().map(|value| PCWSTR(value.as_ptr())).collect();

    // Leaving the addresses out lets Windows answer with all of this PC's addresses.
    let instance = unsafe {
        DnsServiceConstructInstance(
            &HSTRING::from(serviceName),
            &HSTRING::from(hostName),
            None,
            None,
            port,
            0,
            0,
            records.len() as u32,
            keyPointers.as_ptr(),
            valuePointers.as_ptr(),
        )
    };
    if instance.is_null() {
        return Err(format!("Cannot create the Bonjour service {serviceName}").into());
    }

    let request = DNS_SERVICE_REGISTER_REQUEST {
        Version: DNS_QUERY_REQUEST_VERSION1.0,
        InterfaceIndex: 0,
        pServiceInstance: instance,
        pRegisterCompletionCallback: Some(onRegisterComplete),
        pQueryContext: std::ptr::null_mut(),
        hCredentials: HANDLE::default(),
        unicastEnabled: false.into(),
    };
    let status = unsafe { DnsServiceRegister(&request, None) };
    if status != DNS_REQUEST_PENDING as u32 {
        unsafe { DnsServiceFreeInstance(instance) };
        return Err(format!("Bonjour registration of {serviceName} failed ({status})").into());
    }

    Ok(instance)
}

/// DNS-SD registration callback: pass the status on to `advertise`.
///
/// Parameters:
///     Mandatory:
///         - status (u32): 0 on success, otherwise a Win32 error code.
///         - _context (*const c_void): Unused; the status goes through REGISTER_RESULTS.
///         - instance (*const DNS_SERVICE_INSTANCE): A copy the callback must free.
unsafe extern "system" fn onRegisterComplete(
    status: u32,
    _context: *const c_void,
    instance: *const DNS_SERVICE_INSTANCE,
) {
    if !instance.is_null() {
        unsafe { DnsServiceFreeInstance(instance) };
    }
    if let Some(sender) = REGISTER_RESULTS.get() {
        // Fails only when `advertise` stopped waiting after a timeout and already failed.
        let _ = sender.send(status);
    }
}
