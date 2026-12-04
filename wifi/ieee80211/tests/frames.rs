//! Parsing of hand-written frames, builders read back through the parsers,
//! and the data path in both directions.

mod common;

use common::*;
use ieee80211::*;

fn rate_bytes(rates: &[Rate]) -> Vec<u8> {
    rates.iter().map(|rate| rate.0).collect()
}

/// A zero-filled frame of `len` bytes with the given frame control.
fn blank(fc: FrameControl, len: usize) -> Vec<u8> {
    let mut frame = vec![0u8; len];
    frame[..2].copy_from_slice(&fc.to_bytes());
    frame
}

// ---------------------------------------------------------------- header

#[test]
fn frame_control_fields() {
    let fc = FrameControl::parse(QOS_DATA_CCMP).unwrap();
    assert_eq!(fc.0, 0x4288);
    assert_eq!(fc.protocol_version(), 0);
    assert_eq!(fc.frame_type(), FrameType::Data);
    assert_eq!(fc.subtype(), subtype::QOS_DATA);
    assert!(fc.is_data() && fc.is_qos_data() && !fc.is_null_data());
    assert!(fc.from_ds() && fc.protected());
    assert!(!fc.to_ds() && !fc.retry() && !fc.more_fragments());
    assert!(!fc.power_mgmt() && !fc.more_data() && !fc.order());

    let fc = FrameControl::parse(BEACON).unwrap();
    assert_eq!(fc.frame_type(), FrameType::Management);
    assert_eq!(fc.subtype(), subtype::BEACON);
    assert!(fc.is_mgmt(subtype::BEACON) && !fc.is_mgmt(subtype::PROBE_RESPONSE));
    assert!(!fc.is_data() && !fc.is_qos_data() && !fc.is_null_data());

    let all = FrameControl::TO_DS
        | FrameControl::FROM_DS
        | FrameControl::MORE_FRAGMENTS
        | FrameControl::RETRY
        | FrameControl::POWER_MGMT
        | FrameControl::MORE_DATA
        | FrameControl::PROTECTED
        | FrameControl::ORDER;
    let fc = FrameControl::new(FrameType::Data, subtype::QOS_NULL, all);
    assert_eq!(fc.to_bytes(), [0xc8, 0xff]);
    assert!(fc.to_ds() && fc.from_ds() && fc.more_fragments() && fc.retry());
    assert!(fc.power_mgmt() && fc.more_data() && fc.protected() && fc.order());
    assert!(fc.is_null_data() && fc.is_qos_data());

    let fc = FrameControl::new(FrameType::Data, subtype::DATA, FrameControl::RETRY);
    assert_eq!(fc.to_bytes(), [0x08, 0x08]);
    assert!(fc.retry() && !fc.to_ds() && !fc.is_qos_data());

    assert_eq!(FrameControl(0x00d4).frame_type(), FrameType::Control);
    assert_eq!(FrameControl(0x000c).frame_type(), FrameType::Extension);
    assert_eq!(FrameControl::parse(&[0x80]), Err(Error::TooShort));
    assert_eq!(FrameControl::parse(&[]), Err(Error::TooShort));
}

#[test]
fn header_of_beacon() {
    let header = Header::parse(BEACON).unwrap();
    assert_eq!(header.fc, FrameControl(0x0080));
    assert_eq!(header.duration, 0);
    assert_eq!(header.addr1, BROADCAST);
    assert_eq!(header.addr2, AP);
    assert_eq!(header.addr3, AP);
    assert_eq!(header.seq_ctrl, 0x12a0);
    assert_eq!(header.sequence_number(), 0x12a);
    assert_eq!(header.fragment_number(), 0);
    assert_eq!(header.addr4, None);
    assert_eq!(header.qos_ctrl, None);
    assert_eq!(header.ht_ctrl, None);
    assert_eq!(header.tid(), None);
    assert_eq!(header.len, 24);
    assert_eq!(header.body(BEACON), &BEACON[24..]);
    assert_eq!(header.body(&BEACON[..10]), &[] as &[u8]);
}

#[test]
fn header_of_qos_data() {
    let header = Header::parse(QOS_DATA_CCMP).unwrap();
    assert_eq!(header.duration, 44);
    assert_eq!(header.addr1, STA);
    assert_eq!(header.addr2, AP);
    assert_eq!(header.addr3, HOST);
    assert_eq!(header.sequence_number(), 0x4f3);
    assert_eq!(header.fragment_number(), 0);
    assert_eq!(header.addr4, None);
    assert_eq!(header.qos_ctrl, Some(0x0006));
    assert_eq!(header.tid(), Some(6));
    assert_eq!(header.ht_ctrl, None);
    assert_eq!(header.len, 26);
}

#[test]
fn header_lengths() {
    use FrameType::{Data, Management};
    let order = FrameControl::ORDER;
    let four = FrameControl::TO_DS | FrameControl::FROM_DS;
    let cases = [
        (FrameControl::new(Management, subtype::ACTION, 0), 24),
        (FrameControl::new(Management, subtype::ACTION, order), 28),
        // To DS and From DS mean nothing in management frames.
        (FrameControl::new(Management, subtype::ACTION, four), 24),
        (FrameControl::new(Data, subtype::DATA, 0), 24),
        // Without QoS the Order bit is not HT Control.
        (FrameControl::new(Data, subtype::DATA, order), 24),
        (FrameControl::new(Data, subtype::DATA, four), 30),
        (FrameControl::new(Data, subtype::NULL, 0), 24),
        (FrameControl::new(Data, subtype::QOS_DATA, 0), 26),
        (FrameControl::new(Data, subtype::QOS_NULL, 0), 26),
        (FrameControl::new(Data, subtype::QOS_DATA, order), 30),
        (FrameControl::new(Data, subtype::QOS_DATA, four), 32),
        (FrameControl::new(Data, subtype::QOS_DATA, four | order), 36),
    ];
    for (fc, len) in cases {
        let frame = blank(fc, len);
        let header = Header::parse(&frame).unwrap();
        assert_eq!(header.len, len, "{fc:?}");
        assert_eq!(
            header.addr4.is_some(),
            fc.is_data() && fc.to_ds() && fc.from_ds()
        );
        assert_eq!(header.qos_ctrl.is_some(), fc.is_qos_data());
        assert_eq!(
            Header::parse(&frame[..len - 1]),
            Err(Error::TooShort),
            "{fc:?}"
        );
    }
}

#[test]
fn header_optional_fields() {
    let fc = FrameControl::new(
        FrameType::Data,
        subtype::QOS_DATA,
        FrameControl::TO_DS | FrameControl::FROM_DS | FrameControl::ORDER,
    );
    let mut frame = blank(fc, 36);
    frame[22..24].copy_from_slice(&[0x57, 0x34]);
    frame[24..30].copy_from_slice(&HOST);
    frame[30..32].copy_from_slice(&[0x85, 0x01]);
    frame[32..36].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    let header = Header::parse(&frame).unwrap();
    assert_eq!(header.sequence_number(), 0x345);
    assert_eq!(header.fragment_number(), 7);
    assert_eq!(header.addr4, Some(HOST));
    assert_eq!(header.qos_ctrl, Some(0x0185));
    assert_eq!(header.tid(), Some(5));
    assert_eq!(header.ht_ctrl, Some(0x4433_2211));
}

#[test]
fn header_rejects_other_frames() {
    // ACK (control) and an extension frame.
    assert_eq!(
        Header::parse(&blank(FrameControl(0x00d4), 40)),
        Err(Error::Unsupported)
    );
    assert_eq!(
        Header::parse(&blank(FrameControl(0x000c), 40)),
        Err(Error::Unsupported)
    );
    // Protocol version 1.
    assert_eq!(
        Header::parse(&blank(FrameControl(0x0081), 40)),
        Err(Error::Unsupported)
    );
    assert_eq!(Header::parse(&[]), Err(Error::TooShort));
}

// -------------------------------------------------------------- elements

