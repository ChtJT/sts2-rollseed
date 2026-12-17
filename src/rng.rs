//! Numerical primitives. Overflow is part of the specification, including in debug builds.
use std::num::Wrapping as W;
use std::sync::LazyLock;

pub const ALPHABET: &[u8; 34] = b"0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const P: u64 = 11400714785074694791;
pub(crate) const Q: u64 = 14029467366897019727;
pub(crate) const R: u64 = 1609587929392839161;
const S: u64 = 9650029242287828579;
const T: u64 = 2870177450012600261;

pub fn normalize(input: &str) -> Result<String, String> {
    let code = input
        .trim()
        .to_ascii_uppercase()
        .replace('O', "0")
        .replace('I', "1");
    if !(1..=12).contains(&code.len()) || !code.bytes().all(|b| ALPHABET.contains(&b)) {
        return Err("种子应为 1–12 位英文字母或数字。".into());
    }
    Ok(code)
}

/// XXH64 for seeds and stream identifiers (all shorter than 32 bytes).
pub fn hash(text: &str) -> u64 {
    let mut bytes = text.as_bytes();
    assert!(bytes.len() < 32);
    let [p, q, r, s, t] = [P, Q, R, S, T].map(W);
    let mut h = t + W(bytes.len() as u64);
    while bytes.len() >= 8 {
        let part = W(u64::from_le_bytes(bytes[..8].try_into().unwrap()));
        h ^= W((part * q).0.rotate_left(31)) * p;
        h = W(h.0.rotate_left(27)) * p + s;
        bytes = &bytes[8..];
    }
    if bytes.len() >= 4 {
        h ^= W(u32::from_le_bytes(bytes[..4].try_into().unwrap()) as u64) * p;
        h = W(h.0.rotate_left(23)) * q + r;
        bytes = &bytes[4..];
    }
    for &b in bytes {
        h = W((h ^ (W(b as u64) * t)).0.rotate_left(11)) * p;
    }
    finish(h)
}
#[inline]
fn finish(mut h: W<u64>) -> u64 {
    h = (h ^ (h >> 33)) * W(Q);
    h = (h ^ (h >> 29)) * W(R);
    h.0 ^ (h.0 >> 32)
}

// Search codes are exactly 8 + 4 bytes. The last little-endian word
// contributes two additive terms before the XOR. Share 18,496 bytes across
// every worker, never a full 34^4 table per query.
const PAIRS: usize = 34 * 34;
static TERMS: LazyLock<[[u64; PAIRS]; 2]> = LazyLock::new(|| {
    [0, 16].map(|shift| {
        std::array::from_fn(|i| {
            let pair = u16::from_le_bytes([ALPHABET[i / 34], ALPHABET[i % 34]]);
            (u64::from(pair) << shift).wrapping_mul(P)
        })
    })
});

#[derive(Clone, Copy)]
pub(crate) struct SeedBlock {
    prefix: W<u64>,
    suffix: usize,
}

impl SeedBlock {
    pub(crate) fn new(base: [u8; 12]) -> Self {
        let word = W(u64::from_le_bytes(base[..8].try_into().unwrap()));
        let h = W(T + 12) ^ (W((word * W(Q)).0.rotate_left(31)) * W(P));
        let prefix = W(h.0.rotate_left(27)) * W(P) + W(S);
        let suffix = base[8..].iter().fold(0usize, |i, b| {
            i * 34 + ALPHABET.iter().position(|a| a == b).unwrap()
        });
        Self { prefix, suffix }
    }

    /// After a carry into the prefix, use the ordinary hash until the next
    /// work slice starts with its own prefix. This includes alphabet wrap.
    #[inline]
    pub(crate) fn at(&self, offset: usize) -> Option<u64> {
        let k = self.suffix + offset;
        if k >= PAIRS * PAIRS {
            return None;
        }
        let table = &*TERMS;
        Some(tail_hash(
            self.prefix.0,
            table[0][k / PAIRS],
            table[1][k % PAIRS],
        ))
    }
    pub(crate) fn remaining(self) -> usize {
        PAIRS * PAIRS - self.suffix
    }
    pub(crate) fn parts(self) -> (u64, usize) {
        (self.prefix.0, self.suffix)
    }
    /// The inner loop only needs a prefix, one high term and a contiguous
    /// low slice. One division per pair of changing digits, including wrap.
    pub(crate) fn rows(
        self,
        from: usize,
        len: usize,
        mut visit: impl FnMut(usize, u64, u64, &[u64]) -> bool,
    ) {
        assert!(from + len <= self.remaining());
        let table = &*TERMS;
        let mut pos = self.suffix + from;
        let end = pos + len;
        while pos < end {
            let row = pos / PAIRS;
            let col = pos - row * PAIRS;
            let count = (PAIRS - col).min(end - pos);
            if !visit(
                pos - self.suffix,
                self.prefix.0,
                table[0][row],
                &table[1][col..col + count],
            ) {
                break;
            }
            pos += count;
        }
    }
}

