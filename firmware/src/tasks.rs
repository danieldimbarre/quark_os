//! Embassy tasks. Each one owns its service and logs its own failures.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant, Timer};
use esp_hal::{
    peripherals::{FLASH, WIFI},
    system::software_reset,
};
use log::{error, info, warn};
use quark_bsp::{Board, Serial, SettingsFlash};
use quark_core::{
    console::{Command, CommandError, ERROR_PREFIX, Input, LineEditor, MAX_LINE, OK},
    settings::{Key, NumberKey, Settings, SettingsError},
    text::Escaped,
};
use quark_radio::wifi::{Wifi, WifiError};

/// How often the serial port is read. Also bounds how fast a flood of input is processed.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Why a command did not work. Shown after [`ERROR_PREFIX`].
#[derive(Debug, thiserror::Error)]
enum Failure {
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
}

/// What the commands work on. A service that did not start is `None`.
struct Services {
    wifi: Option<Wifi>,
    settings: Option<Settings<SettingsFlash>>,
    psram_bytes: usize,
}

/// Reads commands from the serial port and runs them.
#[embassy_executor::task]
pub async fn console(
    mut serial: Serial,
    wifi: WIFI<'static>,
    flash: FLASH<'static>,
    psram_bytes: usize,
) {
    let mut services = Services::start(wifi, flash, psram_bytes);
    let mut editor = LineEditor::default();
    let mut received = [0; 64];
    info!("console ready, type `help`");

    loop {
        Timer::after(POLL_INTERVAL).await;

        let count = serial.read(&mut received);
        for &byte in received.iter().take(count) {
            match editor.push(byte) {
                Input::Ignored => {}
                Input::Echo(byte) => serial.write_bytes(&[byte]),
                Input::Erase => serial.write_bytes(b"\x08 \x08"),
                Input::TooLong => {
                    serial.write_bytes(b"\n");
                    close(&mut serial, Err(Failure::TooLong));
                }
                Input::Line(line) => {
                    let command = Command::parse(line);
                    serial.write_bytes(b"\n");
                    match command {
                        Ok(None) => {}
                        Ok(Some(command)) => {
                            serial.flush();
                            let outcome = services.run(command, &mut serial).await;
                            let restart = command == Command::Reboot;
                            close(&mut serial, outcome);
                            if restart {
                                serial.flush();
                                software_reset();
                            }
                        }
                        Err(error) => close(&mut serial, Err(error.into())),
                    }
                }
            }
        }
        serial.flush();
    }
}

/// Ends an answer. The line is written in one piece so that no log record can split it.
fn close(serial: &mut Serial, outcome: Result<(), Failure>) {
    let mut line = heapless::String::<128>::new();
    // A message too long for the buffer is cut, and the line still ends.
    _ = match outcome {
        Ok(()) => line.write_str(OK),
        Err(failure) => write!(line, "{ERROR_PREFIX}{failure}"),
    };
    while line.push('\n').is_err() {
        line.pop();
    }
    serial.write_bytes(line.as_bytes());
}

impl Services {
    fn start(wifi: WIFI<'static>, flash: FLASH<'static>, psram_bytes: usize) -> Self {
        let wifi = Wifi::new(wifi)
            .inspect_err(|error| error!("wifi unavailable: {error}"))
            .ok();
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
        }
    }

    async fn run(&mut self, command: Command<'_>, serial: &mut Serial) -> Result<(), Failure> {
        // Writing to the port cannot fail: without a host the text is dropped.
        match command {
            Command::Help => _ = writeln!(serial, "{}", Command::HELP),
            Command::Info => self.info(serial),
            Command::WifiScan => self.scan(serial).await?,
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

    fn info(&self, serial: &mut Serial) {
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
        _ = writeln!(serial, "uptime: {} s", Instant::now().as_secs());
    }

    async fn scan(&mut self, serial: &mut Serial) -> Result<(), Failure> {
        let dwell_ms = self.number(NumberKey::WifiDwellMs).await;
        let wifi = self.wifi.as_mut().ok_or(Failure::NoWifi)?;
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

    async fn list_settings(&mut self, serial: &mut Serial) -> Result<(), Failure> {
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
