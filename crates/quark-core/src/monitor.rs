//! What the packet monitor listens to and what it counts.

use core::fmt::{self, Display, Formatter};

use crate::frame::{Header, Kind};

/// Channels of the 2.4 GHz band.
pub const FIRST_CHANNEL: u8 = 1;
/// Last channel of the band.
pub const LAST_CHANNEL: u8 = 13;

/// Where the monitor listens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// All channels, one after the other.
    Hop,
    /// One channel.
    Fixed(u8),
}

impl Channel {
    /// Reads `hop` or a channel number.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        if word == "hop" {
            return Some(Self::Hop);
        }
        word.parse()
            .ok()
            .filter(|channel| (FIRST_CHANNEL..=LAST_CHANNEL).contains(channel))
            .map(Self::Fixed)
    }

    /// The channel to start on.
    #[must_use]
    pub const fn first(self) -> u8 {
        match self {
            Self::Hop => FIRST_CHANNEL,
            Self::Fixed(channel) => channel,
        }
    }
}

/// The channel a hopping monitor moves to after `channel`.
#[must_use]
pub const fn next_channel(channel: u8) -> u8 {
    if channel >= LAST_CHANNEL {
        FIRST_CHANNEL
    } else {
        channel + 1
    }
}

/// Frames seen, by kind.
#[derive(Debug, Default, Clone, Copy)]
pub struct Counters {
    kinds: [u32; Kind::ALL.len()],
    unreadable: u32,
}

impl Counters {
    /// Counts a frame. `None` is one whose header could not be read.
    pub fn add(&mut self, header: Option<&Header>) {
        let count = match header {
            Some(header) => Kind::ALL
                .iter()
                .zip(&mut self.kinds)
                .find_map(|(&kind, count)| (kind == header.kind).then_some(count)),
            None => Some(&mut self.unreadable),
        };
        if let Some(count) = count {
            *count = count.saturating_add(1);
        }
    }

    /// Frames of one kind.
    #[must_use]
    pub fn of(&self, kind: Kind) -> u32 {
        Kind::ALL
            .iter()
            .zip(&self.kinds)
            .find_map(|(&each, &count)| (each == kind).then_some(count))
            .unwrap_or(0)
    }

    /// Every frame counted.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.kinds
            .iter()
            .fold(self.unreadable, |sum, &count| sum.saturating_add(count))
    }
}

/// The total, then one line for each kind that was seen.
impl Display for Counters {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "frames: {}", self.total())?;
        let counted = Kind::ALL.iter().zip(&self.kinds);
        for (kind, count) in counted.filter(|&(_, &count)| count > 0) {
            write!(f, "\n  {}: {count}", kind.name())?;
        }
        if self.unreadable > 0 {
            write!(f, "\n  unreadable: {}", self.unreadable)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::*;
    use crate::wifi::MacAddress;

    #[test]
    fn reads_channels() {
        assert_eq!(Channel::parse("hop"), Some(Channel::Hop));
        assert_eq!(Channel::parse("13"), Some(Channel::Fixed(13)));
        for word in ["0", "14", "-1", "all", ""] {
            assert_eq!(Channel::parse(word), None);
        }
    }

    #[test]
    fn hops_around_the_band() {
        assert_eq!(next_channel(1), 2);
        assert_eq!(next_channel(13), 1);
        assert_eq!(Channel::Hop.first(), 1);
    }

    #[test]
    fn counts_by_kind() {
        let header = |kind| Header {
            kind,
            receiver: MacAddress([0; 6]),
            transmitter: None,
            reason: None,
        };
        let mut counters = Counters::default();
        counters.add(Some(&header(Kind::Data)));
        counters.add(Some(&header(Kind::Beacon)));
        counters.add(Some(&header(Kind::Data)));
        counters.add(None);
        assert_eq!((counters.of(Kind::Data), counters.total()), (2, 4));
        assert_eq!(
            counters.to_string(),
            "frames: 4\n  beacon: 1\n  data: 2\n  unreadable: 1"
        );
    }
}
