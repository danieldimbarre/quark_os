# Hardware limits

Read this before using a pin, a peripheral or memory. Values come from the Espressif datasheets
listed at the end; measured values say so.

## ESP32-S3-WROOM-1 N16R8

### Electrical

| Limit | Value | Consequence |
| --- | --- | --- |
| Supply voltage | 3.0 to 3.6 V | Never 5 V on the `3V3` pin |
| Pin input voltage | up to VDD + 0.3 V | Pins are **not 5 V tolerant**: use a level shifter |
| Supply current | at least 500 mA | A weak regulator causes resets when the radio transmits |
| Radio peak current | 355 mA on Wi-Fi, 344 mA on Bluetooth LE | Add bulk capacitance close to the module |
| Pin current, typical | 40 mA source, 28 mA sink at the highest drive | Not a continuous budget: drive LEDs, motors and relays with a transistor |
| Ambient temperature | -40 to 65 °C | Lower than other variants because of the octal PSRAM |

### Pins

The module exposes 36 GPIOs and 27 are free. `FreePins` contains only those.

| GPIO | Use | Available |
| --- | --- | --- |
| 1, 2, 4 to 10 | ADC1, touch | Yes |
| 11 to 18 | General. ADC2 does not work together with Wi-Fi | Yes, digital only |
| 21, 38, 47, 48 | General | Yes |
| 39 to 42 | JTAG by pins. Free because debug goes through USB | Yes |
| 43, 44 | UART0. GPIO43 prints the ROM log on every reset | Yes, with care |
| 0 | Boot button. Low at reset enters download mode | No |
| 3 | Strapping: JTAG source | No |
| 45 | Strapping: flash voltage. A wrong level can stop the boot | No |
| 46 | Strapping: boot mode and ROM log | No |
| 19, 20 | USB D- and D+ | No |
| 35, 36, 37 | Octal PSRAM, inside the module | **Never** |
| 22 to 25, 26 to 34 | Do not exist, or not exposed by the module | Never |

GPIO1 to GPIO18 are driven low for about 60 us at power-up, and GPIO18 is also driven high. A pull
resistor does not prevent it. Control relays, transmitters and anything that must not trigger by
itself from GPIO21, 38 to 42, 47 or 48.

### Memory

| Memory | Total | Notes |
| --- | --- | --- |
| SRAM | 512 KiB | Code in RAM, caches, statics, stacks and heap share it |
| RTC SRAM | 16 KiB | Survives deep sleep |
| PSRAM | 8 MiB | Octal, 80 MHz. Large buffers only |
| Flash | 16 MiB | Quad, 80 MHz. 100,000 erase cycles per sector |

Measured with `cargo xtask size` (release, 2026-12-17):

| Build | Code in RAM | Statics, with 64 KiB of heap | Free SRAM, used as main stack | Flash |
| --- | --- | --- | --- | --- |
| Console, settings and Wi-Fi: station, access point, monitor, TCP, Telnet, ESP-NOW (current) | 50 KiB | 102 KiB | 180 KiB | 0.63 MiB |
| Wi-Fi, BLE, sniffer and ESP-NOW (trial build) | 71 KiB | 104 KiB | 158 KiB | 0.65 MiB |

Another 64 KiB of heap is reclaimed from the bootloader after start-up, so the radio has 128 KiB. These figures are
fixed at build time: the heap the radio really uses is only known on the board. Measured there with
`info`: 80 KiB free with Wi-Fi started, 76 KiB with the access point running. The monitor queues its
frames in 256 KiB of PSRAM.

Rules:

- Keep at least 64 KiB of SRAM free. Check `cargo xtask size` after adding a static buffer.
- Never put atomics, mutexes, channels or task state in PSRAM.
- PSRAM with DMA needs aligned buffers, and the SD/MMC peripheral cannot use it at all.
- Erasing a flash sector takes 70 ms, up to 500 ms, and code cannot run from flash meanwhile. Do not
  write to flash during a capture, and do not store counters that change every second.

