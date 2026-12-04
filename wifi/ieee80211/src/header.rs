//! Frame control field and MAC header of management and data frames.

use crate::{le16, le32, mac, Error, MacAddr};

/// The frame type held in bits 2 and 3 of the frame control field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    /// Management frames (beacon, authentication, association and so on).
    Management,
    /// Control frames (ACK, RTS, CTS and so on).
    Control,
    /// Data frames.
    Data,
    /// Extension frames.
    Extension,
}

/// Subtype values of the frames this crate deals with.
///
/// The same number means different things for management and data frames, so
/// a subtype is only meaningful together with the [`FrameType`].
pub mod subtype {
    /// Management: association request.
    pub const ASSOC_REQUEST: u8 = 0;
    /// Management: association response.
    pub const ASSOC_RESPONSE: u8 = 1;
    /// Management: reassociation request.
    pub const REASSOC_REQUEST: u8 = 2;
    /// Management: reassociation response.
    pub const REASSOC_RESPONSE: u8 = 3;
    /// Management: probe request.
    pub const PROBE_REQUEST: u8 = 4;
    /// Management: probe response.
    pub const PROBE_RESPONSE: u8 = 5;
    /// Management: beacon.
    pub const BEACON: u8 = 8;
    /// Management: disassociation.
    pub const DISASSOC: u8 = 10;
    /// Management: authentication.
    pub const AUTH: u8 = 11;
    /// Management: deauthentication.
    pub const DEAUTH: u8 = 12;
    /// Management: action.
    pub const ACTION: u8 = 13;
    /// Data: plain data.
    pub const DATA: u8 = 0;
    /// Data: null function (no payload).
    pub const NULL: u8 = 4;
    /// Data: QoS data.
    pub const QOS_DATA: u8 = 8;
    /// Data: QoS null function (no payload).
    pub const QOS_NULL: u8 = 12;
}

/// The 16-bit frame control field, as the little-endian value read from the
/// first two bytes of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameControl(pub u16);

impl FrameControl {
    /// To DS flag.
    pub const TO_DS: u16 = 0x0100;
    /// From DS flag.
    pub const FROM_DS: u16 = 0x0200;
    /// More Fragments flag.
    pub const MORE_FRAGMENTS: u16 = 0x0400;
    /// Retry flag.
    pub const RETRY: u16 = 0x0800;
    /// Power Management flag.
    pub const POWER_MGMT: u16 = 0x1000;
    /// More Data flag.
    pub const MORE_DATA: u16 = 0x2000;
    /// Protected Frame flag.
    pub const PROTECTED: u16 = 0x4000;
    /// Order flag (in QoS data and management frames: HT Control present).
    pub const ORDER: u16 = 0x8000;

    /// Composes a frame control value for protocol version 0. `flags` is an
    /// OR of the flag constants of this type; other bits of it are ignored.
    pub fn new(frame_type: FrameType, subtype: u8, flags: u16) -> Self {
        let frame_type: u16 = match frame_type {
            FrameType::Management => 0,
            FrameType::Control => 1,
            FrameType::Data => 2,
            FrameType::Extension => 3,
        };
        FrameControl((frame_type << 2) | (u16::from(subtype & 0x0f) << 4) | (flags & 0xff00))
    }

    /// Reads the frame control field from the start of a frame.
    pub fn parse(frame: &[u8]) -> Result<Self, Error> {
        le16(frame, 0).map(FrameControl).ok_or(Error::TooShort)
    }

