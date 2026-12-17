//! Board support package.
//!
//! Every board module exports the same two items, so the rest of the firmware never names a chip:
//!
//! - `Board`: the peripherals the firmware may use, plus `LIMITS` and `init()`.
//! - `FreePins`: the GPIOs that are safe to wire. Pins taken by flash, PSRAM, USB or boot
//!   configuration are left out, so using them does not compile.

#![no_std]

mod memory;
mod serial;
mod storage;
mod system;

#[cfg(all(feature = "board-s3-n16r8", feature = "board-c5-n16r8"))]
compile_error!("select exactly one `board-*` feature");

cfg_select! {
    feature = "board-s3-n16r8" => {
        #[path = "boards/s3_n16r8.rs"]
        mod board;
    }
    feature = "board-c5-n16r8" => {
        #[path = "boards/c5_n16r8.rs"]
        mod board;
    }
    _ => {
        compile_error!("select a board, for example with `cargo xtask build --board s3-n16r8`");
    }
}

pub use board::{Board, FreePins};
pub use memory::PsramArena;
pub use serial::Serial;
pub use storage::{SettingsFlash, StorageError, settings_flash};
