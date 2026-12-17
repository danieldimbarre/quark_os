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
| 1.3 Wi-Fi connection | A | todo |
| 1.4 Wi-Fi access point | A | todo |
| 1.5 Wi-Fi packet monitor | A | todo |
| 1.6 Deauth detector | A | todo |
| 1.7 BLE scan | B | todo |
| 1.8 BLE explorer and keyboard | B | todo |
| 1.9 USB keyboard and Ducky scripts | C | todo |
| 1.10 ESP-NOW link | A | todo |
| 1.11 Light sleep | | todo |

**1.1 Serial console.** `help`, `info` and `wifi scan` over the port that already carries the log,
also driven by `cargo xtask send`. The async halves of the USB Serial/JTAG driver are not `Send`,
which the logger requires, so `quark-bsp::serial` shares a blocking transmitter and the console
polls the receiver.

**1.2 Settings in flash.** `settings`, `set <key> <value>` and `settings reset` on the console; the
first key is `wifi.dwell_ms`. Logic and tests in `quark-core::settings`, over `sequential-storage`
8.0.2 (MIT or Apache-2.0), in the `nvs` partition. Checked on the board: a value survives `reboot`
and a hardware reset, and a partition filled with noise or zeros gives the defaults and takes new
values.

**1.3 Wi-Fi connection.** `Wifi::connect` with DHCP through `embassy-net`, reconnect with increasing
delay. Credentials come from the console or the settings, never from the source code. Never log the
password. It needs text settings, and the password hidden both in the console echo and in the line
that `cargo xtask send` prints. The flash is not encrypted: stored credentials can be read from it.

**1.4 Wi-Fi access point.** Own network with WPA2 and a DHCP server, to configure the device from a
phone. At most 4 clients.

**1.5 Wi-Fi packet monitor.** Feature `sniffer` of `esp-radio`. Passive only. The receive callback
runs in the driver: copy a bounded header to a channel, count what is dropped, return. Parse in
`quark-core` (evaluate the `ieee80211` crate). Fixed channel and channel hopping, counters by frame
type, then PCAP output over USB. Large buffers go to PSRAM: this task creates the explicit PSRAM
allocator.

**1.6 Deauth detector.** Uses 1.5: warns when deauthentication frames exceed a rate. Threshold logic
in `quark-core`, with tests.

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

**1.10 ESP-NOW link.** Encrypted messages between two QuarkOS devices.

**1.11 Light sleep.** Automatic sleep between radio events. The USB log keeps the chip awake, so this
needs a setting that moves the log to UART0.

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
