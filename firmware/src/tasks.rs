//! Embassy tasks. The console task owns the services and runs what the serial port asks.

use core::fmt::Write as _;

use embassy_time::{Duration, Timer};
use esp_hal::system::software_reset;
use log::info;
use quark_bsp::Serial;
use quark_core::console::{Command, ERROR_PREFIX, Input, LineEditor, OK};
use quark_radio::wifi::NetRunner;

use crate::services::{Failure, Services};

/// How often the serial port is read and the services are looked after. Also bounds how fast a
/// flood of input is processed.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Moves the packets of one network stack.
#[embassy_executor::task(pool_size = quark_radio::wifi::NETWORKS)]
pub async fn network(runner: NetRunner) {
    runner.run().await;
}

/// Reads commands from the serial port and runs them.
#[embassy_executor::task]
pub async fn console(mut serial: Serial, mut services: Services) {
    let mut editor = LineEditor::default();
    let mut received = [0; 64];
    info!("console ready, type `help`");

    loop {
        Timer::after(POLL_INTERVAL).await;
        services.tick(&mut serial).await;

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
