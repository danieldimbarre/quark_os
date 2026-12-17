//! Settings kept in flash, as typed keys in a log-structured store that spreads wear.

use core::ops::RangeInclusive;

use embedded_storage_async::nor_flash::MultiwriteNorFlash;
use sequential_storage::{
    Error as StoreError,
    cache::{Cache, Uncached},
    map::{MapConfig, MapStorage},
};

/// Room for the largest stored item, its key and the padding to whole flash words.
const BUFFER_BYTES: usize = 32;

/// A setting the firmware knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Time a Wi-Fi scan listens on each channel, in milliseconds.
    WifiDwellMs,
}

impl Key {
    /// Every setting, in the order they are listed.
    pub const ALL: &[Self] = &[Self::WifiDwellMs];

    /// Name typed on the console.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::WifiDwellMs => "wifi.dwell_ms",
        }
    }

    /// The setting with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|key| key.name() == name)
    }

    /// Value used while nothing is stored.
    #[must_use]
    pub const fn default_value(self) -> u16 {
        match self {
            // As in ESP-IDF. The 20 ms default of `esp-radio` can miss access points.
            Self::WifiDwellMs => 120,
        }
    }

    /// Values the setting accepts.
    #[must_use]
    pub const fn range(self) -> RangeInclusive<u16> {
        match self {
            // Above 1500 ms a scan can drop an ongoing connection.
            Self::WifiDwellMs => 20..=1500,
        }
    }

    /// Identifier in flash. Never reuse one for another setting.
    const fn id(self) -> u8 {
        match self {
            Self::WifiDwellMs => 1,
        }
    }
}

/// Failure of the settings store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    /// The value is not one the setting accepts.
    #[error("the value must be between {min} and {max}")]
    OutOfRange {
        /// Smallest accepted value.
        min: u16,
        /// Largest accepted value.
        max: u16,
    },
    /// The flash region cannot hold a store.
    #[error("the settings region is too small")]
    Region,
    /// The flash did not read, write or erase.
    #[error("flash failed")]
    Flash,
}

type Store<S> = MapStorage<u8, S, Cache<Uncached, Uncached, Uncached, u8>>;

/// Owner of the settings region. A region that cannot be understood is erased, which brings back
/// the defaults.
pub struct Settings<S: MultiwriteNorFlash> {
    store: Store<S>,
    was_reset: bool,
}

impl<S: MultiwriteNorFlash> Settings<S> {
    /// Uses all of `flash`. Nothing is read or written yet.
    ///
    /// # Errors
    ///
    /// Fails when the region is smaller than two sectors or does not end on a sector.
    pub fn new(flash: S) -> Result<Self, SettingsError> {
        let end = u32::try_from(flash.capacity()).map_err(|_| SettingsError::Region)?;
        let config = MapConfig::try_new(0..end).map_err(|_| SettingsError::Region)?;
        Ok(Self {
            store: MapStorage::new(flash, config, Cache::new_uncached()),
            was_reset: false,
        })
    }

    /// The stored value, or the default when there is none.
    ///
    /// # Errors
    ///
    /// Fails when the flash does.
    pub async fn get(&mut self, key: Key) -> Result<u16, SettingsError> {
        let mut buffer = [0; BUFFER_BYTES];
        match self.store.fetch_item::<u16>(&mut buffer, &key.id()).await {
            // A firmware with another range may have written it.
            Ok(Some(value)) if key.range().contains(&value) => Ok(value),
            Ok(_) => Ok(key.default_value()),
            Err(error) => {
                self.recover(error).await?;
                Ok(key.default_value())
            }
        }
    }

    /// Stores a value. Nothing is written when it is already the current one.
    ///
    /// # Errors
    ///
    /// Fails when the value is out of range or the flash fails.
    pub async fn set(&mut self, key: Key, value: u16) -> Result<(), SettingsError> {
        let range = key.range();
        if !range.contains(&value) {
            return Err(SettingsError::OutOfRange {
                min: *range.start(),
                max: *range.end(),
            });
        }
        if self.get(key).await? == value {
            return Ok(());
        }
        let mut buffer = [0; BUFFER_BYTES];
        if let Err(error) = self.store.store_item(&mut buffer, &key.id(), &value).await {
            self.recover(error).await?;
            self.store
                .store_item(&mut buffer, &key.id(), &value)
                .await
                .map_err(|_| SettingsError::Flash)?;
        }
        Ok(())
    }

    /// Forgets every stored value.
    ///
    /// # Errors
    ///
    /// Fails when the flash does.
    pub async fn erase(&mut self) -> Result<(), SettingsError> {
        self.store
            .erase_all()
            .await
            .map_err(|_| SettingsError::Flash)
    }

    /// Whether an unreadable region was erased since the last call.
    pub fn take_reset(&mut self) -> bool {
        core::mem::take(&mut self.was_reset)
    }

