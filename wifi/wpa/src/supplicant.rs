//! The 4-way handshake and the group key handshake, supplicant side
//! (IEEE 802.11-2020 12.7.6 and 12.7.7), for EAPOL-Key descriptor version 2.

use std::fmt;

use crate::kdf::prf;
use crate::keywrap;
use crate::sha1::HmacSha1;
use crate::util::{ct_eq, Reader};
use crate::Error;

/// IEEE 802.1X protocol version put in the frames we send. Version 1 is what
/// other supplicants send by default, because some access points drop
/// version 2 frames.
const EAPOL_VERSION: u8 = 1;
const EAPOL_HEADER_LEN: usize = 4;
const EAPOL_TYPE_KEY: u8 = 3;
const DESCRIPTOR_TYPE_RSN: u8 = 2;
/// Octets of the key descriptor before the key data.
const DESCRIPTOR_FIXED_LEN: usize = 95;
/// Offset of the Key MIC field from the start of the EAPOL frame.
const MIC_OFFSET: usize = 81;
const MIC_LEN: usize = 16;

const KEY_INFO_VERSION_MASK: u16 = 0x0007;
/// Descriptor version 2: HMAC-SHA1-128 MIC, AES key wrap.
const KEY_INFO_VERSION_2: u16 = 0x0002;
const KEY_INFO_PAIRWISE: u16 = 0x0008;
const KEY_INFO_KEY_INDEX_MASK: u16 = 0x0030;
const KEY_INFO_INSTALL: u16 = 0x0040;
const KEY_INFO_ACK: u16 = 0x0080;
const KEY_INFO_MIC: u16 = 0x0100;
const KEY_INFO_SECURE: u16 = 0x0200;
const KEY_INFO_ERROR: u16 = 0x0400;
const KEY_INFO_REQUEST: u16 = 0x0800;
const KEY_INFO_ENCRYPTED: u16 = 0x1000;
const KEY_INFO_SMK: u16 = 0x2000;

const ELEMENT_RSN: u8 = 48;
const ELEMENT_VENDOR: u8 = 0xdd;
/// Length of a CCMP-128 temporal key, pairwise or group.
const CCMP_KEY_LEN: u16 = 16;

/// What the driver must do after [`Supplicant::handle_eapol`] accepted a
/// frame. Execute the actions in the order they are returned.
///
/// The `Debug` output never contains key material.
#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    /// Transmit this EAPOL frame (it starts at the 802.1X header) to the
    /// access point as a data frame with ethertype 0x888E.
    ///
    /// Encryption rule: send it encrypted with the pairwise key if one is
    /// installed at the moment this action is executed, and in the clear
    /// otherwise. `Send` always precedes the `InstallPairwiseKey` of the same
    /// call, so messages 2 and 4 of the first handshake go out unencrypted,
    /// while messages 2 and 4 of a later rekey, and every group key handshake
    /// reply, go out encrypted with the key that is current at that time
    /// (for message 4 of a rekey, still the old one).
    ///
    /// The frame must be on its way with that choice made before the next
    /// action is executed: if the transmit path is asynchronous, a message 4
    /// that ends up encrypted with the key installed right after it is
    /// discarded by the access point.
    Send(Vec<u8>),
    /// Install `tk` as the CCMP-128 pairwise key (key index 0) for both
    /// directions, with transmit and receive packet numbers starting at 0.
    InstallPairwiseKey {
        /// The 128-bit temporal key.
        tk: [u8; 16],
    },
    /// Install `gtk` as the CCMP-128 group key for receiving broadcast and
    /// multicast frames.
    InstallGroupKey {
        /// Key index (1 to 3 on a conforming access point) that frames
        /// protected with this key carry in their CCMP header.
        key_index: u8,
        /// The 128-bit group temporal key.
        gtk: [u8; 16],
        /// The receive sequence counter to start from: the last packet number
        /// the access point used with this key, least significant octet
        /// first (PN0 to PN5, the first six octets of the Key RSC field as
        /// transmitted). Frames with a packet number not greater than this
        /// must be dropped.
        rsc: [u8; 6],
    },
    /// A 4-way handshake finished and its keys were handed over: once the
    /// preceding actions are done, normal data traffic may flow. This is
    /// emitted again after every successful pairwise rekey, never for a
    /// retransmission and never for a group key handshake.
    Complete,
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Send(frame) => write!(f, "Send({} bytes)", frame.len()),
            Action::InstallPairwiseKey { .. } => f.write_str("InstallPairwiseKey { tk: <hidden> }"),
            Action::InstallGroupKey { key_index, rsc, .. } => write!(
                f,
                "InstallGroupKey {{ key_index: {key_index}, gtk: <hidden>, rsc: {rsc:02x?} }}"
            ),
            Action::Complete => f.write_str("Complete"),
        }
    }
}

