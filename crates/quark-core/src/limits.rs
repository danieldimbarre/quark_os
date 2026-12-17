//! Hard limits of the supported modules, taken from the Espressif datasheets.
//!
//! Only limits that the compiler cannot enforce by itself live here. Pins, DMA channels and
//! peripherals are limited by ownership: a board simply does not hand out what must not be used.
//! See `docs/hardware-limits.md` for the full list and the sources.

/// Bytes in one kibibyte.
pub const KIB: usize = 1024;
/// Bytes in one mebibyte.
pub const MIB: usize = 1024 * KIB;

/// Physical limits of one module (chip, flash and PSRAM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleLimits {
    /// Commercial name of the module.
    pub name: &'static str,
    /// Number of application cores.
    pub cores: u8,
    /// Maximum CPU clock.
    pub cpu_mhz: u16,
    /// Internal SRAM, shared by code in RAM, caches, statics, stacks and the heap.
    pub sram_bytes: usize,
    /// External PSRAM. Slower than SRAM and not usable for atomics on Xtensa.
    pub psram_bytes: usize,
    /// External flash.
    pub flash_bytes: usize,
}

impl ModuleLimits {
    /// Fails the build (in a `const` context) when a board reserves more SRAM than it may.
    ///
    /// Half of the SRAM is kept for radio code in RAM, caches, statics and stacks.
    pub const fn assert_heap_fits(&self, heap_bytes: usize) {
        assert!(
            heap_bytes <= self.sram_bytes / 2,
            "internal heap exceeds half of the SRAM"
        );
    }
}

/// ESP32-S3-WROOM-1-N16R8: dual-core Xtensa, quad flash, octal PSRAM.
pub const ESP32_S3_WROOM_1_N16R8: ModuleLimits = ModuleLimits {
    name: "ESP32-S3-WROOM-1-N16R8",
    cores: 2,
    cpu_mhz: 240,
    sram_bytes: 512 * KIB,
    psram_bytes: 8 * MIB,
    flash_bytes: 16 * MIB,
};

/// ESP32-C5-WROOM-1-N16R8: single-core RISC-V, quad flash, quad PSRAM.
pub const ESP32_C5_WROOM_1_N16R8: ModuleLimits = ModuleLimits {
    name: "ESP32-C5-WROOM-1-N16R8",
    cores: 1,
    cpu_mhz: 240,
    sram_bytes: 384 * KIB,
    psram_bytes: 8 * MIB,
    flash_bytes: 16 * MIB,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_heap_of_half_the_sram() {
        ESP32_S3_WROOM_1_N16R8.assert_heap_fits(256 * KIB);
    }

    #[test]
    #[should_panic(expected = "internal heap exceeds half of the SRAM")]
    fn rejects_a_heap_above_half_the_sram() {
        ESP32_S3_WROOM_1_N16R8.assert_heap_fits(256 * KIB + 1);
    }
}
