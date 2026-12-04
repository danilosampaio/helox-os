//! Management frames: parsers for what the access point sends and builders
//! for what the station sends.

use crate::element::{element_id, Elements};
use crate::header::{subtype, FrameControl, FrameType, Header};
use crate::phy::Rate;
use crate::{le16, Error, MacAddr, BROADCAST};

/// Longest SSID the standard allows, in bytes.
pub const MAX_SSID_LEN: usize = 32;

/// The Capability Information field of beacons and association frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability(pub u16);

impl Capability {
    /// The sender is an access point of an infrastructure network.
    pub const ESS: u16 = 0x0001;
    /// The sender is a station of an ad hoc network.
    pub const IBSS: u16 = 0x0002;
    /// Data frames are encrypted (WEP, WPA or WPA2).
    pub const PRIVACY: u16 = 0x0010;
    /// Short preamble is allowed (2.4 GHz).
    pub const SHORT_PREAMBLE: u16 = 0x0020;
    /// Short slot time is in use (802.11g).
    pub const SHORT_SLOT_TIME: u16 = 0x0400;

    /// ESS bit: an infrastructure network.
    pub fn ess(self) -> bool {
        self.0 & Self::ESS != 0
    }

    /// IBSS bit: an ad hoc network.
    pub fn ibss(self) -> bool {
        self.0 & Self::IBSS != 0
    }

    /// Privacy bit: the network requires encryption.
    pub fn privacy(self) -> bool {
        self.0 & Self::PRIVACY != 0
    }

    /// Short Preamble bit.
    pub fn short_preamble(self) -> bool {
        self.0 & Self::SHORT_PREAMBLE != 0
    }

    /// Short Slot Time bit.
    pub fn short_slot_time(self) -> bool {
        self.0 & Self::SHORT_SLOT_TIME != 0
    }
}

/// What a beacon or probe response says about a network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beacon {
    /// True if the frame was a probe response, false for a beacon.
    pub probe_response: bool,
    /// BSSID of the network (address 3 of the frame).
    pub bssid: MacAddr,
    /// SSID bytes, not necessarily UTF-8. Empty when the element is missing
    /// or has length zero; see [`Beacon::is_hidden`].
    pub ssid: Vec<u8>,
    /// Timestamp of the access point, in microseconds.
    pub timestamp: u64,
    /// Beacon interval in time units of 1024 microseconds.
    pub beacon_interval: u16,
    /// Capability Information field.
    pub capability: Capability,
    /// Supported Rates followed by Extended Supported Rates, with the basic
    /// flag kept. BSS membership selectors are kept too; see
    /// [`Rate::is_membership_selector`].
    pub rates: Vec<Rate>,
    /// Channel from the DS Parameter Set element.
    pub ds_channel: Option<u8>,
    /// Primary channel from the HT Operation element.
    pub ht_primary_channel: Option<u8>,
    /// The whole RSN element (identifier 48), including its 2-byte header.
    pub rsn: Option<Vec<u8>>,
    /// A WPA version 1 vendor element (00-50-F2 type 1) is present.
    pub has_wpa1: bool,
    /// An HT Capabilities element is present (802.11n).
    pub has_ht: bool,
    /// A VHT Capabilities element is present (802.11ac).
    pub has_vht: bool,
    /// An HE Capabilities element is present (802.11ax).
    pub has_he: bool,
    /// Country string: two letters and an environment byte.
    pub country: Option<[u8; 3]>,
    /// DTIM period from the TIM element, in beacon intervals.
    pub dtim_period: Option<u8>,
}

impl Beacon {
    /// The channel the network operates on: from the DS Parameter Set if
    /// present, otherwise the HT Operation primary channel. `None` when the
    /// frame has neither (plain 802.11a); the channel the frame was received
    /// on is then the only source.
    pub fn channel(&self) -> Option<u8> {
        self.ds_channel.or(self.ht_primary_channel)
    }

    /// True if the SSID is hidden: empty or made only of zero bytes.
    pub fn is_hidden(&self) -> bool {
        self.ssid.iter().all(|&b| b == 0)
    }
}

/// The fixed fields of an authentication frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Auth {
    /// Authentication algorithm: 0 open system, 1 shared key, 3 SAE.
    pub algorithm: u16,
    /// Transaction sequence number: 1 in the request, 2 in the response.
    pub sequence: u16,
    /// Status code; 0 is success.
    pub status: u16,
}

