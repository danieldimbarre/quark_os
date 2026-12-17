//! Frames on their way from the radio to the console: a ring of fixed slots over memory the caller
//! provides.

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

    use std::vec;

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
    fn without_memory_it_takes_nothing() {
        let mut ring = FrameRing::new(&mut []);
        assert!(!ring.push(captured(1, 1), &[1]));
        assert_eq!(ring.pop(&mut [0; SNAP]), None);
    }
}
