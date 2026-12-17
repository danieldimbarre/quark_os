//! `wifi monitor start`, `wifi monitor stop` and `wifi monitor status`.

use core::{fmt::Write as _, time::Duration as Uptime};

use embassy_time::{Duration, Instant};
use log::{info, warn};
use quark_bsp::Serial;
use quark_core::{
    capture::{self, Captured, Line, SNAP},
    deauth::{Detector, WINDOW_SECONDS},
    frame::{Header, Kind},
    monitor::{Channel, Counters, next_channel},
    radio::Mode,
    settings::NumberKey,
};

use super::{Failure, Services, Writer};

/// The monitor stops by itself after this long.
const TIME_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Time on each channel while hopping.
const HOP_INTERVAL: Duration = Duration::from_millis(300);
/// Frames counted between two looks at the serial port.
const FRAMES_PER_TICK: usize = 32;
/// Frames written out between two looks at it. Fewer: each one is a long line.
const PCAP_FRAMES_PER_TICK: usize = 8;

/// The packet monitor and what it saw last.
#[derive(Default)]
pub struct Monitor {
    run: Option<Run>,
    counters: Counters,
    detector: Detector,
    alarms: u32,
}

struct Run {
    channel: Channel,
    pcap: bool,
    /// Where the radio is now.
    current: u8,
    hop_at: Instant,
    stops_at: Instant,
}

/// Writes a frame as one line in one piece, so that no log record can split it.
fn write_frame(serial: &mut Serial, captured: Captured, frame: &[u8]) {
    let mut line = heapless::String::<{ capture::MAX_LINE + 1 }>::new();
    // The buffer holds the longest line there is.
    if writeln!(line, "{}", Line { captured, frame }).is_ok() {
        serial.write_bytes(line.as_bytes());
    }
}

impl Monitor {
    fn count(&mut self, header: Option<&Header>, captured: Captured) {
        self.counters.add(header);
        let Some(header) = header else {
            return;
        };
        if !matches!(header.kind, Kind::Deauthentication | Kind::Disassociation) {
            return;
        }
        if let Some(count) = self.detector.observe(Uptime::from_micros(captured.micros)) {
            self.alarms = self.alarms.saturating_add(1);
            // Addresses are printed as received: they are six bytes, not text.
            let from = header.transmitter.unwrap_or(header.receiver);
            warn!(
                "deauth: {count} frames in {WINDOW_SECONDS} s, the last from {from} to {} on channel {}",
                header.receiver, captured.channel
            );
        }
    }
}

impl Services {
    pub(super) async fn start_monitor(
        &mut self,
        channel: Channel,
        pcap: bool,
    ) -> Result<(), Failure> {
        let threshold = self.number(NumberKey::DeauthFrames).await;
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
                pcap,
                current,
                hop_at: now + HOP_INTERVAL,
                stops_at: now + TIME_LIMIT,
            }),
            counters: Counters::default(),
            detector: Detector::new(threshold),
            alarms: 0,
        };
        Ok(())
    }

    pub(super) fn stop_monitor(&mut self) -> Result<(), Failure> {
        if self.monitor.run.take().is_some() {
            self.radio.release(Mode::Monitor);
            self.wifi()?.stop_monitor()?;
            // What was queued is counted before the report.
            self.read_frames(usize::MAX, None);
        }
        Ok(())
    }

    pub(super) fn describe_monitor(&self, serial: &mut Writer<'_>) {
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
        _ = writeln!(serial, "deauth alarms: {}", self.monitor.alarms);
        if let Some(wifi) = &self.wifi {
            _ = writeln!(serial, "dropped: {}", wifi.dropped_frames());
        }
    }

    pub(super) fn tick_monitor(&mut self, serial: &mut Serial) {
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
        if run.pcap {
            self.read_frames(PCAP_FRAMES_PER_TICK, Some(serial));
        } else {
            self.read_frames(FRAMES_PER_TICK, None);
        }
    }

    /// Counts queued frames, and writes them to `output` when there is one.
    fn read_frames(&mut self, limit: usize, mut output: Option<&mut Serial>) {
        let Some(wifi) = self.wifi.as_mut() else {
            return;
        };
        let mut frame = [0; SNAP];
        for _ in 0..limit {
            let Some(captured) = wifi.next_frame(&mut frame) else {
                break;
            };
            let Some(kept) = frame.get(..captured.kept()) else {
                continue;
            };
            self.monitor.count(Header::parse(kept).as_ref(), captured);
            if let Some(serial) = output.as_deref_mut() {
                write_frame(serial, captured, kept);
            }
        }
    }
}
