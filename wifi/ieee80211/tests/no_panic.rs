//! Fuzz-like tests: no parser may panic, whatever bytes arrive.
//!
//! Every prefix of every sample and built frame, random byte strings, random
//! bytes behind every possible frame control value, and corrupted copies of
//! the samples go through every parser. A few invariants of the results are
//! checked on the way.

mod common;

use common::*;
use ieee80211::*;

const RX_OPTIONS: [RxOptions; 4] = [
    RxOptions {
        decrypted: false,
        mic_attached: false,
    },
    RxOptions {
        decrypted: false,
        mic_attached: true,
    },
    RxOptions {
        decrypted: true,
        mic_attached: false,
    },
    RxOptions {
        decrypted: true,
        mic_attached: true,
    },
];

const TX_OPTIONS: [TxOptions; 4] = [
    TxOptions {
        tid: None,
        protection: TxProtection::None,
    },
    TxOptions {
        tid: Some(7),
        protection: TxProtection::BitOnly,
    },
    TxOptions {
        tid: None,
        protection: TxProtection::CcmpHeader {
            pn: u64::MAX,
            key_id: 255,
        },
    },
    TxOptions {
        tid: Some(255),
        protection: TxProtection::CcmpHeader { pn: 0, key_id: 0 },
    },
];

/// Walks an element list and checks that every byte is accounted for.
fn walk_elements(buf: &[u8]) {
    let mut elements = Elements::new(buf);
    let mut consumed = 0;
    for element in elements.by_ref() {
        assert_eq!(element.raw.len(), 2 + usize::from(element.raw[1]));
        assert!(element.data.len() <= 255);
        assert_eq!(
            element.ext_id.is_some(),
            element.id == 255 && element.raw.len() > 2
        );
        let _ = element.is_vendor([0x00, 0x50, 0xf2], 1);
        consumed += element.raw.len();
    }
    assert_eq!(consumed + elements.remainder().len(), buf.len());
    assert!(elements.next().is_none());
}

/// Feeds `bytes` to every parser of the crate.
fn feed(bytes: &[u8]) {
    let fc = FrameControl::parse(bytes);
    assert_eq!(fc.is_ok(), bytes.len() >= 2);
    if let Ok(fc) = fc {
        let _ = (fc.protocol_version(), fc.frame_type(), fc.subtype());
        let _ = (fc.is_data(), fc.is_qos_data(), fc.is_null_data());
        let _ = fc.is_mgmt(subtype::BEACON);
    }

    if let Ok(header) = Header::parse(bytes) {
        assert!((24..=36).contains(&header.len));
        assert!(header.len <= bytes.len());
        assert_eq!(header.body(bytes).len(), bytes.len() - header.len);
        let _ = (
            header.sequence_number(),
            header.fragment_number(),
            header.tid(),
        );
        walk_elements(header.body(bytes));
    }
    walk_elements(bytes);

    if let Ok(beacon) = parse_beacon(bytes) {
        assert!(beacon.ssid.len() <= MAX_SSID_LEN);
        let _ = (beacon.channel(), beacon.is_hidden());
        if let Some(rsn) = &beacon.rsn {
            assert_eq!(rsn.len(), 2 + usize::from(rsn[1]));
            assert_eq!(rsn[0], 48);
        }
        for rate in &beacon.rates {
            let _ = (
                rate.is_basic(),
                rate.value(),
                rate.kbps(),
                rate.is_membership_selector(),
            );
        }
        assert!(beacon_elements(bytes).is_ok());
    }
    if let Ok(elements) = beacon_elements(bytes) {
        let _ = elements.count();
    }
    let _ = parse_auth(bytes);
    if let Ok(response) = parse_assoc_response(bytes) {
        assert!(response.aid <= 0x3fff);
    }
    let _ = parse_disconnect(bytes);

    for options in &RX_OPTIONS {
        if let Ok(ethernet) = data_frame_to_ethernet(bytes, options) {
            assert!(ethernet.len() >= 14);
            assert!(ethernet.len() < bytes.len());
        }
    }
    if let Some(ccmp) = ccmp_header(bytes) {
        assert!(ccmp.pn < 1 << 48);
        assert!(ccmp.key_id < 4);
    }
    let _ = CcmpHeader::from_bytes(bytes);

    // The transmit side takes host data, but must hold as well.
    for options in &TX_OPTIONS {
        match ethernet_to_data_frame(bytes, [0x02, 0, 0, 0, 0, 1], options) {
            Ok(frame) => {
                assert!(bytes.len() >= 14);
                let header = Header::parse(&frame).unwrap();
                assert!(header.fc.to_ds() && !header.fc.from_ds());
            }
            Err(error) => {
                assert_eq!(error, Error::TooShort);
                assert!(bytes.len() < 14);
            }
        }
    }
}

