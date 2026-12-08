//! TCP keepalive: how a vanished iPad is found. iOS keeps its event connection silent for
//! as long as it mirrors, so silence alone means nothing.

use std::io;
use std::net::TcpStream;
use std::os::windows::io::AsRawSocket;

use windows::Win32::Networking::WinSock::{
    IPPROTO_TCP, SO_KEEPALIVE, SOCKET, SOL_SOCKET, TCP_KEEPCNT, TCP_KEEPIDLE, TCP_KEEPINTVL,
    WSAGetLastError, setsockopt,
};

use crate::Result;

// Probes start after 10 quiet seconds and repeat every 2; five unanswered ones end the
// connection, about 20 s in all.
const KEEPALIVE_IDLE_SECONDS: u32 = 10;
const KEEPALIVE_INTERVAL_SECONDS: u32 = 2;
const KEEPALIVE_PROBES: u32 = 5;

/// Turn on TCP keepalive, so a connection to a vanished iPad ends within about 20 s while
/// a quiet but present one stays open.
///
/// Parameters:
///     Mandatory:
///         - stream (&TcpStream): A control or mirror connection.
/// Errors:
///     Windows refuses one of the socket options.
pub fn keepAlive(stream: &TcpStream) -> Result<()> {
    let socket = SOCKET(stream.as_raw_socket() as usize);
    let options = [
        (SOL_SOCKET, SO_KEEPALIVE, 1),
        (IPPROTO_TCP.0, TCP_KEEPIDLE, KEEPALIVE_IDLE_SECONDS),
        (IPPROTO_TCP.0, TCP_KEEPINTVL, KEEPALIVE_INTERVAL_SECONDS),
        (IPPROTO_TCP.0, TCP_KEEPCNT, KEEPALIVE_PROBES),
    ];
    for (level, option, value) in options {
        if unsafe { setsockopt(socket, level, option, Some(&value.to_ne_bytes())) } != 0 {
            let error = io::Error::from_raw_os_error(unsafe { WSAGetLastError() }.0);
            return Err(format!("Cannot turn on TCP keepalive: {error}").into());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    /// Keepalive options are accepted on a real connection.
    #[test]
    fn keepAliveIsAccepted() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        keepAlive(&client).unwrap();
        keepAlive(&server).unwrap();
    }
}
