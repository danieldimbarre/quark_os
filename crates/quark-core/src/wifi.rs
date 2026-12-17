//! Wi-Fi domain types, free of any radio driver.

use core::fmt::{self, Display, Formatter};

use crate::text::Escaped;

/// Network name: up to 32 arbitrary bytes, not necessarily UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ssid {
    bytes: [u8; Self::MAX_LEN],
    len: u8,
}

impl Ssid {
    /// Maximum length set by IEEE 802.11.
    pub const MAX_LEN: usize = 32;

    /// Returns `None` when `bytes` is longer than [`Self::MAX_LEN`].
    pub fn new(bytes: &[u8]) -> Option<Self> {
        let len = u8::try_from(bytes.len()).ok()?;
        let mut buffer = [0; Self::MAX_LEN];
        buffer.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some(Self { bytes: buffer, len })
    }

    /// The name as received over the air.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.get(..usize::from(self.len)).unwrap_or_default()
    }

    /// Whether the access point does not announce its name.
    pub fn is_hidden(&self) -> bool {
        self.as_bytes().iter().all(|&byte| byte == 0)
    }
}

impl Display for Ssid {
    /// Escapes control characters, so a hostile name cannot inject terminal sequences.
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.is_hidden() {
            return f.write_str("<hidden>");
        }
        Escaped(self.as_bytes()).fmt(f)
    }
}

/// Address of a network interface. An access point calls its own the BSSID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddress(pub [u8; 6]);

impl MacAddress {
    /// Reads `AA:BB:CC:DD:EE:FF`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let mut bytes = [0; 6];
        for byte in &mut bytes {
            let part = parts.next().filter(|part| part.len() == 2)?;
            // `from_str_radix` alone would take a sign.
            if !part.bytes().all(|digit| digit.is_ascii_hexdigit()) {
                return None;
            }
            *byte = u8::from_str_radix(part, 16).ok()?;
        }
        parts.next().is_none().then_some(Self(bytes))
    }

    /// Whether this is the address of one device, not of a group or of nobody.
    #[must_use]
    pub fn is_device(self) -> bool {
        let [first, ..] = self.0;
        first & 1 == 0 && self.0 != [0; 6]
    }
}

impl Display for MacAddress {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{g:02X}")
    }
}

/// Security announced by an access point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// No encryption.
    Open,
    /// WEP, broken since 2001.
    Wep,
    /// WPA, including WPA/WPA2 mixed mode.
    Wpa,
    /// WPA2 with a shared password.
    Wpa2,
    /// WPA3, including WPA2/WPA3 mixed mode.
    Wpa3,
    /// Any 802.1X (enterprise) network.
    Enterprise,
    /// Any other scheme.
    Other,
}

impl Display for Security {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Open => "open",
            Self::Wep => "wep",
            Self::Wpa => "wpa",
            Self::Wpa2 => "wpa2",
            Self::Wpa3 => "wpa3",
            Self::Enterprise => "enterprise",
            Self::Other => "other",
        })
    }
}

/// Access point seen during a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessPoint {
    /// Network name.
    pub ssid: Ssid,
    /// MAC address.
    pub bssid: MacAddress,
    /// Primary channel.
    pub channel: u8,
    /// Signal strength.
    pub rssi_dbm: i8,
    /// Announced security.
    pub security: Security,
}

impl Display for AccessPoint {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ch {:>3} {:>4} dBm {:<10} {}",
            self.bssid, self.channel, self.rssi_dbm, self.security, self.ssid
        )
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::*;

    fn ssid(bytes: &[u8]) -> Ssid {
        Ssid::new(bytes).unwrap()
    }

    #[test]
    fn ssid_accepts_up_to_32_bytes() {
        assert_eq!(ssid(&[b'a'; 32]).as_bytes(), [b'a'; 32]);
        assert_eq!(Ssid::new(&[b'a'; 33]), None);
        assert_eq!(Ssid::new(&[b'a'; 300]), None);
    }

    #[test]
    fn ssid_shows_hidden_networks() {
        assert_eq!(ssid(b"").to_string(), "<hidden>");
        assert_eq!(ssid(&[0; 8]).to_string(), "<hidden>");
    }

    #[test]
    fn ssid_escapes_untrusted_bytes() {
        assert_eq!(ssid("café".as_bytes()).to_string(), "café");
        assert_eq!(ssid(b"a\x1b[2Jb").to_string(), "a\\u{1b}[2Jb");
        assert_eq!(ssid(b"a\xffb").to_string(), "a\u{fffd}b");
    }

    #[test]
    fn reads_addresses() {
        let address = MacAddress([0xde, 0xad, 0xbe, 0xef, 0x00, 0x01]);
        assert_eq!(MacAddress::parse("DE:AD:BE:EF:00:01"), Some(address));
        assert_eq!(MacAddress::parse("de:ad:be:ef:00:01"), Some(address));
        for text in [
            "",
            "DE:AD:BE:EF:00",
            "DE:AD:BE:EF:00:01:02",
            "DE:AD:BE:EF:0:001",
            "DE:AD:BE:EF:00:+1",
            "DE-AD-BE-EF-00-01",
        ] {
            assert_eq!(MacAddress::parse(text), None, "{text}");
        }
        assert!(address.is_device());
        assert!(!MacAddress([0xff; 6]).is_device());
        assert!(!MacAddress([0; 6]).is_device());
    }

    #[test]
    fn access_point_is_one_aligned_line() {
        let access_point = AccessPoint {
            ssid: ssid(b"lab"),
            bssid: MacAddress([0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x01]),
            channel: 6,
            rssi_dbm: -42,
            security: Security::Wpa2,
        };
        assert_eq!(
            access_point.to_string(),
            "DE:AD:BE:EF:00:01 ch   6  -42 dBm wpa2       lab"
        );
    }
}
