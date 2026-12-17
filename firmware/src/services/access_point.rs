//! `wifi ap start`, `wifi ap stop` and `wifi ap status`.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant};
use log::{info, warn};
use quark_core::{
    radio::Mode,
    settings::{NumberKey, TextKey, TextValue},
    text::Escaped,
};
use quark_radio::wifi::ACCESS_POINT_ADDRESS;

use super::{Failure, Services, Writer};

/// The network stops by itself after this long.
const TIME_LIMIT: Duration = Duration::from_secs(30 * 60);

/// The network the board runs.
#[derive(Default)]
pub struct AccessPoint {
    ssid: TextValue,
    channel: u16,
    stops_at: Option<Instant>,
}

impl Services {
    pub(super) async fn start_access_point(
        &mut self,
        serial: &mut Writer<'_>,
    ) -> Result<(), Failure> {
        let password = self.required(TextKey::ApPassword).await?;
        let mut ssid = self.settings()?.text(TextKey::ApSsid).await?;
        let channel = self.number(NumberKey::ApChannel).await;
        let wifi = self.wifi()?;
        if ssid.is_empty() {
            let [.., a, b] = wifi.access_point_mac().0;
            // Twelve bytes always fit.
            _ = write!(ssid, "QuarkOS-{a:02X}{b:02X}");
        }

        self.radio.claim(Mode::AccessPoint)?;
        // The range of the setting fits in a byte.
        let driver_channel = u8::try_from(channel).unwrap_or(1);
        if let Err(error) = self
            .wifi()?
            .start_access_point(&ssid, &password, driver_channel)
        {
            self.radio.release(Mode::AccessPoint);
            return Err(error.into());
        }

        self.access_point = AccessPoint {
            ssid,
            channel,
            stops_at: Some(Instant::now() + TIME_LIMIT),
        };
        self.describe_access_point(serial);
        Ok(())
    }

    pub(super) fn stop_access_point(&mut self) -> Result<(), Failure> {
        if self.access_point.stops_at.take().is_some() {
            self.radio.release(Mode::AccessPoint);
            self.wifi()?.stop_access_point()?;
        }
        Ok(())
    }

    pub(super) fn describe_access_point(&mut self, serial: &mut Writer<'_>) {
        let Some(stops_at) = self.access_point.stops_at else {
            _ = writeln!(serial, "state: off");
            return;
        };
        let left = stops_at.saturating_duration_since(Instant::now()).as_secs();
        _ = writeln!(serial, "state: running, stops in {} min", left.div_ceil(60));
        _ = writeln!(
            serial,
            "network: {}",
            Escaped(self.access_point.ssid.as_bytes())
        );
        _ = writeln!(serial, "channel: {}", self.access_point.channel);
        _ = writeln!(serial, "address: {ACCESS_POINT_ADDRESS}/24");
        if let Some(wifi) = self.wifi.as_ref() {
            _ = writeln!(serial, "addresses given: {}", wifi.leases());
        }
    }

    pub(super) async fn tick_access_point(&mut self) {
        let Some(stops_at) = self.access_point.stops_at else {
            return;
        };
        if Instant::now() >= stops_at {
            info!("ap: time limit reached");
            if let Err(failure) = self.stop_access_point() {
                warn!("ap: {failure}");
            }
            return;
        }
        if let Some(wifi) = self.wifi.as_mut()
            && let Some(lease) = wifi.serve_access_point().await
        {
            info!("ap: {} has address {}", lease.device, lease.ip);
        }
    }
}
