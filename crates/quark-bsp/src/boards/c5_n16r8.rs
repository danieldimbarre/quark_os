//! ESP32-C5-WROOM-1-N16R8. Compile-checked only, not yet run on hardware.
//!
//! Pins that are not handed out:
//!
//! - GPIO2, GPIO3, GPIO7, GPIO25, GPIO26, GPIO27, GPIO28: strapping pins.
//! - GPIO13, GPIO14: USB D- and D+.
//! - GPIO15: chip select of the PSRAM.
//!
//! GPIO11 prints the ROM boot log on every reset.

use esp_hal::{
    peripherals::{
        FLASH, GPIO0, GPIO1, GPIO4, GPIO5, GPIO6, GPIO8, GPIO9, GPIO10, GPIO11, GPIO12, GPIO23,
        GPIO24, WIFI,
    },
    psram::{Psram, PsramConfig},
};
use quark_core::limits::{self, ModuleLimits};

use crate::{memory::PsramArena, serial, serial::Serial, system};

/// Peripherals the firmware may use on this board.
pub struct Board {
    /// Serial port over USB. The logger is already installed on it.
    pub serial: Serial,
    /// External flash, shared by the program and the partitions.
    pub flash: FLASH<'static>,
    /// Wi-Fi radio. Shares the antenna with Bluetooth.
    pub wifi: WIFI<'static>,
    /// External RAM, not part of the heap.
    pub psram: PsramArena,
    /// GPIOs that are safe to wire.
    pub pins: FreePins,
}

/// GPIOs that are safe to wire.
#[expect(missing_docs, reason = "fields are named after the pins")]
pub struct FreePins {
    pub gpio0: GPIO0<'static>,
    pub gpio1: GPIO1<'static>,
    pub gpio4: GPIO4<'static>,
    pub gpio5: GPIO5<'static>,
    pub gpio6: GPIO6<'static>,
    pub gpio8: GPIO8<'static>,
    pub gpio9: GPIO9<'static>,
    pub gpio10: GPIO10<'static>,
    pub gpio11: GPIO11<'static>,
    pub gpio12: GPIO12<'static>,
    pub gpio23: GPIO23<'static>,
    pub gpio24: GPIO24<'static>,
}

impl Board {
    /// Limits of the module soldered on this board.
    pub const LIMITS: ModuleLimits = limits::ESP32_C5_WROOM_1_N16R8;

    /// Brings the board up. Must be called once, first thing in `main`.
    pub fn init() -> Self {
        let p = esp_hal::init(system::config());
        let serial = serial::init(p.USB_DEVICE, p.GPIO14, p.GPIO13);
        let psram = Psram::new(p.PSRAM, PsramConfig::default());
        system::start(p.TIMG0);

        Self {
            serial,
            flash: p.FLASH,
            wifi: p.WIFI,
            psram: PsramArena::new(psram),
            pins: FreePins {
                gpio0: p.GPIO0,
                gpio1: p.GPIO1,
                gpio4: p.GPIO4,
                gpio5: p.GPIO5,
                gpio6: p.GPIO6,
                gpio8: p.GPIO8,
                gpio9: p.GPIO9,
                gpio10: p.GPIO10,
                gpio11: p.GPIO11,
                gpio12: p.GPIO12,
                gpio23: p.GPIO23,
                gpio24: p.GPIO24,
            },
        }
    }
}
