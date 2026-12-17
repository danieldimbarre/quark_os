//! Notices when frames that throw devices out arrive faster than a working network sends them.

use core::time::Duration;

/// Seconds the detector looks back.
pub const WINDOW_SECONDS: u64 = 10;
/// One count per second of the window.
const BUCKETS: usize = 10;

/// Counts deauthentication and disassociation frames over the last [`WINDOW_SECONDS`].
#[derive(Debug, Default, Clone, Copy)]
pub struct Detector {
    threshold: u16,
    buckets: [u16; BUCKETS],
    /// Second of the newest frame.
    newest: u64,
    /// No new alarm before this second: one for each window is enough.
    quiet_until: u64,
}

impl Detector {
    /// Raises an alarm when `threshold` frames arrive within the window.
    #[must_use]
    pub fn new(threshold: u16) -> Self {
        Self {
            threshold,
            ..Self::default()
        }
    }

    /// Records one frame seen at `now`, which never goes back. Returns the frames of the window
    /// when they call for an alarm.
    pub fn observe(&mut self, now: Duration) -> Option<u32> {
        let second = now.as_secs();
        // Forget the seconds that passed since the newest frame.
        let passed = second.saturating_sub(self.newest).min(WINDOW_SECONDS);
        for step in 1..=passed {
            if let Some(bucket) = self.bucket(self.newest + step) {
                *bucket = 0;
            }
        }
        self.newest = self.newest.max(second);
        if let Some(bucket) = self.bucket(second) {
            *bucket = bucket.saturating_add(1);
        }

        let count: u32 = self.buckets.iter().copied().map(u32::from).sum();
        if count < u32::from(self.threshold) || second < self.quiet_until {
            return None;
        }
        self.quiet_until = second + WINDOW_SECONDS;
        Some(count)
    }

    fn bucket(&mut self, second: u64) -> Option<&mut u16> {
        let index = usize::try_from(second % WINDOW_SECONDS).ok()?;
        self.buckets.get_mut(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(detector: &mut Detector, milliseconds: u64) -> Option<u32> {
        detector.observe(Duration::from_millis(milliseconds))
    }

    #[test]
    fn alarms_when_the_rate_is_reached() {
        let mut detector = Detector::new(3);
        assert_eq!(at(&mut detector, 100), None);
        assert_eq!(at(&mut detector, 200), None);
        assert_eq!(at(&mut detector, 9_900), Some(3));
    }

    #[test]
    fn forgets_old_frames() {
        let mut detector = Detector::new(3);
        assert_eq!(at(&mut detector, 0), None);
        assert_eq!(at(&mut detector, 5_000), None);
        // The first one left the window.
        assert_eq!(at(&mut detector, 10_000), None);
        assert_eq!(at(&mut detector, 60_000), None);
        assert_eq!(at(&mut detector, 61_000), None);
        assert_eq!(at(&mut detector, 69_999), Some(3));
    }

    #[test]
    fn alarms_once_for_each_window() {
        let mut detector = Detector::new(2);
        assert_eq!(at(&mut detector, 1_000), None);
        assert_eq!(at(&mut detector, 1_000), Some(2));
        assert_eq!(at(&mut detector, 2_000), None);
        assert_eq!(at(&mut detector, 10_000), None);
        assert_eq!(at(&mut detector, 11_000), Some(3));
    }
}