    /// The two bytes of the field in transmission order.
    pub fn to_bytes(self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    /// Protocol version; 0 for every frame this crate handles.
    pub fn protocol_version(self) -> u8 {
        (self.0 & 0x0003) as u8
    }

    /// Frame type.
    pub fn frame_type(self) -> FrameType {
        match (self.0 >> 2) & 0x0003 {
            0 => FrameType::Management,
            1 => FrameType::Control,
            2 => FrameType::Data,
            _ => FrameType::Extension,
        }
    }

    /// Frame subtype (see [`subtype`]).
    pub fn subtype(self) -> u8 {
        ((self.0 >> 4) & 0x000f) as u8
    }

    /// True for a management frame of the given subtype.
    pub fn is_mgmt(self, subtype: u8) -> bool {
        self.frame_type() == FrameType::Management && self.subtype() == subtype
    }

    /// True for any data frame, with or without payload.
    pub fn is_data(self) -> bool {
        self.frame_type() == FrameType::Data
    }

    /// True for a data frame that carries a QoS Control field.
    pub fn is_qos_data(self) -> bool {
        self.is_data() && self.subtype() & 0x08 != 0
    }

    /// True for a data frame of a subtype that carries no payload (null
    /// function, QoS null and the contention-free variants).
    pub fn is_null_data(self) -> bool {
        self.is_data() && self.subtype() & 0x04 != 0
    }

    /// To DS flag: the frame goes from a station to the access point.
    pub fn to_ds(self) -> bool {
        self.0 & Self::TO_DS != 0
    }

    /// From DS flag: the frame comes from the access point.
    pub fn from_ds(self) -> bool {
        self.0 & Self::FROM_DS != 0
    }

    /// More Fragments flag.
    pub fn more_fragments(self) -> bool {
        self.0 & Self::MORE_FRAGMENTS != 0
    }

    /// Retry flag: the frame is a retransmission.
    pub fn retry(self) -> bool {
        self.0 & Self::RETRY != 0
    }

    /// Power Management flag: the sender goes to power save after the frame.
    pub fn power_mgmt(self) -> bool {
        self.0 & Self::POWER_MGMT != 0
    }

    /// More Data flag: the access point holds more frames for the station.
    pub fn more_data(self) -> bool {
        self.0 & Self::MORE_DATA != 0
    }

    /// Protected Frame flag: the frame body is (or was) encrypted.
    pub fn protected(self) -> bool {
        self.0 & Self::PROTECTED != 0
    }

    /// Order flag.
    pub fn order(self) -> bool {
        self.0 & Self::ORDER != 0
    }
}

/// The MAC header of a management or data frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Frame control field.
    pub fc: FrameControl,
    /// Duration/ID field.
    pub duration: u16,
    /// Address 1: the receiver.
    pub addr1: MacAddr,
    /// Address 2: the transmitter.
    pub addr2: MacAddr,
    /// Address 3: BSSID, source or destination, depending on To DS/From DS.
    pub addr3: MacAddr,
    /// Sequence control field: fragment number in the low 4 bits, sequence
    /// number in the upper 12.
    pub seq_ctrl: u16,
    /// Address 4, present only in data frames with both To DS and From DS.
    pub addr4: Option<MacAddr>,
    /// QoS Control field, present in QoS data frames.
    pub qos_ctrl: Option<u16>,
    /// HT Control field, present in management and QoS data frames that have
    /// the Order bit set.
    pub ht_ctrl: Option<u32>,
    /// Length of the whole header in bytes, including address 4, QoS Control
    /// and HT Control when present. The frame body starts at this offset.
    pub len: usize,
}

impl Header {
    /// Parses the header of a management or data frame.
    ///
    /// Control and extension frames, and frames whose protocol version is not
    /// 0, give [`Error::Unsupported`]: their headers have other layouts.
    pub fn parse(frame: &[u8]) -> Result<Header, Error> {
        let fc = FrameControl::parse(frame)?;
        if fc.protocol_version() != 0 {
            return Err(Error::Unsupported);
        }
        let is_data = match fc.frame_type() {
            FrameType::Management => false,
            FrameType::Data => true,
            FrameType::Control | FrameType::Extension => return Err(Error::Unsupported),
        };
        let duration = le16(frame, 2).ok_or(Error::TooShort)?;
        let addr1 = mac(frame, 4).ok_or(Error::TooShort)?;
        let addr2 = mac(frame, 10).ok_or(Error::TooShort)?;
        let addr3 = mac(frame, 16).ok_or(Error::TooShort)?;
        let seq_ctrl = le16(frame, 22).ok_or(Error::TooShort)?;
        let mut len = 24;

        let mut addr4 = None;
        if is_data && fc.to_ds() && fc.from_ds() {
            addr4 = Some(mac(frame, len).ok_or(Error::TooShort)?);
            len += 6;
        }
        let mut qos_ctrl = None;
        if fc.is_qos_data() {
            qos_ctrl = Some(le16(frame, len).ok_or(Error::TooShort)?);
            len += 2;
        }
        let mut ht_ctrl = None;
        if fc.order() && (!is_data || qos_ctrl.is_some()) {
            ht_ctrl = Some(le32(frame, len).ok_or(Error::TooShort)?);
            len += 4;
        }

        Ok(Header {
            fc,
            duration,
            addr1,
            addr2,
            addr3,
            seq_ctrl,
            addr4,
            qos_ctrl,
            ht_ctrl,
            len,
        })
    }

    /// Sequence number (0 to 4095).
    pub fn sequence_number(&self) -> u16 {
        self.seq_ctrl >> 4
    }

    /// Fragment number (0 to 15).
    pub fn fragment_number(&self) -> u8 {
        (self.seq_ctrl & 0x000f) as u8
    }

    /// Traffic identifier from the QoS Control field, for QoS data frames.
    pub fn tid(&self) -> Option<u8> {
        self.qos_ctrl.map(|qos| (qos & 0x000f) as u8)
    }

    /// The part of `frame` after this header; empty if `frame` is shorter
    /// than the header.
    pub fn body<'a>(&self, frame: &'a [u8]) -> &'a [u8] {
        frame.get(self.len..).unwrap_or(&[])
    }
}
