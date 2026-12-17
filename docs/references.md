# References

Where each feature is implemented in the projects we learn from. Paths were checked at these commits:

| Project | Commit | License | Platform |
| --- | --- | --- | --- |
| [TentacleOS](https://github.com/HighCodeh/TentacleOS) (High Boy) | `d52521c` | GPL-3.0-or-later | C, ESP-IDF, ESP32-P4 and C5 |
| [Bruce](https://github.com/BruceDevices/firmware) | `2b6ba4d` | AGPL-3.0-or-later | C++, Arduino, many boards |
| [esp-hal examples](https://github.com/esp-rs/esp-hal/tree/esp-hal-v1.3.0/examples) | `esp-hal-v1.3.0` | MIT or Apache-2.0 | Rust, same HAL as QuarkOS |

Clone them outside this repository. **Search order**: Rust crate, esp-hal example, TentacleOS, Bruce,
other open projects, datasheet.

TentacleOS is closer to our structure and cleaner to port. Bruce covers more modules, and its board
`boards/esp32-s3-n16r8-st7789v` uses our exact module.

Short prefixes below: `T5` is `firmware_c5/components` and `T4` is `firmware_p4/components` in
TentacleOS, `B` is `src` in Bruce, `E` is `examples` in esp-hal.

## Phase 1: inside the chip

| Feature | Rust base | TentacleOS | Bruce |
| --- | --- | --- | --- |
| Wi-Fi scan | `E/wifi/embassy_dhcp` | `T5/Applications/wifi/ap_scanner.c` | `B/modules/wifi/ap_info.cpp` |
| Wi-Fi connection | `E/wifi/embassy_dhcp` | `T5/Service/wifi` | `B/core/wifi` |
| Access point | `E/wifi/embassy_access_point` | `T5/Service/wifi`, `T5/Service/http_server` | `B/core/wifi` |
| Packet monitor | `E/wifi/sniffer` | `T5/Applications/wifi/wifi_sniffer.c` | `B/modules/wifi/sniffer.cpp` |
| Channel usage | | `T5/Applications/wifi/signal_monitor.c` | `B/modules/wifi/channel_analyzer.cpp` |
| Clients and probes | | `T5/Applications/wifi/client_scanner.c`, `probe_monitor.c` | `B/modules/wifi/clients.cpp` |
| Deauth detector | | `T5/Applications/wifi/deauther_detector.c` | `B/modules/wifi/jam_detect.cpp` |
| BLE scan | `E/ble/scanner` | `T5/Applications/bluetooth/ble_scanner.c` | `B/modules/ble/ble_common.cpp` |
| BLE tracker detector | | `T5/Applications/bluetooth/tracker_detector.c` | |
| GATT explorer | `E/ble/bas_peripheral` | `T5/Applications/bluetooth/gatt_explorer.c` | `B/modules/ble/ble_common.cpp` |
| BLE keyboard | | `T5/Applications/bluetooth/ble_hid_keyboard.c` | `B/modules/badusb_ble` |
| USB keyboard | `E/async/embassy_usb_serial` | `T4/Applications/bad_usb/hid_hal.c`, `hid_layouts.c` | `B/modules/badusb_ble/ducky_typer.cpp` |
| Ducky script parser | | `T4/Applications/bad_usb/ducky_parser.c` | `B/modules/badusb_ble/ducky_typer.cpp` |
| ESP-NOW | `E/esp-now` | `T5/Service/esp_now` | `B/core/connect/esp_connection.cpp` |
| Serial console | `E/async/embassy_usb_serial_jtag` | `T4/Service/console` | `B/core/serial_commands` |
| Firmware update | `E/ota/update` | `T4/Service/ota` | |
| Light sleep | `E/async/embassy_auto_light_sleep` | `T4/Service/power_manager` | `B/core/powerSave.cpp` |

## Phase 3: external modules

| Module | Rust crate to evaluate | TentacleOS | Bruce |
| --- | --- | --- | --- |
| ST7789, ILI9341 display | `mipidsi` with `embedded-graphics` | `T4/Drivers/st7789` | `lib/TFT_eSPI/TFT_Drivers` |
| Buttons, encoder, touch | | `T4/Drivers/buttons_gpio`, `input_manager` | `B/hal/inputs` |
| SD card | `embedded-sdmmc` | `T4/Service/sd_card` | `B/core/sd_functions.cpp` |
| Infrared | RMT: `E/async/embassy_rmt_rx`, `embassy_rmt_tx` | `T4/Service/ir` | `B/modules/ir/ir_read.cpp` |
| CC1101 Sub-GHz | `cc1101` (last release in 2024) | `T4/Drivers/cc1101`, `T4/Applications/SubGhz` | `B/modules/rf` |
| SX1262 LoRa | `lora-phy` (last release in 2024) | `T4/Drivers/sx1262` | `B/modules/lora` |
| NRF24L01+ | | | `B/modules/NRF24/nrf_common.cpp` |
| PN532, RC522 NFC | | | `B/modules/rfid/PN532.cpp`, `RFID2.cpp` |
| ST25R3916 NFC | | `T4/Drivers/st25r3916`, `T4/Applications/nfc` | `B/modules/rfid/ST25R3916.cpp` |
| 125 kHz RFID | | `T4/Drivers/lf_rfid` | `B/modules/rfid/rfid125.cpp` |
| GPS | | `T4/Service/console/gps_nmea.c` | `B/modules/gps` |
| BQ25896 charger, BQ27220 gauge | | `T4/Drivers/bq25896` | `B/hal/power` |

An empty cell means nothing suitable was found in that project at that commit.

## Guidelines

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html)
- [Mozilla: writing Rust code](https://firefox-source-docs.mozilla.org/writing-rust-code/index.html)
- [The Embedded Rust Book](https://docs.rust-embedded.org/book/)
- [The Rust on ESP Book](https://docs.espressif.com/projects/rust/book/)
- [esp-hal 1.3.0 API](https://docs.espressif.com/projects/rust/esp-hal/1.3.0/)
