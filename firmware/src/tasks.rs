//! Embassy tasks. Each one owns its service and logs its own failures.

use embassy_time::{Duration, Timer};
use esp_hal::peripherals::WIFI;
use log::{error, info, warn};
use quark_radio::wifi::Wifi;

const SCAN_INTERVAL: Duration = Duration::from_secs(10);

/// Scans for access points periodically and logs them.
#[embassy_executor::task]
pub async fn wifi_scan(peripheral: WIFI<'static>) {
    let mut wifi = match Wifi::new(peripheral) {
        Ok(wifi) => wifi,
        Err(error) => {
            error!("wifi unavailable: {error}");
            return;
        }
    };

    loop {
        match wifi.scan().await {
            Ok(access_points) => {
                info!("wifi: {} access point(s)", access_points.len());
                for access_point in &access_points {
                    info!("  {access_point}");
                }
            }
            Err(error) => warn!("wifi scan failed: {error}"),
        }
        Timer::after(SCAN_INTERVAL).await;
    }
}
