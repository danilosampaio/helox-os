//! Client ("supplicant") side of WPA2-Personal key management.
//!
//! This crate implements what a Wi-Fi driver needs between a successful
//! association and the moment encrypted traffic can flow on a WPA2-PSK
//! network: the 4-way handshake and the group key handshake of IEEE 802.11,
//! for
//!
//! - AKM suite 00-0F-AC:2 (PSK),
//! - pairwise cipher CCMP-128 and group cipher CCMP-128,
//! - EAPOL-Key descriptor version 2 (HMAC-SHA1-128 MIC, AES key wrap).
//!
//! It does not touch the radio and it does not encrypt traffic: it consumes
//! received EAPOL frames and answers with [`Action`]s (a frame to transmit, a
//! key to install) that the driver carries out. WPA1, TKIP, WPA3 (SAE),
//! WPA2-Enterprise, fast transition and management frame protection are out
//! of scope; [`ap_group_cipher`] tells whether a network is in scope.
//!
//! It has no dependencies and no `unsafe` code. SHA-1, HMAC, PBKDF2, the
//! 802.11 PRF, AES-128 and the RFC 3394 key wrap are implemented here and
//! tested against published vectors.
//!
//! # Use
//!
//! 1. Scan. For the chosen network, pass the RSN element of its beacon or
//!    probe response to [`ap_group_cipher`]; go on only if it returns
//!    [`GroupCipher::Ccmp`].
//! 2. Compute the PMK once with [`pmk_from_passphrase`].
//! 3. Associate, with [`build_rsn_ie`] as the RSN element of the association
//!    request.
//! 4. Create a [`Supplicant`] and give every received EAPOL frame to
//!    [`Supplicant::handle_eapol`], executing the returned actions in order,
//!    for as long as the association lasts.
//!
//! ```
//! use wpa::{Action, Supplicant};
//!
//! # fn transmit(_frame: &[u8]) {}
//! # fn install_pairwise_key(_tk: &[u8; 16]) {}
//! # fn install_group_key(_key_index: u8, _gtk: &[u8; 16], _rsc: &[u8; 6]) {}
//! # fn open_data_port() {}
//! # fn secure_random(buffer: &mut [u8]) { buffer.fill(0) }
//! fn on_eapol_frame(supplicant: &mut Supplicant, frame: &[u8]) {
//!     match supplicant.handle_eapol(frame, &mut |nonce| secure_random(nonce)) {
//!         Ok(actions) => {
//!             for action in actions {
//!                 match action {
//!                     Action::Send(frame) => transmit(&frame),
//!                     Action::InstallPairwiseKey { tk } => install_pairwise_key(&tk),
//!                     Action::InstallGroupKey { key_index, gtk, rsc } => {
//!                         install_group_key(key_index, &gtk, &rsc)
//!                     }
//!                     Action::Complete => open_data_port(),
//!                 }
//!             }
//!         }
//!         Err(error) => eprintln!("EAPOL frame dropped: {error}"),
//!     }
//! }
//! ```
//!
//! # What the driver must get right
//!
//! - **Order.** Execute the actions in the order returned. Message 4 must
//!   leave before the pairwise key is installed; see [`Action::Send`] for the
//!   rule on which frames go out encrypted.
//! - **Receive filtering.** Only hand over frames with ethertype 0x888E whose
//!   transmitter is the access point of the current association. Once a
//!   pairwise key is installed, drop EAPOL frames that arrive unencrypted:
//!   message 1 is not authenticated, and accepting it in the clear lets
//!   anyone in range disturb an established connection.
//! - **Lifetime.** One [`Supplicant`] per association. Reusing one across a
//!   reassociation would make it refuse the new handshake (replay counters
//!   restart) or skip the installation of keys the hardware has forgotten.
//! - **Randomness.** The SNonce source must be a cryptographically secure
//!   generator.
//! - **Timeouts.** There are none in here.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod aes;
mod kdf;
mod keywrap;
mod rsn;
mod sha1;
mod supplicant;
mod util;

use std::fmt;

pub use kdf::pmk_from_passphrase;
pub use rsn::{ap_group_cipher, build_rsn_ie, GroupCipher};
pub use supplicant::{Action, Supplicant};

/// Why a frame or an element was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The frame ends before the fields its headers and length fields
    /// announce.
    Truncated,
    /// An EAPOL frame of a type other than EAPOL-Key (for example an EAP
    /// packet, which a PSK network has no use for).
    NotEapolKey,
    /// An EAPOL-Key frame whose descriptor type is not RSN (2), such as a
    /// WPA1 frame, or whose key descriptor version is not 2.
    UnsupportedDescriptor,
    /// A well-formed EAPOL-Key frame that is not a message an access point
    /// may send at this point: flags that match no handshake message, a
    /// message 3 or group key message before any message 1, a frame that
    /// only a supplicant sends.
    UnexpectedMessage,
    /// The replay counter is not greater than that of the last frame that
    /// was accepted as authentic.
    Replay,
    /// The message integrity code is wrong: the frame was corrupted or
    /// forged, or, on message 3 of the very first handshake, the passphrase
    /// is not the network's.
    BadMic,
    /// Message 3 carries an ANonce different from that of the message 1 its
    /// key was derived from.
    NonceMismatch,
    /// An authentic message 3 or group key message whose key data is not
    /// encrypted.
    KeyDataNotEncrypted,
    /// The encrypted key data has an impossible length or fails the AES key
    /// wrap integrity check.
    KeyUnwrapFailed,
    /// The decrypted key data is not a valid sequence of elements and KDEs.
    MalformedKeyData,
    /// The RSN element in message 3 is absent or differs from the one the
    /// access point advertised in its beacon or probe response: a possible
    /// downgrade attack. The standard says to deauthenticate.
    RsnIeMismatch,
    /// The key data carries no group key (GTK KDE).
    MissingGtk,
    /// The pairwise key length announced in message 3 or the length of the
    /// group key is not 16 octets: the access point is using a cipher other
    /// than CCMP-128 (typically TKIP as group cipher on a mixed WPA/WPA2
    /// network).
    UnsupportedKeyLength,
    /// The bytes are not one well-formed RSN element.
    MalformedRsnElement,
    /// The access point's RSN element does not offer WPA2-PSK with CCMP-128
    /// as pairwise cipher in a way this crate can use.
    UnsupportedNetwork,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::Truncated => "frame is truncated",
            Error::NotEapolKey => "not an EAPOL-Key frame",
            Error::UnsupportedDescriptor => "unsupported EAPOL-Key descriptor type or version",
            Error::UnexpectedMessage => "EAPOL-Key message not expected from an access point now",
            Error::Replay => "replay counter did not increase",
            Error::BadMic => "wrong message integrity code",
            Error::NonceMismatch => "ANonce of message 3 differs from message 1",
            Error::KeyDataNotEncrypted => "key data is not encrypted",
            Error::KeyUnwrapFailed => "key data could not be unwrapped",
            Error::MalformedKeyData => "malformed key data",
            Error::RsnIeMismatch => "RSN element of message 3 differs from the advertised one",
            Error::MissingGtk => "no group key in key data",
            Error::UnsupportedKeyLength => "key length is not that of CCMP-128",
            Error::MalformedRsnElement => "malformed RSN element",
            Error::UnsupportedNetwork => "network does not offer WPA2-PSK with CCMP",
        })
    }
}

impl std::error::Error for Error {}
