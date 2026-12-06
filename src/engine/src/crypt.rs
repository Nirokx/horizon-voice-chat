//! `Secret.encrypt` / `decrypt`: AES-128-GCM with a random 12 byte IV in
//! front of the ciphertext and its 16 byte tag.
//!
//! GCM is written out here over the `aes` block cipher (NIST SP 800-38D, 96 bit
//! IVs, no additional data): Horizon's prebuilt game already links `ring`'s C
//! code, and its mod builds refuse a second copy of a native library, so the
//! mod can't use `ring` itself. `aes` and `getrandom` are pure Rust, at the
//! game's own versions.
use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray};

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

pub struct Crypt {
    aes: Aes128,
    /// GHASH's key, H = E_K(0^128), as a big-endian number.
    h: u128,
}

impl Crypt {
    pub fn new(secret: &[u8; 16]) -> Self {
        let aes = Aes128::new(GenericArray::from_slice(secret));
        let h = u128::from_be_bytes(block(&aes, [0; 16]));
        Self { aes, h }
    }

    pub fn encrypt(&self, plain: &[u8]) -> Vec<u8> {
        let mut iv = [0u8; NONCE_LEN];
        getrandom::getrandom(&mut iv).expect("system randomness");
        let mut out = Vec::with_capacity(NONCE_LEN + plain.len() + TAG_LEN);
        out.extend_from_slice(&iv);
        let mut body = plain.to_vec();
        self.ctr(&iv, &mut body);
        let tag = self.tag(&iv, &body);
        out.extend_from_slice(&body);
        out.extend_from_slice(&tag);
        out
    }

    /// None for a packet that wasn't sealed with this secret.
    pub fn decrypt(&self, payload: &[u8]) -> Option<Vec<u8>> {
        if payload.len() < NONCE_LEN + TAG_LEN {
            return None;
        }
        let iv: [u8; NONCE_LEN] = payload[..NONCE_LEN].try_into().ok()?;
        let (body, tag) = payload[NONCE_LEN..].split_at(payload.len() - NONCE_LEN - TAG_LEN);
        let expected = self.tag(&iv, body);
        // Constant time: every byte is compared whatever the first difference.
        if expected.iter().zip(tag).fold(0u8, |d, (a, b)| d | (a ^ b)) != 0 {
            return None;
        }
        let mut plain = body.to_vec();
        self.ctr(&iv, &mut plain);
        Some(plain)
    }

    /// The counter block J0 + `n` (inc32 on its last four bytes).
    fn counter(iv: &[u8; NONCE_LEN], n: u32) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[..NONCE_LEN].copy_from_slice(iv);
        b[12..].copy_from_slice(&1u32.wrapping_add(n).to_be_bytes());
        b
    }

    /// GCTR from inc32(J0): the keystream XORed over `data`, in place.
    fn ctr(&self, iv: &[u8; NONCE_LEN], data: &mut [u8]) {
        for (i, chunk) in data.chunks_mut(16).enumerate() {
            let ks = block(&self.aes, Self::counter(iv, i as u32 + 1));
            for (d, k) in chunk.iter_mut().zip(ks) {
                *d ^= k;
            }
        }
    }

    /// E_K(J0) XOR GHASH_H(ciphertext, its length): the tag.
    fn tag(&self, iv: &[u8; NONCE_LEN], cipher: &[u8]) -> [u8; TAG_LEN] {
        let mut y = 0u128;
        for chunk in cipher.chunks(16) {
            let mut b = [0u8; 16];
            b[..chunk.len()].copy_from_slice(chunk);
            y = gmul(y ^ u128::from_be_bytes(b), self.h);
        }
        // len(A) = 0, len(C) in bits.
        y = gmul(y ^ (cipher.len() as u128 * 8), self.h);
        let s = u128::from_be_bytes(block(&self.aes, Self::counter(iv, 0)));
        (y ^ s).to_be_bytes()
    }
}

/// One AES block.
fn block(aes: &Aes128, input: [u8; 16]) -> [u8; 16] {
    let mut b = GenericArray::from(input);
    aes.encrypt_block(&mut b);
    b.into()
}

/// Multiplication in GCM's GF(2^128), its bits taken most significant first (SP 800-38D 6.3).
fn gmul(x: u128, y: u128) -> u128 {
    const R: u128 = 0xE1 << 120;
    let (mut z, mut v) = (0u128, y);
    for i in 0..128 {
        if (x >> (127 - i)) & 1 == 1 {
            z ^= v;
        }
        v = if v & 1 == 1 { (v >> 1) ^ R } else { v >> 1 };
    }
    z
}

pub fn random_uuid() -> u128 {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("system randomness");
    u128::from_be_bytes(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_other_keys() {
        let a = Crypt::new(&[7; 16]);
        let sealed = a.encrypt(b"hello voice");
        assert_eq!(sealed.len(), 12 + 11 + 16);
        assert_eq!(a.decrypt(&sealed).unwrap(), b"hello voice");
        assert!(Crypt::new(&[8; 16]).decrypt(&sealed).is_none());
    }

    /// NIST GCM test case 3 (AES-128, 96 bit IV): Java's
    /// `AES/GCM/NoPadding` gives the same bytes.
    #[test]
    fn matches_the_gcm_test_vector() {
        let key: [u8; 16] = hex("feffe9928665731c6d6a8f9467308308").try_into().unwrap();
        let iv = hex("cafebabefacedbaddecaf888");
        let pt = hex(concat!(
            "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72",
            "1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255"
        ));
        let ct = hex(concat!(
            "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e",
            "21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091473f5985",
            "4d5c2af327cd64a62cf35abd2ba6fab4"
        ));
        let payload = [iv, ct].concat();
        assert_eq!(Crypt::new(&key).decrypt(&payload).unwrap(), pt);
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
}
