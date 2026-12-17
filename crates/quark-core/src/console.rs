//! Line editing and command parsing of the serial console.
//!
//! The console is also how programs drive the board, so every answer ends with exactly one line that
//! is either [`OK`] or starts with [`ERROR_PREFIX`].

use core::fmt::{self, Display, Formatter, Write as _};

use heapless::Vec;

use core::net::Ipv4Addr;

use crate::{monitor::Channel, settings::Key};

/// Longest command line, in bytes.
pub const MAX_LINE: usize = 128;
/// Most words of a command.
const MAX_WORDS: usize = 5;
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

/// Where the secret of a line starts, when the line sets a value that must not be shown.
///
/// A name that is not a setting counts as secret: it may be a password key with a typo.
#[must_use]
pub fn secret_start(line: &[u8]) -> Option<usize> {
    let rest = line.trim_ascii_start().strip_prefix(b"set")?;
    if !rest.first()?.is_ascii_whitespace() {
        return None;
    }
    let rest = rest.trim_ascii_start();
    let (name, value) = rest.split_at_checked(rest.iter().position(u8::is_ascii_whitespace)?)?;
    let secret = core::str::from_utf8(name)
        .ok()
        .and_then(Key::from_name)
        .is_none_or(Key::is_secret);
    secret.then(|| line.len() - value.trim_ascii_start().len())
}

/// A command line that is safe to print: a secret value shows as one `*` per character.
#[derive(Debug, Clone, Copy)]
pub struct Masked<'a>(pub &'a str);

