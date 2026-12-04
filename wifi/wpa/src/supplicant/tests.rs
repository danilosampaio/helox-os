//! Tests of the handshake state machine against an authenticator written
//! here, plus one exchange checked against frames produced by an independent
//! implementation.

use super::*;
use crate::util::hex;
use crate::{build_rsn_ie, keywrap};

const AP: [u8; 6] = [0x02, 0x00, 0x00, 0xaa, 0x00, 0x01];
const STA: [u8; 6] = [0x02, 0x00, 0x00, 0xbb, 0x00, 0x02];

const M1_INFO: u16 = 0x008a; // version 2, pairwise, ack
const M2_INFO: u16 = 0x010a; // version 2, pairwise, MIC
const M3_INFO: u16 = 0x13ca; // version 2, pairwise, install, ack, MIC, secure, encrypted
const M4_INFO: u16 = 0x030a; // version 2, pairwise, MIC, secure
const G1_INFO: u16 = 0x1382; // version 2, group, ack, MIC, secure, encrypted
const G2_INFO: u16 = 0x0302; // version 2, group, MIC, secure

/// PMK of passphrase "password" on SSID "IEEE" (IEEE 802.11i Annex H.4).
fn pmk() -> [u8; 32] {
    hex("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e")
        .try_into()
        .unwrap()
}

/// What the access point advertises: like ours but with other capabilities.
fn ap_rsn_ie() -> Vec<u8> {
    hex("30 14 0100 000fac04 0100 000fac04 0100 000fac02 0c00")
}

/// Pads key data the way the standard says before it is wrapped.
fn pad(key_data: &[u8]) -> Vec<u8> {
    let mut padded = key_data.to_vec();
    if padded.len() < 16 || padded.len() % 8 != 0 {
        padded.push(0xdd);
        while padded.len() < 16 || padded.len() % 8 != 0 {
            padded.push(0);
        }
    }
    padded
}

/// A minimal access point side of the handshakes.
struct Authenticator {
    aa: [u8; 6],
    spa: [u8; 6],
    anonce: [u8; 32],
    counter: u64,
    kck: [u8; 16],
    kek: [u8; 16],
    tk: [u8; 16],
    rsn_ie: Vec<u8>,
    gtk: [u8; 16],
    gtk_index: u8,
    rsc: [u8; 8],
}

impl Authenticator {
    fn new(aa: [u8; 6], spa: [u8; 6]) -> Self {
        Authenticator {
            aa,
            spa,
            anonce: [0xa7; 32],
            counter: 0,
            kck: [0; 16],
            kek: [0; 16],
            tk: [0; 16],
            rsn_ie: ap_rsn_ie(),
            gtk: [0x47; 16],
            gtk_index: 1,
            rsc: [1, 2, 3, 4, 5, 6, 0, 0],
        }
    }

    fn message_1(&mut self) -> Vec<u8> {
        self.counter += 1;
        encode_key_frame(M1_INFO, 16, self.counter, &self.anonce, &[0; 8], &[], None)
    }

    /// Derives the PTK with the derivation spelled out here, not with the
    /// code under test.
    fn derive_keys(&mut self, snonce: [u8; 32]) {
        let mut data = Vec::new();
        data.extend_from_slice(&self.aa.min(self.spa));
        data.extend_from_slice(&self.aa.max(self.spa));
        data.extend_from_slice(&self.anonce.min(snonce));
        data.extend_from_slice(&self.anonce.max(snonce));
        let mut ptk = [0u8; 48];
        prf(&pmk(), b"Pairwise key expansion", &data, &mut ptk);
        self.kck.copy_from_slice(&ptk[..16]);
        self.kek.copy_from_slice(&ptk[16..32]);
        self.tk.copy_from_slice(&ptk[32..]);
    }

    fn receive_message_2(&mut self, frame: &[u8]) {
        let m2 = KeyFrame::parse(frame).unwrap();
        assert_eq!(m2.key_info, M2_INFO);
        assert_eq!(m2.replay_counter, self.counter);
        assert_eq!(m2.key_data, build_rsn_ie());
        self.derive_keys(m2.nonce);
        assert!(m2.mic_is_valid(&self.kck), "MIC of message 2");
    }

    fn gtk_kde(&self) -> Vec<u8> {
        let mut kde = vec![0xdd, 22, 0x00, 0x0f, 0xac, 0x01, self.gtk_index, 0x00];
        kde.extend_from_slice(&self.gtk);
        kde
    }

    fn message_3_key_data(&self) -> Vec<u8> {
        [self.rsn_ie.clone(), self.gtk_kde()].concat()
    }

    /// An authenticated frame with wrapped key data and the next counter.
    fn protected(&mut self, key_info: u16, key_data: &[u8]) -> Vec<u8> {
        let wrapped = keywrap::wrap(&self.kek, &pad(key_data)).unwrap();
        self.authenticated(key_info, 16, &wrapped)
    }

    /// An authenticated frame with the key data exactly as given.
    fn authenticated(&mut self, key_info: u16, key_length: u16, key_data: &[u8]) -> Vec<u8> {
        self.counter += 1;
        encode_key_frame(
            key_info,
            key_length,
            self.counter,
            &self.anonce,
            &self.rsc,
            key_data,
            Some(&self.kck),
        )
    }

