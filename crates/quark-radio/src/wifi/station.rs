//! Joining a network.

use core::net::Ipv4Addr;

use esp_radio::wifi::{
    AuthenticationMethodConfig, Config, ConnectionError, DisconnectReason, sta::StationConfig,
};
use log::warn;
use quark_core::station::ConnectFailure;

use super::{Wifi, WifiError};

/// Address the network gave to the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    /// Address of the board.
    pub ip: Ipv4Addr,
    /// Length of the network mask, in bits.
    pub prefix: u8,
    /// Router, when the network has one.
    pub gateway: Option<Ipv4Addr>,
}

impl Wifi {
    /// Joins a network, open when `password` is empty. The address arrives later, see
    /// [`Self::address`]. Dropping the future leaves the attempt running: call
    /// [`Self::disconnect`] after that.
    ///
    /// # Errors
    ///
    /// Fails when the network cannot be joined.
    pub async fn connect(&mut self, ssid: &str, password: &str) -> Result<(), ConnectFailure> {
        let authentication = if password.is_empty() {
            AuthenticationMethodConfig::Open
        } else {
            AuthenticationMethodConfig::Wpa2Personal(password.try_into().map_err(rejected)?)
        };
        let station = StationConfig::default()
            .with_ssid(ssid.try_into().map_err(rejected)?)
            .with_authentication(authentication);
        self.controller
            .set_config(&Config::Station(station))
            .map_err(rejected)?;
        match self.controller.connect_async().await {
            Ok(_) => Ok(()),
            Err(ConnectionError::Failed(info)) => {
                warn!("wifi: the driver says {:?}", info.reason);
                Err(failure(info.reason))
            }
            Err(ConnectionError::WifiError(error)) => Err(rejected(error)),
            Err(_) => Err(ConnectFailure::Other),
        }
    }

    /// Leaves the network, or gives up an attempt. Does nothing when there is neither.
    ///
    /// # Errors
    ///
    /// Fails when the driver does.
    pub async fn disconnect(&mut self) -> Result<(), WifiError> {
        match self.controller.disconnect_async().await {
            Ok(_) | Err(esp_radio::wifi::WifiError::NotConnected) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether the board is joined to a network.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.controller.is_connected()
    }

    /// Signal of the access point the board is joined to.
    #[must_use]
    pub fn signal_dbm(&self) -> Option<i8> {
        self.controller
            .rssi()
            .ok()
            .and_then(|rssi| i8::try_from(rssi).ok())
    }

    /// The address DHCP gave, once it did.
    #[must_use]
    pub fn address(&self) -> Option<Address> {
        self.station.config_v4().map(|config| Address {
            ip: config.address.address(),
            prefix: config.address.prefix_len(),
            gateway: config.gateway,
        })
    }
}

fn rejected(error: esp_radio::wifi::WifiError) -> ConnectFailure {
    warn!("wifi: the driver rejected the request: {error}");
    ConnectFailure::Other
}

fn failure(reason: DisconnectReason) -> ConnectFailure {
    use DisconnectReason as Reason;
    match reason {
        Reason::NoAccessPointFound | Reason::NoAccessPointFoundInRssiThreshold => {
            ConnectFailure::NotFound
        }
        Reason::NoAccessPointFoundWithCompatibleSecurity
        | Reason::NoAccessPointFoundInAuthmodeThreshold => ConnectFailure::Insecure,
        Reason::AuthenticationExpired
        | Reason::AuthenticationFailed
        | Reason::FourWayHandshakeTimeout
        | Reason::HandshakeTimeout
        | Reason::MicFailure
        | Reason::_802_1xAuthenticationFailed => ConnectFailure::Authentication,
        _ => ConnectFailure::Other,
    }
}
