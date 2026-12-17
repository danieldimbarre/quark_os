//! Wi-Fi service.

mod access_point;
mod espnow;
mod monitor;
mod station;
mod tcp;

use embassy_net::{Runner, Stack, StackResources, StaticConfigV4};
use esp_hal::{peripherals::WIFI, rng::Rng, time::Duration};
use esp_radio::wifi::{
    AuthenticationMethod, ControllerConfig, Interface, WifiController,
    scan::{AccessPointInfo, ScanConfig, ScanTypeConfig},
};
use quark_core::wifi::{AccessPoint, MacAddress, Security, Ssid};
use static_cell::StaticCell;

pub use access_point::{ACCESS_POINT_ADDRESS, Lease, MAX_CLIENTS};
pub use espnow::{LinkError, Message};
pub use monitor::MonitorError;
pub use station::Address;

/// Most access points kept per scan. Bounds the RAM used in crowded places.
pub const MAX_ACCESS_POINTS: usize = 32;

/// Sockets the station side can have open. DHCP takes one, the TCP connection another.
const STATION_SOCKETS: usize = 3;
/// Sockets the access point side can have open. The DHCP server takes one.
const ACCESS_POINT_SOCKETS: usize = 2;
/// Networks the radio can run at once: joined to one, or running its own.
pub const NETWORKS: usize = 2;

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
    dhcp: access_point::DhcpServer,
    monitor: monitor::Monitor,
    link: espnow::Link,
    tcp: tcp::Tcp,
    station_mac: MacAddress,
    access_point_mac: MacAddress,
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
    /// `capture_memory` holds the frames the monitor has not read yet.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot allocate its buffers.
    pub fn new(
        peripheral: WIFI<'static>,
        capture_memory: Option<&'static mut [u8]>,
    ) -> Result<(Self, [NetRunner; NETWORKS]), WifiError> {
        static STATION: StaticCell<StackResources<STATION_SOCKETS>> = StaticCell::new();
        static ACCESS_POINT: StaticCell<StackResources<ACCESS_POINT_SOCKETS>> = StaticCell::new();

        let controller = WifiController::new(peripheral, ControllerConfig::default())?;
        let random = Rng::new();
        // The driver hands out each interface once, and panics on a second request.
        let station_interface = Interface::station();
        let access_point_interface = Interface::access_point();
        let station_mac = MacAddress(station_interface.mac_address());
        let access_point_mac = MacAddress(access_point_interface.mac_address());

        let seed = || u64::from(random.random()) << 32 | u64::from(random.random());
        let (station, station_runner) = embassy_net::new(
            station_interface,
            embassy_net::Config::dhcpv4(Default::default()),
            STATION.init(StackResources::new()),
            seed(),
        );
        // No gateway: the board routes nothing.
        let address = StaticConfigV4 {
            address: access_point::address(),
            gateway: None,
            dns_servers: Default::default(),
        };
        let (access_point, access_point_runner) = embassy_net::new(
            access_point_interface,
            embassy_net::Config::ipv4_static(address),
            ACCESS_POINT.init(StackResources::new()),
            seed(),
        );
        let wifi = Self {
            controller,
            station,
            dhcp: access_point::DhcpServer::new(access_point),
            monitor: monitor::Monitor::new(capture_memory),
            link: espnow::Link::default(),
            tcp: tcp::Tcp::new(station),
            station_mac,
            access_point_mac,
        };
        let runners = [NetRunner(station_runner), NetRunner(access_point_runner)];
        Ok((wifi, runners))
    }

    /// Address of the station interface, which other boards use to reach this one.
    #[must_use]
    pub const fn station_mac(&self) -> MacAddress {
        self.station_mac
    }

    /// Address of the access point interface.
    #[must_use]
    pub const fn access_point_mac(&self) -> MacAddress {
        self.access_point_mac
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
        bssid: MacAddress(info.bssid),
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
