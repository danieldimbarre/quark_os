# Roadmap

Tasks are small enough for one agent and a few commits. Take them in order unless the user says
otherwise. Tasks of **different** groups touch different services and can run in parallel; tasks of
the same group run one after the other. Tasks without a group run alone.

Status: `todo`, `doing`, `built` (passes `cargo xtask ci`, not tried on the board), `verified` (seen
working on the board by the user or in a serial log).

## Phase 0: foundation

| Task | Status |
| --- | --- |
| 0.1 Workspace, boards, limits, Wi-Fi scan, project commands | built |
| 0.2 First boot on the ESP32-S3: boot report without warnings, then a list of networks | verified (2026-12-17) |
| 0.3 Check the antenna: with a hotspot 3 m away, the board reads within 10 dB of the computer | verified (2026-12-17) |

**0.3 Antenna.** On the first boot the board heard only 1 of the 7 networks in 2.4 GHz that the
computer beside it listed. With a phone hotspot 3 m away, the board read -58 dBm and the computer
-54 dBm (median of 6 samples), so the antenna works. Every network the board missed then read
-87 dBm or weaker on the computer. Position matters: one network went from -95 to -76 dBm between
two measurements on the same day, so keep the antenna end of the module clear of metal and cables
before judging any radio feature by range. The scan dwell matters too, though one scan of each did
not show it: six scans found 3 to 4 networks with 120 ms per channel and 2 to 3 with 20 ms.

## Phase 1: inside the chip (current)