/// A pairwise transient key and the ANonce it was derived from.
#[derive(Clone)]
struct Ptk {
    anonce: [u8; 32],
    /// Key confirmation key: authenticates EAPOL-Key frames (the MIC).
    kck: [u8; 16],
    /// Key encryption key: unwraps the key data.
    kek: [u8; 16],
    /// Temporal key: the CCMP key for unicast traffic.
    tk: [u8; 16],
}

/// Overwrites key material that is no longer needed, as far as safe code
/// can: the optimizer is told the zeros are looked at.
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

impl Drop for Ptk {
    fn drop(&mut self) {
        wipe(&mut self.kck);
        wipe(&mut self.kek);
        wipe(&mut self.tk);
    }
}

impl Ptk {
    /// PTK = PRF-384(PMK, "Pairwise key expansion",
    /// Min(AA, SPA) || Max(AA, SPA) || Min(ANonce, SNonce) || Max(ANonce, SNonce)),
    /// where the comparisons treat the values as big-endian numbers, which
    /// for equally long arrays is the lexicographic order.
    fn derive(
        pmk: &[u8; 32],
        ap_addr: &[u8; 6],
        own_addr: &[u8; 6],
        anonce: &[u8; 32],
        snonce: &[u8; 32],
    ) -> Ptk {
        let (addr_low, addr_high) = if ap_addr <= own_addr {
            (ap_addr, own_addr)
        } else {
            (own_addr, ap_addr)
        };
        let (nonce_low, nonce_high) = if anonce <= snonce {
            (anonce, snonce)
        } else {
            (snonce, anonce)
        };
        let mut data = Vec::with_capacity(76);
        data.extend_from_slice(addr_low);
        data.extend_from_slice(addr_high);
        data.extend_from_slice(nonce_low);
        data.extend_from_slice(nonce_high);

        let mut bytes = [0u8; 48];
        prf(pmk, b"Pairwise key expansion", &data, &mut bytes);
        let mut ptk = Ptk {
            anonce: *anonce,
            kck: [0; 16],
            kek: [0; 16],
            tk: [0; 16],
        };
        ptk.kck.copy_from_slice(&bytes[..16]);
        ptk.kek.copy_from_slice(&bytes[16..32]);
        ptk.tk.copy_from_slice(&bytes[32..]);
        ptk
    }
}

/// A received EAPOL-Key frame, split into its fields. All slices borrow from
/// the received bytes.
struct KeyFrame<'a> {
    key_info: u16,
    key_length: u16,
    replay_counter: u64,
    nonce: [u8; 32],
    rsc: [u8; 8],
    mic: [u8; MIC_LEN],
    key_data: &'a [u8],
    /// The octets the MIC covers, before and after the MIC field itself.
    before_mic: &'a [u8],
    after_mic: &'a [u8],
}

impl<'a> KeyFrame<'a> {
    fn parse(eapol: &'a [u8]) -> Result<Self, Error> {
        let mut outer = Reader::new(eapol, Error::Truncated);
        let _protocol_version = outer.u8()?;
        let packet_type = outer.u8()?;
        let body_len = usize::from(outer.u16_be()?);
        if packet_type != EAPOL_TYPE_KEY {
            return Err(Error::NotEapolKey);
        }
        // Anything after the body is link-layer padding: ignored, and not
        // covered by the MIC.
        let body = outer.take(body_len)?;

        let mut r = Reader::new(body, Error::Truncated);
        if r.u8()? != DESCRIPTOR_TYPE_RSN {
            return Err(Error::UnsupportedDescriptor);
        }
        let key_info = r.u16_be()?;
        let key_length = r.u16_be()?;
        let replay_counter = u64::from_be_bytes(r.array()?);
        let nonce = r.array()?;
        let _key_iv = r.take(16)?;
        let rsc = r.array()?;
        let _reserved = r.take(8)?;
        let mic = r.array()?;
        let key_data_len = usize::from(r.u16_be()?);
        let key_data = r.take(key_data_len)?;

        let frame = eapol
            .get(..EAPOL_HEADER_LEN + body_len)
            .ok_or(Error::Truncated)?;
        let before_mic = frame.get(..MIC_OFFSET).ok_or(Error::Truncated)?;
        let after_mic = frame.get(MIC_OFFSET + MIC_LEN..).ok_or(Error::Truncated)?;
        Ok(KeyFrame {
            key_info,
            key_length,
            replay_counter,
            nonce,
            rsc,
            mic,
            key_data,
            before_mic,
            after_mic,
        })
    }

