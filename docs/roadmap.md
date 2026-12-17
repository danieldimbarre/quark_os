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
| 0.3 Check the antenna: with a hotspot 3 m away, the board reads within 10 dB of the computer | doing, needs the user |

**0.3 Antenna.** On the first boot the board heard only 1 of the 7 networks in 2.4 GHz that the
computer beside it listed, about -86 dBm for the strongest. A scan dwell of 120 ms per channel,
instead of 20 ms, was tried and changed nothing.

With a phone hotspot next to the board it read -35 dBm, so the radio receives. That does not clear
the antenna: the one distant network read -95 dBm on the board and -71 dBm on the computer. Next, put
the hotspot 3 m from both and compare (`iw dev <interface> scan dump` shows dBm on the computer), and
check whether the module is a WROOM-1U, which needs an external antenna. Do it before judging any
radio feature by range.

## Phase 1: inside the chip (current)

| Task | Group | Status |
| --- | --- | --- |
| 1.1 Serial console | | todo |
| 1.2 Settings in flash | | todo |
| 1.3 Wi-Fi connection | A | todo |
| 1.4 Wi-Fi access point | A | todo |
| 1.5 Wi-Fi packet monitor | A | todo |
| 1.6 Deauth detector | A | todo |
| 1.7 BLE scan | B | todo |
| 1.8 BLE explorer and keyboard | B | todo |
| 1.9 USB keyboard and Ducky scripts | C | todo |
| 1.10 ESP-NOW link | A | todo |
| 1.11 Light sleep | | todo |

**1.1 Serial console.** Commands over the port that already carries the log: `help`, `info`,
`wifi scan`. `esp_log::init_usb_split!` returns a blocking receiver: use `UsbSerialJtag::into_async`,
split it and give the transmitter to `esp_log::init` instead. Parser in `quark-core::console`, with a fixed line
buffer and tests. Replaces the automatic scan every 10 seconds. Done when an unknown or oversized
line answers an error and nothing else.

**1.2 Settings in flash.** Typed keys in the `nvs` partition. Evaluate `sequential-storage`, which
spreads wear. Needs `Board` to hand out the flash. Write only when a value changes. Done when a value
survives a reset and a corrupted partition falls back to defaults.

**1.3 Wi-Fi connection.** `Wifi::connect` with DHCP through `embassy-net`, reconnect with increasing
delay. Credentials come from the console or the settings, never from the source code. Never log the
password.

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
