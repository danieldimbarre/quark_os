//! Telnet option negotiation (RFC 854), just enough to talk to a plain-text service: every option
//! is refused, so the connection stays in its default, unnegotiated mode.

/// Telnet control bytes used here.
mod byte {
    /// Marks the start of a command.
    pub const IAC: u8 = 255;
    pub const WILL: u8 = 251;
    pub const WONT: u8 = 252;
    pub const DO: u8 = 253;
    pub const DONT: u8 = 254;
    /// Subnegotiation: an option's data, ended by `IAC SE`.
    pub const SB: u8 = 250;
    pub const SE: u8 = 240;
}

/// What one byte of input produced.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// A byte of the conversation itself, if this one carried one.
    pub data: Option<u8>,
    /// The three bytes to send back, if the peer asked about an option.
    pub reply: Option<[u8; 3]>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Data,
    Command,
    /// Waiting for the option that `WILL`, `WONT`, `DO` or `DONT` names.
    Option(u8),
    Subnegotiation,
    /// Inside a subnegotiation, just after an `IAC`: `SE` ends it, anything else continues it.
    SubnegotiationIac,
}

/// Strips negotiation out of a byte stream and answers it, refusing every option.
#[derive(Debug, Default, Clone, Copy)]
pub struct Filter {
    state: State,
}

impl Filter {
    /// Reads one byte of the connection.
    pub fn feed(&mut self, input: u8) -> Step {
        match (self.state, input) {
            (State::Data, byte::IAC) => {
                self.state = State::Command;
                Step::default()
            }
            (State::Data, _) => Step {
                data: Some(input),
                reply: None,
            },
            // `IAC IAC` is one literal 0xff of data.
            (State::Command, byte::IAC) => {
                self.state = State::Data;
                Step {
                    data: Some(byte::IAC),
                    reply: None,
                }
            }
            (State::Command, byte::WILL | byte::WONT | byte::DO | byte::DONT) => {
                self.state = State::Option(input);
                Step::default()
            }
            (State::Command, byte::SB) => {
                self.state = State::Subnegotiation;
                Step::default()
            }
            // A command with no option, such as a line break request: nothing to refuse.
            (State::Command, _) => {
                self.state = State::Data;
                Step::default()
            }
            (State::Option(command), option) => {
                self.state = State::Data;
                let refusal = match command {
                    byte::WILL => byte::DONT,
                    byte::DO => byte::WONT,
                    // The peer already refused: no answer is owed.
                    _ => return Step::default(),
                };
                Step {
                    data: None,
                    reply: Some([byte::IAC, refusal, option]),
                }
            }
            (State::Subnegotiation, byte::IAC) => {
                self.state = State::SubnegotiationIac;
                Step::default()
            }
            (State::Subnegotiation, _) => Step::default(),
            (State::SubnegotiationIac, byte::SE) => {
                self.state = State::Data;
                Step::default()
            }
            (State::SubnegotiationIac, byte::IAC) => Step::default(),
            (State::SubnegotiationIac, _) => {
                self.state = State::Subnegotiation;
                Step::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(bytes: &[u8]) -> (heapless::Vec<u8, 32>, heapless::Vec<u8, 32>) {
        let mut filter = Filter::default();
        let mut data = heapless::Vec::new();
        let mut replies = heapless::Vec::new();
        for &byte in bytes {
            let step = filter.feed(byte);
            if let Some(byte) = step.data {
                data.push(byte).unwrap();
            }
            if let Some(reply) = step.reply {
                replies.extend_from_slice(&reply).unwrap();
            }
        }
        (data, replies)
    }

    #[test]
    fn passes_plain_text_through() {
        let (data, replies) = feed(b"hello");
        assert_eq!(data, b"hello".as_slice());
        assert!(replies.is_empty());
    }

    #[test]
    fn refuses_every_option_offered() {
        let (data, replies) = feed(&[byte::IAC, byte::WILL, 1, b'a', byte::IAC, byte::DO, 31]);
        assert_eq!(data, b"a".as_slice());
        assert_eq!(
            replies,
            [byte::IAC, byte::DONT, 1, byte::IAC, byte::WONT, 31].as_slice()
        );
    }

    #[test]
    fn does_not_answer_a_refusal() {
        let (data, replies) = feed(&[byte::IAC, byte::WONT, 1, byte::IAC, byte::DONT, 1]);
        assert!(data.is_empty());
        assert!(replies.is_empty());
    }

    #[test]
    fn an_escaped_0xff_is_one_data_byte() {
        let (data, replies) = feed(&[byte::IAC, byte::IAC]);
        assert_eq!(data, [0xff].as_slice());
        assert!(replies.is_empty());
    }

    #[test]
    fn subnegotiation_is_discarded() {
        let (data, replies) = feed(&[byte::IAC, byte::SB, 24, 0, byte::IAC, byte::SE, b'x']);
        assert_eq!(data, b"x".as_slice());
        assert!(replies.is_empty());
    }

    #[test]
    fn an_escaped_0xff_inside_subnegotiation_does_not_end_it() {
        let (data, _) = feed(&[
            byte::IAC,
            byte::SB,
            byte::IAC,
            byte::IAC,
            byte::IAC,
            byte::SE,
            b'x',
        ]);
        assert_eq!(data, b"x".as_slice());
    }
}
