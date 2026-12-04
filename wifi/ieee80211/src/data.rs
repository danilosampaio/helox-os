//! The data path: Ethernet II frames to and from 802.11 data frames, and the
//! CCMP header that travels in protected frames.

use crate::header::{subtype, FrameControl, FrameType, Header};
use crate::{Error, MacAddr};

/// Length of the CCMP header that follows the MAC header of a protected
/// frame.
pub const CCMP_HEADER_LEN: usize = 8;

/// Length of the CCMP message integrity code at the end of a protected frame.
pub const CCMP_MIC_LEN: usize = 8;

/// LLC/SNAP header of RFC 1042 encapsulation, before the EtherType.
const RFC1042: [u8; 6] = [0xaa, 0xaa, 0x03, 0x00, 0x00, 0x00];
/// LLC/SNAP header of bridge tunnel encapsulation (802.1H).
const BRIDGE_TUNNEL: [u8; 6] = [0xaa, 0xaa, 0x03, 0x00, 0x00, 0xf8];
/// EtherTypes that 802.1H sends with the bridge tunnel header.
const ETHERTYPE_AARP: u16 = 0x80f3;
const ETHERTYPE_IPX: u16 = 0x8137;
/// Smallest EtherType; lower values of the field are an 802.3 length.
const ETHERTYPE_MIN: u16 = 0x0600;
/// Largest value of the 802.3 length field.
const MAX_8023_LEN: usize = 1500;
/// A-MSDU Present bit of the QoS Control field.
const QOS_AMSDU_PRESENT: u16 = 0x0080;
/// Ext IV bit of the key identifier byte: always set in CCMP.
const EXT_IV: u8 = 0x20;

/// The contents of a CCMP header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CcmpHeader {
    /// Packet number: 48 bits, strictly increasing for each key.
    pub pn: u64,
    /// Key identifier, 0 to 3.
    pub key_id: u8,
}

impl CcmpHeader {
    /// The 8 header bytes. Bits of `pn` above the 48th and of `key_id` above
    /// the 2nd are dropped.
    pub fn to_bytes(self) -> [u8; CCMP_HEADER_LEN] {
        let pn = self.pn.to_le_bytes();
        let [pn0, pn1, pn2, pn3, pn4, pn5, _, _] = pn;
        [
            pn0,
            pn1,
            0,
            EXT_IV | ((self.key_id & 0x03) << 6),
            pn2,
            pn3,
            pn4,
            pn5,
        ]
    }

    /// Reads a CCMP header from the first 8 bytes of `bytes`. `None` if there
    /// are fewer bytes or the Ext IV bit is clear (not a CCMP header).
    pub fn from_bytes(bytes: &[u8]) -> Option<CcmpHeader> {
        let header: [u8; CCMP_HEADER_LEN] = bytes.get(..CCMP_HEADER_LEN)?.try_into().ok()?;
        let [pn0, pn1, _, key, pn2, pn3, pn4, pn5] = header;
        if key & EXT_IV == 0 {
            return None;
        }
        Some(CcmpHeader {
            pn: u64::from_le_bytes([pn0, pn1, pn2, pn3, pn4, pn5, 0, 0]),
            key_id: key >> 6,
        })
    }
}

/// Extracts the CCMP packet number and key identifier of a received
/// protected frame, for replay checks.
///
/// `None` if the frame is not a data or management frame with the Protected
/// bit set, is too short, or does not carry a CCMP header. Replay counters
/// are kept for each key and each TID ([`Header::tid`]).
pub fn ccmp_header(frame: &[u8]) -> Option<CcmpHeader> {
    let header = Header::parse(frame).ok()?;
    if !header.fc.protected() {
        return None;
    }
    CcmpHeader::from_bytes(header.body(frame))
}

/// How a transmitted data frame is marked for encryption.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TxProtection {
    /// No encryption: Protected bit clear (EAPOL before keys, open networks).
    #[default]
    None,
    /// Protected bit set, no room left for a CCMP header.
    BitOnly,
    /// Protected bit set and the 8-byte CCMP header inserted right after the
    /// MAC header. The payload stays in clear and no MIC is appended: this
    /// is the layout for hardware that encrypts by itself.
    CcmpHeader {
        /// Packet number for this frame; the caller keeps the counter.
        pn: u64,
        /// Key identifier, 0 to 3 (0 for the pairwise key).
        key_id: u8,
    },
}

