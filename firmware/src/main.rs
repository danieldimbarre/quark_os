//! QuarkOS firmware entry point.
//!
//! Only composition happens here: bring the board up, build the services, spawn the tasks.

#![no_std]
#![no_main]

mod boot_report;
mod services;
mod tasks;

use embassy_executor::Spawner;
use esp_backtrace as _;
use quark_bsp::Board;
use quark_radio::wifi::Wifi;

use crate::services::Services;

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal::main]
async fn main(spawner: Spawner) {
    let board = Board::init();
    boot_report::log(&board);

    let wifi = match Wifi::new(board.wifi) {
        Ok((wifi, runners)) => {
            for runner in runners {
                match tasks::network(runner) {
                    Ok(task) => spawner.spawn(task),
                    Err(error) => log::error!("network task not started: {error}"),
                }
            }
            Some(wifi)
        }
        Err(error) => {
            log::error!("wifi unavailable: {error}");
            None
        }
    };

    let services = Services::new(wifi, board.flash, board.psram.size());
    match tasks::console(board.serial, services) {
        Ok(task) => spawner.spawn(task),
        Err(error) => log::error!("console task not started: {error}"),
    }
}
