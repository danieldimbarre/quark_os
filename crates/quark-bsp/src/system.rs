//! Start-up steps shared by every board.

use esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE;
use esp_hal::{clock::CpuClock, peripherals::TIMG0, ram, timer::timg::TimerGroup};
use quark_core::limits::KIB;

/// Heap taken from regular SRAM, on top of the memory reclaimed from the bootloader.
const EXTRA_HEAP_BYTES: usize = 64 * KIB;

/// Internal heap. Only the radio stack may allocate from it.
pub(crate) const HEAP_BYTES: usize = RECLAIMED_MEMORY_SIZE + EXTRA_HEAP_BYTES;

const _: () = crate::Board::LIMITS.assert_heap_fits(HEAP_BYTES);

/// Runs the CPU at the maximum clock, which the radio requires on some chips.
pub(crate) fn config() -> esp_hal::Config {
    esp_hal::Config::default().with_cpu_clock(CpuClock::max())
}

/// Creates the heap and starts the scheduler that drives Embassy and the radio.
pub(crate) fn start(timer: TIMG0<'static>) {
    esp_alloc::heap_allocator!(#[ram(reclaimed)] size: RECLAIMED_MEMORY_SIZE);
    esp_alloc::heap_allocator!(size: EXTRA_HEAP_BYTES);
    esp_rtos::start(TimerGroup::new(timer).timer0);
}
