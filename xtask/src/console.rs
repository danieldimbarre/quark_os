//! Drives the console of a connected board from the host, without resetting it.
//!
//! The port is configured with `stty`, so this needs Linux.

use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Write},
    process::Command,
    time::{Duration, Instant},
};

use quark_core::console::{Masked, end_of_answer};

use crate::Result;

const DEFAULT_PORT: &str = "/dev/ttyACM0";
/// Longest wait for the answer to one command.
const DEFAULT_SECONDS: u64 = 30;
/// Silence that means the port has nothing old left to say.
const QUIET: Duration = Duration::from_millis(300);
/// Old output is not waited for longer than this, even when the board keeps logging.
const DRAIN_LIMIT: Duration = Duration::from_secs(2);

/// Open port, plus the bytes received that do not form a whole line yet.
struct Port {
    file: File,
    pending: Vec<u8>,
}

impl Port {
    fn open(path: &str) -> std::result::Result<Self, String> {
        // `min 0 time 1` makes a read return after 100 ms of silence. `-hupcl` leaves the control
        // lines alone on close: toggling them resets the board.
        let status = Command::new("stty")
            .args(["-F", path, "115200", "raw", "-echo", "-hupcl"])
            .args(["min", "0", "time", "1"])
            .status()
            .map_err(|error| format!("cannot run `stty`: {error}"))?;
        if !status.success() {
            return Err(format!(
                "cannot configure {path}: is the board connected and are you in the `dialout` group?"
            ));
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|error| format!("cannot open {path}: {error}"))?;
        Ok(Self {
            file,
            pending: Vec::new(),
        })
    }

    fn send_line(&mut self, line: &str) -> Result {
        self.file
            .write_all(format!("{line}\r").as_bytes())
            .map_err(|error| format!("cannot write to the port: {error}"))
    }

    /// The next line received before `deadline`, without terminal colors.
    fn line(&mut self, deadline: Instant) -> std::result::Result<Option<String>, String> {
        loop {
            if let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=end).collect();
                return Ok(Some(plain(&line)));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            let mut buffer = [0; 512];
            match self.file.read(&mut buffer) {
                Ok(count) => self.pending.extend(buffer.iter().take(count)),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(format!("cannot read the port: {error}")),
            }
        }
    }

    /// Discards what the board said before we asked anything.
    fn drain(&mut self) -> Result {
        let limit = Instant::now() + DRAIN_LIMIT;
        while Instant::now() < limit && self.line(Instant::now() + QUIET)?.is_some() {}
        self.pending.clear();
        Ok(())
    }
}

/// Text of a received line, without line ending and without ANSI color sequences.
fn plain(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    let mut result = String::with_capacity(text.len());
    let mut characters = text.trim_end_matches(['\r', '\n']).chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            let _ = characters.find(char::is_ascii_alphabetic);
        } else {
            result.push(character);
        }
    }
    result
}

/// Options given before the commands.
struct Options<'a> {
    port: &'a str,
    seconds: u64,
    rest: &'a [&'a str],
}

impl<'a> Options<'a> {
    fn parse(mut args: &'a [&'a str]) -> std::result::Result<Self, String> {
        let (mut port, mut seconds) = (DEFAULT_PORT, DEFAULT_SECONDS);
        loop {
            match args {
                ["--port", value, rest @ ..] => (port, args) = (value, rest),
                ["--seconds", value, rest @ ..] => {
                    seconds = value
                        .parse()
                        .map_err(|_| format!("`{value}` is not a number of seconds"))?;
                    args = rest;
                }
                rest => {
                    return Ok(Self {
                        port,
                        seconds,
                        rest,
                    });
                }
            }
        }
    }
}

/// Sends each command and prints its answer. Fails when any of them answers an error.
pub fn send(args: &[&str]) -> Result {
    let options = Options::parse(args)?;
    if options.rest.is_empty() {
        return Err("nothing to send, for example: cargo xtask send \"wifi scan\"".into());
    }
    let mut port = Port::open(options.port)?;
    // Ends a line someone may have left half typed.
    port.send_line("")?;
    port.drain()?;

    let mut failed = 0;
    for command in options.rest {
        // The board echoes a secret hidden, and it is never printed here either.
        let shown = Masked(command).to_string();
        println!("> {shown}");
        port.send_line(command)?;
        let deadline = Instant::now() + Duration::from_secs(options.seconds);
        let mut echo = Some(shown);
        loop {
            let line = port
                .line(deadline)?
                .ok_or_else(|| format!("no answer within {} s", options.seconds))?;
            if echo.take_if(|echo| *echo == line).is_some() {
                continue;
            }
            println!("{line}");
            if let Some(worked) = end_of_answer(&line) {
                failed += usize::from(!worked);
                break;
            }
        }
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(format!("{failed} command(s) failed"))
    }
}

/// Prints what the board logs for some seconds.
pub fn listen(args: &[&str]) -> Result {
    let options = Options::parse(args)?;
    if !options.rest.is_empty() {
        return Err("usage: cargo xtask listen [--port <path>] [--seconds <n>]".into());
    }
    let mut port = Port::open(options.port)?;
    let deadline = Instant::now() + Duration::from_secs(options.seconds);
    while let Some(line) = port.line(deadline)? {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colors_and_line_endings() {
        assert_eq!(plain(b"\x1b[32mINFO - ready\x1b[0m\r\n"), "INFO - ready");
        assert_eq!(plain(b"ok\n"), "ok");
    }

    #[test]
    fn reads_options_before_the_commands() {
        let args = ["--seconds", "5", "--port", "/dev/x", "wifi scan", "info"];
        let options = Options::parse(&args).unwrap();
        assert_eq!((options.port, options.seconds), ("/dev/x", 5));
        assert_eq!(options.rest, ["wifi scan", "info"]);
        assert!(Options::parse(&["--seconds", "soon"]).is_err());
    }
}
