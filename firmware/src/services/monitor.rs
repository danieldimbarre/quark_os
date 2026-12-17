//! `wifi monitor start`, `wifi monitor stop` and `wifi monitor status`.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant};
use log::{info, warn};
use quark_bsp::Serial;
use quark_core::{
    capture::SNAP,
    frame::Header,
    monitor::{Channel, Counters, next_channel},
    radio::Mode,
};

use super::{Failure, Services};

/// The monitor stops by itself after this long.
const TIME_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Time on each channel while hopping.
const HOP_INTERVAL: Duration = Duration::from_millis(300);
/// Frames read between two looks at the serial port.
const FRAMES_PER_TICK: usize = 32;

/// The packet monitor and what it saw last.
#[derive(Default)]
pub struct Monitor {
    run: Option<Run>,
    counters: Counters,
}

struct Run {
    channel: Channel,
    /// Where the radio is now.
    current: u8,
    hop_at: Instant,
    stops_at: Instant,
}

impl Services {
    pub(super) fn start_monitor(&mut self, channel: Channel) -> Result<(), Failure> {
        self.wifi()?;
        self.radio.claim(Mode::Monitor)?;
        let current = channel.first();
        if let Err(error) = self.wifi()?.start_monitor(current) {
            self.monitor.run = None;
            self.radio.release(Mode::Monitor);
            return Err(error.into());
        }
        let now = Instant::now();
        self.monitor = Monitor {
            run: Some(Run {
                channel,
                current,
                hop_at: now + HOP_INTERVAL,
                stops_at: now + TIME_LIMIT,
            }),
            counters: Counters::default(),
        };
        Ok(())
    }

    pub(super) fn stop_monitor(&mut self) -> Result<(), Failure> {
        if self.monitor.run.take().is_some() {
            self.radio.release(Mode::Monitor);
            self.wifi()?.stop_monitor()?;
            // What was queued is counted before the report.
            self.read_frames(usize::MAX);
        }
        Ok(())
    }

    pub(super) fn describe_monitor(&self, serial: &mut Serial) {
        match &self.monitor.run {
            Some(run) => {
                let left = run.stops_at.saturating_duration_since(Instant::now());
                _ = match run.channel {
                    Channel::Hop => write!(serial, "state: hopping"),
                    Channel::Fixed(channel) => write!(serial, "state: on channel {channel}"),
                };
                _ = writeln!(serial, ", stops in {} min", left.as_secs().div_ceil(60));
            }
            None => _ = writeln!(serial, "state: off"),
        }
        _ = writeln!(serial, "{}", self.monitor.counters);
        if let Some(wifi) = &self.wifi {
            _ = writeln!(serial, "dropped: {}", wifi.dropped_frames());
        }
    }

    pub(super) fn tick_monitor(&mut self) {
        let Some(run) = &mut self.monitor.run else {
            return;
        };
        let now = Instant::now();
        if now >= run.stops_at {
            info!("monitor: time limit reached");
            if let Err(failure) = self.stop_monitor() {
                warn!("monitor: {failure}");
            }
            return;
        }
        if run.channel == Channel::Hop && now >= run.hop_at {
            run.hop_at = now + HOP_INTERVAL;
            run.current = next_channel(run.current);
            if let Some(wifi) = self.wifi.as_mut()
                && let Err(error) = wifi.set_monitor_channel(run.current)
            {
                warn!("monitor: channel {}: {error}", run.current);
            }
        }
        self.read_frames(FRAMES_PER_TICK);
    }

    fn read_frames(&mut self, limit: usize) {
        let Some(wifi) = self.wifi.as_mut() else {
            return;
        };
        let mut frame = [0; SNAP];
        for _ in 0..limit {
            let Some(captured) = wifi.next_frame(&mut frame) else {
                break;
            };
            let header = frame.get(..captured.kept()).and_then(Header::parse);
            self.monitor.counters.add(header.as_ref());
        }
    }
}
