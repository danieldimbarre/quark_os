//! Line editing and command parsing of the serial console.
//!
//! The console is also how programs drive the board, so every answer ends with exactly one line that
//! is either [`OK`] or starts with [`ERROR_PREFIX`].

use heapless::Vec;

use crate::settings::Key;

/// Longest command line, in bytes.
pub const MAX_LINE: usize = 128;
/// Last line of the answer to a command that worked.
pub const OK: &str = "ok";
/// Start of the last line of the answer to a command that failed.
pub const ERROR_PREFIX: &str = "error: ";

/// Whether `line` closes an answer, and if so whether the command worked.
#[must_use]
pub fn end_of_answer(line: &str) -> Option<bool> {
    if line == OK {
        Some(true)
    } else {
        line.starts_with(ERROR_PREFIX).then_some(false)
    }
}

/// What the console has to do after one received byte.
#[derive(Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// Nothing to show.
    Ignored,
    /// The byte joined the line: echo it.
    Echo(u8),
    /// The last character left the line.
    Erase,
    /// The line is complete.
    Line(&'a [u8]),
    /// The line did not fit and was thrown away.
    TooLong,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    /// A line ended with `\r`, so a `\n` right after it belongs to the same line ending.
    AfterReturn,
    Escape,
    /// Inside a terminal sequence such as the one an arrow key sends.
    Sequence,
}

/// Assembles the bytes of a serial port into lines of at most [`MAX_LINE`] bytes.
#[derive(Debug, Default)]
pub struct LineEditor {
    line: Vec<u8, MAX_LINE>,
    state: State,
    complete: bool,
    overflowed: bool,
}

impl LineEditor {
    /// Takes one received byte.
    pub fn push(&mut self, byte: u8) -> Input<'_> {
        if self.complete {
            self.complete = false;
            self.line.clear();
        }

        let previous = core::mem::take(&mut self.state);
        match (previous, byte) {
            (State::Escape, b'[' | b'O') => self.state = State::Sequence,
            (State::Sequence, 0x40..=0x7e) | (State::Escape, _) | (State::AfterReturn, b'\n') => {}
            (State::Sequence, _) => self.state = State::Sequence,
            (_, b'\r') => {
                self.state = State::AfterReturn;
                return self.finish();
            }
            (_, b'\n') => return self.finish(),
            (_, 0x1b) => self.state = State::Escape,
            (_, 0x08 | 0x7f) => return self.erase(),
            (_, 0x00..=0x1f) => {}
            _ => {
                if self.line.push(byte).is_ok() {
                    return Input::Echo(byte);
                }
                self.overflowed = true;
            }
        }
        Input::Ignored
    }

    fn finish(&mut self) -> Input<'_> {
        self.complete = true;
        if core::mem::take(&mut self.overflowed) {
            Input::TooLong
        } else {
            Input::Line(&self.line)
        }
    }

    /// Removes one character, which may be several UTF-8 bytes.
    fn erase(&mut self) -> Input<'_> {
        if self.overflowed || self.line.is_empty() {
            return Input::Ignored;
        }
        while let Some(byte) = self.line.pop() {
            let continuation = byte & 0xc0 == 0x80;
            if !continuation {
                break;
            }
        }
        Input::Erase
    }
}

/// Command typed on the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Lists the commands.
    Help,
    /// Shows the board and its memory.
    Info,
    /// Lists the access points around.
    WifiScan,
    /// Shows every setting.
    Settings,
    /// Changes one setting.
    Set(Key, u16),
    /// Brings every setting back to its default.
    SettingsReset,
    /// Restarts the board.
    Reboot,
}

/// Why a line is not a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// No command has this name and these arguments.
    #[error("unknown command, try `help`")]
    Unknown,
    /// The line is not UTF-8.
    #[error("the line is not text")]
    NotText,
    /// No setting has this name.
    #[error("no such setting, try `settings`")]
    UnknownSetting,
    /// The value of a setting is not a number it could hold.
    #[error("the value is not a number from 0 to 65535")]
    NotANumber,
}

impl Command {
    /// Answer to `help`.
    pub const HELP: &str = "help               this list
info               board, memory and uptime
wifi scan          access points around
settings           values kept across restarts
set <key> <value>  change one of them
settings reset     back to the defaults
reboot             restart the board";