/// Every frame the builders make, in several variants.
fn built_frames() -> Vec<Vec<u8>> {
    let rates: Vec<u8> = RATES_2GHZ.to_vec();
    let request = AssocRequest {
        capability: Capability(0x0431),
        listen_interval: 10,
        ssid: b"HeloxNet",
        rates: &rates,
        rsn: Some(RSN),
        extra: &[0xdd, 0x07, 0x00, 0x50, 0xf2, 0x02, 0x00, 0x01, 0x00],
    };
    let ethernet: Vec<u8> = [&HOST[..], &STA[..], &[0x08, 0x00], QOS_DATA_PAYLOAD].concat();
    let mut frames = vec![
        build_auth_request(STA, AP),
        build_assoc_request(STA, AP, &request),
        build_deauth(STA, AP, 3),
        build_disassoc(STA, AP, 8),
        build_probe_request(STA, b"", &RATES_5GHZ),
        build_probe_request(STA, b"HeloxNet", &RATES_2GHZ),
        build_null(STA, AP, true),
        build_qos_null(STA, AP, 6, false),
        ethernet.clone(),
    ];
    for options in &TX_OPTIONS {
        let frame = ethernet_to_data_frame(&ethernet, AP, options).unwrap();
        frames.push(relay_through_ap(&frame));
        frames.push(frame);
    }
    frames
}

fn all_frames() -> Vec<Vec<u8>> {
    let mut frames: Vec<Vec<u8>> = SAMPLES.iter().map(|sample| sample.to_vec()).collect();
    frames.extend(built_frames());
    frames
}

#[test]
fn every_prefix_of_every_frame() {
    for frame in all_frames() {
        for len in 0..=frame.len() {
            feed(&frame[..len]);
        }
    }
}

#[test]
fn every_suffix_of_every_frame() {
    // Suffixes start at arbitrary bytes: element lists read as headers and
    // the other way round.
    for frame in all_frames() {
        for start in 0..=frame.len() {
            feed(&frame[start..]);
        }
    }
}

#[test]
fn random_bytes() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..20_000 {
        let len = rng.below(400);
        feed(&rng.bytes(len));
    }
}

#[test]
fn random_bytes_behind_every_frame_control() {
    // Random bytes rarely pass the type checks; here every type, subtype and
    // flag combination leads the frame, so every parser gets past its gate.
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    for fc in 0..=u16::MAX {
        let len = rng.below(120);
        let mut frame = fc.to_le_bytes().to_vec();
        frame.extend_from_slice(&rng.bytes(len));
        feed(&frame);
    }
}

#[test]
fn constant_bytes() {
    for value in [0x00, 0x01, 0x7f, 0x80, 0xaa, 0xdd, 0xfe, 0xff] {
        for len in 0..600 {
            feed(&vec![value; len]);
        }
    }
    // The same behind the frame control of each sample.
    for sample in SAMPLES {
        for value in [0x00, 0xff] {
            for len in 2..600 {
                let mut frame = vec![value; len];
                frame[..2].copy_from_slice(&sample[..2]);
                feed(&frame);
            }
        }
    }
}

#[test]
fn corrupted_frames() {
    let mut rng = Rng(0xfeed_face_cafe_beef);
    let frames = all_frames();
    for round in 0..40_000 {
        let mut frame = frames[round % frames.len()].clone();
        // Corrupt up to 4 bytes, mostly after the frame control so that the
        // frame still reaches its own parser.
        for _ in 0..=rng.below(4) {
            let low = if rng.below(8) == 0 { 0 } else { 2 };
            if frame.len() > low {
                let at = low + rng.below(frame.len() - low);
                frame[at] = match rng.below(4) {
                    0 => 0x00,
                    1 => 0xff,
                    _ => rng.next() as u8,
                };
            }
        }
        // Then sometimes cut the tail or add garbage.
        match rng.below(4) {
            0 => frame.truncate(rng.below(frame.len() + 1)),
            1 => {
                let extra = rng.below(64);
                frame.extend_from_slice(&rng.bytes(extra));
            }
            _ => {}
        }
        feed(&frame);
    }
}

#[test]
fn every_element_length_byte() {
    // Each length byte of the beacon's element list takes every value.
    let mut offsets = Vec::new();
    let mut offset = 36;
    for element in beacon_elements(BEACON).unwrap() {
        offsets.push(offset + 1);
        offset += element.raw.len();
    }
    assert_eq!(offset, BEACON.len());
    for at in offsets {
        for value in 0..=255u8 {
            let mut frame = BEACON.to_vec();
            frame[at] = value;
            feed(&frame);
        }
    }
}
