//! Ports and port lists, shared by the TCP client, listener and port scan commands. Hosts are
//! IPv4 literals: `core::net::Ipv4Addr` already parses them, so there is no type for that here.

use heapless::Vec;

/// Most ports one `tcp scan` command looks at. Bounds how long a scan takes.
pub const MAX_SCAN_PORTS: usize = 64;

/// Why a port or a port list was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PortsError {
    /// A port, or a range bound, is missing, not 1 to 65535, or a range runs backwards. An empty
    /// list falls under this too: splitting it still names one, empty, port.
    #[error("the ports are 1 to 65535, comma-separated, a range written low-high")]
    Invalid,
    /// The list names more ports than [`MAX_SCAN_PORTS`].
    #[error("at most {MAX_SCAN_PORTS} ports at a time")]
    TooMany,
}

/// Reads one port. Zero is never a port to connect to or listen on.
#[must_use]
pub fn parse_port(text: &str) -> Option<u16> {
    text.parse().ok().filter(|&port| port != 0)
}

/// Reads a comma-separated list of ports and `low-high` ranges, in the order given, without
/// removing repeats.
///
/// # Errors
///
/// Fails when a port or a range is invalid, the list is empty, or expanding it names more than
/// [`MAX_SCAN_PORTS`] ports.
pub fn parse_ports(text: &str) -> Result<Vec<u16, MAX_SCAN_PORTS>, PortsError> {
    let mut ports = Vec::new();
    for part in text.split(',') {
        let (low, high) = match part.split_once('-') {
            Some((low, high)) => (
                parse_port(low).ok_or(PortsError::Invalid)?,
                parse_port(high).ok_or(PortsError::Invalid)?,
            ),
            None => {
                let port = parse_port(part).ok_or(PortsError::Invalid)?;
                (port, port)
            }
        };
        if low > high {
            return Err(PortsError::Invalid);
        }
        for port in low..=high {
            ports.push(port).map_err(|_| PortsError::TooMany)?;
        }
    }
    Ok(ports)
}

/// Why a TCP action did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TcpFailure {
    /// A connection, or a scan, is already using the one socket there is.
    #[error("tcp is already in use, send `tcp close` first")]
    Busy,
    /// Nothing is open to send on, or to close.
    #[error("there is no open connection, `tcp connect` or `tcp listen` first")]
    Closed,
    /// No route to that address: there may be no network joined at all.
    #[error("no route to that address")]
    NoRoute,
    /// The peer rejected the connection, or reset one that was open.
    #[error("the connection was refused or reset")]
    Refused,
    /// Nothing answered, or no client arrived, within the time allowed.
    #[error("timed out")]
    Timeout,
    /// The port cannot be listened on.
    #[error("invalid port")]
    InvalidPort,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_port() {
        assert_eq!(parse_port("80"), Some(80));
        assert_eq!(parse_port("65535"), Some(65535));
        for text in ["0", "65536", "", "-1", "80 ", "0x50"] {
            assert_eq!(parse_port(text), None, "{text}");
        }
    }

    #[test]
    fn reads_a_list_of_ports_and_ranges() {
        assert_eq!(parse_ports("80").as_deref(), Ok([80].as_slice()));
        assert_eq!(
            parse_ports("80,443,8080").as_deref(),
            Ok([80, 443, 8080].as_slice())
        );
        assert_eq!(
            parse_ports("20-23").as_deref(),
            Ok([20, 21, 22, 23].as_slice())
        );
        assert_eq!(
            parse_ports("22,100-102").as_deref(),
            Ok([22, 100, 101, 102].as_slice())
        );
        // One port twice is kept: the caller decides what to do with the answer.
        assert_eq!(parse_ports("80,80").as_deref(), Ok([80, 80].as_slice()));
    }

    #[test]
    fn refuses_a_bad_list() {
        assert_eq!(parse_ports(""), Err(PortsError::Invalid));
        assert_eq!(parse_ports("0"), Err(PortsError::Invalid));
        assert_eq!(parse_ports("100-99"), Err(PortsError::Invalid));
        assert_eq!(parse_ports("80,"), Err(PortsError::Invalid));
        assert_eq!(parse_ports("1-70000"), Err(PortsError::Invalid));
        assert_eq!(parse_ports("1-65"), Err(PortsError::TooMany));
    }
}
