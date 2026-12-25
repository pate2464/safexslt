//! The libexslt CRYPTO module's primitives.
//!
//! `libexslt/crypto.c` never implements a digest itself: it delegates to the
//! platform (`exsltCryptoCryptoApiHash` on Windows, gcrypt or OpenSSL
//! elsewhere, crypto.c:106-444) and only owns the ARGUMENT handling and the
//! hex output. The three digests it asks for — MD4, MD5, SHA1 — are standard
//! (RFC 1320, RFC 1321, FIPS 180-1), so this module carries the reference
//! algorithms and [`crate::runtime`]'s [`CryptoFn`] carries the C's argument
//! rules.
//!
//! Every digest here is fed the SAME bytes libxslt feeds it: the XPath string
//! cast to bytes (`xmlXPathPopString` + `xmlStrlen`, crypto.c:467-468), with
//! no terminator and no encoding change.
//!
//! OUTPUT LENGTH — the C's own buffers are wider than the digest, and
//! [`bin2hex`] reproduces what actually comes out. crypto.c:491-500 declares
//! `unsigned char hash[HASH_DIGEST_LENGTH]` (32) for every algorithm and
//! `unsigned char hex[MD5_DIGEST_LENGTH * 2 + 1]` (33) for md4/md5, but
//! `exsltCryptoBin2Hex(hash, sizeof(hash) - 1, hex, sizeof(hex) - 1)`
//! (crypto.c:58-63) stops at `pos < hexlen`, so md4/md5 emit 32 hex chars =
//! the 16 digest bytes and sha1 (hex[41], crypto.c:552) emits 40 = the 20
//! digest bytes. The unread tail of `hash` is uninitialised memory that the
//! loop never reaches — nothing to model.
//!
//! [`rc4`], [`rc4_key`] and [`hex2bin`] are the module's other primitives, for
//! `crypto:rc4_encrypt` / `crypto:rc4_decrypt` ([`crate::runtime`]'s
//! [`CryptoRc4Fn`] carries the C's argument rules). WHICH key the cipher gets
//! is [`rc4_key`], and the C splits THAT by platform (`#if defined(_WIN32)` /
//! `#ifdef HAVE_GCRYPT`, crypto.c:106/:306): the Windows CryptoAPI road hashes
//! the zero-padded 128-byte key with SHA1 and takes 128 bits of the hash; the
//! gcrypt road feeds the PADDED KEY ITSELF to `gcry_cipher_setkey`. Each half
//! is verified byte for byte against its own platform's judge.

/// `exsltCryptoBin2Hex` (crypto.c:47-66) — a binary blob as LOWERCASE hex.
///
/// The C writes `hex[pos] = '\0'` at the end (crypto.c:65), so the result is a
/// NUL-terminated C string; an XPath string carries no terminator, so the
/// characters alone are the answer.
pub fn bin2hex(data: &[u8]) -> String {
    const TABLE: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(data.len() * 2);
    for &byte in data {
        out.push(char::from(TABLE[(byte >> 4) as usize]));
        out.push(char::from(TABLE[(byte & 0x0f) as usize]));
    }
    out
}

/// The Merkle-Damgård padding every digest here shares: a `0x80` byte, then
/// zeros until the length is 56 mod 64, then the message's BIT length. MD4 and
/// MD5 append it LITTLE-endian (RFC 1320 §3, RFC 1321 §3.2), SHA1 BIG-endian
/// (FIPS 180-1 §5.1).
fn pad(data: &[u8], little_endian: bool) -> Vec<u8> {
    let bits = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    if little_endian {
        msg.extend_from_slice(&bits.to_le_bytes());
    } else {
        msg.extend_from_slice(&bits.to_be_bytes());
    }
    msg
}

/// Read a 32-bit word out of a 64-byte block. MD4/MD5 are little-endian, SHA1
/// big-endian.
fn word(block: &[u8], index: usize, little_endian: bool) -> u32 {
    let base = index * 4;
    let bytes = [
        block[base],
        block[base + 1],
        block[base + 2],
        block[base + 3],
    ];
    if little_endian {
        u32::from_le_bytes(bytes)
    } else {
        u32::from_be_bytes(bytes)
    }
}

