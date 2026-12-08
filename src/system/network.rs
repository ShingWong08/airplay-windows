//! This PC's network addresses, shown so they can be compared with the iPad's.

use std::net::{IpAddr, ToSocketAddrs};

/// Every IPv4 address of this PC. All of them, because with a VPN the route to the
/// internet is not the network the iPad is on.
///
/// Parameters:
///     Mandatory:
///         - hostName (&str): This PC's name, which Windows resolves to its own addresses
///           without asking the network.
/// Returns:
///     Vec<String>: e.g. ["10.0.0.101"]; no loopback or self-assigned 169.254 addresses,
///     and empty without a network.
pub fn addresses(hostName: &str) -> Vec<String> {
    // Fails only when no adapter has an address, which the empty list says.
    let Ok(addresses) = (hostName, 0).to_socket_addrs() else {
        return Vec::new();
    };

    addresses
        .filter_map(|each| match each.ip() {
            IpAddr::V4(address) if !address.is_loopback() && !address.is_link_local() => {
                Some(address.to_string())
            }
            _ => None,
        })
        .collect()
}
