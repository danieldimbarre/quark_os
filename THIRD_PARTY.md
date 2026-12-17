# Third-party code

Files ported from other projects. Add a row in the same commit that ports the code.

| File | Origin | Commit | License |
| --- | --- | --- | --- |
| `crates/quark-radio/src/wifi/access_point.rs`, the DHCP loop | [edge-dhcp](https://github.com/sysgrok/edge-net) `io::server::run` | 0.8.1 | MIT or Apache-2.0 |

Projects QuarkOS may port from:

| Project | License | Copyright |
| --- | --- | --- |
| [TentacleOS](https://github.com/HighCodeh/TentacleOS) | GPL-3.0-or-later | 2025 HIGH CODE LLC |
| [Bruce](https://github.com/BruceDevices/firmware) | AGPL-3.0-or-later | Bruce contributors. Parts come from other projects, see its `THIRD_PARTY.md` |

Rust dependencies keep their own licenses, listed in their `Cargo.toml`.
