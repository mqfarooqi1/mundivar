//! FNV-1a 64-bit hashing.
//!
//! Used for cache keys and semantic world identifiers. It is stable across
//! platforms and Rust versions (unlike `std`'s `DefaultHasher`), but it is
//! **not** cryptographic: never use these ids as tamper evidence.

#[derive(Clone, Copy)]
pub struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn bytes(&mut self, b: &[u8]) {
        for byte in b {
            self.0 ^= *byte as u64;
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    /// Length-prefixed, so ("ab","c") and ("a","bc") hash differently.
    pub fn str(&mut self, s: &str) {
        self.u64(s.len() as u64);
        self.bytes(s.as_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn finish(&self) -> u64 {
        self.0
    }
}

/// Hash of program text with line endings normalised, so an LF and a CRLF
/// copy of the same program have the same fingerprint.
pub fn source_hash(src: &str) -> u64 {
    hash_str(&src.replace("\r\n", "\n"))
}

pub fn hash_str(s: &str) -> u64 {
    let mut h = Fnv::new();
    h.str(s);
    h.finish()
}