Each task is exercised from the serial console without resetting the board (see
[AGENTS.md](../AGENTS.md#console)).

| Task | Group | Status |
| --- | --- | --- |
| 1.1 Serial console | | verified (2026-12-17) |
| 1.2 Settings in flash | | verified (2026-12-17) |
| 1.3 Wi-Fi connection | A | built |
| 1.4 Wi-Fi access point | A | built |
| 1.5 Wi-Fi packet monitor | A | verified (2026-12-17) |
| 1.6 Deauth detector | A | built |
| 1.7 BLE scan | B | todo |
| 1.8 BLE explorer and keyboard | B | todo |
| 1.9 USB keyboard and Ducky scripts | C | todo |
| 1.10 ESP-NOW link | A | built |
| 1.11 Light sleep | | todo |
| 1.12 Modem sleep (Wi-Fi power save) | | todo |
| 1.13 Deep sleep with timer wake | | todo |
| 1.14 GPIO wake from sleep | | todo |
| 1.15 CPU clock speed | | todo |
| 1.16 Reset and wake reason | | todo |
| 1.17 Chip info and eFuse | | todo |
| 1.18 Hardware random number | | todo |
| 1.19 Watchdog | | todo |
| 1.20 Internal temperature sensor | | todo |
| 1.21 Touch pads | | todo |
| 1.22 ULP coprocessor in deep sleep | | todo |
| 1.23 OTA update from flash partitions | | todo |
| 1.24 Secure boot and flash encryption | | todo |
| 1.25 TCP client and listener | A | todo |
| 1.26 Telnet and SSH client | A | todo |
| 1.27 Host and TCP port scan | A | todo |
| 1.28 WireGuard tunnel | A | todo |
| 1.29 NTP clock and RTC | | todo |
| 1.30 ESP-NOW file and command transfer | A | todo |

**1.1 Serial console.** `help`, `info` and `wifi scan` over the port that already carries the log,
also driven by `cargo xtask send`. The async halves of the USB Serial/JTAG driver are not `Send`,
which the logger requires, so `quark-bsp::serial` shares a blocking transmitter and the console
polls the receiver.

**1.2 Settings in flash.** `settings`, `set <key> <value>` and `settings reset` on the console; the
first key is `wifi.dwell_ms`. Logic and tests in `quark-core::settings`, over `sequential-storage`
8.0.2 (MIT or Apache-2.0), in the `nvs` partition. Checked on the board: a value survives `reboot`
and a hardware reset, and a partition filled with noise or zeros gives the defaults and takes new
values.

**1.3 Wi-Fi connection.** `wifi connect`, `wifi disconnect` and `wifi status`, with DHCP through
`embassy-net`. The network is the settings `wifi.ssid` and `wifi.password`; type the password with
`cargo xtask secret wifi.password`. Retries wait 1 s, doubling up to 60 s, and stop after three
rejections in a row. The console waits during an attempt, up to 18 s, and `wifi connect` up to 10 s more for the address. The flash is not encrypted:
stored credentials can be read from it. Checked on the board, with a network that does not exist:
errors, retries and `wifi disconnect`. Not yet: joining a real network, its address and a wrong
password.

**1.4 Wi-Fi access point.** `wifi ap start`, `stop` and `status`: a WPA2 network on `ap.channel`, at
most 4 clients, off after 30 minutes. `ap.password` is required and the name is `ap.ssid` or
`QuarkOS-XXXX`. The board is 192.168.4.1 and hands out addresses with `edge-dhcp` 0.8.1 (MIT or
Apache-2.0), without a gateway, so a phone keeps using its mobile data. Checked: the computer sees
the network, with WPA2. Not yet: a device joining and getting an address.

**1.5 Wi-Fi packet monitor.** `wifi monitor start <channel|hop> [pcap]`, `stop` and `status`, passive,
for 10 minutes. `cargo xtask capture file.pcap 6` writes a PCAP file with radiotap headers. 256
bytes of each frame are kept, in a queue of 256 KiB of PSRAM; what does not fit is counted as
dropped. The header parser is `quark-core::frame`: the few fields needed did not justify the
`ieee80211` crate. Checked on the board: counts on busy and quiet channels, hopping, and a capture of
399 frames in 8 s with no damaged line. The file was checked by script, not opened in Wireshark.

**1.6 Deauth detector.** The monitor warns when `deauth.frames` (default 10) deauthentication or
disassociation frames arrive within 10 s. Threshold logic in `quark-core::deauth`, with tests.
Checked: the warning, with a temporary build that counted beacons instead. Not yet: a real
deauthentication frame. To try: `set deauth.frames 1`, monitor the channel of your own network and
turn Wi-Fi off on a phone joined to it.

**1.7 BLE scan.** New `ble` service in `quark-radio`, with the features `ble` and `coex`. A trial
build of scan, Wi-Fi, sniffer and ESP-NOW together already linked for the ESP32-S3 with
`trouble-host 0.8.0` (features `default-packet-pool-mtu-255`, `derive`, `gatt`, `scan`) and
`bt-hci 0.10.1`, with 158 KiB of SRAM left. Needs `Board` to hand out `BT`. The BLE driver panics when
the heap is full, so log the peak use (`internal-heap-stats` of `esp-alloc`) with Wi-Fi active.

**1.8 BLE explorer and keyboard.** List services and characteristics of one device chosen by the
user. Then act as an HID keyboard, sharing the script parser with 1.9.

**1.9 USB keyboard and Ducky scripts.** Parser in `quark-core::ducky`. USB device with `embassy-usb
0.7` on USB OTG, in the new crate `quark-usb`. OTG and Serial/JTAG share one PHY, so the console
must move to UART0 or stop while the keyboard is active: decide before coding. A script only runs
after an explicit command. Not available on the ESP32-C5.

**1.10 ESP-NOW link.** `espnow start`, `send <text>`, `stop` and `status`. The settings are
`espnow.peer` (the address `info` shows on the other board), `espnow.key` (16 characters) and
`espnow.channel`. Messages go to that peer only, encrypted with the key; broadcasts and other senders
are dropped. Off after 30 minutes. It is not known whether the driver drops an unencrypted frame that
carries the peer's address, so treat a message as untrusted. Checked with one board: errors, and no
acknowledgement from an absent peer. Not yet: anything that needs a second board.

**1.11 Light sleep.** Automatic sleep between radio events. The USB log keeps the chip awake, so this
needs a setting that moves the log to UART0.

**1.12 Modem sleep.** Wi-Fi power save while connected, set from the console. Measure the effect on
the current draw before calling it done.

**1.13 Deep sleep with timer wake.** `sleep deep <seconds>` on the console, then the chip wakes by
timer and reboots. RAM is lost; only RTC memory and flash survive. The USB port drops while the chip
sleeps, so the console is back only after the wake. Reports the wake reason through 1.16.

**1.14 GPIO wake from sleep.** Wake from light or deep sleep on a pin. The pin is chosen with the
user and checked against [hardware-limits.md](hardware-limits.md) first; do not pick a pin that
strapping or USB uses.

**1.15 CPU clock speed.** `set` the CPU frequency from the console, and report the current value in
`info`. Lower clocks save power but slow the radio tasks, so keep the Wi-Fi scan usable at the
lowest value.

**1.16 Reset and wake reason.** `info` shows why the chip last started: power on, reset, deep sleep
timer or GPIO. Used by 1.13 and 1.14 to tell a wake from a cold boot.

**1.17 Chip info and eFuse.** `info` shows the chip revision, MAC addresses, flash and PSRAM size,
read from the eFuses and the chip itself, not from constants in the code.

**1.18 Hardware random number.** A console command prints random bytes from the hardware generator.
It is the source for any later key or nonce; only use it where the radio is on, as the docs say.

**1.19 Watchdog.** A task that is stuck or in a loop resets the board. Fed by the tasks that must
keep running; a reset is logged with the reason from 1.16.

**1.20 Internal temperature sensor.** `info` or a console command reports the chip temperature. It
reads the die, not the room, so label it that way.

**1.21 Touch pads.** Read the capacitive touch pads on the chosen pins from the console. Pins are
checked against [hardware-limits.md](hardware-limits.md) first. Needed later for wake from 1.14.

**1.22 ULP coprocessor in deep sleep.** A small program runs while the main core sleeps, reads a
sensor or a pin and wakes the chip only when a condition holds. Its program is built from the source
in the repository, not downloaded.

**1.23 OTA update from flash partitions.** Write a new firmware to the inactive OTA slot over the
console and boot it after a check. A failed image keeps the old slot. Needs a partition table change,
so it is a separate commit.

**1.24 Secure boot and flash encryption.** Signed firmware and encrypted flash. The eFuses are
burned once and cannot be undone, so the keys and the step are agreed with the user before any
board is touched. Stays `todo` until the user says so.

**1.25 TCP client and listener.** Open a TCP connection to a host the user types, or listen on a port
of the own network. Both use the Wi-Fi connection of 1.3 and stop on a timeout. Received bytes are
escaped before printing, as for every radio input.

**1.26 Telnet and SSH client.** Telnet first, on top of 1.25. SSH needs a `no_std` crate for the
protocol and crypto: check its license and last release before coding, and keep the host key in
settings, not in the source.

**1.27 Host and TCP port scan.** Lists the hosts that answer on the local network and the open ports
of one host the user picks. It sends traffic, so it is off until the command runs, has a time limit,
and only touches the network the user is connected to.

**1.28 WireGuard tunnel.** Route the traffic of the console and the clients through a WireGuard
server the user runs. Check the crate for `no_std`, its license and its last release first. Keys
stay out of the repository.

**1.29 NTP clock and RTC.** Set the internal RTC from NTP over Wi-Fi, or by hand from the console.
The RTC is the chip's own clock, so it keeps time across deep sleep (1.13).

**1.30 ESP-NOW file and command transfer.** Send or receive a file, or a console command, over the
link of 1.10. The receiver limits the size before it allocates or writes anything, and checks a hash
at the end before it keeps the file.

### Ideas, not scheduled

- A configuration page served by the access point, to set the device up from a phone.
- Join the network of the settings at start-up.
- Restart instead of halting on a panic, so that a session driven from the computer survives it.

## Phase 2: ESP32-C5

Starts when the board is on the bench.

| Task | Status |
| --- | --- |
| 2.1 Boot and fix `boards/c5_n16r8.rs` | todo |
| 2.2 5 GHz scan and monitor | todo |
| 2.3 802.15.4 monitor (Zigbee, Thread) | todo |

## Phase 3: external modules

Starts when the user confirms which modules they have. Suggested order: display and buttons, SD card,
infrared, Sub-GHz, NFC. Sources in [references.md](references.md#phase-3-external-modules), steps in
[extending.md](extending.md#add-a-driver-for-an-external-chip).

Ideas from Bruce that need one of these modules, not yet ordered: a UART terminal on chosen pins
with a baud rate preset, an I2C bus scan and register access, an SPI flash check and console, and
wardriving with a GPS receiver.

## Not planned

Ideas from Bruce that the radio rules in [AGENTS.md](../AGENTS.md#radio-safety) exclude. They
disturb third parties or capture other people's credentials:

- Deauth flood, and deauth of a target or an evil portal with deauth: disrupts others' devices.
- Beacon spam, and BLE spam (iOS, Windows, Samsung, Android, all): flooding by design.
- Brucegotchi and the pwngrid spam of faces and names: flooding.
- Evil Portal, Responder, ARP spoofing and ARP poisoning: capture credentials or intercept others'
  traffic.

Revisit one only if the user asks for it and the radio rules are settled for it.