#[test]
fn elements_of_beacon() {
    let mut elements = beacon_elements(BEACON).unwrap();
    let list: Vec<Element> = elements.by_ref().collect();
    assert!(elements.remainder().is_empty());

    let ids: Vec<u8> = list.iter().map(|e| e.id).collect();
    assert_eq!(ids, [0, 1, 3, 5, 7, 48, 50, 45, 61, 221, 221, 255, 255]);
    let lengths: Vec<usize> = list.iter().map(|e| e.data.len()).collect();
    assert_eq!(lengths, [8, 8, 1, 4, 6, 20, 4, 26, 22, 22, 24, 21, 6]);
    for element in &list {
        assert_eq!(element.raw[0], element.id);
        assert_eq!(usize::from(element.raw[1]) + 2, element.raw.len());
        assert!(element.raw.ends_with(element.data));
        assert_eq!(
            element.ext_id.is_some(),
            element.id == element_id::EXTENSION
        );
    }
    assert_eq!(list[0].data, b"HeloxNet");
    assert_eq!(list[5].raw, RSN);
    assert!(list[9].is_vendor([0x00, 0x50, 0xf2], 1));
    assert!(!list[9].is_vendor([0x00, 0x50, 0xf2], 2));
    assert!(list[10].is_vendor([0x00, 0x50, 0xf2], 2));
    assert!(!list[0].is_vendor([0x00, 0x50, 0xf2], 1));
    assert_eq!(list[11].ext_id, Some(element_id::EXT_HE_CAPABILITIES));
    assert_eq!(list[11].data.len() + 3, list[11].raw.len());
    assert_eq!(list[12].ext_id, Some(36));
    assert_eq!(list[12].data, [0xf4, 0x3f, 0x00, 0x19, 0xfc, 0xff]);
}

#[test]
fn elements_edge_cases() {
    assert_eq!(Elements::new(&[]).count(), 0);

    // An extension element without even the extended identifier.
    let list: Vec<Element> = Elements::new(&[0xff, 0x00, 0x03, 0x01, 0x0b]).collect();
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].id, list[0].ext_id), (255, None));
    assert!(list[0].data.is_empty());
    assert_eq!(list[0].raw, [0xff, 0x00]);
    assert_eq!((list[1].id, list[1].data), (3, &[0x0b][..]));

    // An extension element with only the extended identifier.
    let list: Vec<Element> = Elements::new(&[0xff, 0x01, 0x23]).collect();
    assert_eq!(list[0].ext_id, Some(0x23));
    assert!(list[0].data.is_empty());

    // The second element states 5 bytes and has 2.
    let mut elements = Elements::new(&[0x00, 0x01, b'a', 0x01, 0x05, 0x82, 0x84]);
    assert_eq!(elements.next().unwrap().data, b"a");
    assert_eq!(elements.next(), None);
    assert_eq!(elements.next(), None);
    assert_eq!(elements.remainder(), [0x01, 0x05, 0x82, 0x84]);

    // A lone identifier byte.
    let mut elements = Elements::new(&[0x30]);
    assert_eq!(elements.next(), None);
    assert_eq!(elements.remainder(), [0x30]);

    // The longest element.
    let mut buf = vec![0xdd, 0xff];
    buf.extend_from_slice(&[0x5a; 255]);
    let list: Vec<Element> = Elements::new(&buf).collect();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].data.len(), 255);
}

// ---------------------------------------------------------------- beacon

#[test]
fn beacon_fields() {
    let beacon = parse_beacon(BEACON).unwrap();
    assert!(!beacon.probe_response);
    assert_eq!(beacon.bssid, AP);
    assert_eq!(beacon.ssid, b"HeloxNet");
    assert!(!beacon.is_hidden());
    assert_eq!(beacon.timestamp, 0x1122_3344_5566_7788);
    assert_eq!(beacon.beacon_interval, 100);
    assert_eq!(beacon.capability, Capability(0x0431));
    assert!(beacon.capability.ess());
    assert!(!beacon.capability.ibss());
    assert!(beacon.capability.privacy());
    assert!(beacon.capability.short_preamble());
    assert!(beacon.capability.short_slot_time());
    assert_eq!(
        rate_bytes(&beacon.rates),
        [0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24, 0x30, 0x48, 0x60, 0x6c]
    );
    let values: Vec<u8> = beacon.rates.iter().map(|r| r.value()).collect();
    assert_eq!(values, RATES_2GHZ);
    let basic: Vec<bool> = beacon.rates.iter().map(|r| r.is_basic()).collect();
    assert_eq!(&basic[..4], [true; 4]);
    assert_eq!(&basic[4..], [false; 8]);
    assert_eq!(beacon.ds_channel, Some(6));
    assert_eq!(beacon.ht_primary_channel, Some(6));
    assert_eq!(beacon.channel(), Some(6));
    assert_eq!(beacon.rsn.as_deref(), Some(RSN));
    assert!(beacon.has_wpa1);
    assert!(beacon.has_ht);
    assert!(!beacon.has_vht);
    assert!(beacon.has_he);
    assert_eq!(beacon.country, Some(*b"BR "));
    assert_eq!(beacon.dtim_period, Some(3));
}

#[test]
fn probe_response_fields() {
    let beacon = parse_beacon(PROBE_RESPONSE_5GHZ).unwrap();
    assert!(beacon.probe_response);
    assert_eq!(beacon.bssid, AP_5GHZ);
    assert!(beacon.ssid.is_empty());
    assert!(beacon.is_hidden());
    assert_eq!(beacon.timestamp, 0x1000);
    assert_eq!(beacon.beacon_interval, 200);
    assert_eq!(beacon.capability, Capability(0x0001));
    assert!(beacon.capability.ess());
    assert!(!beacon.capability.privacy());
    assert!(!beacon.capability.short_preamble());
    assert!(!beacon.capability.short_slot_time());
    assert_eq!(
        rate_bytes(&beacon.rates),
        [0x8c, 0x12, 0x98, 0x24, 0xb0, 0x48, 0x60, 0x6c]
    );
    let values: Vec<u8> = beacon.rates.iter().map(|r| r.value()).collect();
    assert_eq!(values, RATES_5GHZ);
    assert_eq!(beacon.ds_channel, None);
    assert_eq!(beacon.ht_primary_channel, Some(36));
    assert_eq!(beacon.channel(), Some(36));
    assert_eq!(beacon.rsn, None);
    assert!(!beacon.has_wpa1);
    assert!(beacon.has_ht);
    assert!(beacon.has_vht);
    assert!(!beacon.has_he);
    assert_eq!(beacon.country, None);
    assert_eq!(beacon.dtim_period, None);

    let ids: Vec<u8> = beacon_elements(PROBE_RESPONSE_5GHZ)
        .unwrap()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, [0, 1, 45, 61, 191, 192]);
}

/// A beacon made of the fixed part of [`BEACON`] and the given elements.
fn beacon_with(elements: &[u8]) -> Vec<u8> {
    let mut frame = BEACON[..36].to_vec();
    frame.extend_from_slice(elements);
    frame
}

