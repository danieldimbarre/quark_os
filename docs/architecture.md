# Architecture

## Crates

```text
firmware          composition: start-up, tasks                     (binary)
  ├── quark-radio   Wi-Fi and Bluetooth services                   (esp-radio)
  ├── quark-bsp     boards: pins, peripherals, memory, start-up    (esp-hal)
  └── quark-core    types, limits, parsers, state machines         (no hardware)
xtask             project commands, runs on the host
```

Dependencies only point down. `quark-radio` and `quark-bsp` do not know each other, and nothing
depends on `firmware`.

| Crate | Put here | Never here |
| --- | --- | --- |
| `quark-core` | Domain types, protocol parsing, formatting, limits | HAL, async runtime, `unsafe` |
| `quark-bsp` | One file per board, shared start-up | Features, protocols |
| `quark-radio` | Services that own a radio peripheral | `esp-radio` types in public signatures |
| `firmware` | `main`, Embassy tasks, channels between them | Logic worth testing |

Future crates, created together with their first real content:

- `quark-usb`: USB device classes (roadmap 1.9).
- `quark-drivers`: external chips, generic over `embedded-hal` (roadmap phase 3).

## Start-up

1. `Board::init()` sets the clock, installs the log on the USB serial port, creates the internal heap
   and starts the scheduler.
2. `boot_report::log()` compares the PSRAM found with the limits of the board.
3. `main` moves each peripheral into the task that owns it.

## Patterns

**Ownership is the arbiter.** A peripheral is a value that moves into one service, so two features
cannot use it at the same time. Features that share the radio become methods of one service, not two
services.

**One way in.** The serial console drives every feature: `quark-core::console` reads the line, a task
in `firmware` runs the command and closes the answer with `ok` or `error: ...`.

**Settings.** `quark-core::settings` holds the keys, their limits and the store, generic over the
flash, so it is tested on the host. `quark-bsp` hands it the `nvs` partition. A write stops the whole
program while the flash is busy: write on a command, never periodically.

**Service and task.** A service (`Wifi`) is a struct with `async` methods, no task and no global
state. A task in `firmware` owns the service, decides when to call it and handles its errors.

**Talking between tasks.** Use `embassy_sync` channels or signals created in `firmware` and passed as
arguments. No global mutable state.

**Boards are chosen at build time.** A Cargo feature (`board-*`) picks one file of `quark-bsp`, which
exports `Board` and `FreePins`. Code outside `quark-bsp` never checks which chip it runs on.

## Limits as code

| Limit | Enforced by |
| --- | --- |
| Reserved pins | `FreePins` does not have them: using one does not compile |
| One owner per peripheral | Rust ownership |
| Internal heap size | `ModuleLimits::assert_heap_fits`, checked at build time |
| Main stack size | esp-hal fails the link below 8 KiB and guards the stack at run time |
| Firmware size | Partition table, checked by `espflash` before flashing |
| Wrong module | Boot report warns when the PSRAM size differs |
| Electrical limits | Not enforceable: read [hardware-limits.md](hardware-limits.md) |

## Decisions

| Decision | Reason | Cost |
| --- | --- | --- |
| `esp-hal`, not `esp-idf-hal` | Real `no_std`, full control, no C build | Fewer ready-made features |
| Embassy on `esp-rtos` | Async tasks without one stack each; `esp-radio` needs its scheduler | Blocking code stalls everything |
| `log`, not `defmt` | Readable in any terminal, works in host tests | Strings use flash, which is plentiful |
| Log on USB Serial/JTAG | No external converter, frees GPIO43 and GPIO44 | Console must move when USB OTG is in use |
| Console polls a blocking receiver | The logger needs a `Send` writer and the async halves are not | Up to 10 ms of latency |
| PSRAM outside the heap | Atomics do not work in PSRAM on Xtensa, and it is slower | Large buffers are placed explicitly |
| `xtask`, not shell scripts | Same language, no extra tool | None |
| Pre-release `esp-radio`, pinned | The only version that works with `esp-hal` 1.3 | Review the changelog on upgrade |
