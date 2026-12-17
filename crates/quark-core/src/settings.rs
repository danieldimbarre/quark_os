//! Settings kept in flash, as typed keys in a log-structured store that spreads wear.

use core::ops::RangeInclusive;

use embedded_storage_async::nor_flash::MultiwriteNorFlash;
use heapless::{String, Vec};
use sequential_storage::{
    Error as StoreError,
    cache::{Cache, Uncached},
    map::{MapConfig, MapStorage},
};

use crate::wifi::MacAddress;

/// Longest text a setting holds, in bytes.
pub const MAX_TEXT: usize = 64;
/// Room for the largest stored item, its key and the padding to whole flash words.
const BUFFER_BYTES: usize = 128;

/// Value of a text setting. Empty while it is not set.
pub type TextValue = String<MAX_TEXT>;

/// Bytes of a stored value.
type Stored = Vec<u8, MAX_TEXT>;

/// A setting that holds a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKey {
    /// Time a Wi-Fi scan listens on each channel, in milliseconds.
    WifiDwellMs,
    /// Channel of the network the board runs.
    ApChannel,
    /// Deauthentication frames within ten seconds that the monitor warns about.
    DeauthFrames,
    /// Channel of the ESP-NOW link. Both boards use the same.
    EspNowChannel,
}

impl NumberKey {
    /// Value used while nothing is stored.
    #[must_use]
    pub const fn default_value(self) -> u16 {
        match self {
            // As in ESP-IDF. The 20 ms default of `esp-radio` can miss access points.
            Self::WifiDwellMs => 120,
            Self::ApChannel => 1,
            // A device joining or leaving causes one or two.
            Self::DeauthFrames => 10,
            Self::EspNowChannel => 1,
        }
    }

    /// Values the setting accepts.
    #[must_use]
    pub const fn range(self) -> RangeInclusive<u16> {
        match self {
            // Above 1500 ms a scan can drop an ongoing connection.
            Self::WifiDwellMs => 20..=1500,
            // Allowed in every country.
            Self::ApChannel => 1..=11,
            Self::DeauthFrames => 1..=1000,
            Self::EspNowChannel => 1..=13,
        }
    }
}

/// A setting that holds a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKey {
    /// Name of the network to join.
    WifiSsid,
    /// Password of that network. Not set for an open one.
    WifiPassword,
    /// Name of the network the board runs. Not set for one made from its address.
    ApSsid,
    /// Password of the network the board runs. Required: it is never open.
    ApPassword,
    /// Address of the board at the other end of the ESP-NOW link.
    EspNowPeer,
    /// Key both boards encrypt the ESP-NOW link with.
    EspNowKey,
}

impl TextKey {
    /// Accepted lengths, in bytes.
    #[must_use]
    pub const fn length(self) -> RangeInclusive<usize> {
        match self {
            Self::WifiSsid | Self::ApSsid => 1..=32,
            // WPA2 and WPA3 passphrases.
            Self::WifiPassword | Self::ApPassword => 8..=63,
            Self::EspNowPeer => 17..=17,
            Self::EspNowKey => 16..=16,
        }
    }
}

/// Any setting, as named on the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A number.
    Number(NumberKey),
    /// A text.
    Text(TextKey),
}

impl Key {
    /// Every setting, in the order they are listed.
    pub const ALL: &[Self] = &[
        Self::Number(NumberKey::WifiDwellMs),
        Self::Text(TextKey::WifiSsid),
        Self::Text(TextKey::WifiPassword),
        Self::Text(TextKey::ApSsid),
        Self::Text(TextKey::ApPassword),
        Self::Number(NumberKey::ApChannel),
        Self::Number(NumberKey::DeauthFrames),
        Self::Text(TextKey::EspNowPeer),
        Self::Text(TextKey::EspNowKey),
        Self::Number(NumberKey::EspNowChannel),
    ];

