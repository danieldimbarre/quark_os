//! `wifi connect`, `wifi disconnect`, `wifi status` and the retries in between.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant, Timer, with_timeout};
use log::{info, warn};
use quark_bsp::Serial;
use quark_core::{
    radio::Mode,
    settings::{TextKey, TextValue},
    station::{ConnectFailure, Reconnect, State, Status, Step},
    text::Escaped,
};
use quark_radio::wifi::Address;

use super::{Failure, Services, uptime};

/// Longest wait for one attempt to join.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Longest wait for the driver to leave a network.
const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Longest wait of `wifi connect` for DHCP, after joining.
const ADDRESS_TIMEOUT: Duration = Duration::from_secs(10);

/// The connection the user asked for.
#[derive(Default)]
pub struct Station {
    reconnect: Reconnect,
    /// Read when `wifi connect` ran, so that retries do not change under the user's feet.
    ssid: TextValue,
    password: TextValue,
    /// Whether the address of this connection was logged.
    announced: bool,
}

/// Address and prefix length, as usually written.
fn write_address(serial: &mut Serial, address: Address) {
    _ = writeln!(serial, "address: {}/{}", address.ip, address.prefix);
    if let Some(gateway) = address.gateway {
        _ = writeln!(serial, "gateway: {gateway}");
    }
}

impl Services {
    pub(super) async fn connect(&mut self, serial: &mut Serial) -> Result<(), Failure> {
        let ssid = self.required(TextKey::WifiSsid).await?;
        let password = self.settings()?.text(TextKey::WifiPassword).await?;
        self.wifi()?;
        self.radio.claim(Mode::Station)?;
        self.leave().await?;

        self.station.ssid = ssid;
        self.station.password = password;
        self.station.reconnect.start();
        self.attempt().await;
        match self.station.reconnect.state() {
            State::Connected => {}
            State::Waiting {
                failure: Some(failure),
                ..
            } => return Err(Failure::Retrying(failure)),
            State::GaveUp(failure) => return Err(Failure::GaveUp(failure)),
            State::Off | State::Waiting { failure: None, .. } => {
                return Err(Failure::Retrying(ConnectFailure::Other));
            }
        }

        let started = Instant::now();
        while started.elapsed() < ADDRESS_TIMEOUT {
            if let Some(address) = self.wifi()?.address() {
                write_address(serial, address);
                return Ok(());
            }
            Timer::after(Duration::from_millis(100)).await;
        }
        Err(Failure::NoAddress)
    }

    pub(super) async fn disconnect(&mut self) -> Result<(), Failure> {
        self.station.reconnect.stop();
        self.radio.release(Mode::Station);
        self.leave().await
    }

    pub(super) async fn status(&mut self, serial: &mut Serial) -> Result<(), Failure> {
        let status = Status {
            state: self.station.reconnect.state(),
            now: uptime(),
        };
        _ = writeln!(serial, "state: {status}");
        if status.state == State::Off {
            return Ok(());
        }
        _ = writeln!(serial, "network: {}", Escaped(self.station.ssid.as_bytes()));
        let wifi = self.wifi()?;
        if wifi.is_connected() {
            if let Some(address) = wifi.address() {
                write_address(serial, address);
            }
            if let Some(signal) = wifi.signal_dbm() {
                _ = writeln!(serial, "signal: {signal} dBm");
            }
        }
        Ok(())
    }

    pub(super) async fn tick_station(&mut self) {
        let Some(wifi) = self.wifi.as_ref() else {
            return;
        };
        let joined = wifi.is_connected();
        match self.station.reconnect.poll(uptime(), joined) {
            Step::Lost => {
                self.station.announced = false;
                warn!("wifi: connection lost");
            }
            Step::Connect => self.attempt().await,
            Step::Stay => {}
        }
        if !self.station.announced
            && self.station.reconnect.state() == State::Connected
            && let Some(address) = self.wifi.as_ref().and_then(|wifi| wifi.address())
        {
            self.station.announced = true;
            info!("wifi: address {}/{}", address.ip, address.prefix);
        }
    }

    /// Ends the current connection, if there is one.
    async fn leave(&mut self) -> Result<(), Failure> {
        self.station.announced = false;
        let wifi = self.wifi()?;
        with_timeout(DISCONNECT_TIMEOUT, wifi.disconnect())
            .await
            .unwrap_or(Ok(()))?;
        Ok(())
    }

    /// Tries to join once and records how it went. The console waits meanwhile.
    async fn attempt(&mut self) {
        let Some(wifi) = self.wifi.as_mut() else {
            return;
        };
        let attempt = wifi.connect(&self.station.ssid, &self.station.password);
        let outcome = match with_timeout(CONNECT_TIMEOUT, attempt).await {
            Ok(outcome) => outcome,
            Err(_) => {
                // The driver is still at it.
                if let Ok(Err(error)) = with_timeout(DISCONNECT_TIMEOUT, wifi.disconnect()).await {
                    warn!("wifi: {error}");
                }
                Err(ConnectFailure::Timeout)
            }
        };

        let now = uptime();
        match outcome {
            Ok(()) => {
                self.station.reconnect.succeeded();
                info!(
                    "wifi: connected to {}",
                    Escaped(self.station.ssid.as_bytes())
                );
            }
            Err(failure) => {
                self.station.reconnect.failed(now, failure);
                let state = self.station.reconnect.state();
                if let State::GaveUp(_) = state {
                    self.radio.release(Mode::Station);
                }
                warn!("wifi: {}", Status { state, now });
            }
        }
    }
}
