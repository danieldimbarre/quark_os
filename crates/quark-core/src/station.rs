//! When a station tries to reach its network: retries with a growing delay.

use core::{
    fmt::{self, Display, Formatter},
    time::Duration,
};

/// Delay before the first retry. It doubles after each failure.
const FIRST_DELAY: Duration = Duration::from_secs(1);
/// Longest delay between two attempts.
const MAX_DELAY: Duration = Duration::from_secs(60);
/// Rejections in a row after which trying again cannot help: a wrong password never fixes itself.
/// Not one, because a weak signal can also break the handshake.
const MAX_REJECTIONS: u8 = 3;

/// Why an attempt to join a network failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConnectFailure {
    /// No access point has the name, or its signal is too weak.
    #[error("network not found")]
    NotFound,
    /// The network is open or weaker than WPA2, and a password is set.
    #[error("the network is less secure than a password asks for")]
    Insecure,
    /// The access point refused the credentials.
    #[error("authentication failed, check the password")]
    Authentication,
    /// Nothing came back in time.
    #[error("no answer in time")]
    Timeout,
    /// Anything else, including a driver that rejects the request.
    #[error("connection failed, see the log")]
    Other,
}

/// Where the connection stands.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nobody asked to connect.
    #[default]
    Off,
    /// Joined to the network.
    Connected,
    /// Not joined: the next attempt is due at `until`.
    Waiting {
        /// Time of the next attempt, since start-up.
        until: Duration,
        /// How the last attempt failed, when there was one.
        failure: Option<ConnectFailure>,
    },
    /// Trying again cannot help.
    GaveUp(ConnectFailure),
}

/// What the owner of the radio has to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing.
    Stay,
    /// The connection was just lost.
    Lost,
    /// Try to connect.
    Connect,
}

/// Decides when to connect. Times are counted from start-up.
#[derive(Debug, Default)]
pub struct Reconnect {
    state: State,
    delay: Duration,
    rejections: u8,
}

impl Reconnect {
    /// Asks for a connection, starting now.
    pub fn start(&mut self) {
        *self = Self {
            state: State::Waiting {
                until: Duration::ZERO,
                failure: None,
            },
            delay: FIRST_DELAY,
            rejections: 0,
        };
    }

    /// Stops asking.
    pub fn stop(&mut self) {
        self.state = State::Off;
    }

    /// Where the connection stands.
    #[must_use]
    pub const fn state(&self) -> State {
        self.state
    }

    /// Call often, with whether the radio is joined right now.
    pub fn poll(&mut self, now: Duration, joined: bool) -> Step {
        match self.state {
            State::Connected if !joined => {
                self.state = State::Waiting {
                    until: now.saturating_add(FIRST_DELAY),
                    failure: None,
                };
                Step::Lost
            }
            State::Waiting { until, .. } if now >= until => Step::Connect,
            _ => Step::Stay,
        }
    }

    /// Records that an attempt worked.
    pub fn succeeded(&mut self) {
        self.state = State::Connected;
        self.delay = FIRST_DELAY;
        self.rejections = 0;
    }

    /// Records that an attempt failed.
    pub fn failed(&mut self, now: Duration, failure: ConnectFailure) {
        self.rejections = if failure == ConnectFailure::Authentication {
            self.rejections.saturating_add(1)
        } else {
            0
        };
        self.state = if self.rejections >= MAX_REJECTIONS {
            State::GaveUp(failure)
        } else {
            let until = now.saturating_add(self.delay);
            self.delay = self.delay.saturating_mul(2).min(MAX_DELAY);
            State::Waiting {
                until,
                failure: Some(failure),
            }
        };
    }
}

/// A [`State`] as the console shows it at time `now`.
#[derive(Debug, Clone, Copy)]
pub struct Status {
    /// The state to show.
    pub state: State,
    /// Time since start-up.
    pub now: Duration,
}

