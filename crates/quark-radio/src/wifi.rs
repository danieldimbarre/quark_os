//! Wi-Fi service.

use esp_hal::{peripherals::WIFI, time::Duration};
use esp_radio::wifi::{
    AuthenticationMethod, ControllerConfig, WifiController,
    scan::{AccessPointInfo, ScanConfig, ScanTypeConfig},
};
use quark_core::wifi::{AccessPoint, Bssid, Security, Ssid};

/// Most access points kept per scan. Bounds the RAM used in crowded places.
pub const MAX_ACCESS_POINTS: usize = 32;

/// Time spent on each channel, as in ESP-IDF. `esp-radio` defaults to 20 ms.
const DWELL: Duration = Duration::from_millis(120);

/// Result of a scan, strongest signal first.
pub type ScanResults = heapless::Vec<AccessPoint, MAX_ACCESS_POINTS>;

/// Failure reported by the Wi-Fi driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("wifi driver: {0}")]
pub struct WifiError(#[from] esp_radio::wifi::WifiError);

/// Owner of the Wi-Fi radio.
pub struct Wifi {
    controller: WifiController<'static>,
}

impl Wifi {
    /// Powers the radio on in station mode.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot allocate its buffers.
    pub fn new(peripheral: WIFI<'static>) -> Result<Self, WifiError> {
        let controller = WifiController::new(peripheral, ControllerConfig::default())?;
        Ok(Self { controller })
    }

    /// Scans every channel once and returns the strongest access points.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects the scan, for example while connecting.
    pub async fn scan(&mut self) -> Result<ScanResults, WifiError> {
        let config = ScanConfig::default()
            .with_show_hidden(true)
            .with_scan_type(ScanTypeConfig::Active {
                min: DWELL,
                max: DWELL,
            })
            .with_max(MAX_ACCESS_POINTS);
        let found = self.controller.scan_async(&config).await?;

        let mut results: ScanResults = found.iter().filter_map(access_point).collect();
        results.sort_unstable_by_key(|ap| core::cmp::Reverse(ap.rssi_dbm));
        Ok(results)
    }
}

fn access_point(info: &AccessPointInfo) -> Option<AccessPoint> {
    Some(AccessPoint {
        ssid: Ssid::new(info.ssid.as_bytes())?,
        bssid: Bssid(info.bssid),
        channel: info.channel,
        rssi_dbm: info.signal_strength,
        security: info.auth_method.map_or(Security::Other, security),
    })
}

fn security(method: AuthenticationMethod) -> Security {
    match method {
        AuthenticationMethod::None => Security::Open,
        AuthenticationMethod::Wep => Security::Wep,
        AuthenticationMethod::Wpa | AuthenticationMethod::WpaWpa2Personal => Security::Wpa,
        AuthenticationMethod::Wpa2Personal => Security::Wpa2,
        AuthenticationMethod::Wpa3Personal | AuthenticationMethod::Wpa2Wpa3Personal => {
            Security::Wpa3
        }
        AuthenticationMethod::WpaEnterprise
        | AuthenticationMethod::Wpa2Enterprise
        | AuthenticationMethod::Wpa3Enterprise
        | AuthenticationMethod::Wpa2Wpa3Enterprise
        | AuthenticationMethod::Wpa3EntSuiteB192Bit => Security::Enterprise,
        _ => Security::Other,
    }
}