    fn mic_is_valid(&self, kck: &[u8; 16]) -> bool {
        ct_eq(&compute_mic(kck, self.before_mic, self.after_mic), &self.mic)
    }

    /// The key data in the clear. Never called before the MIC was verified.
    fn unwrap_key_data(&self, kek: &[u8; 16]) -> Result<Vec<u8>, Error> {
        if self.key_info & KEY_INFO_ENCRYPTED == 0 {
            return Err(Error::KeyDataNotEncrypted);
        }
        keywrap::unwrap(kek, self.key_data).ok_or(Error::KeyUnwrapFailed)
    }
}

/// HMAC-SHA1-128 over the whole EAPOL frame with the MIC field set to zero.
fn compute_mic(kck: &[u8; 16], before_mic: &[u8], after_mic: &[u8]) -> [u8; MIC_LEN] {
    let mut mac = HmacSha1::new(kck);
    mac.update(before_mic);
    mac.update(&[0; MIC_LEN]);
    mac.update(after_mic);
    let mut mic = [0u8; MIC_LEN];
    mic.copy_from_slice(&mac.finalize()[..MIC_LEN]);
    mic
}

/// Builds an EAPOL-Key frame, with a MIC when `kck` is given.
/// `key_data` must be short enough for the 16-bit length fields; the callers
/// pass nothing or an RSN element (at most 257 octets).
fn encode_key_frame(
    key_info: u16,
    key_length: u16,
    replay_counter: u64,
    nonce: &[u8; 32],
    rsc: &[u8; 8],
    key_data: &[u8],
    kck: Option<&[u8; 16]>,
) -> Vec<u8> {
    let body_len = DESCRIPTOR_FIXED_LEN + key_data.len();
    let mut head = Vec::with_capacity(EAPOL_HEADER_LEN + body_len);
    head.push(EAPOL_VERSION);
    head.push(EAPOL_TYPE_KEY);
    head.extend_from_slice(&(body_len as u16).to_be_bytes());
    head.push(DESCRIPTOR_TYPE_RSN);
    head.extend_from_slice(&key_info.to_be_bytes());
    head.extend_from_slice(&key_length.to_be_bytes());
    head.extend_from_slice(&replay_counter.to_be_bytes());
    head.extend_from_slice(nonce);
    head.extend_from_slice(&[0; 16]); // Key IV, unused with descriptor version 2
    head.extend_from_slice(rsc);
    head.extend_from_slice(&[0; 8]); // reserved
    debug_assert_eq!(head.len(), MIC_OFFSET);

    let mut tail = Vec::with_capacity(2 + key_data.len());
    tail.extend_from_slice(&(key_data.len() as u16).to_be_bytes());
    tail.extend_from_slice(key_data);

    let mic = match kck {
        Some(kck) => compute_mic(kck, &head, &tail),
        None => [0; MIC_LEN],
    };
    let mut frame = head;
    frame.extend_from_slice(&mic);
    frame.extend_from_slice(&tail);
    frame
}

/// What this crate looks for in decrypted key data.
struct KeyData<'a> {
    /// The first RSN element, with its 2-byte header.
    rsn_ie: Option<&'a [u8]>,
    /// Key index and key of the first GTK KDE (00-0F-AC, data type 1).
    gtk: Option<(u8, &'a [u8])>,
}

impl<'a> KeyData<'a> {
    /// Walks the elements and KDEs of decrypted key data. Elements and KDEs
    /// this crate has no use for (PMKID, IGTK, vendor data...) are skipped.
    fn parse(data: &'a [u8]) -> Result<Self, Error> {
        let mut found = KeyData {
            rsn_ie: None,
            gtk: None,
        };
        let mut r = Reader::new(data, Error::MalformedKeyData);
        // The data ends with nothing, with a lone 0xdd, or with 0xdd, a zero
        // length and zero padding (12.7.2: padding of key data).
        while let [id, length, ..] = r.remaining() {
            let (id, length) = (*id, *length);
            if id == ELEMENT_VENDOR && length == 0 {
                break;
            }
            let element = r.take(2 + usize::from(length))?;
            let body = element.get(2..).ok_or(Error::MalformedKeyData)?;
            match (id, body) {
                (ELEMENT_RSN, _) => {
                    found.rsn_ie.get_or_insert(element);
                }
                (ELEMENT_VENDOR, [0x00, 0x0f, 0xac, 0x01, gtk_kde @ ..]) => match gtk_kde {
                    [flags, _reserved, key @ ..] => {
                        found.gtk.get_or_insert((flags & 0x03, key));
                    }
                    _ => return Err(Error::MalformedKeyData),
                },
                _ => {}
            }
        }
        Ok(found)
    }