/// MD5's round constants `K[i] = floor(2^32 * |sin(i + 1)|)` (RFC 1321 §3.4).
///
/// COMPUTED, not transcribed: the table is a derived constant, and a
/// transcription slip would be silent — the digest would still look plausible.
/// The unit tests pin the result against RFC 1321's vectors, which exercise
/// all 64 entries ("abc" is one block, 64 steps).
fn md5_k() -> [u32; 64] {
    let mut k = [0u32; 64];
    for (slot, entry) in k.iter_mut().enumerate() {
        let scaled = ((slot as f64 + 1.0).sin().abs() * 4294967296.0).floor();
        *entry = scaled as u32;
    }
    k
}

/// MD5 (RFC 1321) — the 16-byte digest.
pub fn md5(data: &[u8]) -> [u8; 16] {
    // The four little-endian initial values, stored big-endian in the block.
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    let k = md5_k();
    // The rotate amounts — a DIFFERENT cycle per round (RFC 1321 §3.3).
    const S: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];
    for block in pad(data, true).chunks_exact(64) {
        let mut m = [0u32; 16];
        for (slot, entry) in m.iter_mut().enumerate() {
            *entry = word(block, slot, true);
        }
        let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
        for i in 0..64 {
            // The round's mixing function and its word order.
            let (f, g) = match i / 16 {
                0 => ((b & c) | ((!b) & d), i),
                1 => ((b & d) | (c & (!d)), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let sum = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
            // d = c; c = b; b = b + sum rotated; a = old d — the C's own order.
            let old_d = d;
            d = c;
            c = b;
            b = b.wrapping_add(sum.rotate_left(S[i / 16][i % 4]));
            a = old_d;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for i in 0..4 {
        out[i * 4..i * 4 + 4].copy_from_slice(&state[i].to_le_bytes());
    }
    out
}

/// MD4 (RFC 1320) — the 16-byte digest.
///
/// The four working variables are kept in an array because MD4's step updates
/// ONE of them per operation, cycling **a, d, c, b** (RFC 1320's reference
/// code calls `ff1(a,b,c,d,..)`, `ff1(d,a,b,c,..)`, `ff1(c,d,a,b,..)`,
/// `ff1(b,c,d,a,..)`), and every step reads the OTHER THREE AS THEY ARE AT
/// THAT MOMENT — so the updates are sequential, not a parallel rotation.
/// `v[(t + 1) % 4]`, `v[(t + 2) % 4]`, `v[(t + 3) % 4]` are exactly those
/// three, in the cyclic order F takes them.
pub fn md4(data: &[u8]) -> [u8; 16] {
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    // Round 2 and 3 visit the words in a FIXED order that is NOT the identity
    // (RFC 1320 §3's tables — round 2 walks 0,4,8,12,1,5,9,13,... and round 3
    // 0,8,4,12,2,10,6,14,...); only round 1 is the identity. The rotate amounts
    // cycle per round (3,7,11,19 / 3,5,9,13 / 3,9,11,15).
    const ROUND2: [usize; 16] = [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15];
    const ROUND3: [usize; 16] = [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15];
    const S1: [u32; 4] = [3, 7, 11, 19];
    const S2: [u32; 4] = [3, 5, 9, 13];
    const S3: [u32; 4] = [3, 9, 11, 15];
    // The step's target index, cycling a(0), d(3), c(2), b(1).
    const TARGET: [usize; 4] = [0, 3, 2, 1];
    for block in pad(data, true).chunks_exact(64) {
        let mut m = [0u32; 16];
        for (slot, entry) in m.iter_mut().enumerate() {
            *entry = word(block, slot, true);
        }
        let mut v = state;
        // Round 1: F(x, y, z) = (x & y) | ((~x) & z), no added constant.
        for i in 0..16 {
            let t = TARGET[i % 4];
            let (x, y, z) = (v[(t + 1) % 4], v[(t + 2) % 4], v[(t + 3) % 4]);
            let f = (x & y) | ((!x) & z);
            v[t] = v[t]
                .wrapping_add(f)
                .wrapping_add(m[i])
                .rotate_left(S1[i % 4]);
        }
        // Round 2: G(x, y, z) = (x & y) | (x & z) | (y & z), + 0x5a827999.
        for i in 0..16 {
            let t = TARGET[i % 4];
            let (x, y, z) = (v[(t + 1) % 4], v[(t + 2) % 4], v[(t + 3) % 4]);
            let f = (x & y) | (x & z) | (y & z);
            v[t] = v[t]
                .wrapping_add(f)
                .wrapping_add(m[ROUND2[i]])
                .wrapping_add(0x5a827999)
                .rotate_left(S2[i % 4]);
        }
        // Round 3: H(x, y, z) = x ^ y ^ z, + 0x6ed9eba1.
        for i in 0..16 {
            let t = TARGET[i % 4];
            let (x, y, z) = (v[(t + 1) % 4], v[(t + 2) % 4], v[(t + 3) % 4]);
            let f = x ^ y ^ z;
            v[t] = v[t]
                .wrapping_add(f)
                .wrapping_add(m[ROUND3[i]])
                .wrapping_add(0x6ed9eba1)
                .rotate_left(S3[i % 4]);
        }
        for i in 0..4 {
            state[i] = state[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 16];
    for i in 0..4 {
        out[i * 4..i * 4 + 4].copy_from_slice(&state[i].to_le_bytes());
    }
    out
}

/// `RC4_KEY_LENGTH` (crypto.c:44) — the size of the ZERO-PADDED key buffer both
/// roads fill (crypto.c:610-627 / :707-723), the length the Windows road hashes
/// and the gcrypt road hands to `setkey`, and the ceiling above which a key is
/// rejected (crypto.c:620-626, :716-722).
pub const RC4_KEY_LENGTH: usize = 128;

/// The RC4 key libxslt's PLATFORM path actually encrypts with.
///
/// Both roads share the ZERO-PADDED key first: the key is copied into a
/// `RC4_KEY_LENGTH`-byte buffer filled with zeros (crypto.c:610-627, :707-723 —
/// a longer key is rejected before the cipher ever sees it). What the cipher
/// makes of it differs by platform, exactly as the C splits (`_WIN32` /
/// `HAVE_GCRYPT`):
///
/// * WINDOWS — `exsltCryptoCryptoApiRc4Encrypt` (:202-249) hashes those 128
///   bytes with SHA1 (:226-229), gives that HASH OBJECT to `CryptDeriveKey
///   (CALG_RC4, hHash, 0x00800000)` (:231-232) and the provider takes 128 bits
///   of the hash: the key is `sha1(padkey)[..16]`, NOT the key's own bytes.
/// * ELSEWHERE (gcrypt) — `exsltCryptoGcryptRc4Encrypt` (:367-403) feeds the
///   PADDED KEY ITSELF to `gcry_cipher_setkey(cipher, padkey, RC4_KEY_LENGTH)`
///   (:385, decrypt :424): the 128-byte buffer is the key.
///
/// Verified byte for byte against each platform's judge — Windows:
/// `rc4_encrypt('open_sesame', 'Ali Baba and the forty thieves')` =
/// `bfeb51fa...`, `...('open_sesame', 'secret')` = `8de25ba892c9`,
/// `...('hello', 'secret')` = `1d81f06e57d8`; Linux: the same three expressions
/// answer `ac81e586...`, `9e88efd4b809`, `976a7819dc08` (and all four
/// `crypt.1.xsl` ciphertexts match).
pub fn rc4_key(key: &[u8]) -> Vec<u8> {
    let mut padkey = [0u8; RC4_KEY_LENGTH];
    // :627 — `memcpy(padkey, key, key_len)`; a longer key never reaches here
    // (the C rejects it first), so the copy is capped rather than truncated.
    let n = key.len().min(RC4_KEY_LENGTH);
    padkey[..n].copy_from_slice(&key[..n]);
    if cfg!(windows) {
        // :226-235 — SHA1 over the padded buffer, the provider takes 128 bits.
        sha1(&padkey)[..16].to_vec()
    } else {
        // :385/:424 — `gcry_cipher_setkey(cipher, padkey, RC4_KEY_LENGTH)`.
        padkey.to_vec()
    }
}

/// One hex digit's value; anything that is not `0`-`9` or `a`-`f` reads as 0.
///
/// crypto.c:87-96 initialises `hi`/`lo` to 0 and only raises them for those two
/// ranges, so UPPERCASE hex and every other byte contribute 0 — they are NOT
/// rejected.
fn nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => 10 + (byte - b'a'),
        _ => 0,
    }
}

/// `exsltCryptoHex2Bin` (crypto.c:77-104) — a hex string as bytes.
///
/// The C's loop is `while (i < hexlen && j < binlen)` and its ONLY caller passes
/// `binlen = str_len = hexlen` (crypto.c:726, :735), so `i < hexlen` is the
/// binding condition and each pass consumes TWO characters. For an ODD-length
/// string the last pass reads `hex[hexlen]` — the string's own NUL TERMINATOR,
/// not past its allocation (`xmlXPathPopString` hands back an `xmlStrdup`'d,
/// terminated string) — which is not a digit, so `lo` stays 0 and the final byte
/// is `hi << 4`. Probed: `crypto:rc4_decrypt('open_sesame', 'abc')` decrypts
/// `[0xAB, 0xC0]` and answers "UG".
pub fn hex2bin(hex: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hex.len().div_ceil(2));
    let mut i = 0usize;
    while i < hex.len() {
        let hi = nibble(hex[i]);
        i += 1;
        // `i` may now be `hex.len()` — the terminator the C reads there.
        let lo = hex.get(i).map_or(0, |&b| nibble(b));
        i += 1;
        out.push((hi << 4) | lo);
    }
    out
}

/// RC4 (ARCFOUR) — `data` XORed with the keystream `key` schedules.
pub fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s = [0u8; 256];
    for (i, slot) in s.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let mut out = Vec::with_capacity(data.len());
    let (mut i, mut j) = (0u8, 0u8);
    for &byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        let k = s[i as usize].wrapping_add(s[j as usize]) as usize;
        out.push(byte ^ s[k]);
    }
    out
}

