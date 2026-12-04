//! Building and parsing IEEE 802.11 frames for the station (client) side.
//!
//! The crate covers what a driver needs to scan, authenticate (open system),
//! associate without HT/VHT/HE and move data frames to and from an access
//! point:
//!
//! * [`FrameControl`] and [`Header`]: the MAC header of management and data
//!   frames;
//! * [`Elements`]: an iterator over information elements;
//! * [`parse_beacon`], [`parse_auth`], [`parse_assoc_response`],
//!   [`parse_disconnect`]: management frames received from the access point;
//! * `build_*`: management and null frames the station transmits;
//! * [`ethernet_to_data_frame`] and [`data_frame_to_ethernet`]: the data path,
//!   with the CCMP header handled for hardware that encrypts by itself;
//! * rate and channel helpers.
//!
//! Every frame is a full MAC frame starting at the frame control field and
//! **without** the FCS. Frames that are built leave the duration and the
//! sequence control fields zero.
//!
//! Nothing here panics on input from the air: parsers return an error (or
//! `None`) for anything truncated or malformed.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]

mod data;
mod element;
mod header;
mod mgmt;
mod phy;

pub use data::{
    ccmp_header, data_frame_to_ethernet, ethernet_to_data_frame, CcmpHeader, RxDrop, RxOptions,
    TxOptions, TxProtection, CCMP_HEADER_LEN, CCMP_MIC_LEN,
};
pub use element::{element_id, Element, Elements};
pub use header::{subtype, FrameControl, FrameType, Header};
pub use mgmt::{
    beacon_elements, build_assoc_request, build_auth_request, build_deauth, build_disassoc,
    build_null, build_probe_request, build_qos_null, parse_assoc_response, parse_auth,
    parse_beacon, parse_disconnect, AssocRequest, AssocResponse, Auth, Beacon, Capability,
    Disconnect, MAX_SSID_LEN,
};
pub use phy::{
    channel_to_frequency, frequency_to_channel, Rate, CCK_RATES, OFDM_RATES, RATES_2GHZ, RATES_5GHZ,
};

/// A 48-bit MAC address in transmission order.
pub type MacAddr = [u8; 6];

/// The broadcast address, also used as the wildcard BSSID.
pub const BROADCAST: MacAddr = [0xff; 6];

/// Why a frame could not be parsed or built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The buffer ends before a mandatory field.
    TooShort,
    /// The frame is well formed but is not of the type the parser handles.
    WrongType,
    /// The frame is of a kind this crate does not handle: protocol version
    /// other than 0, a control or extension frame where a header is wanted,
    /// or a management frame with the Protected bit set.
    Unsupported,
    /// A field holds a value the standard does not allow.
    Malformed,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Error::TooShort => "frame too short",
            Error::WrongType => "unexpected frame type",
            Error::Unsupported => "unsupported frame",
            Error::Malformed => "malformed frame",
        })
    }
}

impl std::error::Error for Error {}

pub(crate) fn le16(buf: &[u8], off: usize) -> Option<u16> {
    let bytes = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

pub(crate) fn le32(buf: &[u8], off: usize) -> Option<u32> {
    let bytes = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

pub(crate) fn mac(buf: &[u8], off: usize) -> Option<MacAddr> {
    buf.get(off..off.checked_add(6)?)?.try_into().ok()
}