#[test]
fn beacon_edge_cases() {
    // Fixed fields only: no elements at all.
    let beacon = parse_beacon(&beacon_with(&[])).unwrap();
    assert!(beacon.ssid.is_empty() && beacon.rates.is_empty());
    assert_eq!(beacon.channel(), None);
    assert_eq!(parse_beacon(&BEACON[..35]), Err(Error::TooShort));
    assert_eq!(beacon_elements(&BEACON[..35]).err(), Some(Error::TooShort));
    assert_eq!(beacon_elements(&BEACON[..36]).unwrap().count(), 0);

    // A hidden SSID sent as zero bytes keeps its length.
    let beacon = parse_beacon(&beacon_with(&[0x00, 0x04, 0, 0, 0, 0])).unwrap();
    assert_eq!(beacon.ssid, [0, 0, 0, 0]);
    assert!(beacon.is_hidden());

    // A 32-byte SSID is the longest; 33 is refused.
    let mut elements = vec![0x00, 32];
    elements.extend_from_slice(&[b'x'; 32]);
    assert_eq!(
        parse_beacon(&beacon_with(&elements)).unwrap().ssid,
        [b'x'; 32]
    );
    let mut elements = vec![0x00, 33];
    elements.extend_from_slice(&[b'x'; 33]);
    assert_eq!(parse_beacon(&beacon_with(&elements)), Err(Error::Malformed));

    // The first SSID, DS, TIM, country and RSN count; elements too short for
    // their field give nothing; a truncated last element is ignored.
    let beacon = parse_beacon(&beacon_with(&[
        0x00, 0x01, b'a', 0x00, 0x01, b'b', // two SSIDs
        0x03, 0x00, // DS without the channel
        0x03, 0x01, 0x0b, 0x03, 0x01, 0x01, // DS 11, then DS 1
        0x05, 0x01, 0x00, // TIM without the period
        0x07, 0x02, b'B', b'R', // country too short
        0x3d, 0x00, // HT operation without the channel
        0x30, 0x02, 0x01, 0x00, 0x30, 0x02, 0x02, 0x00, // two RSN
        0xdd, 0x03, 0x00, 0x50, 0xf2, // vendor without the type byte
        0xdd, 0x04, 0x00, 0x50, 0xf2, 0x04, // WPS, not WPA
        0xff, 0x00, // empty extension
        0xff, 0x01, 0x24, // extension that is not HE capabilities
        0x01, 0x08, 0x82, // truncated rates
    ]))
    .unwrap();
    assert_eq!(beacon.ssid, b"a");
    assert_eq!(beacon.ds_channel, Some(11));
    assert_eq!(beacon.ht_primary_channel, None);
    assert_eq!(beacon.channel(), Some(11));
    assert_eq!(beacon.dtim_period, None);
    assert_eq!(beacon.country, None);
    assert_eq!(beacon.rsn.as_deref(), Some(&[0x30, 0x02, 0x01, 0x00][..]));
    assert!(!beacon.has_wpa1 && !beacon.has_he && !beacon.has_ht && !beacon.has_vht);
    assert!(beacon.rates.is_empty());

    // WMM alone (00-50-F2 type 2) is not WPA; type 1 alone is.
    let wmm = [0xdd, 0x07, 0x00, 0x50, 0xf2, 0x02, 0x00, 0x01, 0x00];
    assert!(!parse_beacon(&beacon_with(&wmm)).unwrap().has_wpa1);
    let wpa = [0xdd, 0x06, 0x00, 0x50, 0xf2, 0x01, 0x01, 0x00];
    assert!(parse_beacon(&beacon_with(&wpa)).unwrap().has_wpa1);
    // Each capability element alone sets only its own flag.
    let flags = |elements: &[u8]| {
        let beacon = parse_beacon(&beacon_with(elements)).unwrap();
        (beacon.has_ht, beacon.has_vht, beacon.has_he)
    };
    assert_eq!(flags(&[0x2d, 0x01, 0x00]), (true, false, false));
    assert_eq!(flags(&[0xbf, 0x01, 0x00]), (false, true, false));
    assert_eq!(flags(&[0xff, 0x02, 0x23, 0x00]), (false, false, true));
    // HT operation and VHT operation are not capabilities.
    assert_eq!(
        flags(&[0x3d, 0x01, 0x24, 0xc0, 0x01, 0x00]),
        (false, false, false)
    );

    // Other frames are not beacons.
    assert_eq!(parse_beacon(ASSOC_RESPONSE), Err(Error::WrongType));
    assert_eq!(parse_beacon(QOS_DATA_CCMP), Err(Error::WrongType));
    assert_eq!(beacon_elements(AUTH_RESPONSE).err(), Some(Error::WrongType));
    assert_eq!(parse_beacon(&[]), Err(Error::TooShort));
    // A protected management frame has an encrypted body.
    let mut protected = BEACON.to_vec();
    protected[1] |= 0x40;
    assert_eq!(parse_beacon(&protected), Err(Error::Unsupported));
    // Protocol version 1.
    let mut version = BEACON.to_vec();
    version[0] |= 0x01;
    assert_eq!(parse_beacon(&version), Err(Error::Unsupported));
}

#[test]
fn beacon_with_ht_control() {
    // Order bit set: 4 bytes of HT Control before the fixed fields.
    let mut frame = BEACON[..24].to_vec();
    frame[1] |= 0x80;
    frame.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
    frame.extend_from_slice(&BEACON[24..]);
    let mut expected = parse_beacon(BEACON).unwrap();
    let beacon = parse_beacon(&frame).unwrap();
    assert_eq!(beacon, expected);
    expected.ssid.clear();
    assert_ne!(beacon, expected);
}

#[test]
fn membership_selectors() {
    assert!(Rate(0xff).is_membership_selector());
    assert!(Rate(0xfe).is_membership_selector());
    assert!(Rate(0xfa).is_membership_selector());
    assert!(!Rate(0x7f).is_membership_selector());
    assert!(!Rate(0xec).is_membership_selector());
    assert!(!Rate(0x82).is_membership_selector());
    assert_eq!(Rate(0x8b).value(), 11);
    assert_eq!(Rate(0x8b).kbps(), 5500);
    assert_eq!(Rate(0x6c).kbps(), 54_000);
    assert!(Rate(Rate::BASIC | 2).is_basic());
}

// ------------------------------------------------- other received frames

#[test]
fn auth_response_fields() {
    let auth = parse_auth(AUTH_RESPONSE).unwrap();
    assert_eq!(auth.algorithm, 0);
    assert_eq!(auth.sequence, 2);
    assert_eq!(auth.status, 0);

    let mut refused = AUTH_RESPONSE.to_vec();
    refused[24..30].copy_from_slice(&[0x03, 0x00, 0x02, 0x00, 0x0d, 0x00]);
    assert_eq!(
        parse_auth(&refused),
        Ok(Auth {
            algorithm: 3,
            sequence: 2,
            status: 13
        })
    );

    assert_eq!(parse_auth(&AUTH_RESPONSE[..29]), Err(Error::TooShort));
    assert_eq!(parse_auth(DEAUTH), Err(Error::WrongType));
    assert_eq!(parse_auth(QOS_DATA_CCMP), Err(Error::WrongType));
}

#[test]
fn assoc_response_fields() {
    let response = parse_assoc_response(ASSOC_RESPONSE).unwrap();
    assert!(!response.reassoc);
    assert_eq!(response.capability, Capability(0x0431));
    assert!(response.capability.ess() && response.capability.privacy());
    assert!(response.capability.short_preamble() && response.capability.short_slot_time());
    assert_eq!(response.status, 0);
    assert_eq!(response.aid, 5);
    assert_eq!(
        rate_bytes(&response.rates),
        [0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24, 0x30, 0x48, 0x60, 0x6c]
    );

    let header = Header::parse(ASSOC_RESPONSE).unwrap();
    assert_eq!((header.addr1, header.addr2, header.addr3), (STA, AP, AP));
    assert_eq!(header.duration, 314);
    assert_eq!(header.sequence_number(), 0x12b);

    // Reassociation response, refused (status 17), AID field 0x3fff | top.
    let mut reassoc = ASSOC_RESPONSE.to_vec();
    reassoc[0] = 0x30;
    reassoc[26..30].copy_from_slice(&[0x11, 0x00, 0xff, 0xff]);
    let response = parse_assoc_response(&reassoc).unwrap();
    assert!(response.reassoc);
    assert_eq!(response.status, 17);
    assert_eq!(response.aid, 0x3fff);

    // Fixed fields only.
    let response = parse_assoc_response(&ASSOC_RESPONSE[..30]).unwrap();
    assert_eq!(response.aid, 5);
    assert!(response.rates.is_empty());
    assert_eq!(
        parse_assoc_response(&ASSOC_RESPONSE[..29]),
        Err(Error::TooShort)
    );
    assert_eq!(parse_assoc_response(BEACON), Err(Error::WrongType));
    assert_eq!(parse_assoc_response(AUTH_RESPONSE), Err(Error::WrongType));
}

