//! AES key wrap (RFC 3394) with a 128-bit key-encryption key and the default
//! initial value, as used for the key data of EAPOL-Key descriptor version 2.

use crate::aes::Aes128;
use crate::util::ct_eq;

const DEFAULT_IV: [u8; 8] = [0xA6; 8];

/// Unwraps `wrapped` (the 8-octet integrity block followed by n >= 2 blocks of
/// 8 octets). Returns `None` when the length is not valid or the integrity
/// check fails, which is what a wrong key or modified data produces.
pub(crate) fn unwrap(kek: &[u8; 16], wrapped: &[u8]) -> Option<Vec<u8>> {
    if wrapped.len() < 24 || wrapped.len() % 8 != 0 {
        return None;
    }
    let aes = Aes128::new(kek);
    let mut a: [u8; 8] = wrapped.get(..8)?.try_into().ok()?;
    let mut r = wrapped.get(8..)?.to_vec();
    let n = (r.len() / 8) as u64;
    for j in (0..6u64).rev() {
        for (i, chunk) in (1..=n).rev().zip(r.chunks_exact_mut(8).rev()) {
            let t = (n * j + i).to_be_bytes();
            let mut block = [0u8; 16];
            for (b, (a, t)) in block.iter_mut().zip(a.iter().zip(t)) {
                *b = a ^ t;
            }
            block[8..].copy_from_slice(chunk);
            aes.decrypt_block(&mut block);
            a.copy_from_slice(&block[..8]);
            chunk.copy_from_slice(&block[8..]);
        }
    }
    if ct_eq(&a, &DEFAULT_IV) {
        Some(r)
    } else {
        None
    }
}

/// Wraps `plain`, whose length must be a multiple of 8 and at least 16.
/// Only an authenticator wraps; here that is the one in the tests.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn wrap(kek: &[u8; 16], plain: &[u8]) -> Option<Vec<u8>> {
    if plain.len() < 16 || plain.len() % 8 != 0 {
        return None;
    }
    let aes = Aes128::new(kek);
    let mut a = DEFAULT_IV;
    let mut r = plain.to_vec();
    let n = (r.len() / 8) as u64;
    for j in 0..6u64 {
        for (i, chunk) in (1..=n).zip(r.chunks_exact_mut(8)) {
            let mut block = [0u8; 16];
            block[..8].copy_from_slice(&a);
            block[8..].copy_from_slice(chunk);
            aes.encrypt_block(&mut block);
            let t = (n * j + i).to_be_bytes();
            for (a, (b, t)) in a.iter_mut().zip(block.iter().zip(t)) {
                *a = b ^ t;
            }
            chunk.copy_from_slice(&block[8..]);
        }
    }
    let mut wrapped = a.to_vec();
    wrapped.extend_from_slice(&r);
    Some(wrapped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    // RFC 3394 section 4.1: 128 bits of key data wrapped with a 128-bit KEK.
    // (Sections 4.2 to 4.6 use 192- and 256-bit KEKs, which this crate does
    // not implement.)
    const KEK: &str = "000102030405060708090a0b0c0d0e0f";
    const KEY_DATA: &str = "00112233445566778899aabbccddeeff";
    const WRAPPED: &str = "1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5";

    fn kek() -> [u8; 16] {
        hex(KEK).try_into().unwrap()
    }

    #[test]
    fn unwrap_rfc_3394_section_4_1() {
        assert_eq!(unwrap(&kek(), &hex(WRAPPED)), Some(hex(KEY_DATA)));
    }

    #[test]
    fn wrap_rfc_3394_section_4_1() {
        assert_eq!(wrap(&kek(), &hex(KEY_DATA)), Some(hex(WRAPPED)));
    }

    #[test]
    fn unwrap_rejects_modified_data_and_wrong_key() {
        let wrapped = hex(WRAPPED);
        for i in 0..wrapped.len() {
            let mut bad = wrapped.clone();
            bad[i] ^= 1;
            assert_eq!(unwrap(&kek(), &bad), None, "byte {i}");
        }
        assert_eq!(unwrap(&[0x55; 16], &wrapped), None);
    }

    #[test]
    fn unwrap_rejects_every_invalid_length() {
        let wrapped = hex(WRAPPED);
        for len in 0..wrapped.len() {
            assert_eq!(unwrap(&kek(), &wrapped[..len]), None, "length {len}");
        }
    }

    #[test]
    fn wrap_then_unwrap_longer_data() {
        let plain: Vec<u8> = (0..56u8).collect();
        let wrapped = wrap(&kek(), &plain).unwrap();
        assert_eq!(wrapped.len(), plain.len() + 8);
        assert_eq!(unwrap(&kek(), &wrapped), Some(plain));
    }
}
