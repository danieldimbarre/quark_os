//! Wi-Fi service.

mod station;

use embassy_net::{Runner, Stack, StackResources};
use esp_hal::{peripherals::WIFI, rng::Rng, time::Duration};
use esp_radio::wifi::{
    AuthenticationMethod, ControllerConfig, Interface, WifiController,
    scan::{AccessPointInfo, ScanConfig, ScanTypeConfig},
};
use quark_core::wifi::{AccessPoint, Bssid, Security, Ssid};
use static_cell::StaticCell;

pub use station::Address;

/// Most access points kept per scan. Bounds the RAM used in crowded places.
pub const MAX_ACCESS_POINTS: usize = 32;

/// Sockets the station side can have open. DHCP takes one.
const STATION_SOCKETS: usize = 3;

/// Result of a scan, strongest signal first.
pub type ScanResults = heapless::Vec<AccessPoint, MAX_ACCESS_POINTS>;

/// Failure reported by the Wi-Fi driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("wifi driver: {0}")]
pub struct WifiError(#[from] esp_radio::wifi::WifiError);

/// Owner of the Wi-Fi radio.
pub struct Wifi {
    controller: WifiController<'static>,
    station: Stack<'static>,
}

/// Moves packets between the radio and a network stack. Run each one in its own task.
pub struct NetRunner(Runner<'static, Interface>);

impl NetRunner {
    /// Never returns.
    pub async fn run(mut self) -> ! {
        self.0.run().await
    }
}

impl Wifi {
    /// Powers the radio on in station mode. Call once: the network stacks live in statics.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot allocate its buffers.
    pub fn new(peripheral: WIFI<'static>) -> Result<(Self, NetRunner), WifiError> {
        static STATION: StaticCell<StackResources<STATION_SOCKETS>> = StaticCell::new();

        let controller = WifiController::new(peripheral, ControllerConfig::default())?;
        let random = Rng::new();
        let seed = u64::from(random.random()) << 32 | u64::from(random.random());
        let (station, runner) = embassy_net::new(
            Interface::station(),
            embassy_net::Config::dhcpv4(Default::default()),
            STATION.init(StackResources::new()),
            seed,
        );
        let wifi = Self {
            controller,
            station,
        };
        Ok((wifi, NetRunner(runner)))
    }

    /// Scans every channel once, listening `dwell_ms` on each, and returns the strongest access
    /// points.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects the scan, for example while connecting.
    pub async fn scan(&mut self, dwell_ms: u16) -> Result<ScanResults, WifiError> {
        let dwell = Duration::from_millis(dwell_ms.into());
        let config = ScanConfig::default()
            .with_show_hidden(true)
            .with_scan_type(ScanTypeConfig::Active {
                min: dwell,
                max: dwell,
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