#[test]
fn disconnect_fields() {
    assert_eq!(
        parse_disconnect(DEAUTH),
        Ok(Disconnect {
            deauth: true,
            reason: 7
        })
    );
    let mut disassoc = DEAUTH.to_vec();
    disassoc[0] = 0xa0;
    disassoc[24..26].copy_from_slice(&[0x08, 0x01]);
    assert_eq!(
        parse_disconnect(&disassoc),
        Ok(Disconnect {
            deauth: false,
            reason: 0x0108
        })
    );
    assert_eq!(parse_disconnect(&DEAUTH[..25]), Err(Error::TooShort));
    assert_eq!(parse_disconnect(AUTH_RESPONSE), Err(Error::WrongType));
    // With management frame protection the body is encrypted.
    let mut protected = DEAUTH.to_vec();
    protected[1] |= 0x40;
    assert_eq!(parse_disconnect(&protected), Err(Error::Unsupported));
}

// -------------------------------------------------------------- builders

/// Checks the header every built frame to the access point shares.
fn assert_header_to_ap(frame: &[u8], frame_type: FrameType, subtype: u8) -> Header {
    let header = Header::parse(frame).unwrap();
    assert_eq!(header.fc.protocol_version(), 0);
    assert_eq!(header.fc.frame_type(), frame_type);
    assert_eq!(header.fc.subtype(), subtype);
    assert_eq!(header.duration, 0);
    assert_eq!(header.addr1, AP);
    assert_eq!(header.addr2, STA);
    assert_eq!(header.seq_ctrl, 0);
    assert!(!header.fc.protected() && !header.fc.retry() && !header.fc.order());
    assert!(!header.fc.from_ds() && !header.fc.more_fragments() && !header.fc.more_data());
    header
}

#[test]
fn auth_request_round_trip() {
    let frame = build_auth_request(STA, AP);
    let header = assert_header_to_ap(&frame, FrameType::Management, subtype::AUTH);
    assert_eq!(header.addr3, AP);
    assert!(!header.fc.to_ds() && !header.fc.power_mgmt());
    assert_eq!(frame.len(), 30);
    assert_eq!(
        parse_auth(&frame),
        Ok(Auth {
            algorithm: 0,
            sequence: 1,
            status: 0
        })
    );
    // The same bytes a known-good implementation sends.
    let mut expected = vec![0xb0, 0x00, 0x00, 0x00];
    expected.extend_from_slice(&AP);
    expected.extend_from_slice(&STA);
    expected.extend_from_slice(&AP);
    expected.extend_from_slice(&[0, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(frame, expected);
}

#[test]
fn assoc_request_round_trip() {
    let rates: Vec<u8> = [0x82, 0x84, 0x8b, 0x96]
        .into_iter()
        .chain(OFDM_RATES)
        .collect();
    let extra = [0xdd, 0x07, 0x00, 0x50, 0xf2, 0x02, 0x00, 0x01, 0x00];
    let request = AssocRequest {
        capability: Capability(Capability::ESS | Capability::PRIVACY | Capability::SHORT_SLOT_TIME),
        listen_interval: 10,
        ssid: b"HeloxNet",
        rates: &rates,
        rsn: Some(RSN),
        extra: &extra,
    };
    let frame = build_assoc_request(STA, AP, &request);
    let header = assert_header_to_ap(&frame, FrameType::Management, subtype::ASSOC_REQUEST);
    assert_eq!(header.addr3, AP);
    assert!(!header.fc.to_ds());

    let body = header.body(&frame);
    assert_eq!(&body[..4], [0x11, 0x04, 0x0a, 0x00]);
    let mut elements = Elements::new(&body[4..]);
    let list: Vec<Element> = elements.by_ref().collect();
    assert!(elements.remainder().is_empty());
    assert_eq!(list.len(), 5);
    assert_eq!(
        (list[0].id, list[0].data),
        (element_id::SSID, &b"HeloxNet"[..])
    );
    assert_eq!(
        (list[1].id, list[1].data),
        (element_id::SUPPORTED_RATES, &rates[..8])
    );
    assert_eq!(
        (list[2].id, list[2].data),
        (element_id::EXT_SUPPORTED_RATES, &rates[8..])
    );
    assert_eq!(list[3].raw, RSN);
    assert_eq!(list[4].raw, extra);
    assert!(list[4].is_vendor([0x00, 0x50, 0xf2], 2));
    // RSN and the extra bytes close the frame, untouched.
    assert!(frame.ends_with(&[RSN, &extra[..]].concat()));

    // The exact bytes.
    let mut expected = vec![0x00, 0x00, 0x00, 0x00];
    expected.extend_from_slice(&AP);
    expected.extend_from_slice(&STA);
    expected.extend_from_slice(&AP);
    expected.extend_from_slice(&[0x00, 0x00, 0x11, 0x04, 0x0a, 0x00]);
    expected.extend_from_slice(&[0x00, 0x08]);
    expected.extend_from_slice(b"HeloxNet");
    expected.extend_from_slice(&[0x01, 0x08, 0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24]);
    expected.extend_from_slice(&[0x32, 0x04, 0x30, 0x48, 0x60, 0x6c]);
    expected.extend_from_slice(RSN);
    expected.extend_from_slice(&extra);
    assert_eq!(frame, expected);
}

#[test]
fn assoc_request_variants() {
    let base = AssocRequest {
        capability: Capability(Capability::ESS),
        listen_interval: 0x0102,
        ssid: b"open",
        rates: &RATES_5GHZ,
        rsn: None,
        extra: &[],
    };
    // Eight rates: no extended element; no RSN, nothing extra.
    let frame = build_assoc_request(STA, AP, &base);
    assert_eq!(&frame[24..28], [0x01, 0x00, 0x02, 0x01]);
    let list: Vec<Element> = Elements::new(&frame[28..]).collect();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].data, b"open");
    assert_eq!(
        (list[1].id, list[1].data),
        (element_id::SUPPORTED_RATES, &RATES_5GHZ[..])
    );

    // Nine rates: the ninth goes to the extended element.
    let nine = [2, 4, 11, 22, 12, 18, 24, 36, 48];
    let frame = build_assoc_request(
        STA,
        AP,
        &AssocRequest {
            rates: &nine,
            ..base
        },
    );
    let list: Vec<Element> = Elements::new(&frame[28..]).collect();
    assert_eq!(list.len(), 3);
    assert_eq!(list[1].data, &nine[..8]);
    assert_eq!(
        (list[2].id, list[2].data),
        (element_id::EXT_SUPPORTED_RATES, &[48u8][..])
    );

    // No rates: no rate elements.
    let frame = build_assoc_request(STA, AP, &AssocRequest { rates: &[], ..base });
    let list: Vec<Element> = Elements::new(&frame[28..]).collect();
    assert_eq!(list.len(), 1);

    // An SSID past 32 bytes is cut, and the element list stays well formed.
    let long = [b's'; 40];
    let frame = build_assoc_request(
        STA,
        AP,
        &AssocRequest {
            ssid: &long,
            ..base
        },
    );
    let mut elements = Elements::new(&frame[28..]);
    assert_eq!(elements.next().unwrap().data, &long[..MAX_SSID_LEN]);
    assert_eq!(elements.next().unwrap().id, element_id::SUPPORTED_RATES);
    assert_eq!(elements.next(), None);
    assert!(elements.remainder().is_empty());

    // An absurd rate list still gives a well formed frame.
    let many = [0x0c; 300];
    let frame = build_assoc_request(
        STA,
        AP,
        &AssocRequest {
            rates: &many,
            ..base
        },
    );
    let mut elements = Elements::new(&frame[28..]);
    let lengths: Vec<usize> = elements.by_ref().map(|e| e.data.len()).collect();
    assert_eq!(lengths, [4, 8, 255]);
    assert!(elements.remainder().is_empty());
}

#[test]
fn deauth_and_disassoc_round_trip() {
    let frame = build_deauth(STA, AP, 3);
    let header = assert_header_to_ap(&frame, FrameType::Management, subtype::DEAUTH);
    assert_eq!(header.addr3, AP);
    assert_eq!(frame.len(), 26);
    assert_eq!(
        parse_disconnect(&frame),
        Ok(Disconnect {
            deauth: true,
            reason: 3
        })
    );

    let frame = build_disassoc(STA, AP, 0x1234);
    let header = assert_header_to_ap(&frame, FrameType::Management, subtype::DISASSOC);
    assert_eq!(header.addr3, AP);
    assert_eq!(&frame[24..], [0x34, 0x12]);
    assert_eq!(
        parse_disconnect(&frame),
        Ok(Disconnect {
            deauth: false,
            reason: 0x1234
        })
    );
}

