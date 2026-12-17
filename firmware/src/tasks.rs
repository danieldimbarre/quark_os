//! Embassy tasks. Each one owns its service and logs its own failures.

use core::fmt::Write as _;

use embassy_time::{Duration, Instant, Timer};
use esp_hal::peripherals::WIFI;
use log::{error, info};
use quark_bsp::{Board, Serial};
use quark_core::console::{Command, CommandError, ERROR_PREFIX, Input, LineEditor, MAX_LINE, OK};
use quark_radio::wifi::{Wifi, WifiError};

/// How often the serial port is read. Also bounds how fast a flood of input is processed.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Why a command did not work. Shown after [`ERROR_PREFIX`].
#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("wifi unavailable")]
    NoWifi,
    #[error(transparent)]
    Wifi(#[from] WifiError),
}

/// Reads commands from the serial port and runs them.
#[embassy_executor::task]
pub async fn console(mut serial: Serial, wifi: WIFI<'static>, psram_bytes: usize) {
    let mut wifi = Wifi::new(wifi)
        .inspect_err(|error| error!("wifi unavailable: {error}"))
        .ok();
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
                    _ = writeln!(serial, "\n{ERROR_PREFIX}line longer than {MAX_LINE} bytes");
                }
                Input::Line(line) => {
                    let command = Command::parse(line);
                    serial.write_bytes(b"\n");
                    let outcome = match command {
                        Ok(None) => continue,
                        Ok(Some(command)) => {
                            serial.flush();
                            run(command, &mut serial, wifi.as_mut(), psram_bytes).await
                        }
                        Err(error) => Err(error.into()),
                    };
                    // Writing to the port cannot fail: without a host the text is dropped.
                    _ = match outcome {
                        Ok(()) => writeln!(serial, "{OK}"),
                        Err(failure) => writeln!(serial, "{ERROR_PREFIX}{failure}"),
                    };
                }
            }
        }
        serial.flush();
    }
}

async fn run(
    command: Command,
    serial: &mut Serial,
    wifi: Option<&mut Wifi>,
    psram_bytes: usize,
) -> Result<(), Failure> {
    match command {
        Command::Help => _ = writeln!(serial, "{}", Command::HELP),
        Command::Info => info(serial, psram_bytes),
        Command::WifiScan => scan(serial, wifi.ok_or(Failure::NoWifi)?).await?,
    }
    Ok(())
}

fn info(serial: &mut Serial, psram_bytes: usize) {
    let limits = Board::LIMITS;
    let version = env!("CARGO_PKG_VERSION");
    _ = writeln!(serial, "QuarkOS {version} on {}", limits.name);
    _ = writeln!(
        serial,
        "cpu: {} core(s) at {} MHz",
        limits.cores, limits.cpu_mhz
    );
    _ = writeln!(serial, "heap: {} bytes free", esp_alloc::HEAP.free());
    _ = writeln!(serial, "psram: {psram_bytes} bytes");
    _ = writeln!(serial, "uptime: {} s", Instant::now().as_secs());
}

async fn scan(serial: &mut Serial, wifi: &mut Wifi) -> Result<(), WifiError> {
    let access_points = wifi.scan().await?;
    _ = writeln!(serial, "{} access point(s)", access_points.len());
    for access_point in &access_points {
        _ = writeln!(serial, "  {access_point}");
    }
    Ok(())
}