    fn message_3(&mut self) -> Vec<u8> {
        let key_data = self.message_3_key_data();
        self.protected(M3_INFO, &key_data)
    }

    fn group_message_1(&mut self) -> Vec<u8> {
        let key_data = self.gtk_kde();
        self.protected(G1_INFO, &key_data)
    }

    fn receive_message_4(&self, frame: &[u8]) {
        self.receive_confirmation(frame, M4_INFO);
    }

    fn receive_group_message_2(&self, frame: &[u8]) {
        self.receive_confirmation(frame, G2_INFO);
    }

    fn receive_confirmation(&self, frame: &[u8], key_info: u16) {
        let reply = KeyFrame::parse(frame).unwrap();
        assert_eq!(reply.key_info, key_info);
        assert_eq!(reply.replay_counter, self.counter);
        assert_eq!(reply.nonce, [0; 32]);
        assert!(reply.key_data.is_empty());
        assert!(reply.mic_is_valid(&self.kck), "MIC of the confirmation");
    }
}

/// The supplicant with a deterministic nonce source that counts its calls:
/// the n-th SNonce is 32 octets of 0x50 + n.
struct Station {
    supplicant: Supplicant,
    draws: u8,
}

impl Station {
    fn rx(&mut self, frame: &[u8]) -> Result<Vec<Action>, Error> {
        let draws = &mut self.draws;
        self.supplicant.handle_eapol(frame, &mut |nonce| {
            *draws += 1;
            nonce.fill(0x50 + *draws);
        })
    }
}

fn setup_with(aa: [u8; 6], spa: [u8; 6], ap_rsn_ie: Option<Vec<u8>>) -> (Authenticator, Station) {
    let supplicant = Supplicant::new(pmk(), spa, aa, build_rsn_ie().to_vec(), ap_rsn_ie).unwrap();
    (
        Authenticator::new(aa, spa),
        Station {
            supplicant,
            draws: 0,
        },
    )
}

fn setup() -> (Authenticator, Station) {
    setup_with(AP, STA, Some(ap_rsn_ie()))
}

fn sent(actions: &[Action]) -> &[u8] {
    match actions.first() {
        Some(Action::Send(frame)) => frame,
        other => panic!("expected a Send first, got {other:?}"),
    }
}

/// Messages 1 and 2.
fn start(auth: &mut Authenticator, sta: &mut Station) {
    let m1 = auth.message_1();
    let actions = sta.rx(&m1).unwrap();
    assert_eq!(actions.len(), 1);
    auth.receive_message_2(sent(&actions));
}

