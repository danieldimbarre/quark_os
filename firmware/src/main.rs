//! QuarkOS firmware entry point.
//!
//! Only composition happens here: bring the board up, build the services, spawn the tasks.

#![no_std]
#![no_main]

mod boot_report;
mod tasks;

use embassy_executor::Spawner;
use esp_backtrace as _;
use quark_bsp::Board;

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal::main]
async fn main(spawner: Spawner) {
    let board = Board::init();
    boot_report::log(&board);

    match tasks::console(board.serial, board.wifi, board.flash, board.psram.size()) {
        Ok(task) => spawner.spawn(task),
        Err(error) => log::error!("console task not started: {error}"),
    }
}