impl Display for Masked<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let start = secret_start(self.0.as_bytes()).unwrap_or(self.0.len());
        let (shown, secret) = self.0.split_at_checked(start).unwrap_or(("", self.0));
        f.write_str(shown)?;
        secret.chars().try_for_each(|_| f.write_char('*'))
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
                    return self.echo(byte);
                }
                self.overflowed = true;
            }
        }
        Input::Ignored
    }

    /// Echo of the byte that just joined the line.
    fn echo(&self, byte: u8) -> Input<'_> {
        if secret_start(&self.line).is_none_or(|start| self.line.len() <= start) {
            Input::Echo(byte)
        } else if byte & 0xc0 == 0x80 {
            // One `*` per character, so that erasing one matches.
            Input::Ignored
        } else {
            Input::Echo(b'*')
        }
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
pub enum Command<'a> {
    /// Lists the commands.
    Help,
    /// Shows the board and its memory.
    Info,
    /// Lists the access points around.
    WifiScan,
    /// Joins the network named in the settings.
    WifiConnect,
    /// Leaves it and stops retrying.
    WifiDisconnect,
    /// Shows the connection.
    WifiStatus,
    /// Starts the network of the board.
    ApStart,
    /// Stops it.
    ApStop,
    /// Shows it.
    ApStatus,
    /// Starts counting the frames of a channel, and writes them out when `pcap` is set.
    MonitorStart {
        /// Where to listen.
        channel: Channel,
        /// Whether every frame goes to the console.
        pcap: bool,
    },
    /// Stops it.
    MonitorStop,
    /// Shows the counters.
    MonitorStatus,
    /// Starts the link with the board named in the settings.
    EspNowStart,
    /// Stops it.
    EspNowStop,
    /// Shows it.
    EspNowStatus,
    /// Sends a text to that board: the rest of the line, spaces included.
    EspNowSend(&'a str),
    /// Sends a command for that board to run, as if it were typed there: the rest of the line.
    EspNowExec(&'a str),
    /// Opens a connection to `host:port`. `telnet` also answers Telnet option negotiation.
    TcpConnect {
        /// The other side.
        host: Ipv4Addr,
        /// Its port.
        port: u16,
        /// Whether to answer Telnet option negotiation.
        telnet: bool,
    },
    /// Waits for one client on a port.
    TcpListen(u16),
    /// Ends the connection.
    TcpClose,
    /// Shows it.
    TcpStatus,
    /// Sends a text over it: the rest of the line, spaces included.
    TcpSend(&'a str),
    /// The open ports of one host, out of the list or ranges named.
    TcpScan {
        /// The host to probe.
        host: Ipv4Addr,
        /// Ports and `low-high` ranges, comma-separated.
        ports: &'a str,
    },
    /// Shows every setting.
    Settings,
    /// Changes one setting. The value is the rest of the line, spaces included.
    Set(Key, &'a str),
    /// Brings one setting back to its default.
    Unset(Key),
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
    /// The monitor takes a channel or `hop`.
    #[error("the channel is 1 to 13, or `hop`")]
    Channel,
    /// The host must be an IPv4 address.
    #[error("the host must be an IPv4 address, for example 192.168.1.10")]
    Host,
    /// The port is out of range.
    #[error("the port is 1 to 65535")]
    Port,
}

/// Splits the first word off `text`. The rest starts at the next word.
fn word(text: &str) -> (&str, &str) {
    let text = text.trim_ascii_start();
    let end = text
        .find(|character: char| character.is_ascii_whitespace())
        .unwrap_or(text.len());
    let (word, rest) = text.split_at_checked(end).unwrap_or((text, ""));
    (word, rest.trim_ascii_start())
}

impl<'a> Command<'a> {
    /// Answer to `help`.
    pub const HELP: &str = "help               this list
info               board, memory and uptime
wifi scan          access points around
wifi connect       join the network of the settings
wifi disconnect    leave it and stop retrying
wifi status        connection, address and signal
wifi ap start      run a network of the board, for 30 minutes
wifi ap stop       stop it
wifi ap status     its name and clients
wifi monitor start <channel|hop> [pcap]
                   count the frames in the air for 10 minutes, `pcap` prints them
wifi monitor stop  stop and show the counters
wifi monitor status
                   counters so far
espnow start       link with the board of the settings, for 30 minutes
espnow send <text> send it, encrypted
espnow exec <command>
                   have it run there, and show the answer
espnow stop        end the link
espnow status      peer and messages
tcp connect <host> <port>
                   open a connection, for 10 minutes
telnet <host> <port>
                   the same, answering Telnet negotiation
tcp listen <port>  wait up to a minute for one client, then as above
tcp send <text>    send it over the open connection
tcp close          end it
tcp status         peer and bytes moved
tcp scan <host> <ports>
                   open ports of one host, e.g. `22,100-102`
settings           values kept across restarts
set <key> <value>  change one of them
unset <key>        bring one back to its default
settings reset     erase them all
reboot             restart the board";

    fn monitor(channel: &str, pcap: bool) -> Result<Self, CommandError> {
        let channel = Channel::parse(channel).ok_or(CommandError::Channel)?;
        Ok(Self::MonitorStart { channel, pcap })
    }

    fn host(text: &str) -> Result<Ipv4Addr, CommandError> {
        text.parse().map_err(|_| CommandError::Host)
    }

    fn port(text: &str) -> Result<u16, CommandError> {
        crate::net::parse_port(text).ok_or(CommandError::Port)
    }

    fn tcp_connect(host: &str, port: &str, telnet: bool) -> Result<Self, CommandError> {
        Ok(Self::TcpConnect {
            host: Self::host(host)?,
            port: Self::port(port)?,
            telnet,
        })
    }

    /// Reads one line. A blank line is no command.
    ///
    /// # Errors
    ///
    /// Fails when the line is not text or names no command.
    pub fn parse(line: &'a [u8]) -> Result<Option<Self>, CommandError> {
        let line = core::str::from_utf8(line).map_err(|_| CommandError::NotText)?;
        let setting = |name| Key::from_name(name).ok_or(CommandError::UnknownSetting);

        // A value keeps its spaces, so `set` is not split into words.
        let (first, rest) = word(line);
        if first == "set" {
            let (name, value) = word(rest);
            return if value.is_empty() {
                Err(CommandError::Unknown)
            } else {
                Ok(Some(Self::Set(setting(name)?, value)))
            };
        }

        // The text of a message keeps its spaces too.
        if first == "espnow" {
            let (action, text) = word(rest);
            if !text.is_empty() {
                if action == "send" {
                    return Ok(Some(Self::EspNowSend(text)));
                } else if action == "exec" {
                    return Ok(Some(Self::EspNowExec(text)));
                }
            }
        }
        if first == "tcp" {
            let (action, text) = word(rest);
            if action == "send" && !text.is_empty() {
                return Ok(Some(Self::TcpSend(text)));
            }
        }

        let mut words = Vec::<&str, MAX_WORDS>::new();
        for word in line.split_ascii_whitespace() {
            words.push(word).map_err(|_| CommandError::Unknown)?;
        }
        let command = match words.as_slice() {
            [] => return Ok(None),
            ["help"] => Self::Help,
            ["info"] => Self::Info,
            ["wifi", "scan"] => Self::WifiScan,
            ["wifi", "connect"] => Self::WifiConnect,
            ["wifi", "disconnect"] => Self::WifiDisconnect,
            ["wifi", "status"] => Self::WifiStatus,
            ["wifi", "ap", "start"] => Self::ApStart,
            ["wifi", "ap", "stop"] => Self::ApStop,
            ["wifi", "ap", "status"] => Self::ApStatus,
            ["wifi", "monitor", "start", channel] => Self::monitor(channel, false)?,
            ["wifi", "monitor", "start", channel, "pcap"] => Self::monitor(channel, true)?,
            ["wifi", "monitor", "stop"] => Self::MonitorStop,
            ["wifi", "monitor", "status"] => Self::MonitorStatus,
            ["espnow", "start"] => Self::EspNowStart,
            ["espnow", "stop"] => Self::EspNowStop,
            ["espnow", "status"] => Self::EspNowStatus,
            ["tcp", "connect", host, port] => Self::tcp_connect(host, port, false)?,
            ["telnet", host, port] => Self::tcp_connect(host, port, true)?,
            ["tcp", "listen", port] => Self::TcpListen(Self::port(port)?),
            ["tcp", "close"] => Self::TcpClose,
            ["tcp", "status"] => Self::TcpStatus,
            ["tcp", "scan", host, ports] => Self::TcpScan {
                host: Self::host(host)?,
                ports,
            },
            ["settings"] => Self::Settings,
            ["settings", "reset"] => Self::SettingsReset,
            ["unset", name] => Self::Unset(setting(name)?),
            ["reboot"] => Self::Reboot,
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
        assert_eq!(
            Command::parse(b"wifi connect"),
            Ok(Some(Command::WifiConnect))
        );
        assert_eq!(
            Command::parse(b"wifi disconnect"),
            Ok(Some(Command::WifiDisconnect))
        );
        assert_eq!(
            Command::parse(b"wifi status"),
            Ok(Some(Command::WifiStatus))
        );
        assert_eq!(Command::parse(b"wifi ap start"), Ok(Some(Command::ApStart)));
        assert_eq!(Command::parse(b"wifi ap stop"), Ok(Some(Command::ApStop)));
        assert_eq!(
            Command::parse(b"wifi ap status"),
            Ok(Some(Command::ApStatus))
        );
        assert_eq!(
            Command::parse(b"wifi monitor start hop"),
            Ok(Some(Command::MonitorStart {
                channel: Channel::Hop,
                pcap: false
            }))
        );
        assert_eq!(
            Command::parse(b"wifi monitor start 6 pcap"),
            Ok(Some(Command::MonitorStart {
                channel: Channel::Fixed(6),
                pcap: true
            }))
        );
        assert_eq!(
            Command::parse(b"wifi monitor start 40"),
            Err(CommandError::Channel)
        );
        assert_eq!(
            Command::parse(b"wifi monitor stop"),
            Ok(Some(Command::MonitorStop))
        );
        assert_eq!(Command::parse(b"   "), Ok(None));
    }

    #[test]
    fn parses_the_setting_commands() {
        use crate::settings::{NumberKey, TextKey};

        let dwell = Key::Number(NumberKey::WifiDwellMs);
        let ssid = Key::Text(TextKey::WifiSsid);
        assert_eq!(Command::parse(b"settings"), Ok(Some(Command::Settings)));
        assert_eq!(
            Command::parse(b"settings reset"),
            Ok(Some(Command::SettingsReset))
        );
        assert_eq!(
            Command::parse(b"set wifi.dwell_ms 250"),
            Ok(Some(Command::Set(dwell, "250")))
        );
        assert_eq!(
            Command::parse(b"set  wifi.ssid  Phone of  Ana "),
            Ok(Some(Command::Set(ssid, "Phone of  Ana ")))
        );
        assert_eq!(
            Command::parse(b"unset wifi.ssid"),
            Ok(Some(Command::Unset(ssid)))
        );
        assert_eq!(Command::parse(b"reboot"), Ok(Some(Command::Reboot)));
        assert_eq!(
            Command::parse(b"espnow  send  hi  there "),
            Ok(Some(Command::EspNowSend("hi  there ")))
        );
        assert_eq!(
            Command::parse(b"espnow start"),
            Ok(Some(Command::EspNowStart))
        );
        assert_eq!(Command::parse(b"espnow send"), Err(CommandError::Unknown));
        assert_eq!(
            Command::parse(b"espnow exec wifi status"),
            Ok(Some(Command::EspNowExec("wifi status")))
        );
        assert_eq!(Command::parse(b"espnow exec"), Err(CommandError::Unknown));
        assert_eq!(
            Command::parse(b"tcp connect 192.168.1.10 23"),
            Ok(Some(Command::TcpConnect {
                host: Ipv4Addr::new(192, 168, 1, 10),
                port: 23,
                telnet: false
            }))
        );
        assert_eq!(
            Command::parse(b"telnet 192.168.1.10 23"),
            Ok(Some(Command::TcpConnect {
                host: Ipv4Addr::new(192, 168, 1, 10),
                port: 23,
                telnet: true
            }))
        );
        assert_eq!(
            Command::parse(b"tcp connect not.an.ip 23"),
            Err(CommandError::Host)
        );
        assert_eq!(
            Command::parse(b"tcp connect 192.168.1.10 0"),
            Err(CommandError::Port)
        );
        assert_eq!(
            Command::parse(b"tcp listen 2323"),
            Ok(Some(Command::TcpListen(2323)))
        );
        assert_eq!(Command::parse(b"tcp close"), Ok(Some(Command::TcpClose)));
        assert_eq!(Command::parse(b"tcp status"), Ok(Some(Command::TcpStatus)));
        assert_eq!(
            Command::parse(b"tcp  send  hi  there "),
            Ok(Some(Command::TcpSend("hi  there ")))
        );
        assert_eq!(Command::parse(b"tcp send"), Err(CommandError::Unknown));
        assert_eq!(
            Command::parse(b"tcp scan 10.0.0.1 22,100-102"),
            Ok(Some(Command::TcpScan {
                host: Ipv4Addr::new(10, 0, 0, 1),
                ports: "22,100-102"
            }))
        );
        for line in [&b"set volume 1"[..], b"unset volume"] {
            assert_eq!(Command::parse(line), Err(CommandError::UnknownSetting));
        }
    }

    #[test]
    fn hides_secrets_as_they_are_typed() {
        let echo = |bytes: &[u8]| feed(&mut LineEditor::default(), bytes).1;
        assert_eq!(echo(b"set wifi.password a b"), "set wifi.password ***");
        assert_eq!(
            echo("set wifi.password é1".as_bytes()),
            "set wifi.password **"
        );
        // A typo in the name must not show the password.
        assert_eq!(echo(b"set wifi.pasword ab"), "set wifi.pasword **");
        assert_eq!(echo(b"set wifi.ssid ab"), "set wifi.ssid ab");
        assert_eq!(echo(b"settings reset"), "settings reset");
        // Erasing into the name shows what is typed there again.
        assert_eq!(
            echo(b"set wifi.password x\x7f\x7f\x7fd y"),
            "set wifi.password *<<<d *"
        );
    }

    #[test]
    fn masks_secrets_in_a_line_to_print() {
        use std::string::ToString;

        for (line, shown) in [
            ("set wifi.password hunter22", "set wifi.password ********"),
            ("  set  wifi.password  é b", "  set  wifi.password  ***"),
            ("set wifi.password", "set wifi.password"),
            ("set wifi.ssid lab", "set wifi.ssid lab"),
            ("wifi scan", "wifi scan"),
        ] {
            assert_eq!(Masked(line).to_string(), shown);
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
            b"unset",
            b"unset wifi.ssid now",
            b"settings reset now",
            b"reboot now",
        ] {
            assert_eq!(Command::parse(line), Err(CommandError::Unknown));
        }
        assert_eq!(Command::parse(b"\xff"), Err(CommandError::NotText));
    }
}
