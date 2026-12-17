//! Links the firmware with the memory layout provided by esp-hal.

fn main() {
    println!("cargo:rustc-link-arg-bins=-Tlinkall.x");

    // The Xtensa memory map has code and data in the same RAM, GNU ld warns about it.
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("xtensa") {
        println!("cargo:rustc-link-arg-bins=-Wl,--no-warn-rwx-segments");
    }
}
