//! AES-128 block cipher (FIPS 197), used only for the RFC 3394 key wrap of
//! EAPOL-Key key data.
//!
//! The S-boxes are computed at compile time from their definition instead of
//! being typed in. The implementation is table based and therefore not
//! constant-time with respect to the processor cache; that is acceptable for a
//! few key-unwrap blocks per handshake, and it is not used for traffic.

const fn xtime(x: u8) -> u8 {
    (x << 1) ^ ((x >> 7) * 0x1b)
}

const fn build_sbox() -> [u8; 256] {
    let mut sbox = [0u8; 256];
    // p runs through all non-zero field elements as powers of the generator 3
    // while q is kept equal to its multiplicative inverse.
    let mut p: u8 = 1;
    let mut q: u8 = 1;
    loop {
        p = p ^ xtime(p);
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if (q & 0x80) != 0 {
            q ^= 0x09;
        }
        sbox[p as usize] =
            q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    sbox
}

const fn build_inv_sbox(sbox: &[u8; 256]) -> [u8; 256] {
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        inv[sbox[i] as usize] = i as u8;
        i += 1;
    }
    inv
}

const SBOX: [u8; 256] = build_sbox();
const INV_SBOX: [u8; 256] = build_inv_sbox(&SBOX);

pub(crate) struct Aes128 {
    round_keys: [[u8; 16]; 11],
}

impl Aes128 {
    pub(crate) fn new(key: &[u8; 16]) -> Self {
        let mut words = [[0u8; 4]; 44];
        for (word, bytes) in words.iter_mut().zip(key.chunks_exact(4)) {
            word.copy_from_slice(bytes);
        }
        let mut rcon = 1u8;
        for i in 4..44 {
            let mut t = words[i - 1];
            if i % 4 == 0 {
                t = [
                    SBOX[t[1] as usize] ^ rcon,
                    SBOX[t[2] as usize],
                    SBOX[t[3] as usize],
                    SBOX[t[0] as usize],
                ];
                rcon = xtime(rcon);
            }
            for j in 0..4 {
                words[i][j] = words[i - 4][j] ^ t[j];
            }
        }
        let mut round_keys = [[0u8; 16]; 11];
        for (round_key, four_words) in round_keys.iter_mut().zip(words.chunks_exact(4)) {
            for (dst, word) in round_key.chunks_exact_mut(4).zip(four_words) {
                dst.copy_from_slice(word);
            }
        }
        Aes128 { round_keys }
    }

    /// Only the authenticator side (key wrap) encrypts; the supplicant itself
    /// only ever decrypts, so outside the tests this is unused.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn encrypt_block(&self, block: &mut [u8; 16]) {
        let [first, middle @ .., last] = &self.round_keys;
        add_round_key(block, first);
        for round_key in middle {
            sub_bytes(block, &SBOX);
            shift_rows(block);
            mix_columns(block);
            add_round_key(block, round_key);
        }
        sub_bytes(block, &SBOX);
        shift_rows(block);
        add_round_key(block, last);
    }

    pub(crate) fn decrypt_block(&self, block: &mut [u8; 16]) {
        let [first, middle @ .., last] = &self.round_keys;
        add_round_key(block, last);
        for round_key in middle.iter().rev() {
            inv_shift_rows(block);
            sub_bytes(block, &INV_SBOX);
            add_round_key(block, round_key);
            inv_mix_columns(block);
        }
        inv_shift_rows(block);
        sub_bytes(block, &INV_SBOX);
        add_round_key(block, first);
    }
}

fn add_round_key(state: &mut [u8; 16], round_key: &[u8; 16]) {
    for (s, k) in state.iter_mut().zip(round_key) {
        *s ^= k;
    }
}

fn sub_bytes(state: &mut [u8; 16], table: &[u8; 256]) {
    for s in state.iter_mut() {
        *s = table[*s as usize];
    }
}

