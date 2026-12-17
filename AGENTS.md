# QuarkOS: instructions for agents

QuarkOS is a `no_std` Rust firmware for a lab multi-tool, in the spirit of the Flipper Zero and the
High Boy. The first board is an ESP32-S3-WROOM-1 N16R8. An ESP32-C5 board comes later and must keep
compiling today.

Current phase: **only what is inside the chip** (Wi-Fi, Bluetooth LE, USB, flash, PSRAM). Do not add
drivers for external modules until `docs/roadmap.md` says so.

## Read first

| Document | When |
| --- | --- |
| [docs/roadmap.md](docs/roadmap.md) | Always: pick the task and read its notes |
| [docs/hardware-limits.md](docs/hardware-limits.md) | Before using a pin, a peripheral or memory |
| [docs/architecture.md](docs/architecture.md) | Before creating a file or a dependency |
| [docs/extending.md](docs/extending.md) | Before adding a service, a driver or a board |
| [docs/references.md](docs/references.md) | Before writing a driver or protocol from zero |

## Commands

```sh
cargo xtask ci                       # must pass before every commit
cargo test                           # host tests only, a few seconds
cargo xtask build --board s3-n16r8   # boards: s3-n16r8 (default), c5-n16r8
cargo xtask size                     # RAM and flash used by each section
cargo xtask run                      # flash and monitor, only when the user asks for it
cargo xtask send info "wifi scan"    # run console commands on the board, without resetting it
cargo xtask listen --seconds 20      # print what the board logs
cargo xtask capture out.pcap 6       # save what the packet monitor hears
cargo xtask secret wifi.password     # for the user: asks for a password on their terminal
```

Always go through `cargo xtask`: it selects the toolchain, target and features of the board.

`cargo xtask run` needs an interactive terminal. Without one, flash with the `espflash flash` line of
[.cargo/config.toml](.cargo/config.toml), then drive the board with `cargo xtask send`. For the boot
log use `timeout 30 espflash monitor --non-interactive`, which resets the board and can lose the
first lines. `espflash reset` hangs while another program reads the port.
Setup of a new machine is in the [README](README.md#setup).

## Console

The serial console is how the board is tested, by people and by programs. A feature is not done
until it can be driven from it without resetting the board:

- Add the command to `quark-core::console`, with a test, and list it in `Command::HELP`.
- A command answers zero or more lines, then exactly one `ok` or `error: <reason>` line.
- A command ends by itself. Something that runs longer has commands to start and stop it, and a
  time limit.

## Workflow

1. Take one task from the roadmap. One agent per task; agents working in parallel use one
   `git worktree` and one branch each.
2. Look the feature up in `docs/references.md` and read the original code before writing yours.
3. Put parsing, state machines and formatting in `quark-core` with tests. Keep hardware crates thin.
4. Commit each working step, then update the status of the task in the roadmap.
5. Report what was tested and what was not. Compiling is not proof that it works on the board:
   only the user, or a serial log, can mark a task as verified on hardware.

Do only what the task asks. Put other ideas in the roadmap instead of the diff.

## Commits

- Format: `type: Short description`, in English, at most 60 characters after the colon.
  Examples: `feat: Wifi connection`, `fix: Scan timeout`, `refactor: Split console parser`.
- Types: `feat`, `fix`, `refactor`, `chore`, `docs`, `test`, `perf`, `build`, `ci`, `revert`.
- One change per commit, and every commit passes `cargo xtask ci`, so any of them can be reverted.
- **Never push.** The user pushes. Never rewrite commits that are already on `origin`.
- The hook in `.githooks` checks the format. Enable it once per clone with
  `git config core.hooksPath .githooks`.

## Code rules

Base: [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html),
[Rust Style Guide](https://doc.rust-lang.org/style-guide/),
[Mozilla's Rust guidance](https://firefox-source-docs.mozilla.org/writing-rust-code/index.html) and
[The Embedded Rust Book](https://docs.rust-embedded.org/book/). `rustfmt` and `clippy` settle style.

- **`no_std` everywhere** except `xtask`. No `esp-idf-sys`, no C code.
- **Minimal.** No trait with a single implementation, no option nobody uses, no placeholder module.
- **Memory is bounded.** Use `heapless` or statics with a named capacity. `alloc` is reserved for
  `esp-radio` and its direct results.
- **No panics** after start-up. Return a `Result` with a `thiserror` enum or struct. `unwrap`,
  `expect` and unchecked indexing are linted; tests may use them.
- **No `unsafe`.** If a driver truly needs it, allow it on that item with a `// SAFETY:` comment.
- **Never block.** No busy loop and no blocking wait in a task: `await` a timer, a signal or an
  interrupt.
- **Radio input is hostile.** Validate every length. Escape text before printing it.
- **Comments are short English**, and say why, not what. Public items have a one-line doc comment.
- **No secrets in the repository**: SSIDs, passwords and captures stay out of code and tests.

Silence a lint with `#[expect(lint, reason = "...")]`, never with a bare `allow`.

## Dependencies

- Versions live in the root `Cargo.toml`. Crates use `name.workspace = true`.
- Prefer a maintained `no_std` crate over porting C code. Check its license and last release.
- Espressif crates (`esp-*`) move together, in one commit.
- APIs of `esp-hal` and `esp-radio` change often. Read the source of the version in `Cargo.lock`
  (`~/.cargo/registry/src`) or its docs, do not rely on memory.

## Porting code

QuarkOS is AGPL-3.0-or-later because it ports code from Bruce (AGPL-3.0-or-later) and TentacleOS
(GPL-3.0-or-later). Rewrite the logic in idiomatic Rust instead of translating line by line, start
the file with its origin, and add it to [THIRD_PARTY.md](THIRD_PARTY.md):

```rust
// Ported from TentacleOS (GPL-3.0-or-later), firmware_p4/.../ducky_parser.c @ d52521c.
```

Do not copy code without a compatible license, nor manufacturer keys.

## Radio safety

The tool is for the user's own lab: devices they own or are allowed to test.

- Receiving comes first. Passive features need no special care.
- A feature that transmits test traffic is off by default, acts on one target the user picked,
  stops by itself after a timeout, and respects local radio regulations.
- Out of scope: jammers and indiscriminate flooding. They disturb third parties and are illegal in
  most countries.
