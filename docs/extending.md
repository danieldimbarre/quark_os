# Extending QuarkOS

The packet monitor is a complete example. It touches each layer once:

| Layer | File |
| --- | --- |
| Types, parsing and state, with tests | [quark-core/src/monitor.rs](../crates/quark-core/src/monitor.rs), [frame.rs](../crates/quark-core/src/frame.rs) |
| Hardware side, a method of the radio service | [quark-radio/src/wifi/monitor.rs](../crates/quark-radio/src/wifi/monitor.rs) |
| Console command | [quark-core/src/console.rs](../crates/quark-core/src/console.rs) |
| What the command does, and its periodic work | [firmware/src/services/monitor.rs](../firmware/src/services/monitor.rs) |

## Add a service or feature

1. Model the result in `quark-core`: plain types, `Display` when it is shown, bounded collections.
   Write the tests first; they run in seconds on the host.
2. Add the hardware side as a method of the service that already owns the peripheral, or as a new
   service when the peripheral is new. Convert driver types to `quark-core` types in private
   functions.
3. If the board does not hand out the peripheral yet, add it as a field of `Board` in **every** board
   that has it.
4. Add its console command in `quark-core::console` and run it from a new module in
   `firmware/src/services/`, returning the error to the console. Work that goes on after the command
   goes in a `tick_*` method, called every 10 ms: it must not wait.
5. A feature that holds the radio gets a variant in `quark-core::radio::Mode`, claims it before
   touching the driver, releases it when it stops and has a time limit.
6. Run `cargo xtask size` and compare it with the table in
   [hardware-limits.md](hardware-limits.md#memory).
7. Drive every command on the board, including switching from and to the other modes: the driver can
   panic at run time on things that compile.

## Add a setting

Add a variant to `NumberKey` or `TextKey` in
[quark-core/src/settings.rs](../crates/quark-core/src/settings.rs), list it in `Key::ALL` and give it
a name, its limits and a flash identifier that was never used. Add it to `Key::is_secret` when it must
never be shown. The console lists and changes it without further work.

Keep all stored values far below the 16 KiB of the `nvs` partition: a store that reports itself full is
taken as damaged and erased.

## Add a driver for an external chip

Not before phase 3 of the [roadmap](roadmap.md).

1. Search crates.io for a maintained `no_std` driver that uses `embedded-hal` 1.0. Use it if its
   license is compatible and it does what is needed.
2. Otherwise create `crates/quark-drivers` (first driver only) with one module per chip, and start
   from the sources in [references.md](references.md) and the datasheet.
3. Make the driver generic over the bus, never over a chip of Espressif:

   ```rust
   /// CC1101 Sub-GHz transceiver.
   pub struct Cc1101<SPI> {
       spi: SPI,
   }

   impl<SPI: embedded_hal_async::spi::SpiDevice> Cc1101<SPI> {
       /// Resets the chip and checks its identity.
       pub async fn new(spi: SPI) -> Result<Self, Error<SPI::Error>> { /* ... */ }
   }
   ```

4. `SpiDevice` (not `SpiBus`) lets several chips share one bus. Build it with `embassy-embedded-hal`.
5. Read the identity register in `new` and return an error when the chip does not answer.
6. Keep register maps and framing in pure functions and test them on the host.
7. Give the wiring a name in the board file: move the pins from `FreePins` to a field such as
   `sub_ghz`, so the same pin cannot be used twice.

## Add a board

1. Copy the closest file in `crates/quark-bsp/src/boards/`. List in its header every pin that is not
   handed out, and why.
2. Add a `ModuleLimits` constant in `quark-core/src/limits.rs`, from the module datasheet.
3. Add the `board-<name>` feature to `quark-bsp` and `firmware`, and the module to the `cfg_select!`
   in `quark-bsp/src/lib.rs`. For a new chip, also add its feature to `quark-radio`.
4. Add a row to `BOARDS` in `xtask/src/main.rs`, and a runner in `.cargo/config.toml` for a new target.
5. Add a partition table if the flash is not 16 MiB.
6. Document the differences in [hardware-limits.md](hardware-limits.md).
7. `cargo xtask ci` now checks the new board too. Nothing above `quark-bsp` should have changed.
