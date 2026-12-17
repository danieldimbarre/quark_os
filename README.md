# QuarkOS

Bare-metal (`no_std`) Rust firmware for a home-made lab multi-tool, built on
[esp-hal](https://github.com/esp-rs/esp-hal) and [Embassy](https://embassy.dev).

| Board | Module | Status |
| --- | --- | --- |
| `s3-n16r8` | ESP32-S3-WROOM-1 N16R8 | Main target. Boots, PSRAM, console, Wi-Fi scan and packet monitor checked on hardware |
| `c5-n16r8` | ESP32-C5-WROOM-1 N16R8 | Compile-checked only, keeps the code portable |

Today the firmware boots, reports the hardware it found and takes commands on the serial port
(`help` lists them):

| Commands | What they do |
| --- | --- |
| `wifi scan`, `wifi connect`, `wifi status` | Find networks and join one, with DHCP and retries |
| `wifi ap start` | Run a WPA2 network of the board, with addresses for who joins |
| `wifi monitor start` | Count or capture the frames in the air, and warn about deauthentication |
| `tcp connect`, `tcp listen`, `telnet`, `tcp scan` | Talk to a host, take one connection, or scan its ports |
| `espnow start`, `espnow send`, `espnow exec` | Exchange encrypted messages, or run a command on a second board |
| `settings`, `set`, `unset` | Values kept in flash |
| `info`, `reboot` | The board itself |

The radio does one of these at a time. What is not verified on hardware yet, and what comes next, is
in the [roadmap](docs/roadmap.md).

## Setup

Linux or macOS, with [rustup](https://rustup.rs):

```sh
cargo install espup espflash --locked
espup install --targets esp32s3
git config core.hooksPath .githooks
```

`espup` provides the Xtensa toolchain of the ESP32-S3. The toolchain for the host and the ESP32-C5
is installed by rustup on the first build.

On Linux, flashing needs access to the serial port. Log in again after running:

```sh
sudo usermod -aG dialout "$USER"
```

## Use

```sh
cargo xtask build   # build the firmware
cargo xtask run     # flash it and open the serial monitor
cargo xtask ci      # format, lints, tests and every board
```

Drive a running board from the computer, without resetting it (Linux):

```sh
cargo xtask send help "wifi scan"   # run commands and print the answers
cargo xtask send "set wifi.dwell_ms 200" "wifi scan"
cargo xtask listen --seconds 20     # print the log
cargo xtask secret wifi.password    # type a password: it is not shown nor kept in the shell history
cargo xtask capture --seconds 30 air.pcap 6   # what the monitor hears on channel 6
```

A capture holds addresses and traffic of the networks around: keep it out of the repository.

Connect the native USB port of the board (GPIO19 and GPIO20, usually labelled `USB`): the log uses
the USB Serial/JTAG peripheral, not the UART port.

## Documentation

- [Architecture](docs/architecture.md): crates, boundaries and decisions
- [Hardware limits](docs/hardware-limits.md): pins, memory, power and radio
- [Extending](docs/extending.md): how to add a service, a driver or a board
- [References](docs/references.md): where to find each driver in the projects we learn from
- [Agent instructions](AGENTS.md): rules for contributors, human or not

## License

[AGPL-3.0-or-later](LICENSE). Ported code is listed in [THIRD_PARTY.md](THIRD_PARTY.md).