// The state is stored column by column, as in FIPS 197: byte r + 4c is row r
// of column c.

fn shift_rows(state: &mut [u8; 16]) {
    let old = *state;
    for c in 0..4 {
        for r in 0..4 {
            state[r + 4 * c] = old[r + 4 * ((c + r) % 4)];
        }
    }
}

fn inv_shift_rows(state: &mut [u8; 16]) {
    let old = *state;
    for c in 0..4 {
        for r in 0..4 {
            state[r + 4 * ((c + r) % 4)] = old[r + 4 * c];
        }
    }
}

fn mix_columns(state: &mut [u8; 16]) {
    for column in state.chunks_exact_mut(4) {
        let [a0, a1, a2, a3] = [column[0], column[1], column[2], column[3]];
        column[0] = xtime(a0) ^ xtime(a1) ^ a1 ^ a2 ^ a3;
        column[1] = a0 ^ xtime(a1) ^ xtime(a2) ^ a2 ^ a3;
        column[2] = a0 ^ a1 ^ xtime(a2) ^ xtime(a3) ^ a3;
        column[3] = xtime(a0) ^ a0 ^ a1 ^ a2 ^ xtime(a3);
    }
}

fn inv_mix_columns(state: &mut [u8; 16]) {
    // Multiplication by 9, 11, 13 and 14 in GF(2^8).
    fn multiples(x: u8) -> [u8; 4] {
        let x2 = xtime(x);
        let x4 = xtime(x2);
        let x8 = xtime(x4);
        [x8 ^ x, x8 ^ x2 ^ x, x8 ^ x4 ^ x, x8 ^ x4 ^ x2]
    }
    for column in state.chunks_exact_mut(4) {
        let [a9, a11, a13, a14] = multiples(column[0]);
        let [b9, b11, b13, b14] = multiples(column[1]);
        let [c9, c11, c13, c14] = multiples(column[2]);
        let [d9, d11, d13, d14] = multiples(column[3]);
        column[0] = a14 ^ b11 ^ c13 ^ d9;
        column[1] = a9 ^ b14 ^ c11 ^ d13;
        column[2] = a13 ^ b9 ^ c14 ^ d11;
        column[3] = a11 ^ b13 ^ c9 ^ d14;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    fn check(key: &str, plain: &str, cipher: &str) {
        let key: [u8; 16] = hex(key).try_into().unwrap();
        let plain: [u8; 16] = hex(plain).try_into().unwrap();
        let cipher: [u8; 16] = hex(cipher).try_into().unwrap();
        let aes = Aes128::new(&key);
        let mut block = plain;
        aes.encrypt_block(&mut block);
        assert_eq!(block, cipher);
        aes.decrypt_block(&mut block);
        assert_eq!(block, plain);
    }

    // FIPS 197 Appendix C.1 (AES-128 example vector).
    #[test]
    fn aes128_fips_197_appendix_c1() {
        check(
            "000102030405060708090a0b0c0d0e0f",
            "00112233445566778899aabbccddeeff",
            "69c4e0d86a7b0430d8cdb78070b4c55a",
        );
    }

    // FIPS 197 Appendix B (cipher example).
    #[test]
    fn aes128_fips_197_appendix_b() {
        check(
            "2b7e151628aed2a6abf7158809cf4f3c",
            "3243f6a8885a308d313198a2e0370734",
            "3925841d02dc09fbdc118597196a0b32",
        );
    }

    // First and last S-box entries of each kind as printed in FIPS 197
    // figures 7 and 14.
    #[test]
    fn sbox_matches_fips_197_figures() {
        assert_eq!(SBOX[0x00], 0x63);
        assert_eq!(SBOX[0x01], 0x7c);
        assert_eq!(SBOX[0x53], 0xed);
        assert_eq!(SBOX[0xff], 0x16);
        assert_eq!(INV_SBOX[0x00], 0x52);
        assert_eq!(INV_SBOX[0xff], 0x7d);
    }
}
