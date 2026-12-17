//! External RAM handed out in pieces.
//!
//! It stays out of the heap: atomics do not work in it on Xtensa, so only plain data belongs there.

use esp_hal::psram::Psram;

/// Owner of the external RAM. A piece that was taken is never given back.
pub struct PsramArena {
    free: &'static mut [u8],
    size: usize,
}

impl PsramArena {
    #[expect(
        unsafe_code,
        reason = "the mapped range is only known as a pointer and a length"
    )]
    pub(crate) fn new(psram: Psram) -> Self {
        let (start, length) = psram.raw_parts();
        let free: &'static mut [u8] = if length == 0 {
            &mut []
        } else {
            // SAFETY: the driver mapped `length` writable bytes at `start` until reset, and
            // consuming `psram` leaves this as the only way to reach them.
            unsafe { core::slice::from_raw_parts_mut(start, length) }
        };
        Self { free, size: length }
    }

    /// Size of the external RAM, zero when it did not start.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.size
    }

    /// Takes `length` bytes, or `None` when that many are not left.
    pub fn take(&mut self, length: usize) -> Option<&'static mut [u8]> {
        if length > self.free.len() {
            return None;
        }
        let (taken, free) = core::mem::take(&mut self.free).split_at_mut(length);
        self.free = free;
        Some(taken)
    }
}