/// The whole 4-way handshake; returns what message 3 produced.
fn connect(auth: &mut Authenticator, sta: &mut Station) -> Vec<Action> {
    start(auth, sta);
    let m3 = auth.message_3();
    let actions = sta.rx(&m3).unwrap();
    auth.receive_message_4(sent(&actions));
    actions
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

// ---------------------------------------------------------------------------
// The handshakes going right
// ---------------------------------------------------------------------------

#[test]
fn four_way_handshake_then_group_rekeys() {
    let (mut auth, mut sta) = setup();
    let actions = connect(&mut auth, &mut sta);
    assert_eq!(actions.len(), 4);
    assert!(matches!(actions[0], Action::Send(_)));
    assert_eq!(actions[1], Action::InstallPairwiseKey { tk: auth.tk });
    assert_eq!(
        actions[2],
        Action::InstallGroupKey {
            key_index: 1,
            gtk: [0x47; 16],
            rsc: [1, 2, 3, 4, 5, 6],
        }
    );
    assert_eq!(actions[3], Action::Complete);
    assert_eq!(sta.draws, 1);

    // The access point changes the group key, twice.
    for (index, key, rsc) in [(2u8, [0x99u8; 16], [0u8; 8]), (1, [0x33; 16], [7, 0, 0, 0, 0, 0, 0, 0])] {
        auth.gtk = key;
        auth.gtk_index = index;
        auth.rsc = rsc;
        let g1 = auth.group_message_1();
        let actions = sta.rx(&g1).unwrap();
        auth.receive_group_message_2(sent(&actions));
        let mut expected_rsc = [0u8; 6];
        expected_rsc.copy_from_slice(&rsc[..6]);
        assert_eq!(
            actions[1..],
            [Action::InstallGroupKey {
                key_index: index,
                gtk: key,
                rsc: expected_rsc,
            }]
        );
    }
    assert_eq!(sta.draws, 1);
}

#[test]
fn handshake_works_for_either_order_of_addresses_and_nonces() {
    for (aa, spa) in [(AP, STA), (STA, AP)] {
        // The station's nonce is 0x51 repeated.
        for anonce in [[0x01; 32], [0xfe; 32]] {
            let (mut auth, mut sta) = setup_with(aa, spa, Some(ap_rsn_ie()));
            auth.anonce = anonce;
            let actions = connect(&mut auth, &mut sta);
            assert_eq!(actions[1], Action::InstallPairwiseKey { tk: auth.tk });
            assert_eq!(actions[3], Action::Complete);
        }
    }
}

#[test]
fn message_2_is_laid_out_as_in_the_standard() {
    let (mut auth, mut sta) = setup();
    // Message 1 typed out field by field, without the encoder.
    let mut m1 = vec![
        0x02, 0x03, 0x00, 0x5f, // 802.1X-2004, EAPOL-Key, 95 octets
        0x02, // RSN key descriptor
        0x00, 0x8a, // key information
        0x00, 0x10, // key length
        0, 0, 0, 0, 0, 0, 0x12, 0x34, // replay counter
    ];
    m1.extend_from_slice(&auth.anonce);
    m1.extend_from_slice(&[0; 16 + 8 + 8 + 16 + 2]); // IV, RSC, reserved, MIC, data length
    assert_eq!(m1.len(), 99);

    let actions = sta.rx(&m1).unwrap();
    let m2 = sent(&actions);
    assert_eq!(m2.len(), 121);
    assert_eq!(m2[..9], [0x01, 0x03, 0x00, 0x75, 0x02, 0x01, 0x0a, 0x00, 0x00]);
    assert_eq!(m2[9..17], [0, 0, 0, 0, 0, 0, 0x12, 0x34]);
    assert_eq!(m2[17..49], [0x51; 32]);
    assert_eq!(m2[49..81], [0; 32]);
    assert_eq!(m2[97..99], [0x00, 0x16]);
    assert_eq!(m2[99..], build_rsn_ie());

    auth.counter = 0x1234;
    auth.receive_message_2(m2);
    let mut zeroed = m2.to_vec();
    zeroed[81..97].fill(0);
    let mut mac = HmacSha1::new(&auth.kck);
    mac.update(&zeroed);
    assert_eq!(m2[81..97], mac.finalize()[..16]);
}

// Not a published vector: these frames were produced with Python's hashlib
// and hmac modules and OpenSSL's AES key wrap from the frame layout in the
// standard, for the Annex H.4 PMK of "password"/"IEEE", AA 02:00:00:aa:00:01,
// SPA 02:00:00:bb:00:02, ANonce a0..bf and SNonce 51 repeated. They check the
// whole exchange against code that shares nothing with this crate.
const KAT_TK: &str = "e65c8a4c0fd16e9752b3ce308eeae7d3";
const KAT_M1: &str = "\
    0203005f02008a00100000000000000001a0a1a2a3a4a5a6a7a8a9aaabacadae\
    afb0b1b2b3b4b5b6b7b8b9babbbcbdbebf000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000\
    000000";
const KAT_M2: &str = "\
    0103007502010a00000000000000000001515151515151515151515151515151\
    5151515151515151515151515151515151000000000000000000000000000000\
    00000000000000000000000000000000007d7ce27e40e77f0bb9e6f1d4961224\
    59001630140100000fac040100000fac040100000fac020000";
const KAT_M3: &str = "\
    020300970213ca00100000000000000002a0a1a2a3a4a5a6a7a8a9aaabacadae\
    afb0b1b2b3b4b5b6b7b8b9babbbcbdbebf000000000000000000000000000000\
    000102030405060000000000000000000011ebf9c06a06db12c466655080474e\
    03003862345f51ae1db68296fba8de00017e28233307d9bbee201cfb776463aa\
    922d585f7e819cdd8b2de0e62212e32ef7553a77394baca2655b45";
const KAT_M4: &str = "\
    0103005f02030a00000000000000000002000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000\
    00000000000000000000000000000000002ade9f8ddba5f8ddbafc3c9c8a1501\
    d60000";
const KAT_G1: &str = "\
    0203007f02138200100000000000000003000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000\
    0009080706050400000000000000000000fe2b3c45132f1722c588e4cc99aa75\
    1500203ddfd9552b4788f2a220987c60d463c335c66665eb7ca7d48b51f2f142\
    9c567a";
const KAT_G2: &str = "\
    0103005f02030200000000000000000003000000000000000000000000000000\
    0000000000000000000000000000000000000000000000000000000000000000\
    000000000000000000000000000000000068c5185c50df734fcab7d39fd3eac7\
    000000";

#[test]
fn exchange_matches_an_independent_implementation() {
    let (_, mut sta) = setup();
    let tk: [u8; 16] = hex(KAT_TK).try_into().unwrap();

    assert_eq!(sta.rx(&hex(KAT_M1)), Ok(vec![Action::Send(hex(KAT_M2))]));
    assert_eq!(
        sta.rx(&hex(KAT_M3)),
        Ok(vec![
            Action::Send(hex(KAT_M4)),
            Action::InstallPairwiseKey { tk },
            Action::InstallGroupKey {
                key_index: 1,
                gtk: [0x47; 16],
                rsc: [1, 2, 3, 4, 5, 6],
            },
            Action::Complete,
        ])
    );
    let gtk: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
    assert_eq!(
        sta.rx(&hex(KAT_G1)),
        Ok(vec![
            Action::Send(hex(KAT_G2)),
            Action::InstallGroupKey {
                key_index: 2,
                gtk,
                rsc: [9, 8, 7, 6, 5, 4],
            },
        ])
    );
}

#[test]
fn retransmitted_message_1_gets_the_same_snonce() {
    let (mut auth, mut sta) = setup();
    let m1 = auth.message_1();
    let first = sta.rx(&m1).unwrap();
    // Verbatim again, then with a higher counter as an access point does.
    let second = sta.rx(&m1).unwrap();
    assert_eq!(first, second);
    let m1_again = auth.message_1();
    let third = sta.rx(&m1_again).unwrap();
    assert_eq!(
        KeyFrame::parse(sent(&first)).unwrap().nonce,
        KeyFrame::parse(sent(&third)).unwrap().nonce
    );
    assert_eq!(sta.draws, 1);

    auth.receive_message_2(sent(&third));
    let m3 = auth.message_3();
    let actions = sta.rx(&m3).unwrap();
    auth.receive_message_4(sent(&actions));
    assert_eq!(actions.len(), 4);
}

#[test]
fn message_1_with_a_new_anonce_replaces_the_candidate_key() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let stale_m3 = auth.message_3();

    auth.anonce = [0x3c; 32];
    start(&mut auth, &mut sta);
    // Message 3 of the abandoned attempt no longer verifies.
    assert_eq!(sta.rx(&stale_m3), Err(Error::BadMic));
    let m3 = auth.message_3();
    let actions = sta.rx(&m3).unwrap();
    auth.receive_message_4(sent(&actions));
    assert_eq!(actions[1], Action::InstallPairwiseKey { tk: auth.tk });
    assert_eq!(sta.draws, 1);
}

