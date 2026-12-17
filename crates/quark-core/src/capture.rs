//! Frames on their way from the radio to a capture file: a ring of fixed slots over memory the
//! caller provides, the console line that carries one frame, and the PCAP format.

use core::fmt::{self, Display, Formatter};

/// Bytes kept of each frame.
pub const SNAP: usize = 256;
/// Bytes of a slot before the frame.
const META: usize = 16;
/// Bytes one frame takes in the ring.
pub const SLOT: usize = META + SNAP;

/// What is known about a captured frame, besides its bytes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Captured {
    /// Time of reception, in microseconds since start-up.
    pub micros: u64,
    /// Channel the radio was on.
    pub channel: u8,
    /// Signal strength.
    pub rssi_dbm: i8,
    /// Length of the frame on the air, which may be more than what was kept.
    pub length: u16,
}

impl Captured {
    /// Bytes of the frame that are kept.
    #[must_use]
    pub fn kept(&self) -> usize {
        usize::from(self.length).min(SNAP)
    }

    fn write(self, slot: &mut [u8]) -> Option<()> {
        slot.get_mut(..8)?
            .copy_from_slice(&self.micros.to_le_bytes());
        slot.get_mut(8..10)?
            .copy_from_slice(&self.length.to_le_bytes());
        *slot.get_mut(10)? = self.channel;
        *slot.get_mut(11)? = self.rssi_dbm.to_le_bytes()[0];
        Some(())
    }

    fn read(slot: &[u8]) -> Option<Self> {
        Some(Self {
            micros: u64::from_le_bytes(slot.get(..8)?.try_into().ok()?),
            length: u16::from_le_bytes(slot.get(8..10)?.try_into().ok()?),
            channel: *slot.get(10)?,
            rssi_dbm: i8::from_le_bytes([*slot.get(11)?]),
        })
    }
}

/// Start of a console line that carries a frame.
const LINE_PREFIX: &str = "pcap ";
/// Longest such line, in bytes: the prefix, four numbers and two characters per byte kept.
pub const MAX_LINE: usize = 48 + 2 * SNAP;

/// A frame as one console line: `pcap <microseconds> <channel> <dBm> <length> <hex>`.
#[derive(Debug, Clone, Copy)]
pub struct Line<'a> {
    /// What is known about the frame.
    pub captured: Captured,
    /// The bytes kept of it.
    pub frame: &'a [u8],
}

impl Display for Line<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Captured {
            micros,
            channel,
            rssi_dbm,
            length,
        } = self.captured;
        write!(f, "{LINE_PREFIX}{micros} {channel} {rssi_dbm} {length} ")?;
        self.frame
            .iter()
            .try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// Reads a console line written by [`Line`] into `frame`. `None` when it is not one, or is damaged.
#[must_use]
pub fn parse_line(line: &str, frame: &mut [u8; SNAP]) -> Option<Captured> {
    let mut words = line.strip_prefix(LINE_PREFIX)?.split(' ');
    let captured = Captured {
        micros: words.next()?.parse().ok()?,
        channel: words.next()?.parse().ok()?,
        rssi_dbm: words.next()?.parse().ok()?,
        length: words.next()?.parse().ok()?,
    };
    let hex = words.next()?.as_bytes();
    if words.next().is_some() || hex.len() != 2 * captured.kept() {
        return None;
    }
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let (pairs, _) = hex.as_chunks::<2>();
    for (byte, &[high, low]) in frame.iter_mut().zip(pairs) {
        *byte = u8::try_from(digit(high)? * 16 + digit(low)?).ok()?;
    }
    Some(captured)
}

/// Link type of 802.11 frames preceded by a radiotap header.
const LINKTYPE_RADIOTAP: u32 = 127;
/// Bytes of the radiotap header: version, length, the fields present, channel and signal.
const RADIOTAP: usize = 13;
/// Radiotap fields that follow: channel (bit 3) and signal in dBm (bit 5).
const PRESENT: u32 = 1 << 3 | 1 << 5;
/// Bytes of a record of a PCAP file, at most.
pub const RECORD: usize = 16 + RADIOTAP + SNAP;

