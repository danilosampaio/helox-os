//! SHA-1 (FIPS 180-4) and HMAC-SHA1 (RFC 2104).

pub(crate) const DIGEST_LEN: usize = 20;
const BLOCK_LEN: usize = 64;

#[derive(Clone)]
pub(crate) struct Sha1 {
    state: [u32; 5],
    buffer: [u8; BLOCK_LEN],
    buffered: usize,
    length: u64,
}

impl Sha1 {
    pub(crate) fn new() -> Self {
        Sha1 {
            state: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0],
            buffer: [0; BLOCK_LEN],
            buffered: 0,
            length: 0,
        }
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if self.buffered > 0 {
            let take = (BLOCK_LEN - self.buffered).min(data.len());
            let (head, rest) = data.split_at(take);
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(head);
            self.buffered += take;
            data = rest;
            if self.buffered < BLOCK_LEN {
                return;
            }
            compress(&mut self.state, &self.buffer);
            self.buffered = 0;
        }
        let mut blocks = data.chunks_exact(BLOCK_LEN);
        for block in &mut blocks {
            compress(&mut self.state, block);
        }
        let rest = blocks.remainder();
        self.buffer[..rest.len()].copy_from_slice(rest);
        self.buffered = rest.len();
    }

    pub(crate) fn finalize(mut self) -> [u8; DIGEST_LEN] {
        let bit_length = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        let zeros = [0u8; BLOCK_LEN];
        let padding = (BLOCK_LEN + 56 - self.buffered) % BLOCK_LEN;
        self.update(&zeros[..padding]);
        self.update(&bit_length.to_be_bytes());
        let mut digest = [0u8; DIGEST_LEN];
        for (chunk, word) in digest.chunks_exact_mut(4).zip(self.state) {
            chunk.copy_from_slice(&word.to_be_bytes());
        }
        digest
    }
}

/// `block` is exactly one 64-byte block.
fn compress(state: &mut [u32; 5], block: &[u8]) {
    let mut w = [0u32; 80];
    for (word, bytes) in w.iter_mut().zip(block.chunks_exact(4)) {
        *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, &word) in w.iter().enumerate() {
        let (f, k): (u32, u32) = match i {
            0..=19 => ((b & c) | (!b & d), 0x5A827999),
            20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
            _ => (b ^ c ^ d, 0xCA62C1D6),
        };
        let next = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = next;
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
        *s = s.wrapping_add(v);
    }
}

/// HMAC-SHA1 with the key already absorbed, so it can be cloned and reused
/// cheaply for many messages under the same key (PBKDF2 does that 8192 times).
#[derive(Clone)]
pub(crate) struct HmacSha1 {
    inner: Sha1,
    outer: Sha1,
}

impl HmacSha1 {
    pub(crate) fn new(key: &[u8]) -> Self {
        let mut block = [0u8; BLOCK_LEN];
        if key.len() > BLOCK_LEN {
            let mut hash = Sha1::new();
            hash.update(key);
            block[..DIGEST_LEN].copy_from_slice(&hash.finalize());
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let mut inner = Sha1::new();
        inner.update(&block.map(|b| b ^ 0x36));
        let mut outer = Sha1::new();
        outer.update(&block.map(|b| b ^ 0x5c));
        HmacSha1 { inner, outer }
    }

    pub(crate) fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    pub(crate) fn finalize(mut self) -> [u8; DIGEST_LEN] {
        self.outer.update(&self.inner.finalize());
        self.outer.finalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex;

    fn sha1(data: &[u8]) -> Vec<u8> {
        let mut hash = Sha1::new();
        hash.update(data);
        hash.finalize().to_vec()
    }

    fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
        let mut mac = HmacSha1::new(key);
        mac.update(data);
        mac.finalize().to_vec()
    }

    // FIPS 180 example messages ("abc", the 448-bit message, one million "a")
    // and the empty message from the NIST example values.
    #[test]
    fn sha1_fips_180_examples() {
        assert_eq!(sha1(b""), hex("da39a3ee5e6b4b0d3255bfef95601890afd80709"));
        assert_eq!(sha1(b"abc"), hex("a9993e364706816aba3e25717850c26c9cd0d89d"));
        assert_eq!(
            sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            hex("84983e441c3bd26ebaae4aa1f95129e5e54670f1")
        );
        assert_eq!(
            sha1(&vec![b'a'; 1_000_000]),
            hex("34aa973cd4c4daa4f61eeb2bdbad27316534016f")
        );
    }

    #[test]
    fn sha1_is_independent_of_how_the_input_is_split() {
        let data: Vec<u8> = (0..300u32).map(|i| (i * 7 + 3) as u8).collect();
        let whole = sha1(&data);
        for step in [1, 3, 55, 56, 63, 64, 65, 119, 128, 299] {
            let mut hash = Sha1::new();
            for piece in data.chunks(step) {
                hash.update(piece);
            }
            assert_eq!(hash.finalize().to_vec(), whole, "step {step}");
        }
    }

    // RFC 2202 section 3, test cases 1 to 7.
    #[test]
    fn hmac_sha1_rfc_2202() {
        assert_eq!(
            hmac(&[0x0b; 20], b"Hi There"),
            hex("b617318655057264e28bc0b6fb378c8ef146be00")
        );
        assert_eq!(
            hmac(b"Jefe", b"what do ya want for nothing?"),
            hex("effcdf6ae5eb2fa2d27416d5f184df9c259a7c79")
        );
        assert_eq!(
            hmac(&[0xaa; 20], &[0xdd; 50]),
            hex("125d7342b9ac11cd91a39af48aa17b4f63f175d3")
        );
        assert_eq!(
            hmac(&hex("0102030405060708090a0b0c0d0e0f10111213141516171819"), &[0xcd; 50]),
            hex("4c9007f4026250c6bc8414f9bf50c86c2d7235da")
        );
        assert_eq!(
            hmac(&[0x0c; 20], b"Test With Truncation"),
            hex("4c1a03424b55e07fe7f27be1d58bb9324a9a5a04")
        );
        assert_eq!(
            hmac(&[0xaa; 80], b"Test Using Larger Than Block-Size Key - Hash Key First"),
            hex("aa4ae5e15272d00e95705637ce8a3b55ed402112")
        );
        assert_eq!(
            hmac(
                &[0xaa; 80],
                b"Test Using Larger Than Block-Size Key and Larger Than One Block-Size Data"
            ),
            hex("e8e99d0f45237d786d6bbaa7965c7808bbff1a91")
        );
    }
}