### Peripherals

| Peripheral | Count | Notes |
| --- | --- | --- |
| CPU | 2 cores, 240 MHz | Core 0 runs the radio and Embassy. Core 1 is unused |
| SPI | 2 (SPI2, SPI3) | 80 MHz. One bus is shared by many devices, each with its own CS |
| I2C | 2 | 400 kHz, up to 800 kHz with strong pull-ups |
| UART | 3 | UART0 is also the ROM log |
| I2S | 2 | |
| RMT | 4 TX and 4 RX channels | 48 symbols each. Infrared, Sub-GHz and addressable LEDs compete for them |
| DMA | 5 channels | Shared by SPI, I2S, RMT, AES, SHA, camera and display |
| LEDC (PWM) | 8 channels | |
| ADC | ADC1: 10 channels | ADC2 is not usable with Wi-Fi |
| USB | 1 PHY, full speed, 12 Mbit/s | Serial/JTAG **or** OTG, not both at once |
| USB OTG | 6 endpoints plus control | At most 5 IN endpoints active, control included |

### Radio

| Limit | Consequence |
| --- | --- |
| 2.4 GHz only, 802.11 b/g/n | 5 GHz networks are invisible. That needs the ESP32-C5 |
| Bluetooth LE only | No Bluetooth Classic: no audio, no serial profile |
| One radio and one antenna | Wi-Fi and Bluetooth take turns. A sniffer loses packets while BLE is active |
| One channel at a time | Changing channel drops the Wi-Fi connection. The access point follows the station's channel |
| One mode at a time, by choice | Connection, access point, monitor and ESP-NOW exclude each other |
| Access point | 4 clients, channels 1 to 11 |
| ESP-NOW message | 250 bytes. The console line limits it to 116 |
| Sub-GHz, NFC, 125 kHz, infrared | Not in the chip: they need external modules (roadmap phase 3) |

## ESP32-C5-WROOM-1 N16R8

Not tested on hardware yet. Differences that matter:

| | ESP32-S3 | ESP32-C5 |
| --- | --- | --- |
| CPU | 2 Xtensa cores, 240 MHz | 1 RISC-V core, 240 MHz |
| SRAM | 512 KiB | 384 KiB |
| PSRAM | 8 MiB octal | 8 MiB quad |
| Wi-Fi | 2.4 GHz, Wi-Fi 4 | 2.4 and 5 GHz, Wi-Fi 6 |
| Other radio | Bluetooth LE | Bluetooth LE, 802.15.4 (Zigbee, Thread) |
| USB OTG | Yes | **No**, only Serial/JTAG: no USB keyboard |
| RMT | 4 TX and 4 RX | 2 TX and 2 RX |
| Free pins | 27 | 12 |
| Supply current | at least 500 mA | at least 600 mA |

Reserved pins: 2, 3, 7, 25, 26, 27 and 28 (strapping), 13 and 14 (USB), 15 (PSRAM).

## Sources

- [ESP32-S3-WROOM-1 datasheet](https://www.espressif.com/sites/default/files/documentation/esp32-s3-wroom-1_wroom-1u_datasheet_en.pdf) v1.8: sections 1.2, 3, 4, 5 and 6
- [ESP32-S3 datasheet](https://www.espressif.com/sites/default/files/documentation/esp32-s3_datasheet_en.pdf) v2.2: tables 2-2 and 2-8, sections 4 and 5
- [ESP32-C5-WROOM-1 datasheet](https://www.espressif.com/sites/default/files/documentation/esp32-c5-wroom-1_wroom-1u_datasheet_en.pdf): sections 1.2, 3, 4 and 6
- [ESP32-C5 datasheet](https://www.espressif.com/sites/default/files/documentation/esp32-c5_datasheet_en.pdf) v1.5
- Chip metadata of [esp-hal 1.3.0](https://github.com/esp-rs/esp-hal/tree/esp-hal-v1.3.0/esp-metadata/devices): channel counts and PSRAM restrictions
