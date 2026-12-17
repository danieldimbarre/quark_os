//! `espnow start`, `espnow send`, `espnow exec`, `espnow stop` and `espnow status`.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant, with_timeout};
use log::{info, warn};
use quark_core::{
    console::{Command, ERROR_PREFIX, OK},
    espnow::{self, Kind},
    radio::Mode,
    settings::{Key, NumberKey, TextKey},
    text::Escaped,
    wifi::MacAddress,
};
use quark_radio::wifi::{LinkError, Message};

use super::{Failure, Services, Writer};

/// The link stops by itself after this long.
const TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// Longest wait for the acknowledgement of a message.
const SEND_TIMEOUT: Duration = Duration::from_secs(1);
/// Messages handled between two looks at the serial port.
const MESSAGES_PER_TICK: usize = 8;
/// Longest reply a remote command can send back, after the tag byte. Console input is already far
/// shorter than this, so the frame it travels in has room to spare.
const REPLY_BYTES: usize = 200;
/// Longest a tagged message can be: the reply, and its one tag byte.
const MESSAGE_BYTES: usize = REPLY_BYTES + 1;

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
        self.send_tagged(Kind::Text, text.as_bytes()).await
    }

    /// Sends a command for the peer to run, as `espnow exec` does. The actual answer, if any,
    /// arrives later as a separate message and is only logged: there is no command that waits
    /// for it.
    pub(super) async fn exec_command(&mut self, command: &str) -> Result<(), Failure> {
        self.send_tagged(Kind::Command, command.as_bytes()).await
    }

    async fn send_tagged(&mut self, kind: Kind, payload: &[u8]) -> Result<(), Failure> {
        if self.link.run.is_none() {
            return Err(Failure::NoLink);
        }
        let message =
            espnow::write::<MESSAGE_BYTES>(kind, payload).ok_or(Failure::TooLongForLink)?;
        let send = self.wifi()?.send_to_peer(&message);
        with_timeout(SEND_TIMEOUT, send)
            .await
            .map_err(|_| LinkError::NoAcknowledgement)??;
        Ok(())
    }

    pub(super) fn describe_link(&self, serial: &mut Writer<'_>) {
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

    pub(super) async fn tick_link(&mut self) {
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
        for _ in 0..MESSAGES_PER_TICK {
            let Some(wifi) = self.wifi.as_mut() else {
                return;
            };
            let Some(message) = wifi.next_message() else {
                break;
            };
            self.link.received = self.link.received.saturating_add(1);
            self.handle_message(message).await;
        }
    }

    /// Answers one received message. Runs with `&mut self` free of any other borrow, so it may
    /// run a command and send the reply.
    async fn handle_message(&mut self, message: Message) {
        match espnow::read(&message.data) {
            Some((Kind::Text, payload)) => {
                info!("espnow: {} dBm: {}", message.rssi_dbm, Escaped(payload));
            }
            Some((Kind::Reply, payload)) => {
                info!(
                    "espnow: {} dBm, reply: {}",
                    message.rssi_dbm,
                    Escaped(payload)
                );
            }
            Some((Kind::Command, payload)) => {
                let reply = self.run_remote(payload).await;
                if let Err(failure) = self.send_tagged(Kind::Reply, reply.as_bytes()).await {
                    warn!("espnow: {failure}");
                }
            }
            // Not every byte is a valid tag: an empty or a foreign message is dropped.
            None => warn!("espnow: a message with no valid tag was dropped"),
        }
    }

    /// Runs a command received over the link and formats its answer as the console would,
    /// `reboot` excepted: that one only takes effect when typed locally.
    async fn run_remote(&mut self, command: &[u8]) -> heapless::String<REPLY_BYTES> {
        let mut out = heapless::String::new();
        let outcome = match Command::parse(command) {
            Ok(Some(command)) => self.run(command, &mut out).await,
            Ok(None) => Ok(()),
            Err(error) => Err(error.into()),
        };
        _ = match outcome {
            Ok(()) => out.write_str(OK),
            Err(failure) => write!(out, "{ERROR_PREFIX}{failure}"),
        };
        out
    }
}