#[test]
fn retransmitted_message_3_is_answered_without_reinstalling_keys() {
    let (mut auth, mut sta) = setup();
    connect(&mut auth, &mut sta);
    for _ in 0..3 {
        let m3 = auth.message_3();
        let actions = sta.rx(&m3).unwrap();
        assert_eq!(actions.len(), 1, "{actions:?}");
        auth.receive_message_4(sent(&actions));
    }
}

#[test]
fn pairwise_rekey_installs_a_new_key_with_a_new_snonce() {
    let (mut auth, mut sta) = setup();
    connect(&mut auth, &mut sta);
    let first_tk = auth.tk;

    auth.anonce = [0x6d; 32];
    let actions = connect(&mut auth, &mut sta);
    assert_ne!(auth.tk, first_tk);
    assert_eq!(sta.draws, 2);
    // Same group key as before: it is not installed again.
    assert_eq!(
        actions[1..],
        [Action::InstallPairwiseKey { tk: auth.tk }, Action::Complete]
    );

    // The group key handshake uses the new key.
    auth.gtk = [0x12; 16];
    let g1 = auth.group_message_1();
    let actions = sta.rx(&g1).unwrap();
    auth.receive_group_message_2(sent(&actions));
    assert_eq!(actions.len(), 2);
}

#[test]
fn group_key_already_installed_is_not_installed_again() {
    let (mut auth, mut sta) = setup();
    connect(&mut auth, &mut sta);
    let g1 = auth.group_message_1();
    let actions = sta.rx(&g1).unwrap();
    auth.receive_group_message_2(sent(&actions));
    assert_eq!(actions.len(), 1, "{actions:?}");
}

#[test]
fn forged_message_1_does_not_disturb_an_established_session() {
    let (mut auth, mut sta) = setup();
    connect(&mut auth, &mut sta);

    let forged = encode_key_frame(M1_INFO, 16, 1 << 40, &[0xee; 32], &[0; 8], &[], None);
    assert_eq!(sta.rx(&forged).unwrap().len(), 1);

    // The real access point's later frames (lower counters than the forged
    // one) are still accepted and answered with the established key.
    auth.gtk = [0x21; 16];
    let g1 = auth.group_message_1();
    let actions = sta.rx(&g1).unwrap();
    auth.receive_group_message_2(sent(&actions));
    assert_eq!(actions.len(), 2);
    let m3 = auth.message_3();
    let actions = sta.rx(&m3).unwrap();
    auth.receive_message_4(sent(&actions));
    assert_eq!(actions.len(), 1);
}

#[test]
fn unknown_elements_and_kdes_are_skipped() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let mut key_data = auth.rsn_ie.clone();
    // IGTK KDE (00-0F-AC:9): key ID, packet number, 16-octet key.
    key_data.extend_from_slice(&[0xdd, 28, 0x00, 0x0f, 0xac, 0x09, 4, 0, 0, 0, 0, 0, 0, 0]);
    key_data.extend_from_slice(&[0x77; 16]);
    // A vendor element of another organisation and an unrelated element.
    key_data.extend_from_slice(&[0xdd, 5, 0x00, 0x50, 0xf2, 0x02, 0x01]);
    key_data.extend_from_slice(&[0x7f, 3, 1, 2, 3]);
    // A KDE too short to hold a selector.
    key_data.extend_from_slice(&[0xdd, 2, 0x00, 0x0f]);
    key_data.extend_from_slice(&auth.gtk_kde());
    let m3 = auth.protected(M3_INFO, &key_data);
    let actions = sta.rx(&m3).unwrap();
    auth.receive_message_4(sent(&actions));
    assert_eq!(actions.len(), 4);
    assert_eq!(
        actions[2],
        Action::InstallGroupKey {
            key_index: 1,
            gtk: auth.gtk,
            rsc: [1, 2, 3, 4, 5, 6],
        }
    );
}