/// Start of a PCAP file that holds [`record`]s.
#[must_use]
pub fn file_header() -> [u8; 24] {
    let mut header = [0; 24];
    let magic = 0xa1b2_c3d4_u32.to_le_bytes();
    let version = [2, 0, 4, 0];
    let snap = u32::from_le_bytes([0, 0, 1, 0]).to_le_bytes();
    let link = LINKTYPE_RADIOTAP.to_le_bytes();
    let parts = magic.iter().chain(&version).chain(&[0; 8]);
    for (byte, &value) in header.iter_mut().zip(parts.chain(&snap).chain(&link)) {
        *byte = value;
    }
    header
}

/// Frequency of a channel, and the radiotap flag of its band.
fn frequency(channel: u8) -> (u16, u16) {
    const BAND_2_GHZ: u16 = 0x0080;
    const BAND_5_GHZ: u16 = 0x0100;
    match channel {
        1..=13 => (2407 + 5 * u16::from(channel), BAND_2_GHZ),
        14 => (2484, BAND_2_GHZ),
        _ => (5000 + 5 * u16::from(channel), BAND_5_GHZ),
    }
}

/// Writes the PCAP record of a frame and returns it.
pub fn record<'a>(captured: Captured, frame: &[u8], out: &'a mut [u8; RECORD]) -> &'a [u8] {
    let frame = frame.get(..captured.kept()).unwrap_or(frame);
    let seconds = u32::try_from(captured.micros / 1_000_000).unwrap_or(u32::MAX);
    let micros = u32::try_from(captured.micros % 1_000_000).unwrap_or(0);
    let kept = u32::try_from(RADIOTAP + frame.len()).unwrap_or(u32::MAX);
    let original = u32::from(captured.length).saturating_add(13);
    let (frequency, band) = frequency(captured.channel);
    let rssi = captured.rssi_dbm.to_le_bytes();

    let parts: [&[u8]; 11] = [
        &seconds.to_le_bytes(),
        &micros.to_le_bytes(),
        &kept.to_le_bytes(),
        &original.to_le_bytes(),
        // Radiotap: version and padding, then its length.
        &[0, 0],
        &13_u16.to_le_bytes(),
        &PRESENT.to_le_bytes(),
        &frequency.to_le_bytes(),
        &band.to_le_bytes(),
        &rssi,
        frame,
    ];
    let mut length = 0;
    for (byte, &value) in out.iter_mut().zip(parts.into_iter().flatten()) {
        *byte = value;
        length += 1;
    }
    out.get(..length).unwrap_or_default()
}

/// A queue of frames. When it is full, new frames are refused.
#[derive(Debug)]
pub struct FrameRing<'a> {
    memory: &'a mut [u8],
    first: usize,
    count: usize,
}

impl<'a> FrameRing<'a> {
    /// Uses as many whole slots as `memory` holds.
    pub fn new(memory: &'a mut [u8]) -> Self {
        Self {
            memory,
            first: 0,
            count: 0,
        }
    }

