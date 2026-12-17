//! Listening to every frame on a channel, without sending any.

use core::{
    cell::RefCell,
    sync::atomic::{AtomicU32, Ordering},
};

use critical_section::Mutex;
use esp_hal::time::Instant;
use esp_radio::wifi::{
    SecondaryChannel,
    sniffer::{PromiscuousPkt, Sniffer},
};
use quark_core::capture::{Captured, FrameRing, SNAP};

use super::{Wifi, WifiError};

// The driver takes a plain function, which cannot carry state: the queue has to be global.
static RING: Mutex<RefCell<Option<FrameRing<'static>>>> = Mutex::new(RefCell::new(None));
static DROPPED: AtomicU32 = AtomicU32::new(0);

/// Why the monitor did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MonitorError {
    /// There is no external RAM for the queue.
    #[error("no memory for captures")]
    NoMemory,
    /// The driver failed.
    #[error(transparent)]
    Wifi(#[from] WifiError),
}

pub(super) struct Monitor {
    /// Created on first use: the driver panics on a second one.
    sniffer: Option<Sniffer>,
}

impl Monitor {
    pub(super) fn new(memory: Option<&'static mut [u8]>) -> Self {
        critical_section::with(|cs| RING.borrow(cs).replace(memory.map(FrameRing::new)));
        Self { sniffer: None }
    }
}

/// Runs inside the driver for every frame: copy and leave. No log, no allocation.
fn keep(packet: PromiscuousPkt<'_>) {
    let Some(frame) = packet
        .data
        .get(..packet.len)
        .filter(|frame| !frame.is_empty())
    else {
        return;
    };
    let captured = Captured {
        micros: Instant::now().duration_since_epoch().as_micros(),
        channel: u8::try_from(packet.rx_cntl.channel).unwrap_or(0),
        rssi_dbm: i8::try_from(packet.rx_cntl.rssi).unwrap_or(i8::MIN),
        length: u16::try_from(frame.len()).unwrap_or(u16::MAX),
    };
    critical_section::with(|cs| {
        if let Some(ring) = RING.borrow_ref_mut(cs).as_mut()
            && !ring.push(captured, frame)
        {
            DROPPED.fetch_add(1, Ordering::Relaxed);
        }
    });
}

impl Wifi {
    /// Starts listening on `channel` with an empty queue. The radio must not be joined to a
    /// network nor run one.
    ///
    /// # Errors
    ///
    /// Fails without external RAM, or when the driver does.
    pub fn start_monitor(&mut self, channel: u8) -> Result<(), MonitorError> {
        let ready = critical_section::with(|cs| {
            let mut ring = RING.borrow_ref_mut(cs);
            ring.as_mut().is_some_and(|ring| {
                ring.clear();
                ring.capacity() > 0
            })
        });
        if !ready {
            return Err(MonitorError::NoMemory);
        }
        DROPPED.store(0, Ordering::Relaxed);
        let sniffer = self.monitor.sniffer.get_or_insert_with(|| {
            let mut sniffer = self.controller.sniffer();
            sniffer.set_receive_cb(keep);
            sniffer
        });
        sniffer.set_promiscuous_mode(true).map_err(WifiError)?;
        self.set_monitor_channel(channel)?;
        Ok(())
    }

    /// Stops listening. Queued frames can still be read.
    ///
    /// # Errors
    ///
    /// Fails when the driver does.
    pub fn stop_monitor(&mut self) -> Result<(), WifiError> {
        if let Some(sniffer) = &self.monitor.sniffer {
            sniffer.set_promiscuous_mode(false)?;
        }
        Ok(())
    }

    /// Moves a running monitor to another channel.
    ///
    /// # Errors
    ///
    /// Fails when the driver refuses the channel.
    pub fn set_monitor_channel(&mut self, channel: u8) -> Result<(), WifiError> {
        self.controller
            .set_channel(channel, SecondaryChannel::None)?;
        Ok(())
    }

    /// Takes the oldest frame not read yet, copying what was kept of it to `frame`.
    pub fn next_frame(&mut self, frame: &mut [u8; SNAP]) -> Option<Captured> {
        critical_section::with(|cs| RING.borrow_ref_mut(cs).as_mut()?.pop(frame))
    }

    /// Frames lost because the queue was full, since the monitor started.
    #[must_use]
    pub fn dropped_frames(&self) -> u32 {
        DROPPED.load(Ordering::Relaxed)
    }
}
