//! Radio services.
//!
//! Services translate between `esp-radio` and the types of `quark-core`. No `esp-radio` type is
//! part of the public API, so a driver upgrade or a new chip stays inside this crate.

#![no_std]

pub mod wifi;
