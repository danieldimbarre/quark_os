//! The radio does one thing at a time: each feature claims it and releases it.

/// Feature that holds the radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Joined, or trying to join, a network.
    Station,
}

impl Mode {
    /// Console command that frees the radio from this mode.
    #[must_use]
    pub const fn stop_command(self) -> &'static str {
        match self {
            Self::Station => "wifi disconnect",
        }
    }
}

/// Another feature holds the radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the radio is in use, send `{}` first", .0.stop_command())]
pub struct Busy(pub Mode);

/// Who holds the radio.
#[derive(Debug, Default)]
pub struct Radio {
    mode: Option<Mode>,
}

impl Radio {
    /// Takes the radio for `mode`. A mode may take it again, to start over.
    ///
    /// # Errors
    ///
    /// Fails when another mode holds it.
    pub fn claim(&mut self, mode: Mode) -> Result<(), Busy> {
        match self.mode {
            Some(holder) if holder != mode => Err(Busy(holder)),
            _ => {
                self.mode = Some(mode);
                Ok(())
            }
        }
    }

    /// Gives the radio back, when `mode` holds it.
    pub fn release(&mut self, mode: Mode) {
        if self.mode == Some(mode) {
            self.mode = None;
        }
    }

    /// The mode that holds the radio.
    #[must_use]
    pub const fn mode(&self) -> Option<Mode> {
        self.mode
    }

    /// Whether a scan can run: it needs a free radio or a station.
    ///
    /// # Errors
    ///
    /// Fails when another mode holds the radio.
    pub fn may_scan(&self) -> Result<(), Busy> {
        match self.mode {
            None | Some(Mode::Station) => Ok(()),
        }
    }
}