impl Display for Status {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.state {
            State::Off => f.write_str("off"),
            State::Connected => f.write_str("connected"),
            State::Waiting { until, failure } => {
                let wait = until.saturating_sub(self.now).as_millis().div_ceil(1000);
                write!(f, "retrying in {wait} s")?;
                failure.map_or(Ok(()), |failure| write!(f, " ({failure})"))
            }
            State::GaveUp(failure) => write!(f, "stopped: {failure}"),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::*;

    const fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn started() -> Reconnect {
        let mut reconnect = Reconnect::default();
        reconnect.start();
        reconnect
    }

    /// Fails an attempt at `now` and returns how long the next one waits.
    fn wait_after(reconnect: &mut Reconnect, now: Duration, failure: ConnectFailure) -> u64 {
        reconnect.failed(now, failure);
        match reconnect.state() {
            State::Waiting { until, .. } => (until - now).as_secs(),
            state => panic!("{state:?}"),
        }
    }

    #[test]
    fn connects_only_when_asked() {
        let mut reconnect = Reconnect::default();
        assert_eq!(reconnect.poll(seconds(5), false), Step::Stay);
        reconnect.start();
        assert_eq!(reconnect.poll(seconds(5), false), Step::Connect);
        reconnect.stop();
        assert_eq!(reconnect.poll(seconds(9), false), Step::Stay);
    }

    #[test]
    fn doubles_the_delay_up_to_a_minute() {
        let mut reconnect = started();
        for expected in [1, 2, 4, 8, 16, 32, 60, 60] {
            let wait = wait_after(&mut reconnect, seconds(10), ConnectFailure::NotFound);
            assert_eq!(wait, expected);
        }
        assert_eq!(reconnect.poll(seconds(69), false), Step::Stay);
        assert_eq!(reconnect.poll(seconds(70), false), Step::Connect);
    }

    #[test]
    fn notices_a_lost_connection_and_starts_over() {
        let mut reconnect = started();
        wait_after(&mut reconnect, seconds(0), ConnectFailure::Timeout);
        wait_after(&mut reconnect, seconds(2), ConnectFailure::Timeout);
        reconnect.succeeded();
        assert_eq!(reconnect.poll(seconds(20), true), Step::Stay);
        assert_eq!(reconnect.poll(seconds(30), false), Step::Lost);
        assert_eq!(reconnect.poll(seconds(30), false), Step::Stay);
        assert_eq!(reconnect.poll(seconds(31), false), Step::Connect);
        let wait = wait_after(&mut reconnect, seconds(31), ConnectFailure::NotFound);
        assert_eq!(wait, 1);
    }

    #[test]
    fn gives_up_after_three_rejections_in_a_row() {
        let mut reconnect = started();
        for failure in [
            ConnectFailure::Authentication,
            ConnectFailure::Authentication,
            ConnectFailure::NotFound,
            ConnectFailure::Authentication,
            ConnectFailure::Authentication,
        ] {
            wait_after(&mut reconnect, seconds(1), failure);
        }
        reconnect.failed(seconds(2), ConnectFailure::Authentication);
        assert_eq!(
            reconnect.state(),
            State::GaveUp(ConnectFailure::Authentication)
        );
        assert_eq!(reconnect.poll(seconds(500), false), Step::Stay);
    }

    #[test]
    fn describes_each_state() {
        let mut reconnect = started();
        let show = |reconnect: &Reconnect, now| {
            Status {
                state: reconnect.state(),
                now,
            }
            .to_string()
        };
        reconnect.failed(seconds(4), ConnectFailure::NotFound);
        assert_eq!(
            show(&reconnect, Duration::from_millis(4200)),
            "retrying in 1 s (network not found)"
        );
        reconnect.succeeded();
        assert_eq!(show(&reconnect, seconds(5)), "connected");
        reconnect.stop();
        assert_eq!(show(&reconnect, seconds(5)), "off");
    }
}