#[test]
fn octets_after_the_eapol_body_are_ignored() {
    let (mut auth, mut sta) = setup();
    let mut m1 = auth.message_1();
    m1.extend_from_slice(&[0xab; 7]);
    let actions = sta.rx(&m1).unwrap();
    auth.receive_message_2(sent(&actions));
    let mut m3 = auth.message_3();
    m3.extend_from_slice(&[0xcd; 5]);
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
}

#[test]
fn rsn_element_check_is_skipped_when_the_advertised_one_is_unknown() {
    let (mut auth, mut sta) = setup_with(AP, STA, None);
    auth.rsn_ie = hex("30 14 0100 000fac04 0100 000fac04 0100 000fac02 ffff");
    assert_eq!(connect(&mut auth, &mut sta).len(), 4);

    // Even a message 3 with no RSN element at all.
    let (mut auth, mut sta) = setup_with(AP, STA, None);
    start(&mut auth, &mut sta);
    let key_data = auth.gtk_kde();
    let m3 = auth.protected(M3_INFO, &key_data);
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
}

// ---------------------------------------------------------------------------
// Frames that must be refused
// ---------------------------------------------------------------------------

#[test]
fn wrong_mic_is_rejected_and_the_real_frame_still_works() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let m3 = auth.message_3();
    let mut forged = m3.clone();
    forged[MIC_OFFSET] ^= 0x01;
    assert_eq!(sta.rx(&forged), Err(Error::BadMic));
    let mut forged = m3.clone();
    *forged.last_mut().unwrap() ^= 0x80;
    assert_eq!(sta.rx(&forged), Err(Error::BadMic));
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);

    let g1 = {
        auth.gtk = [0x88; 16];
        auth.group_message_1()
    };
    let mut forged = g1.clone();
    forged[MIC_OFFSET + 15] ^= 0x10;
    assert_eq!(sta.rx(&forged), Err(Error::BadMic));
    assert_eq!(sta.rx(&g1).unwrap().len(), 2);
}

#[test]
fn wrong_passphrase_shows_as_a_wrong_mic() {
    let (mut auth, _) = setup();
    let mut sta = Station {
        supplicant: Supplicant::new([0x13; 32], STA, AP, build_rsn_ie().to_vec(), None).unwrap(),
        draws: 0,
    };
    let m1 = auth.message_1();
    let actions = sta.rx(&m1).unwrap();
    let m2 = KeyFrame::parse(sent(&actions)).unwrap();
    auth.derive_keys(m2.nonce);
    // A real access point stops here: message 2 does not verify.
    assert!(!m2.mic_is_valid(&auth.kck));
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3), Err(Error::BadMic));
}

#[test]
fn replayed_counters_are_rejected() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
    // The very same frame again.
    assert_eq!(sta.rx(&m3), Err(Error::Replay));

    // Two group key messages delivered in the wrong order.
    auth.gtk = [0x61; 16];
    let older = auth.group_message_1();
    auth.gtk = [0x62; 16];
    let newer = auth.group_message_1();
    assert_eq!(sta.rx(&newer).unwrap().len(), 2);
    assert_eq!(sta.rx(&older), Err(Error::Replay));
    assert_eq!(sta.rx(&newer), Err(Error::Replay));

    // A message 1 from the past, then a current one.
    let old_m1 = encode_key_frame(M1_INFO, 16, 1, &auth.anonce, &[0; 8], &[], None);
    assert_eq!(sta.rx(&old_m1), Err(Error::Replay));
    let m1 = auth.message_1();
    assert_eq!(sta.rx(&m1).unwrap().len(), 1);
}

#[test]
fn only_authentic_frames_advance_the_replay_counter() {
    let (mut auth, mut sta) = setup();
    // An unauthenticated message 1 with a huge counter...
    let far_ahead = encode_key_frame(M1_INFO, 16, u64::MAX, &auth.anonce, &[0; 8], &[], None);
    assert_eq!(sta.rx(&far_ahead).unwrap().len(), 1);
    start(&mut auth, &mut sta);
    // ...and a forged message 3 with a huge counter...
    let forged = encode_key_frame(M3_INFO, 16, u64::MAX, &auth.anonce, &[0; 8], &[0; 56], Some(&[0; 16]));
    assert_eq!(sta.rx(&forged), Err(Error::BadMic));
    // ...do not make the station deaf to the real access point.
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
}

#[test]
fn anonce_of_message_3_must_match_message_1() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let real_anonce = auth.anonce;
    auth.anonce[31] ^= 1;
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3), Err(Error::NonceMismatch));
    auth.anonce = real_anonce;
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
}

#[test]
fn rsn_element_of_message_3_must_match_the_advertised_one() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    // Different capabilities.
    auth.rsn_ie = hex("30 14 0100 000fac04 0100 000fac04 0100 000fac02 0000");
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3), Err(Error::RsnIeMismatch));
    // No RSN element at all.
    let key_data = auth.gtk_kde();
    let m3 = auth.protected(M3_INFO, &key_data);
    assert_eq!(sta.rx(&m3), Err(Error::RsnIeMismatch));
    // Nothing was installed; the right element completes the handshake.
    auth.rsn_ie = ap_rsn_ie();
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
}

