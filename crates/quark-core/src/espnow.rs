//! The one byte in front of every message of the ESP-NOW link, saying what the rest of it is.

/// What a message carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Plain text for a person to read.
    Text,
    /// A console command for the peer to run.
    Command,
    /// The answer to one.
    Reply,
}

impl Kind {
    const fn tag(self) -> u8 {
        match self {
            Self::Text => 0,
            Self::Command => 1,
            Self::Reply => 2,
        }
    }

    /// Reads a tag byte. `None` when it names no kind, for example a message from before this
    /// tag existed.
    #[must_use]
    pub const fn parse(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Text),
            1 => Some(Self::Command),
            2 => Some(Self::Reply),
            _ => None,
        }
    }
}

/// Splits a received message into its kind and payload.
///
/// `None` when the message is empty or its tag is not recognised.
#[must_use]
pub fn read(message: &[u8]) -> Option<(Kind, &[u8])> {
    let (&tag, payload) = message.split_first()?;
    Some((Kind::parse(tag)?, payload))
}

/// Writes the tag in front of a message, if both fit in `N` bytes.
#[must_use]
pub fn write<const N: usize>(kind: Kind, payload: &[u8]) -> Option<heapless::Vec<u8, N>> {
    let mut out = heapless::Vec::new();
    out.push(kind.tag()).ok()?;
    out.extend_from_slice(payload).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_carries_its_kind_both_ways() {
        let message = write::<16>(Kind::Command, b"info").unwrap();
        assert_eq!(message, [1, b'i', b'n', b'f', b'o'].as_slice());
        assert_eq!(read(&message), Some((Kind::Command, b"info".as_slice())));
    }

    #[test]
    fn refuses_what_does_not_fit() {
        assert_eq!(
            write::<3>(Kind::Text, b"ab").as_deref(),
            Some([0, b'a', b'b'].as_slice())
        );
        assert_eq!(write::<2>(Kind::Text, b"ab"), None);
    }

    #[test]
    fn refuses_an_empty_or_unknown_message() {
        assert_eq!(read(&[]), None);
        assert_eq!(read(&[9, 1, 2]), None);
    }
}