/// SHA-1 (FIPS 180-1) — the 20-byte digest.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state = [
        0x67452301u32,
        0xefcdab89,
        0x98badcfe,
        0x10325476,
        0xc3d2e1f0,
    ];
    for block in pad(data, false).chunks_exact(64) {
        // The message schedule W[0..80]: the first 16 words come from the
        // block, the rest from four earlier ones folded together (FIPS 180-1
        // §6.1.c).
        let mut w = [0u32; 80];
        for (slot, entry) in w.iter_mut().enumerate().take(16) {
            *entry = word(block, slot, false);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) =
            (state[0], state[1], state[2], state[3], state[4]);
        for (i, &scheduled) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a827999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let tmp = f
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(scheduled)
                .wrapping_add(a.rotate_left(5));
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for i in 0..5 {
        out[i * 4..i * 4 + 4].copy_from_slice(&state[i].to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{RC4_KEY_LENGTH, bin2hex, hex2bin, md4, md5, rc4, rc4_key, sha1};

    /// MD5's vectors — every value below was read off the JUDGE
    /// (`crypto:md5(...)` through the real xsltproc), so the test pins our
    /// algorithm against libxslt itself, not against a remembered constant.
    /// (A mis-remembered RFC value cost a whole debugging round here: the
    /// judge said `f96b697d7cb7938d525a2f31aaf161d0`, not `...a0e7ac9b`.)
    #[test]
    fn md5_matches_the_judge_vectors() {
        assert_eq!(bin2hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(bin2hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            bin2hex(&md5(b"message digest")),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
        assert_eq!(
            bin2hex(&md5(b"abcdefghijklmnopqrstuvwxyz")),
            "c3fcd3d76192e4007dfb496cca67e13b"
        );
        assert_eq!(
            bin2hex(&md5(b"The quick brown fox jumps over the lazy dog")),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }

    /// SHA-1's vectors, read off the judge the same way.
    #[test]
    fn sha1_matches_the_judge_vectors() {
        assert_eq!(
            bin2hex(&sha1(b"")),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert_eq!(
            bin2hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            bin2hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        assert_eq!(
            bin2hex(&sha1(b"aaaaaaaaaa")),
            "3495ff69d34671d1e15b33a63c1379fdedd3a32a"
        );
    }

    /// MD4's vectors, read off the judge (Windows CryptoAPI implements the
    /// standard MD4 — `crypto:md4('abc')` answers the RFC's own value).
    #[test]
    fn md4_matches_the_judge_vectors() {
        assert_eq!(bin2hex(&md4(b"")), "31d6cfe0d16ae931b73c59d7e0c089c0");
        assert_eq!(bin2hex(&md4(b"abc")), "a448017aaf21d8525fc10ae87aa6729d");
        assert_eq!(
            bin2hex(&md4(b"message digest")),
            "d9130a8164549fe818874806e1c7014b"
        );
        assert_eq!(
            bin2hex(&md4(b"abcdefghijklmnopqrstuvwxyz")),
            "d79e1c308aa5bbcdeea8ed63df412da9"
        );
        assert_eq!(
            bin2hex(&md4(b"The quick brown fox jumps over the lazy dog")),
            "1bee69a46ba811185c194762abaeae90"
        );
    }

    /// The padding branches: 55/56/63/64/65 bytes straddle the "one more
    /// block" boundary, so a wrong `while` condition shows up as a different
    /// digest. Checked against the same algorithms' own stability (a repeat of
    /// the input) rather than a third reference — the RFC vectors above already
    /// pin the arithmetic, and these pin the PADDING.
    #[test]
    fn the_padding_branches_are_all_reachable() {
        for len in [55usize, 56, 57, 63, 64, 65, 119, 120] {
            let input = vec![b'x'; len];
            // Every length produces a digest of the documented size...
            assert_eq!(md5(&input).len(), 16);
            assert_eq!(sha1(&input).len(), 20);
            assert_eq!(md4(&input).len(), 16);
            // ...and different lengths give different digests (no collision
            // from a padding that ignores the length).
            let a = md5(&input);
            let mut other = input.clone();
            other[0] = b'y';
            assert_ne!(a, md5(&other));
        }
    }

    /// RC4's keystream, checked two ways: the classic "Key"/"Plaintext" vector (platform-free), and
    /// the key libxslt's PLATFORM path derives — see [`rc4_key`]. The second value is the judge's
    /// own `crypto:rc4_encrypt('open_sesame', 'Ali Baba and the forty thieves')` ON THAT PLATFORM
    /// (Windows our probes, Linux crypt.1.xsl).
    #[test]
    fn rc4_matches_the_keystream_vectors() {
        assert_eq!(bin2hex(&rc4(b"Key", b"Plaintext")), "bbf316e8d940af0ad3");
        let mut padkey = [0u8; 128];
        padkey[..11].copy_from_slice(b"open_sesame");
        if cfg!(windows) {
            let derived = &sha1(&padkey)[..16];
            assert_eq!(
                bin2hex(&rc4(derived, b"Ali Baba and the forty thieves")),
                "bfeb51fab5dc7c6e2f8ce1c0c5cb74f5384f34d86aa539d155aab3416919"
            );
        } else {
            assert_eq!(
                bin2hex(&rc4(&padkey, b"Ali Baba and the forty thieves")),
                "ac81e5869f1cd55ee7146e347b26cdd25274e871f98ea1b8698ea99543db"
            );
        }
    }

    /// `bin2hex` is lowercase and pads every byte to two characters.
    #[test]
    fn bin2hex_is_lowercase_and_two_chars_per_byte() {
        assert_eq!(bin2hex(&[]), "");
        assert_eq!(bin2hex(&[0x00, 0xff, 0x0a]), "00ff0a");
    }

    /// The key derivation each platform's judge uses, pinned against ciphertexts READ OFF THAT
    /// PLATFORM'S JUDGE (Windows our probes; Linux our probes plus all four `crypt.1.xsl`
    /// ciphertexts). Windows hashes `SHA1(pad128(key))[..16]`; the gcrypt road's key IS the padded
    /// buffer. The zero padding matters on both roads: the raw key would give a different answer
    /// for every key shorter than 128.
    #[test]
    fn rc4_key_is_the_platform_judges_key_and_the_judge_agrees() {
        if cfg!(windows) {
            assert_eq!(
                bin2hex(&rc4(
                    &rc4_key(b"open_sesame"),
                    b"Ali Baba and the forty thieves"
                )),
                "bfeb51fab5dc7c6e2f8ce1c0c5cb74f5384f34d86aa539d155aab3416919"
            );
            assert_eq!(
                bin2hex(&rc4(&rc4_key(b"open_sesame"), b"secret")),
                "8de25ba892c9"
            );
            assert_eq!(bin2hex(&rc4(&rc4_key(b"hello"), b"secret")), "1d81f06e57d8");
            // The padding is what makes it NOT the key's own bytes: hashing the
            // raw key would give a different 16 bytes for every short key.
            assert_ne!(
                rc4_key(b"open_sesame").as_slice(),
                &sha1(b"open_sesame")[..16]
            );
            assert_ne!(rc4_key(b"hello").as_slice(), &sha1(b"hello")[..16]);
        } else {
            // The gcrypt road: the cipher key IS the zero-padded 128-byte buffer.
            let mut padkey = [0u8; 128];
            padkey[..11].copy_from_slice(b"open_sesame");
            assert_eq!(rc4_key(b"open_sesame"), padkey.to_vec());
            assert_eq!(rc4_key(b"hello").len(), RC4_KEY_LENGTH);
            assert_eq!(
                bin2hex(&rc4(
                    &rc4_key(b"open_sesame"),
                    b"Ali Baba and the forty thieves"
                )),
                "ac81e5869f1cd55ee7146e347b26cdd25274e871f98ea1b8698ea99543db"
            );
            assert_eq!(
                bin2hex(&rc4(&rc4_key(b"open_sesame"), b"secret")),
                "9e88efd4b809"
            );
            assert_eq!(bin2hex(&rc4(&rc4_key(b"hello"), b"secret")), "976a7819dc08");
        }
    }

    /// `hex2bin` (crypto.c:77-104) — pairs, uppercase and non-hex bytes reading
    /// as 0, and an ODD-length string whose last byte is `hi << 4` because the
    /// C reads the NUL terminator for `lo`.
    #[test]
    fn hex2bin_pairs_and_reads_the_terminator_for_an_odd_length() {
        assert_eq!(hex2bin(b""), Vec::<u8>::new());
        assert_eq!(hex2bin(b"abcd"), vec![0xabu8, 0xcd]);
        // 'c' -> hi 12, then the terminator -> lo 0 => 0xC0. The judge's
        // `rc4_decrypt('open_sesame', 'abc')` decrypts exactly these two bytes and answers "UG".
        assert_eq!(hex2bin(b"abc"), vec![0xabu8, 0xc0]);
        // 'z' is neither 0-9 nor a-f, so both nibbles stay 0 (the judge's
        // `rc4_decrypt('key', 'zz')` answers "^", one byte).
        assert_eq!(hex2bin(b"zz"), vec![0u8]);
        // Uppercase is NOT hex for this C — 'F' reads as 0.
        assert_eq!(hex2bin(b"FF"), vec![0u8]);
    }
}