/// An association or reassociation response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssocResponse {
    /// True for a reassociation response.
    pub reassoc: bool,
    /// Capability Information field.
    pub capability: Capability,
    /// Status code; 0 is success.
    pub status: u16,
    /// Association identifier, with the two top bits of the field cleared.
    pub aid: u16,
    /// Supported Rates followed by Extended Supported Rates.
    pub rates: Vec<Rate>,
}

/// A deauthentication or disassociation frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disconnect {
    /// True for deauthentication, false for disassociation.
    pub deauth: bool,
    /// Reason code.
    pub reason: u16,
}

/// Checks that `frame` is an unprotected management frame of one of the
/// given subtypes and returns its header and body.
fn mgmt_body<'a>(frame: &'a [u8], subtypes: &[u8]) -> Result<(Header, &'a [u8]), Error> {
    let fc = FrameControl::parse(frame)?;
    if fc.protocol_version() != 0 {
        return Err(Error::Unsupported);
    }
    if fc.frame_type() != FrameType::Management || !subtypes.contains(&fc.subtype()) {
        return Err(Error::WrongType);
    }
    let header = Header::parse(frame)?;
    if fc.protected() {
        return Err(Error::Unsupported);
    }
    Ok((header, header.body(frame)))
}

fn collect_rates(rates: &mut Vec<Rate>, data: &[u8]) {
    rates.extend(data.iter().map(|&b| Rate(b)));
}

/// The information elements of a beacon or probe response, after the fixed
/// fields.
pub fn beacon_elements(frame: &[u8]) -> Result<Elements<'_>, Error> {
    let (_, body) = mgmt_body(frame, &[subtype::BEACON, subtype::PROBE_RESPONSE])?;
    body.get(12..).map(Elements::new).ok_or(Error::TooShort)
}

/// Parses a beacon or probe response.
///
/// Unknown elements are skipped, a truncated element at the end is ignored
/// and, of repeated elements, the first one counts (rates are concatenated).
/// An SSID longer than 32 bytes gives [`Error::Malformed`].
pub fn parse_beacon(frame: &[u8]) -> Result<Beacon, Error> {
    let (header, body) = mgmt_body(frame, &[subtype::BEACON, subtype::PROBE_RESPONSE])?;
    let timestamp = body
        .get(..8)
        .and_then(|b| b.try_into().ok())
        .map(u64::from_le_bytes)
        .ok_or(Error::TooShort)?;
    let beacon_interval = le16(body, 8).ok_or(Error::TooShort)?;
    let capability = Capability(le16(body, 10).ok_or(Error::TooShort)?);

    let mut beacon = Beacon {
        probe_response: header.fc.subtype() == subtype::PROBE_RESPONSE,
        bssid: header.addr3,
        ssid: Vec::new(),
        timestamp,
        beacon_interval,
        capability,
        rates: Vec::new(),
        ds_channel: None,
        ht_primary_channel: None,
        rsn: None,
        has_wpa1: false,
        has_ht: false,
        has_vht: false,
        has_he: false,
        country: None,
        dtim_period: None,
    };
    let mut seen_ssid = false;

    for element in Elements::new(body.get(12..).unwrap_or(&[])) {
        match element.id {
            element_id::SSID if !seen_ssid => {
                if element.data.len() > MAX_SSID_LEN {
                    return Err(Error::Malformed);
                }
                beacon.ssid = element.data.to_vec();
                seen_ssid = true;
            }
            element_id::SUPPORTED_RATES | element_id::EXT_SUPPORTED_RATES => {
                collect_rates(&mut beacon.rates, element.data);
            }
            element_id::DS_PARAMS if beacon.ds_channel.is_none() => {
                beacon.ds_channel = element.data.first().copied();
            }
            element_id::TIM if beacon.dtim_period.is_none() => {
                beacon.dtim_period = element.data.get(1).copied();
            }
            element_id::COUNTRY if beacon.country.is_none() => {
                beacon.country = element.data.get(..3).and_then(|b| b.try_into().ok());
            }
            element_id::RSN if beacon.rsn.is_none() => {
                beacon.rsn = Some(element.raw.to_vec());
            }
            element_id::HT_OPERATION if beacon.ht_primary_channel.is_none() => {
                beacon.ht_primary_channel = element.data.first().copied();
            }
            element_id::HT_CAPABILITIES => beacon.has_ht = true,
            element_id::VHT_CAPABILITIES => beacon.has_vht = true,
            element_id::VENDOR if element.is_vendor([0x00, 0x50, 0xf2], 1) => {
                beacon.has_wpa1 = true;
            }
            element_id::EXTENSION if element.ext_id == Some(element_id::EXT_HE_CAPABILITIES) => {
                beacon.has_he = true;
            }
            _ => {}
        }
    }
    Ok(beacon)
}