    async fn recover(&mut self, error: StoreError<S::Error>) -> Result<(), SettingsError> {
        match error {
            // A few small keys cannot fill the region, so `FullStorage` also means it holds data
            // that is not a store: random bytes read as empty but take no new item.
            StoreError::FullStorage
            | StoreError::Corrupted { .. }
            | StoreError::SerializationError(_) => {
                self.erase().await?;
                self.was_reset = true;
                Ok(())
            }
            _ => Err(SettingsError::Flash),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::{
        pin::pin,
        task::{Context, Poll, Waker},
    };

    use embedded_storage_async::nor_flash::{
        ErrorType, NorFlash, NorFlashError, NorFlashErrorKind, ReadNorFlash,
    };

    use super::*;

    const SECTOR: usize = 4096;

    /// NOR flash in RAM: a write can only clear bits.
    struct Ram {
        bytes: [u8; 2 * SECTOR],
        writes: usize,
    }

    impl Ram {
        fn erased() -> Self {
            Self {
                bytes: [0xff; 2 * SECTOR],
                writes: 0,
            }
        }
    }

    #[derive(Debug)]
    struct OutOfBounds;

    impl NorFlashError for OutOfBounds {
        fn kind(&self) -> NorFlashErrorKind {
            NorFlashErrorKind::OutOfBounds
        }
    }

    impl ErrorType for Ram {
        type Error = OutOfBounds;
    }

    impl ReadNorFlash for Ram {
        const READ_SIZE: usize = 1;

        async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), OutOfBounds> {
            let start = offset as usize;
            let source = self.bytes.get(start..start + bytes.len());
            bytes.copy_from_slice(source.ok_or(OutOfBounds)?);
            Ok(())
        }

        fn capacity(&self) -> usize {
            self.bytes.len()
        }
    }

    impl NorFlash for Ram {
        const WRITE_SIZE: usize = 4;
        const ERASE_SIZE: usize = SECTOR;

        async fn erase(&mut self, from: u32, to: u32) -> Result<(), OutOfBounds> {
            let range = self.bytes.get_mut(from as usize..to as usize);
            range.ok_or(OutOfBounds)?.fill(0xff);
            Ok(())
        }

        async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), OutOfBounds> {
            let start = offset as usize;
            let target = self.bytes.get_mut(start..start + bytes.len());
            for (stored, new) in target.ok_or(OutOfBounds)?.iter_mut().zip(bytes) {
                *stored &= new;
            }
            self.writes += 1;
            Ok(())
        }
    }

    impl MultiwriteNorFlash for Ram {}

    /// The futures of a RAM flash never wait.
    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        let mut future = pin!(future);
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }

    const KEY: Key = Key::WifiDwellMs;

    fn open(ram: &mut Ram) -> Settings<&mut Ram> {
        Settings::new(ram).unwrap()
    }

    #[test]
    fn an_empty_region_gives_the_defaults_without_writing() {
        let mut ram = Ram::erased();
        assert_eq!(block_on(open(&mut ram).get(KEY)), Ok(KEY.default_value()));
        assert_eq!(ram.writes, 0);
    }

    #[test]
    fn a_value_survives_a_restart() {
        let mut ram = Ram::erased();
        block_on(open(&mut ram).set(KEY, 300)).unwrap();
        assert_eq!(block_on(open(&mut ram).get(KEY)), Ok(300));
    }

    #[test]
    fn writes_only_when_the_value_changes() {
        let mut ram = Ram::erased();
        block_on(open(&mut ram).set(KEY, KEY.default_value())).unwrap();
        assert_eq!(ram.writes, 0);

        block_on(open(&mut ram).set(KEY, 300)).unwrap();
        let writes = ram.writes;
        block_on(open(&mut ram).set(KEY, 300)).unwrap();
        assert_eq!(ram.writes, writes);
    }

    #[test]
    fn rejects_a_value_out_of_range() {
        let mut ram = Ram::erased();
        let expected = Err(SettingsError::OutOfRange { min: 20, max: 1500 });
        assert_eq!(block_on(open(&mut ram).set(KEY, 19)), expected);
        assert_eq!(block_on(open(&mut ram).set(KEY, 1501)), expected);
        assert_eq!(ram.writes, 0);
    }

    #[test]
    fn a_corrupted_region_falls_back_to_the_defaults() {
        let mut ram = Ram::erased();
        let mut noise = 0x2545_f491_u32;
        for byte in &mut ram.bytes {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            *byte = noise.to_le_bytes()[0];
        }

        let mut settings = open(&mut ram);
        assert_eq!(block_on(settings.get(KEY)), Ok(KEY.default_value()));
        block_on(settings.set(KEY, 300)).unwrap();
        assert!(settings.take_reset());
        assert!(!settings.take_reset());
        assert_eq!(block_on(settings.get(KEY)), Ok(300));
    }

    #[test]
    fn erase_brings_back_the_defaults() {
        let mut ram = Ram::erased();
        let mut settings = open(&mut ram);
        block_on(settings.set(KEY, 300)).unwrap();
        block_on(settings.erase()).unwrap();
        assert_eq!(block_on(settings.get(KEY)), Ok(KEY.default_value()));
    }

    #[test]
    fn needs_two_sectors() {
        struct Small;
        impl ErrorType for Small {
            type Error = OutOfBounds;
        }
        impl ReadNorFlash for Small {
            const READ_SIZE: usize = 1;
            async fn read(&mut self, _: u32, _: &mut [u8]) -> Result<(), OutOfBounds> {
                Err(OutOfBounds)
            }
            fn capacity(&self) -> usize {
                SECTOR
            }
        }
        impl NorFlash for Small {
            const WRITE_SIZE: usize = 4;
            const ERASE_SIZE: usize = SECTOR;
            async fn erase(&mut self, _: u32, _: u32) -> Result<(), OutOfBounds> {
                Err(OutOfBounds)
            }
            async fn write(&mut self, _: u32, _: &[u8]) -> Result<(), OutOfBounds> {
                Err(OutOfBounds)
            }
        }
        impl MultiwriteNorFlash for Small {}

        assert_eq!(Settings::new(Small).err(), Some(SettingsError::Region));
    }

    #[test]
    fn names_are_found() {
        for &key in Key::ALL {
            assert_eq!(Key::from_name(key.name()), Some(key));
            assert!(key.range().contains(&key.default_value()));
        }
        assert_eq!(Key::from_name("wifi.password"), None);
    }
}
