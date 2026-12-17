//! Flash regions, found through the partition table.

use embassy_embedded_hal::adapter::BlockingAsync;
use esp_bootloader_esp_idf::partitions::{
    self, DataPartitionSubType, FlashRegion, PARTITION_TABLE_MAX_LEN, PartitionType,
};
use esp_hal::{
    Blocking,
    flash::{Config, ConfigError, Flash},
    peripherals::FLASH,
};
use static_cell::StaticCell;

/// Flash region of the settings: the `nvs` partition.
///
/// A write or an erase stops the whole program until the flash is done, up to 500 ms.
pub type SettingsFlash = BlockingAsync<FlashRegion<'static, 'static>>;

/// Why a flash region is not available.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// The flash chip was not recognized.
    #[error("flash not recognized: {0}")]
    Flash(#[from] ConfigError),
    /// The partition table is missing or damaged.
    #[error("partition table: {0}")]
    Table(#[from] partitions::Error),
    /// The table has no `nvs` partition.
    #[error("no nvs partition")]
    Missing,
}

/// Takes the flash and returns the settings region.
///
/// # Errors
///
/// Fails when the flash or its partition table cannot be read.
///
/// # Panics
///
/// Panics if called twice, which ownership of `FLASH` prevents.
pub fn settings_flash(flash: FLASH<'static>) -> Result<SettingsFlash, StorageError> {
    static DRIVER: StaticCell<Flash<'static, Blocking>> = StaticCell::new();
    let driver = DRIVER.init(Flash::new(flash, Config::default())?);

    let mut table = [0; PARTITION_TABLE_MAX_LEN];
    let nvs = partitions::read_partition_table(driver, &mut table)?
        .find_partition(PartitionType::Data(DataPartitionSubType::Nvs))?
        .ok_or(StorageError::Missing)?;
    Ok(BlockingAsync::new(nvs.as_flash_region(driver)?))
}