/// Parses an authentication frame (request or response).
pub fn parse_auth(frame: &[u8]) -> Result<Auth, Error> {
    let (_, body) = mgmt_body(frame, &[subtype::AUTH])?;
    Ok(Auth {
        algorithm: le16(body, 0).ok_or(Error::TooShort)?,
        sequence: le16(body, 2).ok_or(Error::TooShort)?,
        status: le16(body, 4).ok_or(Error::TooShort)?,
    })
}

/// Parses an association or reassociation response.
pub fn parse_assoc_response(frame: &[u8]) -> Result<AssocResponse, Error> {
    let (header, body) = mgmt_body(frame, &[subtype::ASSOC_RESPONSE, subtype::REASSOC_RESPONSE])?;
    let capability = Capability(le16(body, 0).ok_or(Error::TooShort)?);
    let status = le16(body, 2).ok_or(Error::TooShort)?;
    let aid = le16(body, 4).ok_or(Error::TooShort)? & 0x3fff;
    let mut rates = Vec::new();
    for element in Elements::new(body.get(6..).unwrap_or(&[])) {
        if matches!(
            element.id,
            element_id::SUPPORTED_RATES | element_id::EXT_SUPPORTED_RATES
        ) {
            collect_rates(&mut rates, element.data);
        }
    }
    Ok(AssocResponse {
        reassoc: header.fc.subtype() == subtype::REASSOC_RESPONSE,
        capability,
        status,
        aid,
        rates,
    })
}

/// Parses a deauthentication or disassociation frame.
pub fn parse_disconnect(frame: &[u8]) -> Result<Disconnect, Error> {
    let (header, body) = mgmt_body(frame, &[subtype::DEAUTH, subtype::DISASSOC])?;
    Ok(Disconnect {
        deauth: header.fc.subtype() == subtype::DEAUTH,
        reason: le16(body, 0).ok_or(Error::TooShort)?,
    })
}

/// A 24-byte header with zero duration and sequence control.
fn header(fc: FrameControl, addr1: MacAddr, addr2: MacAddr, addr3: MacAddr) -> Vec<u8> {
    let mut frame = Vec::with_capacity(64);
    frame.extend_from_slice(&fc.to_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&addr1);
    frame.extend_from_slice(&addr2);
    frame.extend_from_slice(&addr3);
    frame.extend_from_slice(&[0, 0]);
    frame
}

fn mgmt_header(subtype: u8, da: MacAddr, sa: MacAddr, bssid: MacAddr) -> Vec<u8> {
    header(
        FrameControl::new(FrameType::Management, subtype, 0),
        da,
        sa,
        bssid,
    )
}

/// Appends one element; a body longer than 255 bytes is cut at 255.
fn push_element(frame: &mut Vec<u8>, id: u8, data: &[u8]) {
    let data = data.get(..255).unwrap_or(data);
    frame.push(id);
    frame.push(data.len() as u8);
    frame.extend_from_slice(data);
}

fn push_ssid(frame: &mut Vec<u8>, ssid: &[u8]) {
    push_element(
        frame,
        element_id::SSID,
        ssid.get(..MAX_SSID_LEN).unwrap_or(ssid),
    );
}

/// Appends Supported Rates with the first 8 rates and Extended Supported
/// Rates with the others. Nothing is appended for an empty list.
fn push_rates(frame: &mut Vec<u8>, rates: &[u8]) {
    let (first, others) = rates.split_at(rates.len().min(8));
    if !first.is_empty() {
        push_element(frame, element_id::SUPPORTED_RATES, first);
    }
    if !others.is_empty() {
        push_element(frame, element_id::EXT_SUPPORTED_RATES, others);
    }
}

