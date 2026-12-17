//! An encrypted link with one other board, over ESP-NOW.

use esp_radio::{
    esp_now::{EspNow, EspNowError, EspNowWifiInterface, PeerInfo},
    wifi::SecondaryChannel,
};
use quark_core::wifi::MacAddress;

use super::{Wifi, WifiError};

/// Longest message of the first version of the protocol, which every chip speaks.
const MAX_MESSAGE: usize = 250;

/// The ESP-NOW driver failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct DriverError(#[from] EspNowError);

/// Why the link did not do what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// Nothing came back from the other board: it is off, out of range or on another channel.
    #[error("the peer did not acknowledge")]
    NoAcknowledgement,
    /// The link was not started.
    #[error("there is no link")]
    Down,
    /// ESP-NOW failed.
    #[error("esp-now: {0}")]
    EspNow(#[from] DriverError),
    /// The Wi-Fi driver failed.
    #[error(transparent)]
    Wifi(#[from] WifiError),
}

/// A message from the peer. Its bytes came over the air.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// What was sent.
    pub data: heapless::Vec<u8, MAX_MESSAGE>,
    /// Signal strength.
    pub rssi_dbm: i8,
}

#[derive(Default)]
pub(super) struct Link {
    /// Created on first use and kept: the driver panics when it cannot start a second time.
    esp_now: Option<EspNow>,
    /// The other board, while the link is up.
    peer: Option<[u8; 6]>,
}

fn driver(error: EspNowError) -> LinkError {
    LinkError::EspNow(DriverError(error))
}

impl Wifi {
    /// Links with `peer` on `channel`, encrypting with `key`. The radio must not be joined to a
    /// network nor run one.
    ///
    /// # Errors
    ///
    /// Fails when the driver does.
    pub fn start_link(
        &mut self,
        peer: MacAddress,
        key: [u8; 16],
        channel: u8,
    ) -> Result<(), LinkError> {
        self.stop_link()?;
        self.controller
            .set_channel(channel, SecondaryChannel::None)
            .map_err(WifiError)?;
        let esp_now = self
            .link
            .esp_now
            .get_or_insert_with(|| self.controller.esp_now());
        esp_now.set_pmk(&key).map_err(driver)?;
        esp_now
            .add_peer(PeerInfo {
                interface: EspNowWifiInterface::Station,
                peer_address: peer.0,
                lmk: Some(key),
                channel: None,
                encrypt: true,
            })
            .map_err(driver)?;
        // Whatever arrived while there was no link is not for this one.
        while esp_now.receive().is_some() {}
        self.link.peer = Some(peer.0);
        Ok(())
    }

    /// Ends the link. Does nothing when there is none.
    ///
    /// # Errors
    ///
    /// Fails when the driver does.
    pub fn stop_link(&mut self) -> Result<(), LinkError> {
        if let Some(esp_now) = &self.link.esp_now
            && let Some(peer) = self.link.peer.take()
        {
            esp_now.remove_peer(&peer).map_err(driver)?;
        }
        Ok(())
    }

    /// Sends a message to the peer and waits for its radio to acknowledge it.
    ///
    /// # Errors
    ///
    /// Fails without a link, or when nothing acknowledges.
    pub async fn send_to_peer(&mut self, message: &[u8]) -> Result<(), LinkError> {
        let (Some(esp_now), Some(peer)) = (&mut self.link.esp_now, self.link.peer) else {
            return Err(LinkError::Down);
        };
        esp_now
            .send_async(&peer, message)
            .await
            .map_err(|error| match error {
                EspNowError::SendFailed => LinkError::NoAcknowledgement,
                error => driver(error),
            })
    }

    /// Takes the next message of the peer, if one arrived. Frames from other senders, and
    /// broadcasts, which are never encrypted, are dropped.
    pub fn next_message(&mut self) -> Option<Message> {
        let (Some(esp_now), Some(peer)) = (&self.link.esp_now, self.link.peer) else {
            return None;
        };
        while let Some(received) = esp_now.receive() {
            if received.info.src_address == peer
                && received.info.dst_address == self.station_mac.0
                && let Ok(data) = heapless::Vec::from_slice(received.data())
            {
                return Some(Message {
                    data,
                    rssi_dbm: i8::try_from(received.info.rx_control.rssi).unwrap_or(i8::MIN),
                });
            }
        }
        None
    }
}
