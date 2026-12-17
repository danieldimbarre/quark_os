//! ESP32-S3-WROOM-1-N16R8.
//!
//! Pins that are not handed out:
//!
//! - GPIO0, GPIO3, GPIO45, GPIO46: strapping pins, they select the boot mode and flash voltage.
//! - GPIO19, GPIO20: USB D- and D+.
//! - GPIO35, GPIO36, GPIO37: wired to the octal PSRAM inside the module.
//!
//! GPIO43 prints the ROM boot log on every reset. GPIO1 to GPIO18 are driven for
//! 60 us at power-up: keep them away from relays and transmitters.

use esp_hal::{
    peripherals::{
        FLASH, GPIO1, GPIO2, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO10, GPIO11, GPIO12,
        GPIO13, GPIO14, GPIO15, GPIO16, GPIO17, GPIO18, GPIO21, GPIO38, GPIO39, GPIO40, GPIO41,
        GPIO42, GPIO43, GPIO44, GPIO47, GPIO48, WIFI,
    },
    psram::{Psram, PsramConfig, PsramMode},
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
    pub gpio1: GPIO1<'static>,
    pub gpio2: GPIO2<'static>,
    pub gpio4: GPIO4<'static>,
    pub gpio5: GPIO5<'static>,
    pub gpio6: GPIO6<'static>,
    pub gpio7: GPIO7<'static>,
    pub gpio8: GPIO8<'static>,
    pub gpio9: GPIO9<'static>,
    pub gpio10: GPIO10<'static>,
    pub gpio11: GPIO11<'static>,
    pub gpio12: GPIO12<'static>,
    pub gpio13: GPIO13<'static>,
    pub gpio14: GPIO14<'static>,
    pub gpio15: GPIO15<'static>,
    pub gpio16: GPIO16<'static>,
    pub gpio17: GPIO17<'static>,
    pub gpio18: GPIO18<'static>,
    pub gpio21: GPIO21<'static>,
    pub gpio38: GPIO38<'static>,
    pub gpio39: GPIO39<'static>,
    pub gpio40: GPIO40<'static>,
    pub gpio41: GPIO41<'static>,
    pub gpio42: GPIO42<'static>,
    pub gpio43: GPIO43<'static>,
    pub gpio44: GPIO44<'static>,
    pub gpio47: GPIO47<'static>,
    pub gpio48: GPIO48<'static>,
}

impl Board {
    /// Limits of the module soldered on this board.
    pub const LIMITS: ModuleLimits = limits::ESP32_S3_WROOM_1_N16R8;

    /// Brings the board up. Must be called once, first thing in `main`.
    pub fn init() -> Self {
        let p = esp_hal::init(system::config());
        let serial = serial::init(p.USB_DEVICE, p.GPIO20, p.GPIO19);
        let psram = Psram::new(
            p.PSRAM,
            PsramConfig {
                mode: PsramMode::OctalSpi,
                ..Default::default()
            },
        );
        system::start(p.TIMG0);

        Self {
            serial,
            flash: p.FLASH,
            wifi: p.WIFI,
            psram: PsramArena::new(psram),
            pins: FreePins {
                gpio1: p.GPIO1,
                gpio2: p.GPIO2,
                gpio4: p.GPIO4,
                gpio5: p.GPIO5,
                gpio6: p.GPIO6,
                gpio7: p.GPIO7,
                gpio8: p.GPIO8,
                gpio9: p.GPIO9,
                gpio10: p.GPIO10,
                gpio11: p.GPIO11,
                gpio12: p.GPIO12,
                gpio13: p.GPIO13,
                gpio14: p.GPIO14,
                gpio15: p.GPIO15,
                gpio16: p.GPIO16,
                gpio17: p.GPIO17,
                gpio18: p.GPIO18,
                gpio21: p.GPIO21,
                gpio38: p.GPIO38,
                gpio39: p.GPIO39,
                gpio40: p.GPIO40,
                gpio41: p.GPIO41,
                gpio42: p.GPIO42,
                gpio43: p.GPIO43,
                gpio44: p.GPIO44,
                gpio47: p.GPIO47,
                gpio48: p.GPIO48,
            },
        }
    }
}