#[test]
fn probe_request_round_trip() {
    for (ssid, rates) in [
        (&b""[..], &RATES_2GHZ[..]),
        (&b"HeloxNet"[..], &RATES_2GHZ[..]),
        (&b"five"[..], &RATES_5GHZ[..]),
    ] {
        let frame = build_probe_request(STA, ssid, rates);
        let header = Header::parse(&frame).unwrap();
        assert!(header.fc.is_mgmt(subtype::PROBE_REQUEST));
        assert_eq!(header.fc.0 & 0xff00, 0);
        assert_eq!(header.duration, 0);
        assert_eq!(header.addr1, BROADCAST);
        assert_eq!(header.addr2, STA);
        assert_eq!(header.addr3, BROADCAST);
        assert_eq!(header.seq_ctrl, 0);

        let mut elements = Elements::new(header.body(&frame));
        let list: Vec<Element> = elements.by_ref().collect();
        assert!(elements.remainder().is_empty());
        assert_eq!((list[0].id, list[0].data), (element_id::SSID, ssid));
        assert_eq!(list[1].id, element_id::SUPPORTED_RATES);
        let mut read_back = list[1].data.to_vec();
        if rates.len() > 8 {
            assert_eq!(list.len(), 3);
            assert_eq!(list[2].id, element_id::EXT_SUPPORTED_RATES);
            read_back.extend_from_slice(list[2].data);
        } else {
            assert_eq!(list.len(), 2);
        }
        assert_eq!(list[1].data.len(), 8);
        assert_eq!(read_back, rates);
    }

    // The exact bytes of a wildcard probe on 5 GHz.
    let mut expected = vec![0x40, 0x00, 0x00, 0x00];
    expected.extend_from_slice(&BROADCAST);
    expected.extend_from_slice(&STA);
    expected.extend_from_slice(&BROADCAST);
    expected.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    expected.extend_from_slice(&[0x01, 0x08, 12, 18, 24, 36, 48, 72, 96, 108]);
    assert_eq!(build_probe_request(STA, b"", &RATES_5GHZ), expected);
}

#[test]
fn null_frames_round_trip() {
    for power_save in [false, true] {
        let frame = build_null(STA, AP, power_save);
        let header = assert_header_to_ap(&frame, FrameType::Data, subtype::NULL);
        assert_eq!(header.addr3, AP);
        assert!(header.fc.to_ds());
        assert_eq!(header.fc.power_mgmt(), power_save);
        assert!(header.fc.is_null_data() && !header.fc.is_qos_data());
        assert_eq!(header.qos_ctrl, None);
        assert_eq!(frame.len(), 24);
        assert_eq!(header.len, 24);
        assert_eq!(
            data_frame_to_ethernet(&frame, &RxOptions::default()),
            Err(RxDrop::Null)
        );

        let frame = build_qos_null(STA, AP, 6, power_save);
        let header = assert_header_to_ap(&frame, FrameType::Data, subtype::QOS_NULL);
        assert_eq!(header.addr3, AP);
        assert!(header.fc.to_ds());
        assert_eq!(header.fc.power_mgmt(), power_save);
        assert!(header.fc.is_null_data() && header.fc.is_qos_data());
        assert_eq!(header.qos_ctrl, Some(6));
        assert_eq!(header.tid(), Some(6));
        assert_eq!(frame.len(), 26);
        assert_eq!(header.len, 26);
        assert_eq!(
            data_frame_to_ethernet(&frame, &RxOptions::default()),
            Err(RxDrop::Null)
        );
    }
    assert_eq!(&build_null(STA, AP, true)[..2], [0x48, 0x11]);
    assert_eq!(&build_null(STA, AP, false)[..2], [0x48, 0x01]);
    assert_eq!(&build_qos_null(STA, AP, 0, true)[..2], [0xc8, 0x11]);
    // Only the 4 TID bits of QoS Control are ever set.
    assert_eq!(&build_qos_null(STA, AP, 0xff, false)[24..], [0x0f, 0x00]);
}

// ------------------------------------------------------------- data path

