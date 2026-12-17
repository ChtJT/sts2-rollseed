//! Numerical primitives. Overflow is part of the specification, including in debug builds.
use std::num::Wrapping as W;

pub const ALPHABET: &[u8; 34] = b"0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";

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
    let p = W(11400714785074694791u64);
    let q = W(14029467366897019727u64);
    let r = W(1609587929392839161u64);
    let s = W(9650029242287828579u64);
    let t = W(2870177450012600261u64);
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
    h = (h ^ (h >> 33)) * q;
    h = (h ^ (h >> 29)) * r;
    h.0 ^ (h.0 >> 32)
}

#[derive(Clone)]
pub struct Dice([u64; 4]);

impl Dice {
    pub fn new(mut seed: u64) -> Self {
        Self(std::array::from_fn(|_| {
            seed = seed.wrapping_add(0x9e3779b97f4a7c15);
            let x = (seed ^ (seed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            let y = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
            y ^ (y >> 31)
        }))
    }

    pub fn stream(seed: u64, name: &str) -> Self {
        Self::new(seed.wrapping_add(hash(name)))
    }

    #[inline]
    pub fn draw(&mut self) -> u64 {
        let [a, b, c, d] = self.0;
        let result = b.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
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
        ((self.draw() as u128 * n as u128) >> 64) as usize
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
        (self.draw() >> 40) as f32 / 16_777_216.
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