    fn gtk(&self) -> Result<(u8, [u8; 16]), Error> {
        let (key_index, key) = self.gtk.ok_or(Error::MissingGtk)?;
        let key = <[u8; 16]>::try_from(key).map_err(|_| Error::UnsupportedKeyLength)?;
        Ok((key_index, key))
    }
}

/// The supplicant side of the WPA2-PSK key handshakes for one association.
///
/// Create one per association (and a new one for every reassociation or
/// reconnection, also to the same access point), then feed it every EAPOL
/// frame (ethertype 0x888E) received from the access point for as long as the
/// association lasts: the access point may rekey at any time.
///
/// It keeps no timers. Giving up when [`Action::Complete`] does not arrive
/// within a few seconds of associating is the caller's job.
pub struct Supplicant {
    pmk: [u8; 32],
    own_addr: [u8; 6],
    ap_addr: [u8; 6],
    own_rsn_ie: Vec<u8>,
    ap_rsn_ie: Option<Vec<u8>>,
    /// Our nonce for the 4-way handshake in progress. It is reused when
    /// message 1 is retransmitted and discarded when the handshake completes.
    snonce: Option<[u8; 32]>,
    /// Derived from the latest message 1; becomes `established` only when a
    /// message 3 proves the access point derived the same key.
    pending: Option<Ptk>,
    /// The PTK whose TK has been handed to the driver.
    established: Option<Ptk>,
    /// Replay counter of the last frame whose MIC verified.
    last_replay_counter: Option<u64>,
    /// The group key last handed to the driver, so that it is never
    /// installed (and its receive counter rewound) a second time.
    installed_group_key: Option<(u8, [u8; 16])>,
}

impl Drop for Supplicant {
    /// The master key and the group key do not outlive the association in
    /// memory (the transient keys wipe themselves).
    fn drop(&mut self) {
        wipe(&mut self.pmk);
        if let Some((_, gtk)) = &mut self.installed_group_key {
            wipe(gtk);
        }
    }
}

impl fmt::Debug for Supplicant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Supplicant")
            .field("own_addr", &self.own_addr)
            .field("ap_addr", &self.ap_addr)
            .field("established", &self.established.is_some())
            .finish_non_exhaustive()
    }
}

impl Supplicant {
    /// Prepares the handshake for a new association.
    ///
    /// - `pmk`: the pairwise master key, from
    ///   [`pmk_from_passphrase`](crate::pmk_from_passphrase).
    /// - `own_addr`: this station's MAC address as used in the association.
    /// - `ap_addr`: the access point's MAC address (the BSSID).
    /// - `own_rsn_ie`: the RSN element exactly as sent in our (re)association
    ///   request, 2-byte header included; see
    ///   [`build_rsn_ie`](crate::build_rsn_ie). It is repeated in message 2
    ///   and the access point rejects the handshake if the two differ.
    /// - `ap_rsn_ie`: the RSN element from the access point's beacon or probe
    ///   response, 2-byte header included and nothing else. When given,
    ///   message 3 must carry the same element byte for byte, which is what
    ///   detects an attacker who altered the beacon to downgrade the security
    ///   negotiation. `None` skips that check.
    ///
    /// Fails with [`Error::MalformedRsnElement`] if `own_rsn_ie` is not one
    /// RSN element of consistent length.
    pub fn new(
        pmk: [u8; 32],
        own_addr: [u8; 6],
        ap_addr: [u8; 6],
        own_rsn_ie: Vec<u8>,
        ap_rsn_ie: Option<Vec<u8>>,
    ) -> Result<Supplicant, Error> {
        match own_rsn_ie.as_slice() {
            [ELEMENT_RSN, length, body @ ..] if usize::from(*length) == body.len() => {}
            _ => return Err(Error::MalformedRsnElement),
        }
        Ok(Supplicant {
            pmk,
            own_addr,
            ap_addr,
            own_rsn_ie,
            ap_rsn_ie,
            snonce: None,
            pending: None,
            established: None,
            last_replay_counter: None,
            installed_group_key: None,
        })
    }

