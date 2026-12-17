//! `espnow start`, `espnow send`, `espnow stop` and `espnow status`.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant, with_timeout};
use log::{info, warn};
use quark_bsp::Serial;
use quark_core::{
    radio::Mode,
    settings::{Key, NumberKey, TextKey},
    text::Escaped,
    wifi::MacAddress,
};
use quark_radio::wifi::LinkError;

use super::{Failure, Services};

/// The link stops by itself after this long.
const TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// Longest wait for the acknowledgement of a message.
const SEND_TIMEOUT: Duration = Duration::from_secs(1);
/// Messages logged between two looks at the serial port.
const MESSAGES_PER_TICK: usize = 8;

/// The link with the other board.
#[derive(Default)]
pub struct EspNow {
    run: Option<Run>,
    received: u32,
}

struct Run {
    peer: MacAddress,
    channel: u8,
    stops_at: Instant,
}

impl Services {
    pub(super) async fn start_link(&mut self) -> Result<(), Failure> {
        let peer = self.required(TextKey::EspNowPeer).await?;
        let peer = MacAddress::parse(&peer)
            .ok_or(Failure::NotSet(Key::Text(TextKey::EspNowPeer).name()))?;
        let key = self.required(TextKey::EspNowKey).await?;
        let key = <[u8; 16]>::try_from(key.as_bytes())
            .map_err(|_| Failure::NotSet(Key::Text(TextKey::EspNowKey).name()))?;
        // The range of the setting fits in a byte.
        let channel = u8::try_from(self.number(NumberKey::EspNowChannel).await).unwrap_or(1);

        self.wifi()?;
        self.radio.claim(Mode::EspNow)?;
        if let Err(error) = self.wifi()?.start_link(peer, key, channel) {
            self.link.run = None;
            self.radio.release(Mode::EspNow);
            return Err(error.into());
        }
        self.link = EspNow {
            run: Some(Run {
                peer,
                channel,
                stops_at: Instant::now() + TIME_LIMIT,
            }),
            received: 0,
        };
        Ok(())
    }

    pub(super) fn stop_link(&mut self) -> Result<(), Failure> {
        if self.link.run.take().is_some() {
            self.radio.release(Mode::EspNow);
            self.wifi()?.stop_link()?;
        }
        Ok(())
    }

    pub(super) async fn send_message(&mut self, text: &str) -> Result<(), Failure> {
        if self.link.run.is_none() {
            return Err(Failure::NoLink);
        }
        let send = self.wifi()?.send_to_peer(text.as_bytes());
        with_timeout(SEND_TIMEOUT, send)
            .await
            .map_err(|_| LinkError::NoAcknowledgement)??;
        Ok(())
    }

    pub(super) fn describe_link(&self, serial: &mut Serial) {
        let Some(run) = &self.link.run else {
            _ = writeln!(serial, "state: off");
            return;
        };
        let left = run.stops_at.saturating_duration_since(Instant::now());
        _ = writeln!(
            serial,
            "state: linked, stops in {} min",
            left.as_secs().div_ceil(60)
        );
        _ = writeln!(serial, "peer: {}", run.peer);
        _ = writeln!(serial, "channel: {}", run.channel);
        _ = writeln!(serial, "messages received: {}", self.link.received);
    }

    pub(super) fn tick_link(&mut self) {
        let Some(run) = &self.link.run else {
            return;
        };
        if Instant::now() >= run.stops_at {
            info!("espnow: time limit reached");
            if let Err(failure) = self.stop_link() {
                warn!("espnow: {failure}");
            }
            return;
        }
        let Some(wifi) = self.wifi.as_mut() else {
            return;
        };
        for _ in 0..MESSAGES_PER_TICK {
            let Some(message) = wifi.next_message() else {
                break;
            };
            self.link.received = self.link.received.saturating_add(1);
            info!(
                "espnow: {} dBm: {}",
                message.rssi_dbm,
                Escaped(&message.data)
            );
        }
    }
}