    /// Reads one line. A blank line is no command.
    ///
    /// # Errors
    ///
    /// Fails when the line is not text or names no command.
    pub fn parse(line: &[u8]) -> Result<Option<Self>, CommandError> {
        let line = core::str::from_utf8(line).map_err(|_| CommandError::NotText)?;
        let mut words = line.split_ascii_whitespace();
        let words = [(); 4].map(|()| words.next());
        let command = match words {
            [None, ..] => return Ok(None),
            [Some("help"), None, ..] => Self::Help,
            [Some("info"), None, ..] => Self::Info,
            [Some("wifi"), Some("scan"), None, _] => Self::WifiScan,
            [Some("settings"), None, ..] => Self::Settings,
            [Some("settings"), Some("reset"), None, _] => Self::SettingsReset,
            [Some("set"), Some(name), Some(value), None] => Self::Set(
                Key::from_name(name).ok_or(CommandError::UnknownSetting)?,
                value.parse().map_err(|_| CommandError::NotANumber)?,
            ),
            [Some("reboot"), None, ..] => Self::Reboot,
            _ => return Err(CommandError::Unknown),
        };
        Ok(Some(command))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::{string::String, vec::Vec};

    use super::*;

    /// Lines and rejections produced by `bytes`, plus what was echoed.
    fn feed(editor: &mut LineEditor, bytes: &[u8]) -> (Vec<Option<String>>, String) {
        let mut lines = Vec::new();
        let mut echo = Vec::new();
        for &byte in bytes {
            match editor.push(byte) {
                Input::Ignored => {}
                Input::Echo(byte) => echo.push(byte),
                Input::Erase => echo.extend_from_slice(b"<"),
                Input::Line(line) => lines.push(Some(String::from_utf8_lossy(line).into())),
                Input::TooLong => lines.push(None),
            }
        }
        (lines, String::from_utf8_lossy(&echo).into())
    }

    fn lines(bytes: &[u8]) -> Vec<Option<String>> {
        feed(&mut LineEditor::default(), bytes).0
    }

    #[test]
    fn accepts_every_line_ending_once() {
        for bytes in [&b"a\rb\r"[..], b"a\nb\n", b"a\r\nb\r\n"] {
            assert_eq!(lines(bytes), [Some("a".into()), Some("b".into())]);
        }
    }

    #[test]
    fn keeps_blank_lines_apart() {
        assert_eq!(lines(b"\r\r"), [Some("".into()), Some("".into())]);
    }

    #[test]
    fn erases_whole_characters() {
        let mut editor = LineEditor::default();
        let (lines, echo) = feed(&mut editor, "ab\u{e9}\x7f\x08\x08\x08c\r".as_bytes());
        assert_eq!(lines, [Some("c".into())]);
        assert_eq!(echo, "ab\u{e9}<<<c");
    }

    #[test]
    fn drops_control_bytes_and_terminal_sequences() {
        let mut editor = LineEditor::default();
        let (lines, echo) = feed(&mut editor, b"i\x1b[A\x1b[1;5C\x1bOPn\x03\t\x00fo\r");
        assert_eq!(lines, [Some("info".into())]);
        assert_eq!(echo, "info");
    }

    #[test]
    fn rejects_an_oversized_line_and_recovers() {
        let mut editor = LineEditor::default();
        let long = [b'x'; MAX_LINE + 1];
        let (rejected, echo) = feed(&mut editor, &long);
        assert!(rejected.is_empty());
        assert_eq!(echo.len(), MAX_LINE);
        assert_eq!(
            feed(&mut editor, b"\x7f\rhelp\r").0,
            [None, Some("help".into())]
        );
    }

    #[test]
    fn accepts_a_line_of_the_maximum_length() {
        let mut bytes = [b'x'; MAX_LINE + 1];
        bytes[MAX_LINE] = b'\r';
        assert_eq!(lines(&bytes)[0].as_ref().map(String::len), Some(MAX_LINE));
    }

    #[test]
    fn finds_the_end_of_an_answer() {
        assert_eq!(end_of_answer("ok"), Some(true));
        assert_eq!(end_of_answer("error: wifi unavailable"), Some(false));
        for line in [
            "",
            "okay",
            " ok",
            "ERROR - radio",
            "  AA:BB ch 1 -40 dBm wpa2 ok",
        ] {
            assert_eq!(end_of_answer(line), None);
        }
    }

    #[test]
    fn parses_the_commands() {
        assert_eq!(Command::parse(b"help"), Ok(Some(Command::Help)));
        assert_eq!(Command::parse(b"  info "), Ok(Some(Command::Info)));
        assert_eq!(Command::parse(b"wifi  scan"), Ok(Some(Command::WifiScan)));
        assert_eq!(Command::parse(b"   "), Ok(None));
    }

    #[test]
    fn parses_the_setting_commands() {
        assert_eq!(Command::parse(b"settings"), Ok(Some(Command::Settings)));
        assert_eq!(
            Command::parse(b"settings reset"),
            Ok(Some(Command::SettingsReset))
        );
        assert_eq!(
            Command::parse(b"set wifi.dwell_ms 250"),
            Ok(Some(Command::Set(Key::WifiDwellMs, 250)))
        );
        assert_eq!(Command::parse(b"reboot"), Ok(Some(Command::Reboot)));
        assert_eq!(
            Command::parse(b"set volume 1"),
            Err(CommandError::UnknownSetting)
        );
        for value in ["fast", "-1", "65536"] {
            let line = std::format!("set wifi.dwell_ms {value}");
            assert_eq!(
                Command::parse(line.as_bytes()),
                Err(CommandError::NotANumber)
            );
        }
    }

    #[test]
    fn rejects_what_is_not_a_command() {
        for line in [
            &b"wifi"[..],
            b"wifi scan now",
            b"help me",
            b"HELP",
            b"set",
            b"set wifi.dwell_ms",
            b"set wifi.dwell_ms 1 2",
            b"settings reset now",
            b"reboot now",
        ] {
            assert_eq!(Command::parse(line), Err(CommandError::Unknown));
        }
        assert_eq!(Command::parse(b"\xff"), Err(CommandError::NotText));
    }
}