    /// Processes one EAPOL frame received from the access point.
    ///
    /// `eapol` starts at the 802.1X header (protocol version, packet type,
    /// body length) followed by the key descriptor; octets after the length
    /// announced in that header are ignored.
    ///
    /// `snonce_source` must fill the buffer it is given (32 bytes) from a
    /// cryptographically secure random source. It is called at most once per
    /// call, and only when a 4-way handshake starts.
    ///
    /// On success, returns the actions to execute, in order:
    /// - message 1 of the 4-way handshake, also retransmitted or with a new
    ///   ANonce: `[Send(message 2)]`;
    /// - message 3: `[Send(message 4), InstallPairwiseKey, InstallGroupKey,
    ///   Complete]`. `InstallGroupKey` is left out if that exact group key is
    ///   already installed (a pairwise rekey). A retransmitted message 3 only
    ///   yields `[Send(message 4)]`: keys are never installed twice;
    /// - message 1 of the group key handshake: `[Send(message 2),
    ///   InstallGroupKey]`, the latter left out if that key is already
    ///   installed.
    ///
    /// On error, drop the frame: no key was derived, installed or replaced
    /// because of it, and the handshake can still succeed with a later frame.
    /// (The only thing a rejected frame can leave behind is its replay
    /// counter, when its MIC was right and something else was wrong.) No
    /// error by itself requires leaving the network, but after
    /// [`Error::RsnIeMismatch`] the handshake cannot succeed and the standard
    /// says to deauthenticate.
    /// This function never panics, whatever the input.
    pub fn handle_eapol(
        &mut self,
        eapol: &[u8],
        snonce_source: &mut dyn FnMut(&mut [u8]),
    ) -> Result<Vec<Action>, Error> {
        let frame = KeyFrame::parse(eapol)?;
        let info = frame.key_info;
        if info & KEY_INFO_VERSION_MASK != KEY_INFO_VERSION_2 {
            return Err(Error::UnsupportedDescriptor);
        }
        // Every frame an authenticator sends asks for an acknowledgement and
        // none is a request, an error report or an SMK message. This also
        // rejects our own frames reflected back at us.
        if info & KEY_INFO_ACK == 0
            || info & (KEY_INFO_REQUEST | KEY_INFO_ERROR | KEY_INFO_SMK) != 0
        {
            return Err(Error::UnexpectedMessage);
        }
        if let Some(last) = self.last_replay_counter {
            if frame.replay_counter <= last {
                return Err(Error::Replay);
            }
        }

        if info & KEY_INFO_PAIRWISE != 0 {
            if info & KEY_INFO_KEY_INDEX_MASK != 0 {
                Err(Error::UnexpectedMessage)
            } else if info & KEY_INFO_MIC != 0 {
                self.handle_message_3(&frame)
            } else if info & KEY_INFO_ENCRYPTED != 0 {
                // Encrypted key data that nothing authenticates.
                Err(Error::UnexpectedMessage)
            } else {
                Ok(self.handle_message_1(&frame, snonce_source))
            }
        } else if info & KEY_INFO_MIC != 0 {
            self.handle_group_message_1(&frame)
        } else {
            Err(Error::UnexpectedMessage)
        }
    }

    /// Message 1 carries the ANonce and no MIC: nothing in it can be
    /// verified, so it only produces a candidate PTK and never touches the
    /// established one or the replay counter.
    fn handle_message_1(
        &mut self,
        frame: &KeyFrame<'_>,
        snonce_source: &mut dyn FnMut(&mut [u8]),
    ) -> Vec<Action> {
        let snonce = *self.snonce.get_or_insert_with(|| {
            let mut nonce = [0u8; 32];
            snonce_source(&mut nonce);
            nonce
        });
        let ptk = Ptk::derive(
            &self.pmk,
            &self.ap_addr,
            &self.own_addr,
            &frame.nonce,
            &snonce,
        );
        let reply = encode_key_frame(
            KEY_INFO_VERSION_2 | KEY_INFO_PAIRWISE | KEY_INFO_MIC,
            0,
            frame.replay_counter,
            &snonce,
            &[0; 8],
            &self.own_rsn_ie,
            Some(&ptk.kck),
        );
        self.pending = Some(ptk);
        vec![Action::Send(reply)]
    }

