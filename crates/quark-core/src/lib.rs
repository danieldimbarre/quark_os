//! Hardware-independent core of QuarkOS.
//!
//! Nothing here may depend on a chip, a HAL or an async runtime, so every module is tested on the
//! host with `cargo test`.

#![no_std]

pub mod console;
pub mod limits;
pub mod radio;
pub mod settings;
pub mod station;
pub mod text;
pub mod wifi;