/// An Ethernet II frame from the station to [`HOST`].
fn ethernet(ethertype: u16, payload: &[u8]) -> Vec<u8> {
    let mut frame = HOST.to_vec();
    frame.extend_from_slice(&STA);
    frame.extend_from_slice(&ethertype.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

const DECRYPTED: RxOptions = RxOptions {
    decrypted: true,
    mic_attached: false,
};
const DECRYPTED_WITH_MIC: RxOptions = RxOptions {
    decrypted: true,
    mic_attached: true,
};
const SNAP_IPV4: [u8; 8] = [0xaa, 0xaa, 0x03, 0x00, 0x00, 0x00, 0x08, 0x00];

#[test]
fn tx_plain_data() {
    let eth = ethernet(0x0800, QOS_DATA_PAYLOAD);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();

    let mut expected = vec![0x08, 0x01, 0x00, 0x00];
    expected.extend_from_slice(&AP);
    expected.extend_from_slice(&STA);
    expected.extend_from_slice(&HOST);
    expected.extend_from_slice(&[0x00, 0x00]);
    expected.extend_from_slice(&SNAP_IPV4);
    expected.extend_from_slice(QOS_DATA_PAYLOAD);
    assert_eq!(frame, expected);

    let header = assert_header_to_ap(&frame, FrameType::Data, subtype::DATA);
    assert_eq!(header.addr3, HOST);
    assert!(header.fc.to_ds() && !header.fc.power_mgmt());
    assert_eq!(header.len, 24);
    assert_eq!(ccmp_header(&frame), None);
}

#[test]
fn tx_qos_data() {
    let eth = ethernet(0x0800, QOS_DATA_PAYLOAD);
    let options = TxOptions {
        tid: Some(5),
        protection: TxProtection::None,
    };
    let frame = ethernet_to_data_frame(&eth, AP, &options).unwrap();
    assert_eq!(&frame[..2], [0x88, 0x01]);
    let header = Header::parse(&frame).unwrap();
    assert_eq!((header.addr1, header.addr2, header.addr3), (AP, STA, HOST));
    assert_eq!(header.qos_ctrl, Some(0x0005));
    assert_eq!(header.tid(), Some(5));
    assert_eq!(header.seq_ctrl, 0);
    assert_eq!(header.len, 26);
    assert_eq!(&frame[26..34], SNAP_IPV4);
    assert_eq!(&frame[34..], QOS_DATA_PAYLOAD);
}

#[test]
fn tx_protected() {
    let eth = ethernet(0x0800, QOS_DATA_PAYLOAD);

    // Protected bit only: the body is as in an open frame.
    let options = TxOptions {
        tid: None,
        protection: TxProtection::BitOnly,
    };
    let frame = ethernet_to_data_frame(&eth, AP, &options).unwrap();
    assert_eq!(&frame[..2], [0x08, 0x41]);
    assert_eq!(frame.len(), 24 + 8 + QOS_DATA_PAYLOAD.len());
    assert_eq!(&frame[24..32], SNAP_IPV4);

    // CCMP header in place, non-QoS.
    let options = TxOptions {
        tid: None,
        protection: TxProtection::CcmpHeader {
            pn: 0x0000_aabb_ccdd_ee01,
            key_id: 0,
        },
    };
    let frame = ethernet_to_data_frame(&eth, AP, &options).unwrap();
    assert_eq!(&frame[..2], [0x08, 0x41]);
    assert_eq!(
        &frame[24..32],
        [0x01, 0xee, 0x00, 0x20, 0xdd, 0xcc, 0xbb, 0xaa]
    );
    assert_eq!(&frame[32..40], SNAP_IPV4);
    assert_eq!(&frame[40..], QOS_DATA_PAYLOAD);

    // CCMP header in place after QoS Control; no MIC appended.
    let options = TxOptions {
        tid: Some(6),
        protection: TxProtection::CcmpHeader {
            pn: 0x0000_aabb_ccdd_ee01,
            key_id: 0,
        },
    };
    let frame = ethernet_to_data_frame(&eth, AP, &options).unwrap();
    assert_eq!(&frame[..2], [0x88, 0x41]);
    assert_eq!(&frame[24..26], [0x06, 0x00]);
    assert_eq!(
        &frame[26..34],
        [0x01, 0xee, 0x00, 0x20, 0xdd, 0xcc, 0xbb, 0xaa]
    );
    assert_eq!(&frame[34..42], SNAP_IPV4);
    assert_eq!(&frame[42..], QOS_DATA_PAYLOAD);
    assert_eq!(
        ccmp_header(&frame),
        Some(CcmpHeader {
            pn: 0x0000_aabb_ccdd_ee01,
            key_id: 0
        })
    );
    // After the access point relays it, the frame is the sample one but for
    // duration and sequence number.
    let mut relayed = relay_through_ap(&frame);
    relayed[2..4].copy_from_slice(&QOS_DATA_CCMP[2..4]);
    relayed[22..24].copy_from_slice(&QOS_DATA_CCMP[22..24]);
    // The station is the source here and the destination in the sample.
    relayed[4..10].copy_from_slice(&STA);
    relayed[16..22].copy_from_slice(&HOST);
    assert_eq!(relayed, QOS_DATA_CCMP);
}

#[test]
fn tx_special_ethernet_frames() {
    // An 802.3 frame: length 5, LLC inside, 3 bytes of padding dropped.
    let eth = ethernet(5, &[0x42, 0x42, 0x03, 0x00, 0x00, 0xee, 0xee, 0xee]);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
    assert_eq!(&frame[24..], [0x42, 0x42, 0x03, 0x00, 0x00]);
    // The length says more than there is: what there is goes out.
    let eth = ethernet(100, &[0x42, 0x42, 0x03]);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
    assert_eq!(&frame[24..], [0x42, 0x42, 0x03]);
    // 1500 is still a length; 0x0600 is the first EtherType.
    let eth = ethernet(0x05dc, &[0x42; 4]);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
    assert_eq!(&frame[24..], [0x42; 4]);
    let eth = ethernet(0x0600, &[0x42; 4]);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
    assert_eq!(
        &frame[24..32],
        [0xaa, 0xaa, 0x03, 0x00, 0x00, 0x00, 0x06, 0x00]
    );

    // AARP and IPX travel with the bridge tunnel header.
    for ethertype in [0x80f3u16, 0x8137] {
        let eth = ethernet(ethertype, &[1, 2, 3]);
        let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
        assert_eq!(&frame[24..30], [0xaa, 0xaa, 0x03, 0x00, 0x00, 0xf8]);
        assert_eq!(&frame[30..32], ethertype.to_be_bytes());
        assert_eq!(&frame[32..], [1, 2, 3]);
        let back = data_frame_to_ethernet(&relay_through_ap(&frame), &RxOptions::default());
        assert_eq!(back.unwrap(), eth);
    }

    // EAPOL with no payload at all: header only.
    let eth = ethernet(0x888e, &[]);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
    assert_eq!(
        &frame[24..],
        [0xaa, 0xaa, 0x03, 0x00, 0x00, 0x00, 0x88, 0x8e]
    );

    // Shorter than an Ethernet header.
    for len in 0..14 {
        assert_eq!(
            ethernet_to_data_frame(&eth[..len], AP, &TxOptions::default()),
            Err(Error::TooShort)
        );
    }
}

#[test]
fn rx_qos_data_with_ccmp_header() {
    let mut expected = STA.to_vec();
    expected.extend_from_slice(&HOST);
    expected.extend_from_slice(&[0x08, 0x00]);
    expected.extend_from_slice(QOS_DATA_PAYLOAD);

    // The hardware decrypted and removed the MIC.
    assert_eq!(
        data_frame_to_ethernet(QOS_DATA_CCMP, &DECRYPTED).unwrap(),
        expected
    );

    // The hardware decrypted and left the MIC.
    let mut with_mic = QOS_DATA_CCMP.to_vec();
    with_mic.extend_from_slice(&[0xd1, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8]);
    assert_eq!(
        data_frame_to_ethernet(&with_mic, &DECRYPTED_WITH_MIC).unwrap(),
        expected
    );
    // Told the wrong thing, the MIC stays as payload.
    let wrong = data_frame_to_ethernet(&with_mic, &DECRYPTED).unwrap();
    assert_eq!(wrong.len(), expected.len() + 8);

    // Nobody decrypted.
    for mic_attached in [false, true] {
        let options = RxOptions {
            decrypted: false,
            mic_attached,
        };
        assert_eq!(
            data_frame_to_ethernet(QOS_DATA_CCMP, &options),
            Err(RxDrop::StillEncrypted)
        );
    }

    // The packet number, for the replay check.
    assert_eq!(
        ccmp_header(QOS_DATA_CCMP),
        Some(CcmpHeader {
            pn: 0x0000_aabb_ccdd_ee01,
            key_id: 0
        })
    );
    assert_eq!(Header::parse(QOS_DATA_CCMP).unwrap().tid(), Some(6));
}

#[test]
fn rx_protected_frame_lengths() {
    // Header, QoS Control and CCMP header take 34 bytes; then SNAP (8).
    for len in 0..QOS_DATA_CCMP.len() {
        let result = data_frame_to_ethernet(&QOS_DATA_CCMP[..len], &DECRYPTED);
        match len {
            0..=36 => assert_eq!(result, Err(RxDrop::TooShort), "{len}"),
            // 3 to 7 payload bytes: not a whole SNAP header, an 802.3 frame.
            37..=41 => {
                let frame = result.unwrap();
                assert_eq!(frame.len(), 14 + len - 34, "{len}");
                assert_eq!(&frame[12..14], ((len - 34) as u16).to_be_bytes());
            }
            _ => assert_eq!(result.unwrap().len(), 14 + len - 42, "{len}"),
        }
        // With the MIC to remove, everything moves by 8 bytes.
        let result = data_frame_to_ethernet(&QOS_DATA_CCMP[..len], &DECRYPTED_WITH_MIC);
        match len {
            0..=44 => assert_eq!(result, Err(RxDrop::TooShort), "{len}"),
            45..=49 => assert_eq!(result.unwrap().len(), 14 + len - 42, "{len}"),
            _ => assert_eq!(result.unwrap().len(), 14 + len - 50, "{len}"),
        }
    }

    // Ext IV clear: a WEP or otherwise foreign header, not CCMP.
    let mut wep = QOS_DATA_CCMP.to_vec();
    wep[29] = 0x00;
    assert_eq!(
        data_frame_to_ethernet(&wep, &DECRYPTED),
        Err(RxDrop::Malformed)
    );
    assert_eq!(ccmp_header(&wep), None);
}

#[test]
fn rx_unprotected_variants() {
    let payload = [0xde, 0xad, 0xbe, 0xef];
    let mut expected = STA.to_vec();
    expected.extend_from_slice(&HOST);
    expected.extend_from_slice(&[0x08, 0x00]);
    expected.extend_from_slice(&payload);

    // From the access point, non-QoS: addr1 DA, addr2 BSSID, addr3 SA.
    let mut from_ds = vec![0x08, 0x02, 0x2c, 0x00];
    from_ds.extend_from_slice(&STA);
    from_ds.extend_from_slice(&AP);
    from_ds.extend_from_slice(&HOST);
    from_ds.extend_from_slice(&[0x10, 0x00]);
    from_ds.extend_from_slice(&SNAP_IPV4);
    from_ds.extend_from_slice(&payload);
    assert_eq!(
        data_frame_to_ethernet(&from_ds, &RxOptions::default()).unwrap(),
        expected
    );
    // The options matter only to protected frames.
    assert_eq!(
        data_frame_to_ethernet(&from_ds, &DECRYPTED_WITH_MIC).unwrap(),
        expected
    );
    assert_eq!(ccmp_header(&from_ds), None);

    // Direct (To DS 0, From DS 0): addr1 DA, addr2 SA, addr3 BSSID.
    let mut direct = vec![0x08, 0x00, 0x2c, 0x00];
    direct.extend_from_slice(&STA);
    direct.extend_from_slice(&HOST);
    direct.extend_from_slice(&AP);
    direct.extend_from_slice(&[0x10, 0x00]);
    direct.extend_from_slice(&SNAP_IPV4);
    direct.extend_from_slice(&payload);
    assert_eq!(
        data_frame_to_ethernet(&direct, &RxOptions::default()).unwrap(),
        expected
    );

    // QoS data with HT Control (Order bit): 6 more header bytes to skip.
    let mut qos_htc = vec![0x88, 0x82, 0x2c, 0x00];
    qos_htc.extend_from_slice(&STA);
    qos_htc.extend_from_slice(&AP);
    qos_htc.extend_from_slice(&HOST);
    qos_htc.extend_from_slice(&[0x10, 0x00, 0x03, 0x00, 0x01, 0x02, 0x03, 0x04]);
    qos_htc.extend_from_slice(&SNAP_IPV4);
    qos_htc.extend_from_slice(&payload);
    assert_eq!(
        data_frame_to_ethernet(&qos_htc, &RxOptions::default()).unwrap(),
        expected
    );

    // Retry and More Data change nothing.
    let mut retry = from_ds.clone();
    retry[1] |= 0x08 | 0x20;
    assert_eq!(
        data_frame_to_ethernet(&retry, &RxOptions::default()).unwrap(),
        expected
    );

    // Towards an access point: To DS alone, and four addresses.
    for flags in [0x01, 0x03] {
        let mut to_ds = from_ds.clone();
        to_ds[1] = flags;
        to_ds.extend_from_slice(&[0; 6]);
        assert_eq!(
            data_frame_to_ethernet(&to_ds, &RxOptions::default()),
            Err(RxDrop::WrongDirection)
        );
    }
}

#[test]
fn rx_llc_handling() {
    let frame_with = |body: &[u8]| {
        let mut frame = vec![0x08, 0x02, 0x00, 0x00];
        frame.extend_from_slice(&STA);
        frame.extend_from_slice(&AP);
        frame.extend_from_slice(&HOST);
        frame.extend_from_slice(&[0x00, 0x00]);
        frame.extend_from_slice(body);
        frame
    };
    let ethernet_with = |rest: &[u8]| {
        let mut frame = STA.to_vec();
        frame.extend_from_slice(&HOST);
        frame.extend_from_slice(rest);
        frame
    };
    let convert = |body: &[u8]| data_frame_to_ethernet(&frame_with(body), &RxOptions::default());

    // RFC 1042 with nothing after the EtherType.
    assert_eq!(
        convert(&[0xaa, 0xaa, 0x03, 0x00, 0x00, 0x00, 0x88, 0x8e]).unwrap(),
        ethernet_with(&[0x88, 0x8e])
    );
    // Bridge tunnel.
    assert_eq!(
        convert(&[0xaa, 0xaa, 0x03, 0x00, 0x00, 0xf8, 0x81, 0x37, 0x09]).unwrap(),
        ethernet_with(&[0x81, 0x37, 0x09])
    );
    // IPX and AARP under the RFC 1042 header stay 802.3 with their SNAP.
    for ethertype in [[0x81, 0x37], [0x80, 0xf3]] {
        let body = [
            0xaa,
            0xaa,
            0x03,
            0x00,
            0x00,
            0x00,
            ethertype[0],
            ethertype[1],
            0x09,
        ];
        let mut rest = vec![0x00, 0x09];
        rest.extend_from_slice(&body);
        assert_eq!(convert(&body).unwrap(), ethernet_with(&rest));
    }
    // SNAP with another OUI: 802.3.
    let body = [0xaa, 0xaa, 0x03, 0x00, 0x0c, 0x00, 0x20, 0x00, 0x01];
    let mut rest = vec![0x00, 0x09];
    rest.extend_from_slice(&body);
    assert_eq!(convert(&body).unwrap(), ethernet_with(&rest));
    // Plain LLC (spanning tree): 802.3 with the length.
    assert_eq!(
        convert(&[0x42, 0x42, 0x03, 0x00, 0x00]).unwrap(),
        ethernet_with(&[0x00, 0x05, 0x42, 0x42, 0x03, 0x00, 0x00])
    );
    // The shortest LLC frame, and what is under it.
    assert_eq!(
        convert(&[0x42, 0x42, 0x03]).unwrap(),
        ethernet_with(&[0x00, 0x03, 0x42, 0x42, 0x03])
    );
    assert_eq!(convert(&[0x42, 0x42]), Err(RxDrop::TooShort));
    assert_eq!(convert(&[]), Err(RxDrop::TooShort));
    // The longest 802.3 payload, and one byte more.
    let frame = convert(&[0x42; 1500]).unwrap();
    assert_eq!(&frame[12..14], [0x05, 0xdc]);
    assert_eq!(frame.len(), 1514);
    assert_eq!(convert(&[0x42; 1501]), Err(RxDrop::Malformed));
    // With SNAP there is no such limit here.
    let mut body = SNAP_IPV4.to_vec();
    body.extend_from_slice(&[0x42; 2304]);
    assert_eq!(convert(&body).unwrap().len(), 14 + 2304);
}

#[test]
fn rx_drops() {
    let none = RxOptions::default();

    // Not data frames.
    for frame in [
        BEACON,
        PROBE_RESPONSE_5GHZ,
        AUTH_RESPONSE,
        ASSOC_RESPONSE,
        DEAUTH,
    ] {
        assert_eq!(
            data_frame_to_ethernet(frame, &DECRYPTED),
            Err(RxDrop::NotData)
        );
    }
    // An ACK, and a data frame of protocol version 1.
    let ack = [0xd4, 0x00, 0x00, 0x00, 0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0xee];
    assert_eq!(data_frame_to_ethernet(&ack, &none), Err(RxDrop::NotData));
    let mut version = QOS_DATA_CCMP.to_vec();
    version[0] |= 0x01;
    assert_eq!(
        data_frame_to_ethernet(&version, &DECRYPTED),
        Err(RxDrop::NotData)
    );
    assert_eq!(data_frame_to_ethernet(&[], &none), Err(RxDrop::TooShort));
    assert_eq!(
        data_frame_to_ethernet(&[0x08], &none),
        Err(RxDrop::TooShort)
    );

    // Null frames from the access point, every subtype without payload.
    for subtype in [4u8, 5, 6, 7, 12, 13, 14, 15] {
        let mut null = QOS_DATA_CCMP[..26].to_vec();
        null[0] = 0x08 | (subtype << 4);
        null[1] = 0x02;
        assert_eq!(
            data_frame_to_ethernet(&null, &none),
            Err(RxDrop::Null),
            "{subtype}"
        );
    }

    // A-MSDU: bit 7 of QoS Control.
    let mut amsdu = QOS_DATA_CCMP.to_vec();
    amsdu[24] |= 0x80;
    assert_eq!(
        data_frame_to_ethernet(&amsdu, &DECRYPTED),
        Err(RxDrop::Amsdu)
    );
    // The same bit position in a frame without QoS Control is payload.
    let mut plain = QOS_DATA_CCMP.to_vec();
    plain[0] = 0x08;
    plain[1] = 0x02;
    plain[24] = 0xaa;
    plain[25] = 0xaa;
    assert_ne!(data_frame_to_ethernet(&plain, &none), Err(RxDrop::Amsdu));

    // Fragments: More Fragments, or a fragment number.
    let mut first = QOS_DATA_CCMP.to_vec();
    first[1] |= 0x04;
    assert_eq!(
        data_frame_to_ethernet(&first, &DECRYPTED),
        Err(RxDrop::Fragmented)
    );
    let mut last = QOS_DATA_CCMP.to_vec();
    last[22] |= 0x01;
    assert_eq!(
        data_frame_to_ethernet(&last, &DECRYPTED),
        Err(RxDrop::Fragmented)
    );
}

#[test]
fn data_round_trip() {
    let payloads: [&[u8]; 4] = [&[], &[0x01], QOS_DATA_PAYLOAD, &[0x5a; 1500]];
    let protections = [
        TxProtection::None,
        TxProtection::CcmpHeader { pn: 1, key_id: 0 },
        TxProtection::CcmpHeader {
            pn: 0xffff_ffff_ffff,
            key_id: 2,
        },
    ];
    for payload in payloads {
        for ethertype in [0x0800u16, 0x0806, 0x86dd, 0x888e] {
            for tid in [None, Some(0), Some(7)] {
                for protection in protections {
                    let eth = ethernet(ethertype, payload);
                    let options = TxOptions { tid, protection };
                    let frame = ethernet_to_data_frame(&eth, AP, &options).unwrap();
                    let header = Header::parse(&frame).unwrap();
                    assert_eq!(header.tid(), tid);
                    assert_eq!(header.fc.protected(), protection != TxProtection::None);

                    let received = relay_through_ap(&frame);
                    assert_eq!(data_frame_to_ethernet(&received, &DECRYPTED).unwrap(), eth);
                    let mut with_mic = received.clone();
                    if protection != TxProtection::None {
                        with_mic.extend_from_slice(&[0xee; CCMP_MIC_LEN]);
                    }
                    assert_eq!(
                        data_frame_to_ethernet(&with_mic, &DECRYPTED_WITH_MIC).unwrap(),
                        eth
                    );
                    match protection {
                        TxProtection::CcmpHeader { pn, key_id } => {
                            assert_eq!(ccmp_header(&received), Some(CcmpHeader { pn, key_id }));
                        }
                        _ => assert_eq!(ccmp_header(&received), None),
                    }
                }
            }
        }
    }

    // An 802.3 frame survives too, when it has no padding.
    let eth = ethernet(5, &[0x42, 0x42, 0x03, 0x00, 0x00]);
    let frame = ethernet_to_data_frame(&eth, AP, &TxOptions::default()).unwrap();
    let back = data_frame_to_ethernet(&relay_through_ap(&frame), &RxOptions::default());
    assert_eq!(back.unwrap(), eth);

    // The Protected bit alone: the receiver must be told how to read it.
    let options = TxOptions {
        tid: None,
        protection: TxProtection::BitOnly,
    };
    let eth = ethernet(0x0800, QOS_DATA_PAYLOAD);
    let frame = ethernet_to_data_frame(&eth, AP, &options).unwrap();
    assert_eq!(
        data_frame_to_ethernet(&relay_through_ap(&frame), &RxOptions::default()),
        Err(RxDrop::StillEncrypted)
    );
}

// ------------------------------------------------------------------ CCMP

#[test]
fn ccmp_header_bytes() {
    for key_id in 0..4u8 {
        for pn in [0u64, 1, 0x0102_0304_0506, 0xffff_ffff_ffff] {
            let bytes = CcmpHeader { pn, key_id }.to_bytes();
            assert_eq!(bytes.len(), CCMP_HEADER_LEN);
            assert_eq!(bytes[2], 0);
            assert_eq!(bytes[3], 0x20 | (key_id << 6));
            assert_eq!(
                CcmpHeader::from_bytes(&bytes),
                Some(CcmpHeader { pn, key_id })
            );
        }
    }
    let bytes = CcmpHeader {
        pn: 0x0102_0304_0506,
        key_id: 1,
    }
    .to_bytes();
    assert_eq!(bytes, [0x06, 0x05, 0x00, 0x60, 0x04, 0x03, 0x02, 0x01]);

    // Only 48 bits of the number and 2 of the key identifier exist.
    let bytes = CcmpHeader {
        pn: 0xabcd_0000_0000_0007,
        key_id: 0xfd,
    }
    .to_bytes();
    assert_eq!(bytes, [0x07, 0x00, 0x00, 0x60, 0x00, 0x00, 0x00, 0x00]);

    // Reserved bits set by the sender are ignored.
    assert_eq!(
        CcmpHeader::from_bytes(&[0x06, 0x05, 0xff, 0xbf, 0x04, 0x03, 0x02, 0x01, 0x99]),
        Some(CcmpHeader {
            pn: 0x0102_0304_0506,
            key_id: 2
        })
    );
    assert_eq!(
        CcmpHeader::from_bytes(&[0x06, 0x05, 0x00, 0x40, 0x04, 0x03, 0x02, 0x01]),
        None
    );
    assert_eq!(
        CcmpHeader::from_bytes(&[0x06, 0x05, 0x00, 0x20, 0x04, 0x03, 0x02]),
        None
    );
    assert_eq!(CcmpHeader::from_bytes(&[]), None);
}

#[test]
fn ccmp_header_of_frames() {
    // Not protected, not data or management, too short.
    assert_eq!(ccmp_header(BEACON), None);
    assert_eq!(ccmp_header(&[]), None);
    assert_eq!(ccmp_header(&QOS_DATA_CCMP[..33]), None);
    assert!(ccmp_header(&QOS_DATA_CCMP[..34]).is_some());
    let mut ack = QOS_DATA_CCMP.to_vec();
    ack[0] = 0xd4;
    assert_eq!(ccmp_header(&ack), None);

    // A protected management frame (802.11w) has the header at offset 24.
    let mut deauth = DEAUTH[..24].to_vec();
    deauth[1] |= 0x40;
    deauth.extend_from_slice(&[0x09, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00]);
    deauth.extend_from_slice(&[0; 10]);
    assert_eq!(ccmp_header(&deauth), Some(CcmpHeader { pn: 9, key_id: 0 }));

    // A group-addressed frame uses key 1 or 2.
    let mut group = QOS_DATA_CCMP.to_vec();
    group[29] = 0x20 | (2 << 6);
    assert_eq!(
        ccmp_header(&group),
        Some(CcmpHeader {
            pn: 0x0000_aabb_ccdd_ee01,
            key_id: 2
        })
    );
}

// ---------------------------------------------------- rates and channels

#[test]
fn rate_sets() {
    assert_eq!(CCK_RATES, [2, 4, 11, 22]);
    assert_eq!(OFDM_RATES, [12, 18, 24, 36, 48, 72, 96, 108]);
    assert_eq!(RATES_2GHZ[..4], CCK_RATES);
    assert_eq!(RATES_2GHZ[4..], OFDM_RATES);
    assert_eq!(RATES_5GHZ, OFDM_RATES);
    let kbps: Vec<u32> = RATES_2GHZ.iter().map(|&r| Rate(r).kbps()).collect();
    assert_eq!(
        kbps,
        [1000, 2000, 5500, 11000, 6000, 9000, 12000, 18000, 24000, 36000, 48000, 54000]
    );
}

#[test]
fn channels_and_frequencies() {
    let known = [
        (1u8, 2412u16),
        (6, 2437),
        (11, 2462),
        (13, 2472),
        (14, 2484),
        (36, 5180),
        (40, 5200),
        (64, 5320),
        (100, 5500),
        (144, 5720),
        (149, 5745),
        (165, 5825),
        (177, 5885),
    ];
    for (channel, mhz) in known {
        assert_eq!(channel_to_frequency(channel), Some(mhz));
        assert_eq!(frequency_to_channel(mhz), Some(channel));
    }
    for channel in 0..=255u8 {
        let valid = (1..=14).contains(&channel) || (36..=177).contains(&channel);
        let mhz = channel_to_frequency(channel);
        assert_eq!(mhz.is_some(), valid, "{channel}");
        if let Some(mhz) = mhz {
            assert_eq!(frequency_to_channel(mhz), Some(channel));
        }
    }
    let mut centres = 0;
    for mhz in 0..=u16::MAX {
        if let Some(channel) = frequency_to_channel(mhz) {
            assert_eq!(channel_to_frequency(channel), Some(mhz));
            centres += 1;
        }
    }
    assert_eq!(centres, 14 + 142);
    for mhz in [
        0, 2407, 2411, 2413, 2477, 2483, 2485, 5175, 5181, 5890, 5955,
    ] {
        assert_eq!(frequency_to_channel(mhz), None, "{mhz}");
    }
}