#[test]
fn message_3_without_a_usable_group_key_is_rejected() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);

    let key_data = auth.rsn_ie.clone();
    let m3 = auth.protected(M3_INFO, &key_data);
    assert_eq!(sta.rx(&m3), Err(Error::MissingGtk));

    // A 32-octet group key: TKIP.
    let mut key_data = auth.rsn_ie.clone();
    key_data.extend_from_slice(&[0xdd, 38, 0x00, 0x0f, 0xac, 0x01, 1, 0]);
    key_data.extend_from_slice(&[0x55; 32]);
    let m3 = auth.protected(M3_INFO, &key_data);
    assert_eq!(sta.rx(&m3), Err(Error::UnsupportedKeyLength));

    // A GTK KDE too short for its own header.
    let mut key_data = auth.rsn_ie.clone();
    key_data.extend_from_slice(&[0xdd, 5, 0x00, 0x0f, 0xac, 0x01, 1]);
    let m3 = auth.protected(M3_INFO, &key_data);
    assert_eq!(sta.rx(&m3), Err(Error::MalformedKeyData));

    // An element that claims more octets than there are.
    let mut key_data = auth.message_3_key_data();
    key_data.extend_from_slice(&[0x7f, 200, 1, 2, 3, 4, 5, 6]);
    let m3 = auth.protected(M3_INFO, &key_data);
    assert_eq!(sta.rx(&m3), Err(Error::MalformedKeyData));

    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);
}

#[test]
fn message_3_for_another_pairwise_cipher_is_rejected() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let wrapped = keywrap::wrap(&auth.kek, &pad(&auth.message_3_key_data())).unwrap();
    let m3 = auth.authenticated(M3_INFO, 32, &wrapped);
    assert_eq!(sta.rx(&m3), Err(Error::UnsupportedKeyLength));
    // Without the install flag.
    let m3 = auth.authenticated(M3_INFO & !KEY_INFO_INSTALL, 16, &wrapped);
    assert_eq!(sta.rx(&m3), Err(Error::UnexpectedMessage));
}

#[test]
fn key_data_must_be_encrypted_and_must_unwrap() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);

    let plain = pad(&auth.message_3_key_data());
    let m3 = auth.authenticated(M3_INFO & !KEY_INFO_ENCRYPTED, 16, &plain);
    assert_eq!(sta.rx(&m3), Err(Error::KeyDataNotEncrypted));

    // Authentic frames whose key data is not a valid key wrap.
    for key_data in [vec![], vec![0x5a; 8], vec![0x5a; 16], vec![0x5a; 20], vec![0x5a; 24], vec![0x5a; 56]] {
        let m3 = auth.authenticated(M3_INFO, 16, &key_data);
        assert_eq!(sta.rx(&m3), Err(Error::KeyUnwrapFailed), "{} octets", key_data.len());
    }

    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);

    // The same for the group key handshake.
    auth.gtk = [0x29; 16];
    let plain = pad(&auth.gtk_kde());
    let g1 = auth.authenticated(G1_INFO & !KEY_INFO_ENCRYPTED, 16, &plain);
    assert_eq!(sta.rx(&g1), Err(Error::KeyDataNotEncrypted));
    let g1 = auth.authenticated(G1_INFO, 16, &[0x5a; 32]);
    assert_eq!(sta.rx(&g1), Err(Error::KeyUnwrapFailed));
    let g1 = auth.protected(G1_INFO, &[0xdd, 4, 0x00, 0x0f, 0xac, 0x04]);
    assert_eq!(sta.rx(&g1), Err(Error::MissingGtk));
    let g1 = auth.group_message_1();
    assert_eq!(sta.rx(&g1).unwrap().len(), 2);
}

#[test]
fn messages_out_of_place_are_rejected() {
    let (mut auth, mut sta) = setup();

    // Before any message 1 there is no key to check anything with.
    let m3 = auth.message_3();
    assert_eq!(sta.rx(&m3), Err(Error::UnexpectedMessage));
    let g1 = auth.group_message_1();
    assert_eq!(sta.rx(&g1), Err(Error::UnexpectedMessage));

    // A group key message before the 4-way handshake completed.
    start(&mut auth, &mut sta);
    let g1 = auth.group_message_1();
    assert_eq!(sta.rx(&g1), Err(Error::UnexpectedMessage));

    // Frames only a supplicant sends: our own message 2 and message 4.
    let m1 = auth.message_1();
    let actions = sta.rx(&m1).unwrap();
    assert_eq!(sta.rx(sent(&actions)), Err(Error::UnexpectedMessage));
    let m3 = auth.message_3();
    let actions = sta.rx(&m3).unwrap();
    assert_eq!(sta.rx(sent(&actions)), Err(Error::UnexpectedMessage));

    // Flag combinations no handshake message has.
    for info in [
        M1_INFO | KEY_INFO_REQUEST,
        M1_INFO | KEY_INFO_ERROR,
        M1_INFO | KEY_INFO_SMK,
        M1_INFO | KEY_INFO_ENCRYPTED,
        M1_INFO | 0x0010,
        M1_INFO & !KEY_INFO_ACK,
        M1_INFO & !KEY_INFO_PAIRWISE,
    ] {
        let frame = auth.authenticated(info, 16, &[]);
        assert_eq!(sta.rx(&frame), Err(Error::UnexpectedMessage), "{info:#06x}");
    }
}

