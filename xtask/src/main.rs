//! Project commands. They pick the toolchain, target and features of each board, so nobody has to
//! remember them.

mod console;

use std::{
    env,
    process::{Command, ExitCode},
};

const HELP: &str = "\
Usage: cargo xtask <command> [--board <name>]
       cargo xtask send [--port <path>] [--seconds <n>] <console command>...
       cargo xtask secret [--port <path>] <setting>
       cargo xtask listen [--port <path>] [--seconds <n>]
       cargo xtask capture [--port <path>] [--seconds <n>] <file.pcap> [<channel>|hop]

Commands:
  build    Build the release firmware
  run      Build, flash and open the serial monitor (needs espflash)
  clippy   Lint the firmware
  size     Show the memory sections of the release firmware
  test     Run the host tests
  send     Run commands on the console of the board and print the answers
  secret   Type a password without showing it and store it on the board
  listen   Print what the board logs
  capture  Write what the packet monitor hears to a PCAP file
  ci       Everything that must pass before a commit, for every board

Boards: s3-n16r8 (default), c5-n16r8";

/// Commands run from the workspace root, wherever `cargo xtask` was called.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

/// Loads the linker installed by espup, when its environment file exists.
const WITH_ESP_ENV: &str = r#"[ -f "$HOME/export-esp.sh" ] && . "$HOME/export-esp.sh"; exec "$@""#;

type Result = std::result::Result<(), String>;

struct Board {
    name: &'static str,
    target: &'static str,
    /// Xtensa is not part of upstream Rust: it needs Espressif's toolchain and its own `core`.
    xtensa: bool,
}

const BOARDS: &[Board] = &[
    Board {
        name: "s3-n16r8",
        target: "xtensa-esp32s3-none-elf",
        xtensa: true,
    },
    Board {
        name: "c5-n16r8",
        target: "riscv32imac-unknown-none-elf",
        xtensa: false,
    },
];

impl Board {
    fn find(name: &str) -> std::result::Result<&'static Self, String> {
        BOARDS
            .iter()
            .find(|board| board.name == name)
            .ok_or_else(|| format!("unknown board `{name}`"))
    }

    /// Runs a cargo subcommand on the firmware for this board.
    fn cargo(&self, subcommand: &str, extra: &[&str]) -> Result {
        let feature = format!("board-{}", self.name);
        let mut args = vec!["-c", WITH_ESP_ENV, "sh", "cargo"];
        if self.xtensa {
            args.push("+esp");
        }
        args.extend([subcommand, "--package", "quark-firmware", "--release"]);
        args.extend(["--features", &feature, "--target", self.target]);
        if self.xtensa {
            args.push("-Zbuild-std=core,alloc");
        }
        args.extend(extra);
        run("sh", &args)
    }

    fn clippy(&self) -> Result {
        // `--workspace` is not possible: each board needs its own features.
        let packages = ["--package", "quark-bsp", "--package", "quark-radio"];
        self.cargo("clippy", &[&packages[..], &["--", "-Dwarnings"]].concat())
    }

    fn size(&self) -> Result {
        self.cargo("build", &[])?;
        let elf = format!("target/{}/release/quark-os", self.target);
        run("sh", &["-c", WITH_ESP_ENV, "sh", "size", "-A", &elf])
    }
}

fn run(program: &str, args: &[&str]) -> Result {
    let status = Command::new(program)
        .args(args)
        .current_dir(ROOT)
        .status()
        .map_err(|error| format!("cannot run `{program}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program}` failed with {status}"))
    }
}

fn ci() -> Result {
    run("cargo", &["fmt", "--all", "--check"])?;
    run("cargo", &["clippy", "--all-targets", "--", "-Dwarnings"])?;
    run("cargo", &["test"])?;
    for board in BOARDS {
        board.clippy()?;
        board.cargo("build", &[])?;
    }
    Ok(())
}

fn dispatch(args: &[String]) -> Result {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["send", rest @ ..] => return console::send(rest),
        ["secret", rest @ ..] => return console::secret(rest),
        ["listen", rest @ ..] => return console::listen(rest),
        ["capture", rest @ ..] => return console::capture(rest),
        _ => {}
    }
    let (command, board) = match args[..] {
        [command] => (command, "s3-n16r8"),
        [command, "--board", board] => (command, board),
        _ => return Err(HELP.into()),
    };
    let board = Board::find(board)?;

    match command {
        "build" => board.cargo("build", &[]),
        "run" => board.cargo("run", &[]),
        "clippy" => board.clippy(),
        "size" => board.size(),
        "test" => run("cargo", &["test"]),
        "ci" => ci(),
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
