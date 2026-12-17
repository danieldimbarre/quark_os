//! What the console commands do. Each radio feature has its own module under `services/`.

mod access_point;
mod espnow;
mod monitor;
mod station;
mod tcp;

use core::time::Duration;

use embassy_time::Instant;
use esp_hal::peripherals::FLASH;
use log::{error, warn};
use quark_bsp::{Board, Serial, SettingsFlash};
use quark_core::{
    console::{Command, CommandError, MAX_LINE},
    net::{PortsError, TcpFailure},
    radio::{Busy, Radio},
    settings::{Key, NumberKey, Settings, SettingsError, TextKey, TextValue},
    station::ConnectFailure,
    text::Escaped,
};
use quark_radio::wifi::{LinkError, MonitorError, Wifi, WifiError};

/// Where a command's answer goes: the real console, or a buffer for a remote one.
pub(crate) type Writer<'a> = dyn core::fmt::Write + 'a;

/// Why a command did not work. Shown after `error: `.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("line longer than {MAX_LINE} bytes")]
    TooLong,
    #[error("wifi unavailable")]
    NoWifi,
    #[error(transparent)]
    Wifi(#[from] WifiError),
    #[error("settings unavailable")]
    NoSettings,
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Monitor(#[from] MonitorError),
    #[error(transparent)]
    Link(#[from] LinkError),
    #[error("there is no link, send `espnow start` first")]
    NoLink,
    #[error("that does not fit in one frame")]
    TooLongForLink,
    #[error(transparent)]
    Tcp(#[from] TcpFailure),
    #[error(transparent)]
    Ports(#[from] PortsError),
    #[error(transparent)]
    Busy(#[from] Busy),
    #[error("{0} is not set, use `set`")]
    NotSet(&'static str),
    #[error("{0}; still trying, `wifi disconnect` stops")]
    Retrying(ConnectFailure),
    #[error("{0}")]
    GaveUp(ConnectFailure),
    #[error("connected, but the network gave no address")]
    NoAddress,
}

/// What the commands work on. A service that did not start is `None`.
pub struct Services {
    wifi: Option<Wifi>,
    settings: Option<Settings<SettingsFlash>>,
    psram_bytes: usize,
    radio: Radio,
    station: station::Station,
    access_point: access_point::AccessPoint,
    monitor: monitor::Monitor,
    link: espnow::EspNow,
    tcp: tcp::Tcp,
}

/// Time since start-up, as the state machines of `quark-core` count it.
fn uptime() -> Duration {
    Duration::from_millis(Instant::now().as_millis())
}

impl Services {
    /// Opens the settings. A part that does not start is logged and its commands answer an error.
    pub fn new(wifi: Option<Wifi>, flash: FLASH<'static>, psram_bytes: usize) -> Self {
        let settings = quark_bsp::settings_flash(flash)
            .inspect_err(|error| error!("settings unavailable: {error}"))
            .ok()
            .and_then(|region| {
                Settings::new(region)
                    .inspect_err(|error| error!("settings unavailable: {error}"))
                    .ok()
            });
        Self {
            wifi,
            settings,
            psram_bytes,
            radio: Radio::default(),
            station: station::Station::default(),
            access_point: access_point::AccessPoint::default(),
            monitor: monitor::Monitor::default(),
            link: espnow::EspNow::default(),
            tcp: tcp::Tcp::default(),
        }
    }

    /// Work that runs between commands.
    pub async fn tick(&mut self, serial: &mut Serial) {
        self.tick_station().await;
        self.tick_access_point().await;
        self.tick_monitor(serial);
        self.tick_link().await;
        self.tick_tcp().await;
    }

    /// Runs one command and writes its answer, without the closing line. `serial` is the real
    /// console for one typed there, or a bounded buffer for one run on behalf of the ESP-NOW link.
    pub async fn run(
        &mut self,
        command: Command<'_>,
        serial: &mut Writer<'_>,
    ) -> Result<(), Failure> {
        // Writing to the port cannot fail: without a host the text is dropped.
        match command {
            Command::Help => _ = writeln!(serial, "{}", Command::HELP),
            Command::Info => self.info(serial),
            Command::WifiScan => self.scan(serial).await?,
            Command::WifiConnect => self.connect(serial).await?,
            Command::WifiDisconnect => self.disconnect().await?,
            Command::WifiStatus => self.status(serial).await?,
            Command::ApStart => self.start_access_point(serial).await?,
            Command::ApStop => self.stop_access_point()?,
            Command::ApStatus => self.describe_access_point(serial),
            Command::MonitorStart { channel, pcap } => self.start_monitor(channel, pcap).await?,
            Command::MonitorStop => {
                self.stop_monitor()?;
                self.describe_monitor(serial);
            }
            Command::MonitorStatus => self.describe_monitor(serial),
            Command::EspNowStart => self.start_link().await?,
            Command::EspNowStop => self.stop_link()?,
            Command::EspNowStatus => self.describe_link(serial),
            Command::EspNowSend(text) => self.send_message(text).await?,
            Command::EspNowExec(text) => self.exec_command(text).await?,
            Command::TcpConnect { host, port, telnet } => {
                self.tcp_connect(host, port, telnet).await?;
            }
            Command::TcpListen(port) => self.tcp_listen(port).await?,
            Command::TcpClose => self.close_tcp()?,
            Command::TcpStatus => self.describe_tcp(serial),
            Command::TcpSend(text) => self.send_tcp(text).await?,
            Command::TcpScan { host, ports } => self.scan_tcp(host, ports, serial).await?,
            Command::Settings => self.list_settings(serial).await?,
            Command::Set(key, value) => self.settings()?.set(key, value).await?,
            Command::Unset(key) => self.settings()?.unset(key).await?,
            Command::SettingsReset => self.settings()?.erase().await?,
            Command::Reboot => {}
        }
        if self.settings.as_mut().is_some_and(Settings::take_reset) {
            warn!("settings were unreadable: back to the defaults");
        }
        Ok(())
    }

    fn wifi(&mut self) -> Result<&mut Wifi, Failure> {
        self.wifi.as_mut().ok_or(Failure::NoWifi)
    }

    fn settings(&mut self) -> Result<&mut Settings<SettingsFlash>, Failure> {
        self.settings.as_mut().ok_or(Failure::NoSettings)
    }

    /// The stored number, or the default when the store cannot give one.
    async fn number(&mut self, key: NumberKey) -> u16 {
        match self.settings.as_mut() {
            Some(settings) => settings.number(key).await.unwrap_or_else(|error| {
                warn!("{}: {error}", Key::Number(key).name());
                key.default_value()
            }),
            None => key.default_value(),
        }
    }

    /// A text a command cannot work without.
    async fn required(&mut self, key: TextKey) -> Result<TextValue, Failure> {
        let value = self.settings()?.text(key).await?;
        if value.is_empty() {
            return Err(Failure::NotSet(Key::Text(key).name()));
        }
        Ok(value)
    }

    fn info(&self, serial: &mut Writer<'_>) {
        let limits = Board::LIMITS;
        let version = env!("CARGO_PKG_VERSION");
        _ = writeln!(serial, "QuarkOS {version} on {}", limits.name);
        _ = writeln!(
            serial,
            "cpu: {} core(s) at {} MHz",
            limits.cores, limits.cpu_mhz
        );
        _ = writeln!(serial, "heap: {} bytes free", esp_alloc::HEAP.free());
        _ = writeln!(serial, "psram: {} bytes", self.psram_bytes);
        if let Some(wifi) = self.wifi.as_ref() {
            _ = writeln!(serial, "mac: {}", wifi.station_mac());
        }
        _ = writeln!(serial, "uptime: {} s", Instant::now().as_secs());
    }

    async fn scan(&mut self, serial: &mut Writer<'_>) -> Result<(), Failure> {
        self.radio.may_scan()?;
        let dwell_ms = self.number(NumberKey::WifiDwellMs).await;
        let wifi = self.wifi()?;
        let started = Instant::now();
        let access_points = wifi.scan(dwell_ms).await?;
        _ = writeln!(
            serial,
            "{} access point(s) in {} ms",
            access_points.len(),
            started.elapsed().as_millis()
        );
        for access_point in &access_points {
            _ = writeln!(serial, "  {access_point}");
        }
        Ok(())
    }

    async fn list_settings(&mut self, serial: &mut Writer<'_>) -> Result<(), Failure> {
        let settings = self.settings()?;
        for &key in Key::ALL {
            _ = write!(serial, "{} = ", key.name());
            match key {
                Key::Number(number) => {
                    let value = settings.number(number).await?;
                    let range = number.range();
                    _ = writeln!(serial, "{value} ({} to {})", range.start(), range.end());
                }
                Key::Text(text) => {
                    let value = settings.text(text).await?;
                    _ = if value.is_empty() {
                        writeln!(serial, "(not set)")
                    } else if key.is_secret() {
                        writeln!(serial, "(set)")
                    } else {
                        writeln!(serial, "{}", Escaped(value.as_bytes()))
                    };
                }
            }
        }
        Ok(())
    }
}
