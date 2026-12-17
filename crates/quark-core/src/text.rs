//! Printing bytes that came from outside.

use core::fmt::{self, Display, Formatter, Write as _};

/// Shows untrusted bytes without letting them inject terminal sequences: control characters are
/// escaped and bytes that are not UTF-8 are replaced.
#[derive(Debug, Clone, Copy)]
pub struct Escaped<'a>(pub &'a [u8]);

impl Display for Escaped<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for chunk in self.0.utf8_chunks() {
            for character in chunk.valid().chars() {
                if character.is_control() {
                    write!(f, "{}", character.escape_default())?;
                } else {
                    f.write_char(character)?;
                }
            }
            if !chunk.invalid().is_empty() {
                f.write_char(char::REPLACEMENT_CHARACTER)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::*;

    #[test]
    fn escapes_what_a_terminal_would_obey() {
        assert_eq!(Escaped("café".as_bytes()).to_string(), "café");
        assert_eq!(Escaped(b"a\x1b[2J\r\n").to_string(), "a\\u{1b}[2J\\r\\n");
        assert_eq!(Escaped("\u{9b}".as_bytes()).to_string(), "\\u{9b}");
        assert_eq!(Escaped(b"a\xffb").to_string(), "a\u{fffd}b");
    }
}
