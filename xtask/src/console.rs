//! Drives the console of a connected board from the host, without resetting it.
//!
//! The port is configured with `stty`, so this needs Linux.

use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    process::Command,
    time::{Duration, Instant},
};

use quark_core::{
    capture,
    console::{ERROR_PREFIX, Masked, end_of_answer},
    monitor::Channel,
    settings::Key,
};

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
    exchange(&options, options.rest)
}

/// Asks for a value without showing it and stores it, so that it reaches neither the shell history
/// nor the screen.
pub fn secret(args: &[&str]) -> Result {
    let options = Options::parse(args)?;
    let &[name] = options.rest else {
        return Err("usage: cargo xtask secret <setting>, for example wifi.password".into());
    };
    if Key::from_name(name).is_none() {
        return Err(format!("no setting is called `{name}`"));
    }
    let value = read_hidden(&format!("value for {name} (hidden): "))?;
    exchange(&options, &[&format!("set {name} {value}")])
}

/// One line typed on the terminal with the echo off.
fn read_hidden(prompt: &str) -> std::result::Result<String, String> {
    let terminal =
        File::open("/dev/tty").map_err(|_| "a terminal is needed to type a secret".to_string())?;
    let echo = |setting| {
        Command::new("stty")
            .args(["-F", "/dev/tty", setting])
            .status()
            .map_err(|error| format!("cannot run `stty`: {error}"))
    };
    echo("-echo")?;
    eprint!("{prompt}");
    let mut value = String::new();
    let read = BufReader::new(terminal).read_line(&mut value);
    echo("echo")?;
    eprintln!();
    read.map_err(|error| format!("cannot read the terminal: {error}"))?;
    Ok(value.trim_end_matches(['\r', '\n']).to_string())
}

/// Writes what the packet monitor of the board hears to a PCAP file.
pub fn capture(args: &[&str]) -> Result {
    const USAGE: &str = "usage: cargo xtask capture [--seconds <n>] <file.pcap> [<channel>|hop]";
    let options = Options::parse(args)?;
    let (path, channel) = match *options.rest {
        [path] => (path, "hop"),
        [path, channel] => (path, channel),
        _ => return Err(USAGE.into()),
    };
    if Channel::parse(channel).is_none() {
        return Err(USAGE.into());
    }
    let mut pcap = Pcap::create(path)?;

    let mut port = Port::open(options.port)?;
    port.send_line("")?;
    port.drain()?;
    port.send_line(&format!("wifi monitor start {channel} pcap"))?;

    println!("capturing on {channel} for {} s", options.seconds);
    let end = Instant::now() + Duration::from_secs(options.seconds);
    while let Some(line) = port.line(end)? {
        if line.starts_with(ERROR_PREFIX) {
            return Err(line);
        }
        pcap.take(&line)?;
    }

    // The frames still on their way come before the report.
    port.send_line("wifi monitor stop")?;
    let limit = Instant::now() + Duration::from_secs(DEFAULT_SECONDS);
    let mut stopped = false;
    loop {
        let line = port
            .line(limit)?
            .ok_or("the board did not answer `wifi monitor stop`")?;
        if pcap.take(&line)? {
            continue;
        }
        stopped |= line.starts_with("state: off");
        if stopped {
            println!("{line}");
            // The answer to the start may still be in the way: only this one has the report.
            if end_of_answer(&line).is_some() {
                break;
            }
        }
    }
    println!(
        "{} frame(s) in {path}, {} damaged line(s)",
        pcap.frames, pcap.damaged
    );
    Ok(())
}

/// A capture file being written.
struct Pcap<'a> {
    path: &'a str,
    file: File,
    frames: u32,
    damaged: u32,
}

impl<'a> Pcap<'a> {
    fn create(path: &'a str) -> std::result::Result<Self, String> {
        let mut file =
            File::create(path).map_err(|error| format!("cannot create {path}: {error}"))?;
        file.write_all(&capture::file_header())
            .map_err(|error| format!("cannot write {path}: {error}"))?;
        Ok(Self {
            path,
            file,
            frames: 0,
            damaged: 0,
        })
    }

    /// Stores the frame of a line. Returns false when the line carries none.
    fn take(&mut self, line: &str) -> std::result::Result<bool, String> {
        if !line.starts_with("pcap ") {
            return Ok(false);
        }
        let mut frame = [0; capture::SNAP];
        let Some(captured) = capture::parse_line(line, &mut frame) else {
            self.damaged += 1;
            return Ok(true);
        };
        let mut record = [0; capture::RECORD];
        self.file
            .write_all(capture::record(captured, &frame, &mut record))
            .map_err(|error| format!("cannot write {}: {error}", self.path))?;
        self.frames += 1;
        Ok(true)
    }
}

/// Sends each command and prints its answer. Secrets are printed hidden.
fn exchange(options: &Options, commands: &[&str]) -> Result {
    let mut port = Port::open(options.port)?;
    // Ends a line someone may have left half typed.
    port.send_line("")?;
    port.drain()?;

    let mut failed = 0;
    for command in commands {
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