#[test]
fn other_descriptors_and_packet_types_are_rejected() {
    let (mut auth, mut sta) = setup();
    let m1 = auth.message_1();

    // Key descriptor versions 1 (RC4/HMAC-MD5) and 3 (AES-CMAC).
    for version in [0u8, 1, 3, 4, 7] {
        let mut frame = m1.clone();
        frame[6] = (frame[6] & !0x07) | version;
        assert_eq!(sta.rx(&frame), Err(Error::UnsupportedDescriptor), "version {version}");
    }
    // WPA1 descriptor type.
    let mut frame = m1.clone();
    frame[4] = 254;
    assert_eq!(sta.rx(&frame), Err(Error::UnsupportedDescriptor));
    // EAP packet, EAPOL-Start, EAPOL-Logoff.
    for packet_type in [0u8, 1, 2, 4, 255] {
        let mut frame = m1.clone();
        frame[1] = packet_type;
        assert_eq!(sta.rx(&frame), Err(Error::NotEapolKey), "type {packet_type}");
    }
    assert_eq!(sta.rx(&[0x02, 0x00, 0x00, 0x00]), Err(Error::NotEapolKey));
    // Any protocol version is accepted.
    let mut frame = m1.clone();
    frame[0] = 3;
    assert_eq!(sta.rx(&frame).unwrap().len(), 1);
}

#[test]
fn own_rsn_element_must_be_one_well_formed_element() {
    for bad in [
        vec![],
        vec![0x30],
        vec![0x30, 0x02, 0x01],
        vec![0x30, 0x01, 0x01, 0x00],
        vec![0xdd, 0x02, 0x01, 0x00],
    ] {
        assert_eq!(
            Supplicant::new(pmk(), STA, AP, bad.clone(), None).err(),
            Some(Error::MalformedRsnElement),
            "{bad:02x?}"
        );
    }
    assert!(Supplicant::new(pmk(), STA, AP, vec![0x30, 0x02, 0x01, 0x00], None).is_ok());
}

// ---------------------------------------------------------------------------
// Nothing received may panic
// ---------------------------------------------------------------------------

/// Every prefix of `frame`, as is and with the EAPOL length rewritten to
/// match, must be refused as truncated without changing any state.
fn assert_every_truncation_is_refused(sta: &mut Station, frame: &[u8]) {
    for len in 0..frame.len() {
        assert_eq!(sta.rx(&frame[..len]), Err(Error::Truncated), "prefix of {len}");
        if len >= EAPOL_HEADER_LEN {
            let mut consistent = frame[..len].to_vec();
            consistent[2..4].copy_from_slice(&((len - EAPOL_HEADER_LEN) as u16).to_be_bytes());
            assert_eq!(sta.rx(&consistent), Err(Error::Truncated), "body of {len}");
        }
    }
}

#[test]
fn truncated_frames_of_every_length_are_refused() {
    let (mut auth, mut sta) = setup();

    let m1 = auth.message_1();
    assert_every_truncation_is_refused(&mut sta, &m1);
    assert_eq!(sta.draws, 0);
    let actions = sta.rx(&m1).unwrap();
    auth.receive_message_2(sent(&actions));

    let m3 = auth.message_3();
    assert_every_truncation_is_refused(&mut sta, &m3);
    let actions = sta.rx(&m3).unwrap();
    assert_eq!(actions.len(), 4);

    auth.gtk = [0x71; 16];
    let g1 = auth.group_message_1();
    assert_every_truncation_is_refused(&mut sta, &g1);
    assert_eq!(sta.rx(&g1).unwrap().len(), 2);

    // A frame the station itself sends, cut anywhere.
    let m4 = sent(&actions).to_vec();
    for len in 0..m4.len() {
        assert_eq!(sta.rx(&m4[..len]), Err(Error::Truncated));
    }
}

#[test]
fn every_bit_flip_of_an_authenticated_message_is_refused() {
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let m3 = auth.message_3();
    for bit in 0..m3.len() * 8 {
        let mut damaged = m3.clone();
        damaged[bit / 8] ^= 1 << (bit % 8);
        assert!(sta.rx(&damaged).is_err(), "message 3, bit {bit}");
    }
    assert_eq!(sta.rx(&m3).unwrap().len(), 4);

    auth.gtk = [0x72; 16];
    let g1 = auth.group_message_1();
    for bit in 0..g1.len() * 8 {
        let mut damaged = g1.clone();
        damaged[bit / 8] ^= 1 << (bit % 8);
        assert!(sta.rx(&damaged).is_err(), "group message 1, bit {bit}");
    }
    assert_eq!(sta.rx(&g1).unwrap().len(), 2);
}