    /// Frames the ring can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.memory.len() / SLOT
    }

    /// Forgets every queued frame.
    pub fn clear(&mut self) {
        self.first = 0;
        self.count = 0;
    }

    /// Keeps the start of `frame`. Returns false when there is no room.
    pub fn push(&mut self, captured: Captured, frame: &[u8]) -> bool {
        if self.count >= self.capacity() {
            return false;
        }
        let index = (self.first + self.count) % self.capacity();
        let Some(slot) = self.memory.get_mut(index * SLOT..(index + 1) * SLOT) else {
            return false;
        };
        let (meta, data) = slot.split_at_mut(META);
        if captured.write(meta).is_none() {
            return false;
        }
        for (kept, &byte) in data.iter_mut().zip(frame) {
            *kept = byte;
        }
        self.count += 1;
        true
    }

    /// Takes the oldest frame, copying its bytes to the start of `frame`.
    pub fn pop(&mut self, frame: &mut [u8; SNAP]) -> Option<Captured> {
        if self.count == 0 {
            return None;
        }
        let slot = self
            .memory
            .get(self.first * SLOT..(self.first + 1) * SLOT)?;
        let (meta, data) = slot.split_at_checked(META)?;
        let captured = Captured::read(meta)?;
        frame.copy_from_slice(data);
        self.first = (self.first + 1) % self.capacity();
        self.count -= 1;
        Some(captured)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::{string::ToString, vec};

    use super::*;

    fn captured(micros: u64, length: u16) -> Captured {
        Captured {
            micros,
            channel: 6,
            rssi_dbm: -42,
            length,
        }
    }

    #[test]
    fn keeps_frames_in_order_and_wraps() {
        let mut memory = vec![0; 2 * SLOT + 1];
        let mut ring = FrameRing::new(&mut memory);
        assert_eq!(ring.capacity(), 2);
        let mut frame = [0; SNAP];
        assert_eq!(ring.pop(&mut frame), None);

        for round in 0..5 {
            assert!(ring.push(captured(round, 3), &[1, 2, 3]));
            assert!(ring.push(captured(round + 100, 1), &[9]));
            assert!(!ring.push(captured(0, 1), &[0]));
            assert_eq!(ring.pop(&mut frame), Some(captured(round, 3)));
            assert_eq!(frame[..3], [1, 2, 3]);
            assert_eq!(ring.pop(&mut frame), Some(captured(round + 100, 1)));
            assert_eq!(frame[0], 9);
        }
    }

    #[test]
    fn cuts_a_long_frame_and_remembers_its_length() {
        let mut memory = vec![0; SLOT];
        let mut ring = FrameRing::new(&mut memory);
        assert!(ring.push(captured(1, 1500), &[7; 1500]));
        let mut frame = [0; SNAP];
        let kept = ring.pop(&mut frame).unwrap();
        assert_eq!((kept.length, kept.kept()), (1500, SNAP));
        assert_eq!(frame, [7; SNAP]);
    }

    #[test]
    fn a_line_carries_a_frame_both_ways() {
        let text = Line {
            captured: captured(1_234_567, 3),
            frame: &[0x80, 0x00, 0xff],
        }
        .to_string();
        assert_eq!(text, "pcap 1234567 6 -42 3 8000ff");
        let mut frame = [0; SNAP];
        assert_eq!(parse_line(&text, &mut frame), Some(captured(1_234_567, 3)));
        assert_eq!(frame[..3], [0x80, 0x00, 0xff]);

        let longest = Line {
            captured: Captured {
                micros: u64::MAX,
                channel: 165,
                rssi_dbm: -128,
                length: u16::MAX,
            },
            frame: &[0xaa; SNAP],
        }
        .to_string();
        assert!(longest.len() <= MAX_LINE);
        assert_eq!(
            parse_line(&longest, &mut frame).map(|read| read.kept()),
            Some(SNAP)
        );
    }

    #[test]
    fn refuses_damaged_lines() {
        for line in [
            "",
            "ok",
            "pcap 1 6 -42 3 8000",
            "pcap 1 6 -42 3 8000fg",
            "pcap 1 6 -42 3 8000ff 1",
            "pcap 1 6 -42 3 8000ffINFO - radio",
            "pcap 1 6 3 8000ff",
        ] {
            assert_eq!(parse_line(line, &mut [0; SNAP]), None, "{line}");
        }
    }

    #[test]
    fn writes_pcap_with_the_channel_and_signal() {
        let header = file_header();
        assert_eq!(header[..8], [0xd4, 0xc3, 0xb2, 0xa1, 2, 0, 4, 0]);
        assert_eq!(header[16..], [0, 0, 1, 0, 127, 0, 0, 0]);

        let mut out = [0; RECORD];
        let written = record(captured(2_000_005, 3), &[1, 2, 3, 0, 0], &mut out);
        assert_eq!(
            written,
            [
                2, 0, 0, 0, 5, 0, 0, 0, 16, 0, 0, 0, 16, 0, 0, 0, // record
                0, 0, 13, 0, 0x28, 0, 0, 0, 0x85, 0x09, 0x80, 0, 0xd6, // radiotap
                1, 2, 3,
            ]
        );
    }

    #[test]
    fn without_memory_it_takes_nothing() {
        let mut ring = FrameRing::new(&mut []);
        assert!(!ring.push(captured(1, 1), &[1]));
        assert_eq!(ring.pop(&mut [0; SNAP]), None);
    }
}