#[inline(always)]
pub(crate) fn tail_hash(prefix: u64, hi: u64, lo: u64) -> u64 {
    let h = prefix ^ hi.wrapping_add(lo);
    finish(W(h.rotate_left(23)) * W(Q) + W(R))
}

pub(crate) const GAMMA: u64 = 0x9e3779b97f4a7c15;
pub(crate) const MIX_A: u64 = 0xbf58476d1ce4e5b9;
pub(crate) const MIX_B: u64 = 0x94d049bb133111eb;
#[inline(always)]
pub(crate) fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(MIX_A);
    let y = (x ^ (x >> 27)).wrapping_mul(MIX_B);
    y ^ (y >> 31)
}
#[inline(always)]
pub(crate) fn roll(b: u64) -> u64 {
    b.wrapping_mul(5).rotate_left(7).wrapping_mul(9)
}

#[derive(Clone)]
pub struct Dice([u64; 4], bool);

/// The game's NextDouble discards the low eleven bits *before* scaling.
#[inline]
pub(crate) fn unit(word: u64) -> f64 {
    (word >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

#[inline]
pub(crate) fn rank(word: u64, n: usize) -> usize {
    debug_assert!(n > 0);
    (unit(word) * n as f64) as usize
}

#[inline]
pub(crate) fn rank_for(word: u64, n: usize, rounded: bool) -> usize {
    if rounded {
        rank(word, n)
    } else {
        ((word as u128 * n as u128) >> 64) as usize
    }
}

impl Dice {
    pub(crate) fn rounded(mut self, rounded: bool) -> Self {
        self.1 = rounded;
        self
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> [u64; 4] {
        self.0
    }

    pub fn new(mut seed: u64) -> Self {
        Self(
            std::array::from_fn(|_| {
                seed = seed.wrapping_add(GAMMA);
                mix(seed)
            }),
            false,
        )
    }

    pub fn stream(seed: u64, name: &str) -> Self {
        Self::new(seed.wrapping_add(hash(name)))
    }

    #[inline]
    pub fn draw(&mut self) -> u64 {
        let [a, b, c, d] = self.0;
        let result = roll(b);
        self.0 = [
            a ^ d ^ b,
            b ^ c ^ a,
            c ^ a ^ (b << 17),
            (d ^ b).rotate_left(45),
        ];
        result
    }

    pub fn index(&mut self, n: usize) -> usize {
        debug_assert!(n > 0);
        rank_for(self.draw(), n, self.1)
    }

    /// Draw from a pool with at most two earlier items from the same bucket.
    /// Remap the sampled rank past the removed positions in original order.
    /// A collision never consumes a second draw.
    pub fn excluding(&mut self, len: usize, bucket: usize, previous: &[(usize, usize)]) -> usize {
        debug_assert!(previous.len() <= 2);
        let (mut lower, mut higher) = (usize::MAX, usize::MAX);
        let mut available = len;
        for &(group, index) in previous {
            if group == bucket {
                available -= 1;
                higher = if lower == usize::MAX {
                    usize::MAX
                } else {
                    lower.max(index)
                };
                lower = lower.min(index);
            }
        }
        let mut index = self.index(available);
        index += usize::from(index >= lower);
        index + usize::from(index >= higher)
    }

    pub fn fraction(&mut self) -> f32 {
        let word = self.draw();
        if self.1 {
            unit(word) as f32
        } else {
            (word >> 40) as f32 / 16_777_216.
        }
    }

    pub fn skip(&mut self, n: usize) {
        for _ in 0..n {
            self.draw();
        }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            items.swap(last, self.index(last + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removing_two_positions_keeps_order_and_rng_consumption() {
        for size in 3..=16 {
            for a in 0..size {
                for b in 0..size {
                    if a == b {
                        continue;
                    }
                    let mut actual = Dice::new(17);
                    let mut expected = Dice::new(17);
                    for bucket in 0..3 {
                        for other in 0..3 {
                            let left: Vec<_> = (0..size)
                                .filter(|&v| !(bucket == 1 && v == a || bucket == other && v == b))
                                .collect();
                            assert_eq!(
                                actual.excluding(size, bucket, &[(1, a), (other, b)]),
                                left[expected.index(left.len())]
                            );
                        }
                    }
                    assert_eq!(actual.draw(), expected.draw());
                }
            }
        }
    }
    #[test]
    fn vectors() {
        assert_eq!(normalize(" oi12 ").unwrap(), "0112");
        assert!(normalize("种子").is_err());
        assert_eq!(hash("HELLO"), 6684859240357440526);
        assert_eq!(hash("up_front"), 1912476647679082112);
        assert_eq!(hash("treasure_room_relics"), 6791851140579503830);
        assert_eq!(Dice::new(1).draw(), 0xb3f2af6d0fc710c5);
    }
}