#[test]
fn any_byte_value_anywhere_in_message_1_never_panics() {
    let (mut auth, mut sta) = setup();
    let m1 = auth.message_1();
    for position in 0..m1.len() {
        for value in [0x00, 0x01, 0x02, 0x03, 0x7f, 0x80, 0xfe, 0xff] {
            let mut damaged = m1.clone();
            damaged[position] = value;
            let _ = sta.rx(&damaged);
        }
    }
}

#[test]
fn arbitrary_key_data_in_authentic_frames_never_panics() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut auth, mut sta) = setup();
    start(&mut auth, &mut sta);
    let valid = auth.message_3_key_data();
    let mut completed = 0;
    for round in 0..600 {
        let key_data = if round % 2 == 0 {
            let len = rng.below(90);
            rng.bytes(len)
        } else {
            // Valid key data with a few octets changed, sometimes cut short.
            let mut data = valid.clone();
            for _ in 0..1 + rng.below(3) {
                let position = rng.below(data.len());
                data[position] = rng.next() as u8;
            }
            if rng.below(3) == 0 {
                data.truncate(rng.below(data.len()));
            }
            data
        };
        let info = if round % 3 == 0 { G1_INFO } else { M3_INFO };
        let frame = auth.protected(info, &key_data);
        if sta.rx(&frame).is_ok() {
            completed += 1;
        }
    }
    // Some of the mutations leave the key data acceptable; most do not.
    assert!(completed > 0 && completed < 600, "{completed}");
}

#[test]
fn arbitrary_frames_never_panic() {
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    let (mut auth, mut sta) = setup();
    connect(&mut auth, &mut sta);
    for round in 0..4000 {
        let len = rng.below(220);
        let mut frame = rng.bytes(len);
        // Most of the time, make the headers plausible so the parser gets
        // past its first checks.
        if round % 4 != 0 {
            for (position, value) in [(1, 3u8), (2, 0), (4, 2)] {
                if let Some(octet) = frame.get_mut(position) {
                    *octet = value;
                }
            }
            if let Some(octet) = frame.get_mut(3) {
                *octet = if round % 3 == 0 { *octet } else { len.saturating_sub(4) as u8 };
            }
            if let Some(octet) = frame.get_mut(6) {
                *octet = (*octet & !0x07) | 0x02;
            }
        }
        let _ = sta.rx(&frame);
    }
}

#[test]
fn key_data_parser_handles_padding_and_every_prefix() {
    let auth = Authenticator::new(AP, STA);
    let valid = auth.message_3_key_data();

    let parsed = KeyData::parse(&valid).unwrap();
    assert_eq!(parsed.rsn_ie, Some(auth.rsn_ie.as_slice()));
    assert_eq!(parsed.gtk().unwrap(), (1, auth.gtk));

    // Padding in its three shapes.
    for padding in [&[][..], &[0xdd], &[0xdd, 0x00], &[0xdd, 0, 0, 0, 0, 0, 0]] {
        let padded = [valid.as_slice(), padding].concat();
        let parsed = KeyData::parse(&padded).unwrap();
        assert_eq!(parsed.gtk().unwrap(), (1, auth.gtk));
    }
    assert!(KeyData::parse(&[]).unwrap().gtk.is_none());
    assert!(KeyData::parse(&[0xdd]).unwrap().gtk.is_none());

    // The key index is the low two bits of the flags octet.
    let mut kde = auth.gtk_kde();
    kde[6] = 0xfe;
    assert_eq!(KeyData::parse(&kde).unwrap().gtk().unwrap().0, 2);

    // Only the first RSN element and the first GTK count.
    let mut twice = valid.clone();
    twice.extend_from_slice(&[0x30, 2, 9, 9]);
    twice.extend_from_slice(&[0xdd, 22, 0x00, 0x0f, 0xac, 0x01, 3, 0]);
    twice.extend_from_slice(&[0xee; 16]);
    let parsed = KeyData::parse(&twice).unwrap();
    assert_eq!(parsed.rsn_ie, Some(auth.rsn_ie.as_slice()));
    assert_eq!(parsed.gtk().unwrap(), (1, auth.gtk));

    for len in 0..valid.len() {
        // Cut anywhere: an error or fewer findings, never a panic.
        if let Ok(parsed) = KeyData::parse(&valid[..len]) {
            assert!(parsed.gtk.is_none(), "prefix of {len}");
        }
    }
}

#[test]
fn debug_output_hides_keys() {
    let tk = Action::InstallPairwiseKey { tk: [0xab; 16] };
    assert_eq!(format!("{tk:?}"), "InstallPairwiseKey { tk: <hidden> }");
    let gtk = Action::InstallGroupKey {
        key_index: 2,
        gtk: [0xab; 16],
        rsc: [1, 0, 0, 0, 0, 0],
    };
    let text = format!("{gtk:?}");
    assert!(text.contains("key_index: 2") && !text.contains("ab"), "{text}");
    assert_eq!(format!("{:?}", Action::Send(vec![0; 99])), "Send(99 bytes)");

    let (mut auth, mut sta) = setup();
    connect(&mut auth, &mut sta);
    let text = format!("{:?}", sta.supplicant);
    assert!(text.contains("established: true"), "{text}");
    assert!(!text.contains("pmk") && !text.contains("tk"), "{text}");
}
