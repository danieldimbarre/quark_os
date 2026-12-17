//! The MAC header of an 802.11 frame. Every byte here came over the air.

use crate::wifi::MacAddress;

/// What a frame is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An access point announcing itself.
    Beacon,
    /// A device looking for networks.
    ProbeRequest,
    /// The answer to a probe request.
    ProbeResponse,
    /// Authentication, before association.
    Authentication,
    /// Association and reassociation, both directions.
    Association,
    /// A device being thrown out, or leaving.
    Deauthentication,
    /// The end of an association.
    Disassociation,
    /// Management actions.
    Action,
    /// Management frames of other subtypes.
    OtherManagement,
    /// Acknowledgements and channel reservation.
    Control,
    /// Payload.
    Data,
    /// Extension frames.
    Extension,
}

impl Kind {
    /// Every kind, in the order counters list them.
    pub const ALL: [Self; 12] = [
        Self::Beacon,
        Self::ProbeRequest,
        Self::ProbeResponse,
        Self::Authentication,
        Self::Association,
        Self::Deauthentication,
        Self::Disassociation,
        Self::Action,
        Self::OtherManagement,
        Self::Control,
        Self::Data,
        Self::Extension,
    ];

    /// Short name used in reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Beacon => "beacon",
            Self::ProbeRequest => "probe request",
            Self::ProbeResponse => "probe response",
            Self::Authentication => "authentication",
            Self::Association => "association",
            Self::Deauthentication => "deauthentication",
            Self::Disassociation => "disassociation",
            Self::Action => "action",
            Self::OtherManagement => "other management",
            Self::Control => "control",
            Self::Data => "data",
            Self::Extension => "extension",
        }
    }
}

/// The fields of a frame header the firmware looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// What the frame is for.
    pub kind: Kind,
    /// Who it is addressed to.
    pub receiver: MacAddress,
    /// Who sent it. Short control frames do not say.
    pub transmitter: Option<MacAddress>,
    /// Why a device was thrown out. A protected frame hides it.
    pub reason: Option<u16>,
}

/// Length of a management or data header, without the optional fields.
const FULL_HEADER: usize = 24;
/// Flag of the second byte: the body is encrypted.
const PROTECTED: u8 = 0x40;
/// Flag of the second byte: a management header carries four more bytes.
const ORDER: u8 = 0x80;

impl Header {
    /// Returns `None` when `frame` is shorter than its header, or is not of version 0.
    #[must_use]
    pub fn parse(frame: &[u8]) -> Option<Self> {
        let &[control, flags, ..] = frame else {
            return None;
        };
        if control & 0b11 != 0 {
            return None;
        }
        let address = |at: usize| {
            let bytes = frame.get(at..at.checked_add(6)?)?;
            <[u8; 6]>::try_from(bytes).ok().map(MacAddress)
        };
        let kind = match (control >> 2 & 0b11, control >> 4) {
            (0, 0..=3) => Kind::Association,
            (0, 4) => Kind::ProbeRequest,
            (0, 5) => Kind::ProbeResponse,
            (0, 8) => Kind::Beacon,
            (0, 10) => Kind::Disassociation,
            (0, 11) => Kind::Authentication,
            (0, 12) => Kind::Deauthentication,
            (0, 13 | 14) => Kind::Action,
            (0, _) => Kind::OtherManagement,
            (1, _) => Kind::Control,
            (2, _) => Kind::Data,
            _ => Kind::Extension,
        };

        if matches!(kind, Kind::Control | Kind::Extension) {
            return Some(Self {
                kind,
                receiver: address(4)?,
                transmitter: address(10),
                reason: None,
            });
        }
        if frame.len() < FULL_HEADER {
            return None;
        }
        let readable =
            matches!(kind, Kind::Deauthentication | Kind::Disassociation) && flags & PROTECTED == 0;
        let body = FULL_HEADER + if flags & ORDER == 0 { 0 } else { 4 };
        let reason = frame
            .get(body..body + 2)
            .filter(|_| readable)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u16::from_le_bytes);
        Some(Self {
            kind,
            receiver: address(4)?,
            transmitter: address(10),
            reason,
        })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    const TO: [u8; 6] = [1; 6];
    const FROM: [u8; 6] = [2; 6];

    /// A frame with this frame control and body.
    fn frame(control: u8, flags: u8, body: &[u8]) -> Vec<u8> {
        let mut frame = std::vec![control, flags, 0, 0];
        frame.extend(TO);
        frame.extend(FROM);
        frame.extend([3; 6]);
        frame.extend([0, 0]);
        frame.extend(body);
        frame
    }

    #[test]
    fn reads_a_deauthentication() {
        let header = Header::parse(&frame(0xc0, 0, &[7, 0])).unwrap();
        assert_eq!(header.kind, Kind::Deauthentication);
        assert_eq!(header.receiver, MacAddress(TO));
        assert_eq!(header.transmitter, Some(MacAddress(FROM)));
        assert_eq!(header.reason, Some(7));
    }

    #[test]
    fn leaves_the_reason_of_a_protected_frame_alone() {
        let header = Header::parse(&frame(0xa0, PROTECTED, &[7, 0])).unwrap();
        assert_eq!((header.kind, header.reason), (Kind::Disassociation, None));
        // With the order flag the reason comes four bytes later.
        let header = Header::parse(&frame(0xc0, ORDER, &[9, 9, 9, 9, 3, 0])).unwrap();
        assert_eq!(header.reason, Some(3));
    }

    #[test]
    fn names_the_kinds() {
        for (control, kind) in [
            (0x80, Kind::Beacon),
            (0x40, Kind::ProbeRequest),
            (0x50, Kind::ProbeResponse),
            (0xb0, Kind::Authentication),
            (0x00, Kind::Association),
            (0xd0, Kind::Action),
            (0x08, Kind::Data),
            (0x88, Kind::Data),
        ] {
            assert_eq!(Header::parse(&frame(control, 0, &[])).unwrap().kind, kind);
        }
    }

    #[test]
    fn accepts_a_short_control_frame() {
        let mut acknowledgement = std::vec![0xd4, 0, 0, 0];
        acknowledgement.extend(TO);
        let header = Header::parse(&acknowledgement).unwrap();
        assert_eq!((header.kind, header.transmitter), (Kind::Control, None));
    }

    #[test]
    fn rejects_truncated_and_foreign_frames() {
        let whole = frame(0xc0, 0, &[7, 0]);
        for length in 0..FULL_HEADER {
            assert_eq!(Header::parse(&whole[..length]), None);
        }
        assert_eq!(Header::parse(&whole[..25]).unwrap().reason, None);
        assert_eq!(Header::parse(&frame(0x81, 0, &[])), None);
    }
}