/// Options of [`ethernet_to_data_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TxOptions {
    /// `Some(tid)` builds a QoS data frame with that traffic identifier
    /// (0 to 7 for plain priorities); `None` builds a non-QoS data frame.
    pub tid: Option<u8>,
    /// Encryption marking.
    pub protection: TxProtection,
}

/// Converts an Ethernet II frame (destination, source, EtherType, payload;
/// no FCS) into an 802.11 data frame to the access point.
///
/// The frame has To DS set, address 1 `bssid`, address 2 the Ethernet source
/// and address 3 the Ethernet destination. The Ethernet header is replaced
/// by LLC/SNAP and the EtherType. An 802.3 frame (length instead of
/// EtherType) already has its LLC header: its payload is copied as is,
/// without padding past the stated length.
///
/// The only error is [`Error::TooShort`], for input under 14 bytes.
pub fn ethernet_to_data_frame(
    ethernet: &[u8],
    bssid: MacAddr,
    options: &TxOptions,
) -> Result<Vec<u8>, Error> {
    let destination = crate::mac(ethernet, 0).ok_or(Error::TooShort)?;
    let source = crate::mac(ethernet, 6).ok_or(Error::TooShort)?;
    let ethertype_bytes: [u8; 2] = ethernet
        .get(12..14)
        .and_then(|b| b.try_into().ok())
        .ok_or(Error::TooShort)?;
    let ethertype = u16::from_be_bytes(ethertype_bytes);
    let payload = ethernet.get(14..).unwrap_or(&[]);

    let mut flags = FrameControl::TO_DS;
    if options.protection != TxProtection::None {
        flags |= FrameControl::PROTECTED;
    }
    let subtype = match options.tid {
        Some(_) => subtype::QOS_DATA,
        None => subtype::DATA,
    };
    let fc = FrameControl::new(FrameType::Data, subtype, flags);

    let mut frame = Vec::with_capacity(24 + 2 + CCMP_HEADER_LEN + 8 + payload.len());
    frame.extend_from_slice(&fc.to_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&bssid);
    frame.extend_from_slice(&source);
    frame.extend_from_slice(&destination);
    frame.extend_from_slice(&[0, 0]);
    if let Some(tid) = options.tid {
        frame.extend_from_slice(&[tid & 0x0f, 0]);
    }
    if let TxProtection::CcmpHeader { pn, key_id } = options.protection {
        frame.extend_from_slice(&CcmpHeader { pn, key_id }.to_bytes());
    }

    if ethertype >= ETHERTYPE_MIN {
        let snap = match ethertype {
            ETHERTYPE_AARP | ETHERTYPE_IPX => BRIDGE_TUNNEL,
            _ => RFC1042,
        };
        frame.extend_from_slice(&snap);
        frame.extend_from_slice(&ethertype_bytes);
        frame.extend_from_slice(payload);
    } else {
        let stated = usize::from(ethertype);
        frame.extend_from_slice(payload.get(..stated).unwrap_or(payload));
    }
    Ok(frame)
}

/// Options of [`data_frame_to_ethernet`], used only for frames that have the
/// Protected bit set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RxOptions {
    /// The payload is already in clear (the hardware decrypted it) and the
    /// 8-byte CCMP header is still in place after the MAC header.
    pub decrypted: bool,
    /// The 8-byte CCMP MIC is still attached at the end of the frame.
    pub mic_attached: bool,
}

/// Why a received frame gave no Ethernet frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxDrop {
    /// Not a data frame of protocol version 0.
    NotData,
    /// A null function frame (any data subtype without payload).
    Null,
    /// The A-MSDU Present bit is set in QoS Control: the payload is a list
    /// of subframes, which this crate does not split.
    Amsdu,
    /// A fragment (More Fragments set or fragment number not 0); this crate
    /// does not reassemble.
    Fragmented,
    /// The Protected bit is set and [`RxOptions::decrypted`] is false.
    StillEncrypted,
    /// To DS is set: a frame towards an access point, not for a station.
    WrongDirection,
    /// The frame ends before its header, CCMP header, MIC or payload.
    TooShort,
    /// The payload cannot become an Ethernet frame: the protected frame has
    /// no CCMP header (Ext IV clear), or the payload has no LLC/SNAP header
    /// and is longer than an 802.3 length field can state.
    Malformed,
}