/// Builds an open system authentication request (algorithm 0, sequence 1).
pub fn build_auth_request(sta: MacAddr, bssid: MacAddr) -> Vec<u8> {
    let mut frame = mgmt_header(subtype::AUTH, bssid, sta, bssid);
    frame.extend_from_slice(&[0, 0, 1, 0, 0, 0]);
    frame
}

/// The contents of an association request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssocRequest<'a> {
    /// Capability Information of the station. It should have
    /// [`Capability::ESS`], and [`Capability::PRIVACY`] when the network has
    /// it.
    pub capability: Capability,
    /// Listen interval in beacon intervals.
    pub listen_interval: u16,
    /// SSID of the network; bytes past the 32nd are dropped.
    pub ssid: &'a [u8],
    /// Rates the station supports, in units of 500 kb/s, with
    /// [`Rate::BASIC`] set where wanted. The first 8 go into Supported
    /// Rates and the others into Extended Supported Rates.
    pub rates: &'a [u8],
    /// A whole RSN element, including its 2-byte header, appended as is
    /// after the rates. `None` for an open network.
    pub rsn: Option<&'a [u8]>,
    /// Whole elements appended as is at the end. May be empty.
    pub extra: &'a [u8],
}

/// Builds an association request.
pub fn build_assoc_request(sta: MacAddr, bssid: MacAddr, request: &AssocRequest<'_>) -> Vec<u8> {
    let mut frame = mgmt_header(subtype::ASSOC_REQUEST, bssid, sta, bssid);
    frame.extend_from_slice(&request.capability.0.to_le_bytes());
    frame.extend_from_slice(&request.listen_interval.to_le_bytes());
    push_ssid(&mut frame, request.ssid);
    push_rates(&mut frame, request.rates);
    if let Some(rsn) = request.rsn {
        frame.extend_from_slice(rsn);
    }
    frame.extend_from_slice(request.extra);
    frame
}

/// Builds a deauthentication frame to the access point.
pub fn build_deauth(sta: MacAddr, bssid: MacAddr, reason: u16) -> Vec<u8> {
    let mut frame = mgmt_header(subtype::DEAUTH, bssid, sta, bssid);
    frame.extend_from_slice(&reason.to_le_bytes());
    frame
}

/// Builds a disassociation frame to the access point.
pub fn build_disassoc(sta: MacAddr, bssid: MacAddr, reason: u16) -> Vec<u8> {
    let mut frame = mgmt_header(subtype::DISASSOC, bssid, sta, bssid);
    frame.extend_from_slice(&reason.to_le_bytes());
    frame
}

/// Builds a broadcast probe request.
///
/// An empty `ssid` is the wildcard SSID: every network answers. Bytes of
/// `ssid` past the 32nd are dropped. `rates` is split like in
/// [`AssocRequest::rates`].
pub fn build_probe_request(sta: MacAddr, ssid: &[u8], rates: &[u8]) -> Vec<u8> {
    let mut frame = mgmt_header(subtype::PROBE_REQUEST, BROADCAST, sta, BROADCAST);
    push_ssid(&mut frame, ssid);
    push_rates(&mut frame, rates);
    frame
}

fn null_flags(power_save: bool) -> u16 {
    if power_save {
        FrameControl::TO_DS | FrameControl::POWER_MGMT
    } else {
        FrameControl::TO_DS
    }
}

/// Builds a null function data frame to the access point. `power_save` sets
/// the Power Management bit: the station announces it goes to sleep (true)
/// or is awake (false).
pub fn build_null(sta: MacAddr, bssid: MacAddr, power_save: bool) -> Vec<u8> {
    header(
        FrameControl::new(FrameType::Data, subtype::NULL, null_flags(power_save)),
        bssid,
        sta,
        bssid,
    )
}

/// Builds a QoS null function data frame to the access point, for the given
/// traffic identifier (0 to 15). See [`build_null`] for `power_save`.
pub fn build_qos_null(sta: MacAddr, bssid: MacAddr, tid: u8, power_save: bool) -> Vec<u8> {
    let mut frame = header(
        FrameControl::new(FrameType::Data, subtype::QOS_NULL, null_flags(power_save)),
        bssid,
        sta,
        bssid,
    );
    frame.extend_from_slice(&[tid & 0x0f, 0]);
    frame
}