    /// Name typed on the console.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Number(NumberKey::WifiDwellMs) => "wifi.dwell_ms",
            Self::Text(TextKey::WifiSsid) => "wifi.ssid",
            Self::Text(TextKey::WifiPassword) => "wifi.password",
            Self::Text(TextKey::ApSsid) => "ap.ssid",
            Self::Text(TextKey::ApPassword) => "ap.password",
            Self::Number(NumberKey::ApChannel) => "ap.channel",
            Self::Number(NumberKey::DeauthFrames) => "deauth.frames",
            Self::Text(TextKey::EspNowPeer) => "espnow.peer",
            Self::Text(TextKey::EspNowKey) => "espnow.key",
            Self::Number(NumberKey::EspNowChannel) => "espnow.channel",
        }
    }

    /// The setting with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|key| key.name() == name)
    }

    /// Whether the value must never be shown.
    #[must_use]
    pub const fn is_secret(self) -> bool {
        matches!(
            self,
            Self::Text(TextKey::WifiPassword | TextKey::ApPassword | TextKey::EspNowKey)
        )
    }

    /// Identifier in flash. Never reuse one for another setting.
    const fn id(self) -> u8 {
        match self {
            Self::Number(NumberKey::WifiDwellMs) => 1,
            Self::Text(TextKey::WifiSsid) => 2,
            Self::Text(TextKey::WifiPassword) => 3,
            Self::Text(TextKey::ApSsid) => 4,
            Self::Text(TextKey::ApPassword) => 5,
            Self::Number(NumberKey::ApChannel) => 6,
            Self::Number(NumberKey::DeauthFrames) => 7,
            Self::Text(TextKey::EspNowPeer) => 8,
            Self::Text(TextKey::EspNowKey) => 9,
            Self::Number(NumberKey::EspNowChannel) => 10,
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
    /// The setting takes a number and got something else.
    #[error("the value is not a number from 0 to 65535")]
    NotANumber,
    /// The setting takes the address of a device.
    #[error("the value must be a device address like AA:BB:CC:DD:EE:FF")]
    NotAnAddress,
    /// The text is too short or too long.
    #[error("the value must have {min} to {max} bytes")]
    Length {
        /// Fewest bytes accepted.
        min: usize,
        /// Most bytes accepted.
        max: usize,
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

    /// The stored number, or the default when there is none.
    ///
    /// # Errors
    ///
    /// Fails when the flash does.
    pub async fn number(&mut self, key: NumberKey) -> Result<u16, SettingsError> {
        let stored = self.fetch(Key::Number(key)).await?;
        let value = stored
            .and_then(|bytes| <[u8; 2]>::try_from(bytes.as_slice()).ok())
            .map(u16::from_le_bytes)
            // A firmware with another range may have written it.
            .filter(|value| key.range().contains(value));
        Ok(value.unwrap_or(key.default_value()))
    }

    /// The stored text, empty when there is none.
    ///
    /// # Errors
    ///
    /// Fails when the flash does.
    pub async fn text(&mut self, key: TextKey) -> Result<TextValue, SettingsError> {
        let stored = self.fetch(Key::Text(key)).await?;
        let value = stored
            .filter(|bytes| key.length().contains(&bytes.len()))
            .and_then(|bytes| String::from_utf8(bytes).ok());
        Ok(value.unwrap_or_default())
    }

    /// Stores a value written as text. Nothing is written when it is already the current one.
    ///
    /// # Errors
    ///
    /// Fails when the setting does not accept the value or the flash fails.
    pub async fn set(&mut self, key: Key, value: &str) -> Result<(), SettingsError> {
        match key {
            Key::Number(number) => {
                let value: u16 = value
                    .trim_ascii()
                    .parse()
                    .map_err(|_| SettingsError::NotANumber)?;
                let range = number.range();
                if !range.contains(&value) {
                    return Err(SettingsError::OutOfRange {
                        min: *range.start(),
                        max: *range.end(),
                    });
                }
                if self.number(number).await? == value {
                    return Ok(());
                }
                self.store(key, &value.to_le_bytes()).await
            }
            Key::Text(text) => {
                let length = text.length();
                if !length.contains(&value.len()) {
                    return Err(SettingsError::Length {
                        min: *length.start(),
                        max: *length.end(),
                    });
                }
                if text == TextKey::EspNowPeer
                    && !MacAddress::parse(value).is_some_and(MacAddress::is_device)
                {
                    return Err(SettingsError::NotAnAddress);
                }
                if self.text(text).await? == value {
                    return Ok(());
                }
                self.store(key, value.as_bytes()).await
            }
        }
    }

    /// Brings one setting back to its default.
    ///
    /// # Errors
    ///
    /// Fails when the flash does.
    pub async fn unset(&mut self, key: Key) -> Result<(), SettingsError> {
        if self.fetch(key).await?.is_none() {
            return Ok(());
        }
        let mut buffer = [0; BUFFER_BYTES];
        match self.store.remove_item(&mut buffer, &key.id()).await {
            Ok(()) => Ok(()),
            Err(error) => self.recover(error).await,
        }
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

    async fn fetch(&mut self, key: Key) -> Result<Option<Stored>, SettingsError> {
        let mut buffer = [0; BUFFER_BYTES];
        match self.store.fetch_item::<&[u8]>(&mut buffer, &key.id()).await {
            // Something longer than any value is not one of ours.
            Ok(stored) => Ok(stored.and_then(|bytes| Stored::from_slice(bytes).ok())),
            Err(error) => {
                self.recover(error).await?;
                Ok(None)
            }
        }
    }

    async fn store(&mut self, key: Key, value: &[u8]) -> Result<(), SettingsError> {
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

    async fn recover(&mut self, error: StoreError<S::Error>) -> Result<(), SettingsError> {
        match error {
            // A few small values cannot fill the region, so `FullStorage` also means it holds data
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

    const DWELL: NumberKey = NumberKey::WifiDwellMs;
    const KEY: Key = Key::Number(DWELL);
    const SSID: Key = Key::Text(TextKey::WifiSsid);
    const PASSWORD: Key = Key::Text(TextKey::WifiPassword);

    fn open(ram: &mut Ram) -> Settings<&mut Ram> {
        Settings::new(ram).unwrap()
    }

    fn number(ram: &mut Ram) -> u16 {
        block_on(open(ram).number(DWELL)).unwrap()
    }

    fn text(ram: &mut Ram, key: TextKey) -> TextValue {
        block_on(open(ram).text(key)).unwrap()
    }

    fn set(ram: &mut Ram, key: Key, value: &str) -> Result<(), SettingsError> {
        block_on(open(ram).set(key, value))
    }

    #[test]
    fn an_empty_region_gives_the_defaults_without_writing() {
        let mut ram = Ram::erased();
        assert_eq!(number(&mut ram), DWELL.default_value());
        assert_eq!(text(&mut ram, TextKey::WifiSsid), "");
        block_on(open(&mut ram).unset(SSID)).unwrap();
        assert_eq!(ram.writes, 0);
    }

    #[test]
    fn values_survive_a_restart() {
        let mut ram = Ram::erased();
        set(&mut ram, KEY, "300").unwrap();
        set(&mut ram, SSID, "My phone ").unwrap();
        set(&mut ram, PASSWORD, "correct horse battery").unwrap();
        assert_eq!(number(&mut ram), 300);
        assert_eq!(text(&mut ram, TextKey::WifiSsid), "My phone ");
        assert_eq!(
            text(&mut ram, TextKey::WifiPassword),
            "correct horse battery"
        );
    }

    #[test]
    fn writes_only_when_a_value_changes() {
        let mut ram = Ram::erased();
        set(&mut ram, KEY, "120").unwrap();
        assert_eq!(ram.writes, 0);

        set(&mut ram, KEY, "300").unwrap();
        set(&mut ram, SSID, "lab").unwrap();
        let writes = ram.writes;
        set(&mut ram, KEY, " 300 ").unwrap();
        set(&mut ram, SSID, "lab").unwrap();
        assert_eq!(ram.writes, writes);
    }

    #[test]
    fn rejects_values_a_setting_does_not_take() {
        let mut ram = Ram::erased();
        let range = Err(SettingsError::OutOfRange { min: 20, max: 1500 });
        assert_eq!(set(&mut ram, KEY, "19"), range);
        assert_eq!(set(&mut ram, KEY, "1501"), range);
        for value in ["fast", "-1", "65536", "1 2"] {
            assert_eq!(set(&mut ram, KEY, value), Err(SettingsError::NotANumber));
        }
        assert_eq!(
            set(&mut ram, SSID, "a network name of thirty-three by"),
            Err(SettingsError::Length { min: 1, max: 32 })
        );
        assert_eq!(
            set(&mut ram, PASSWORD, "short"),
            Err(SettingsError::Length { min: 8, max: 63 })
        );
        assert_eq!(ram.writes, 0);
    }

    #[test]
    fn takes_only_a_device_as_peer() {
        let mut ram = Ram::erased();
        let peer = Key::Text(TextKey::EspNowPeer);
        for value in [
            "not an address!!!",
            "FF:FF:FF:FF:FF:FF",
            "01:00:5E:00:00:01",
        ] {
            assert_eq!(set(&mut ram, peer, value), Err(SettingsError::NotAnAddress));
        }
        assert_eq!(ram.writes, 0);
        set(&mut ram, peer, "A0:85:E3:EA:6F:F8").unwrap();
    }

    #[test]
    fn unset_brings_back_one_default() {
        let mut ram = Ram::erased();
        set(&mut ram, KEY, "300").unwrap();
        set(&mut ram, PASSWORD, "password1").unwrap();
        block_on(open(&mut ram).unset(PASSWORD)).unwrap();
        assert_eq!(text(&mut ram, TextKey::WifiPassword), "");
        assert_eq!(number(&mut ram), 300);
    }

    #[test]
    fn reads_a_number_stored_as_an_integer() {
        let mut ram = Ram::erased();
        let mut settings = open(&mut ram);
        let mut buffer = [0; BUFFER_BYTES];
        block_on(settings.store.store_item(&mut buffer, &KEY.id(), &300_u16)).unwrap();
        assert_eq!(block_on(settings.number(DWELL)), Ok(300));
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
        assert_eq!(block_on(settings.number(DWELL)), Ok(DWELL.default_value()));
        block_on(settings.set(KEY, "300")).unwrap();
        assert!(settings.take_reset());
        assert!(!settings.take_reset());
        assert_eq!(block_on(settings.number(DWELL)), Ok(300));
    }

    #[test]
    fn erase_brings_back_every_default() {
        let mut ram = Ram::erased();
        let mut settings = open(&mut ram);
        block_on(settings.set(KEY, "300")).unwrap();
        block_on(settings.set(SSID, "lab")).unwrap();
        block_on(settings.erase()).unwrap();
        assert_eq!(block_on(settings.number(DWELL)), Ok(DWELL.default_value()));
        assert_eq!(block_on(settings.text(TextKey::WifiSsid)).unwrap(), "");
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
    fn names_and_identifiers_are_unique() {
        for (index, &key) in Key::ALL.iter().enumerate() {
            assert_eq!(Key::from_name(key.name()), Some(key));
            assert!(
                Key::ALL
                    .iter()
                    .skip(index + 1)
                    .all(|other| other.id() != key.id())
            );
            if let Key::Number(number) = key {
                assert!(number.range().contains(&number.default_value()));
            }
        }
        assert_eq!(Key::from_name("wifi.pasword"), None);
    }
}