    fn handle_message_3(&mut self, frame: &KeyFrame<'_>) -> Result<Vec<Action>, Error> {
        // A MIC that verifies with the candidate PTK completes a handshake;
        // one that verifies with the established PTK is a retransmission
        // (our message 4 was lost).
        let (ptk, fresh) = match (&self.pending, &self.established) {
            (Some(pending), _) if frame.mic_is_valid(&pending.kck) => (pending.clone(), true),
            (_, Some(established)) if frame.mic_is_valid(&established.kck) => {
                (established.clone(), false)
            }
            (None, None) => return Err(Error::UnexpectedMessage),
            _ => return Err(Error::BadMic),
        };
        // The frame is authentic: whatever else is wrong with it, it must
        // not be accepted a second time.
        self.last_replay_counter = Some(frame.replay_counter);

        if frame.nonce != ptk.anonce {
            return Err(Error::NonceMismatch);
        }
        // With CCMP as pairwise cipher the access point always asks for the
        // pairwise key to be installed; accepting otherwise would mean
        // reporting completion with traffic left unprotected.
        if frame.key_info & KEY_INFO_INSTALL == 0 {
            return Err(Error::UnexpectedMessage);
        }
        if frame.key_length != CCMP_KEY_LEN {
            return Err(Error::UnsupportedKeyLength);
        }
        let key_data = frame.unwrap_key_data(&ptk.kek)?;
        let key_data = KeyData::parse(&key_data)?;
        if let Some(expected) = &self.ap_rsn_ie {
            if key_data.rsn_ie != Some(expected.as_slice()) {
                return Err(Error::RsnIeMismatch);
            }
        }
        let (key_index, gtk) = key_data.gtk()?;

        let reply = encode_key_frame(
            KEY_INFO_VERSION_2 | KEY_INFO_PAIRWISE | KEY_INFO_MIC | (frame.key_info & KEY_INFO_SECURE),
            0,
            frame.replay_counter,
            &[0; 32],
            &[0; 8],
            &[],
            Some(&ptk.kck),
        );
        let mut actions = vec![Action::Send(reply)];
        if fresh {
            actions.push(Action::InstallPairwiseKey { tk: ptk.tk });
            self.established = self.pending.take();
            // A new handshake gets a new SNonce, so the PTK just installed
            // can never be derived, and installed, a second time.
            self.snonce = None;
        }
        self.install_group_key(&mut actions, key_index, gtk, &frame.rsc);
        if fresh {
            actions.push(Action::Complete);
        }
        Ok(actions)
    }

    fn handle_group_message_1(&mut self, frame: &KeyFrame<'_>) -> Result<Vec<Action>, Error> {
        let ptk = self
            .established
            .clone()
            .ok_or(Error::UnexpectedMessage)?;
        if !frame.mic_is_valid(&ptk.kck) {
            return Err(Error::BadMic);
        }
        self.last_replay_counter = Some(frame.replay_counter);

        let key_data = frame.unwrap_key_data(&ptk.kek)?;
        let (key_index, gtk) = KeyData::parse(&key_data)?.gtk()?;

        let reply = encode_key_frame(
            KEY_INFO_VERSION_2 | KEY_INFO_MIC | KEY_INFO_SECURE,
            0,
            frame.replay_counter,
            &[0; 32],
            &[0; 8],
            &[],
            Some(&ptk.kck),
        );
        let mut actions = vec![Action::Send(reply)];
        self.install_group_key(&mut actions, key_index, gtk, &frame.rsc);
        Ok(actions)
    }

    /// Asks for the group key to be installed unless it already is:
    /// reinstalling a key in use would rewind its receive counter and let
    /// old broadcast frames be replayed.
    fn install_group_key(
        &mut self,
        actions: &mut Vec<Action>,
        key_index: u8,
        gtk: [u8; 16],
        key_rsc: &[u8; 8],
    ) {
        if self.installed_group_key == Some((key_index, gtk)) {
            return;
        }
        // CCMP packet numbers have six octets; the last two of the field are
        // always zero.
        let [r0, r1, r2, r3, r4, r5, _, _] = *key_rsc;
        actions.push(Action::InstallGroupKey {
            key_index,
            gtk,
            rsc: [r0, r1, r2, r3, r4, r5],
        });
        self.installed_group_key = Some((key_index, gtk));
    }
}

#[cfg(test)]
mod tests;