impl std::fmt::Display for RxDrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RxDrop::NotData => "not a data frame",
            RxDrop::Null => "null function frame",
            RxDrop::Amsdu => "A-MSDU not supported",
            RxDrop::Fragmented => "fragmented frame not supported",
            RxDrop::StillEncrypted => "frame still encrypted",
            RxDrop::WrongDirection => "frame towards an access point",
            RxDrop::TooShort => "data frame too short",
            RxDrop::Malformed => "malformed data frame",
        })
    }
}

impl std::error::Error for RxDrop {}

/// Converts a received 802.11 data frame into an Ethernet II frame
/// (destination, source, EtherType, payload; no FCS, no padding).
///
/// Accepted are frames from the access point (From DS set: destination is
/// address 1, source is address 3) and direct frames (To DS and From DS
/// clear: source is address 2). QoS Control and HT Control are skipped. With
/// the Protected bit set, `options` says how the CCMP header and MIC are
/// removed.
///
/// A payload that starts with the RFC 1042 LLC/SNAP header (or the bridge
/// tunnel one) loses it and its EtherType becomes the Ethernet one. Any
/// other payload is emitted as an 802.3 frame with a length field.
///
/// The addresses are not checked against the station's own, and nothing here
/// knows whether an unprotected frame is acceptable: both are the caller's
/// decisions.
pub fn data_frame_to_ethernet(frame: &[u8], options: &RxOptions) -> Result<Vec<u8>, RxDrop> {
    let fc = FrameControl::parse(frame).map_err(|_| RxDrop::TooShort)?;
    if fc.protocol_version() != 0 || !fc.is_data() {
        return Err(RxDrop::NotData);
    }
    let header = Header::parse(frame).map_err(|_| RxDrop::TooShort)?;
    if fc.is_null_data() {
        return Err(RxDrop::Null);
    }
    if fc.to_ds() {
        return Err(RxDrop::WrongDirection);
    }
    if header
        .qos_ctrl
        .is_some_and(|qos| qos & QOS_AMSDU_PRESENT != 0)
    {
        return Err(RxDrop::Amsdu);
    }
    if fc.more_fragments() || header.fragment_number() != 0 {
        return Err(RxDrop::Fragmented);
    }

    let mut payload = header.body(frame);
    if fc.protected() {
        if !options.decrypted {
            return Err(RxDrop::StillEncrypted);
        }
        let ccmp = payload.get(..CCMP_HEADER_LEN).ok_or(RxDrop::TooShort)?;
        if CcmpHeader::from_bytes(ccmp).is_none() {
            return Err(RxDrop::Malformed);
        }
        payload = payload.get(CCMP_HEADER_LEN..).ok_or(RxDrop::TooShort)?;
        if options.mic_attached {
            let end = payload
                .len()
                .checked_sub(CCMP_MIC_LEN)
                .ok_or(RxDrop::TooShort)?;
            payload = payload.get(..end).ok_or(RxDrop::TooShort)?;
        }
    }

    let destination = header.addr1;
    let source = if fc.from_ds() {
        header.addr3
    } else {
        header.addr2
    };
    let mut ethernet = Vec::with_capacity(14 + payload.len());
    ethernet.extend_from_slice(&destination);
    ethernet.extend_from_slice(&source);

    if let Some(after_snap) = strip_snap(payload) {
        ethernet.extend_from_slice(after_snap);
    } else {
        // An LLC header is at least DSAP, SSAP and control.
        if payload.len() < 3 {
            return Err(RxDrop::TooShort);
        }
        if payload.len() > MAX_8023_LEN {
            return Err(RxDrop::Malformed);
        }
        ethernet.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        ethernet.extend_from_slice(payload);
    }
    Ok(ethernet)
}

/// If `payload` starts with an LLC/SNAP header that stands for an Ethernet
/// II frame, returns what follows the 6 LLC/SNAP bytes: EtherType and data.
fn strip_snap(payload: &[u8]) -> Option<&[u8]> {
    let snap = payload.get(..6)?;
    let ethertype = u16::from_be_bytes(payload.get(6..8)?.try_into().ok()?);
    // AARP and IPX use the bridge tunnel header; with the RFC 1042 header
    // they are 802.3 frames that really carry SNAP and must stay so.
    let rfc1042 = snap == RFC1042 && ethertype != ETHERTYPE_AARP && ethertype != ETHERTYPE_IPX;
    if rfc1042 || snap == BRIDGE_TUNNEL {
        payload.get(6..)
    } else {
        None
    }
}
