//! Boot report: what the firmware expects from the module and what it found.

use log::{info, warn};
use quark_bsp::Board;

/// Logs the limits of the board and warns when the hardware does not match them.
pub fn log(board: &Board) {
    let limits = Board::LIMITS;
    info!(
        "QuarkOS {} on {}: {} core(s) at {} MHz",
        env!("CARGO_PKG_VERSION"),
        limits.name,
        limits.cores,
        limits.cpu_mhz
    );
    info!("heap: {} bytes free", esp_alloc::HEAP.free());

    let psram = board.psram.size();
    if psram == limits.psram_bytes {
        info!("psram: {psram} bytes");
    } else {
        warn!(
            "psram: found {psram} bytes, expected {}",
            limits.psram_bytes
        );
    }
}
