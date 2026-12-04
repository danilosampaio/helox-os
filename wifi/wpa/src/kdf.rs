//! Key derivation: PBKDF2-HMAC-SHA1 (RFC 2898) for the PMK and the
//! IEEE 802.11 PRF (HMAC-SHA1 in counter mode) for the PTK.

use crate::sha1::{HmacSha1, DIGEST_LEN};

const PMK_ITERATIONS: u32 = 4096;

/// Derives the 256-bit pairwise master key (PMK, the "PSK") of a
/// WPA2-Personal network from its passphrase and SSID:
/// PBKDF2-HMAC-SHA1 with 4096 iterations and the SSID as salt.
///
/// This runs 16 384 SHA-1 compressions; expect some milliseconds on a desktop
/// processor in a release build and noticeably more in a debug build. Compute
/// it once per network and keep the result, not once per connection attempt.
///
/// The function accepts any input and never fails. IEEE 802.11 only defines
/// passphrases of 8 to 63 printable ASCII characters and SSIDs of at most 32
/// octets; checking that is left to the caller. A key entered as 64
/// hexadecimal digits is not a passphrase: it is the PMK itself and must not
/// go through this function.
pub fn pmk_from_passphrase(passphrase: &str, ssid: &[u8]) -> [u8; 32] {
    let mut pmk = [0u8; 32];
    pbkdf2_hmac_sha1(passphrase.as_bytes(), ssid, PMK_ITERATIONS, &mut pmk);
    pmk
}

fn pbkdf2_hmac_sha1(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    let keyed = HmacSha1::new(password);
    for (index, chunk) in (1u32..).zip(out.chunks_mut(DIGEST_LEN)) {
        let mut mac = keyed.clone();
        mac.update(salt);
        mac.update(&index.to_be_bytes());
        let mut u = mac.finalize();
        let mut t = u;
        for _ in 1..iterations {
            let mut mac = keyed.clone();
            mac.update(&u);
            u = mac.finalize();
            for (t, u) in t.iter_mut().zip(u) {
                *t ^= u;
            }
        }
        chunk.copy_from_slice(&t[..chunk.len()]);
    }
}

/// The IEEE 802.11 PRF (802.11-2020 12.7.1.2): fills `out` with
/// `HMAC-SHA1(key, label || 0x00 || data || i)` for i = 0, 1, 2...
/// `out` is at most 5100 bytes (the counter is one octet); callers in this
/// crate ask for 48 or 64.
pub(crate) fn prf(key: &[u8], label: &[u8], data: &[u8], out: &mut [u8]) {
    for (counter, chunk) in (0u8..=u8::MAX).zip(out.chunks_mut(DIGEST_LEN)) {
        let mut mac = HmacSha1::new(key);
        mac.update(label);
        mac.update(&[0]);
        mac.update(data);
        mac.update(&[counter]);
        chunk.copy_from_slice(&mac.finalize()[..chunk.len()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    // IEEE 802.11i-2004 Annex H.4.3 (passphrase to PSK mapping), all three
    // test cases.
    #[test]
    fn pmk_ieee_802_11i_annex_h4() {
        assert_eq!(
            pmk_from_passphrase("password", b"IEEE").to_vec(),
            hex("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e")
        );
        assert_eq!(
            pmk_from_passphrase("ThisIsAPassword", b"ThisIsASSID").to_vec(),
            hex("0dc0d6eb90555ed6419756b9a15ec3e3209b63df707dd508d14581f8982721af")
        );
        assert_eq!(
            pmk_from_passphrase("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", b"ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ")
                .to_vec(),
            hex("becb93866bb8c3832cb777c2f559807c8c59afcb6eae734885001300a981cc62")
        );
    }

    #[test]
    fn pmk_accepts_degenerate_input_without_panicking() {
        pmk_from_passphrase("", b"");
        pmk_from_passphrase(&"x".repeat(200), &[0xff; 100]);
    }

    // IEEE 802.11i-2004 Annex H.3 (PRF test vectors, PRF-512, built on the
    // RFC 2202 HMAC-SHA1 cases 1 to 3 with the prefix "prefix").
    //
    // Left out on purpose: the annex's pairwise key derivation example
    // (PMK, AA, SPA, ANonce, SNonce -> KCK/KEK/TK). I could not recall its
    // nonces byte for byte, so it is not reproduced here rather than invented.
    #[test]
    fn prf_ieee_802_11i_annex_h3() {
        let mut out = [0u8; 64];
        prf(&[0x0b; 20], b"prefix", b"Hi There", &mut out);
        assert_eq!(
            out.to_vec(),
            hex("bcd4c650b30b9684951829e0d75f9d54b862175ed9f00606e17d8da35402ffee
                 75df78c3d31e0f889f012120c0862beb67753e7439ae242edb8373698356cf5a")
        );
        prf(b"Jefe", b"prefix", b"what do ya want for nothing?", &mut out);
        assert_eq!(
            out.to_vec(),
            hex("51f4de5b33f249adf81aeb713a3c20f4fe631446fabdfa58244759ae58ef9009
                 a99abf4eac2ca5fa87e692c440eb40023e7babb206d61de7b92f41529092b8fc")
        );
        prf(&[0xaa; 20], b"prefix", &[0xdd; 50], &mut out);
        assert_eq!(
            out.to_vec(),
            hex("e1ac546ec4cb636f9976487be5c86be17a0252ca5d8d8df12cfb0473525249ce
                 9dd8d177ead710bc9b590547239107aef7b4abd43d87f0a68f1cbd9e2b6f7607")
        );
    }

    #[test]
    fn prf_shorter_output_is_a_prefix() {
        let mut long = [0u8; 64];
        let mut short = [0u8; 48];
        prf(b"Jefe", b"prefix", b"data", &mut long);
        prf(b"Jefe", b"prefix", b"data", &mut short);
        assert_eq!(short[..], long[..48]);
    }
}
