//! Necessary first draws. The first output only depends on word 1 of
//! xoshiro256**, i.e. one SplitMix64 evaluation at offset + 2*GAMMA.
use crate::rng::{GAMMA, SeedBlock, hash, mix, roll, tail_hash};

#[cfg(target_arch = "x86_64")]
mod x86;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Draw {
    pub shift: u64,
    pub lo: u64,
    pub size: u64,
}
impl Draw {
    pub fn new(stream: &str, seat: u64, n: usize, k: usize, rounded: bool) -> Option<Self> {
        if n < 2 || k >= n {
            return None;
        }
        // Compile the binary64 cut once. A real product can round up to
        // an integer, so ceiling the exact rational is not equivalent. The
        // exclusive end of the last bucket deliberately wraps to zero.
        let edge = |i: usize| {
            if !rounded {
                return ((i as u128) << 64).div_ceil(n as u128) as u64;
            }
            let (mut low, mut high) = (0u64, 1u64 << 53);
            while low < high {
                let mid = low + (high - low) / 2;
                if crate::rng::rank(mid << 11, n) < i {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            low << 11
        };
        let lo = edge(k);
        Some(Self {
            shift: hash(stream)
                .wrapping_add(seat)
                .wrapping_add(GAMMA.wrapping_mul(2)),
            lo,
            size: edge(k + 1).wrapping_sub(lo),
        })
    }
    #[inline(always)]
    pub fn accepts(self, seed: u64) -> bool {
        roll(mix(seed.wrapping_add(self.shift))).wrapping_sub(self.lo) < self.size
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Backend(Arch);
#[derive(Default, Clone, Copy, Debug)]
enum Arch {
    #[default]
    Scalar,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    #[cfg(target_arch = "x86_64")]
    Avx512,
}
impl Backend {
    pub fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512dq") {
                return Self(Arch::Avx512);
            }
            if is_x86_feature_detected!("avx2") {
                return Self(Arch::Avx2);
            }
        }
        Self(Arch::Scalar)
    }

    /// Visit offsets in the same order as scalar enumeration and stop as
    /// soon as the consumer has enough matches, even inside a vector block.
    pub fn visit(
        self,
        block: SeedBlock,
        from: usize,
        len: usize,
        draw: Option<Draw>,
        mut accept: impl FnMut(usize, u64) -> bool,
    ) {
        block.rows(from, len, |offset, h, hi, row| {
            let Some(d) = draw else {
                return row
                    .iter()
                    .enumerate()
                    .all(|(i, &lo)| accept(offset + i, tail_hash(h, hi, lo)));
            };
            let mut i = 0;
            #[cfg(target_arch = "x86_64")]
            if !matches!(self.0, Arch::Scalar) {
                while let Some(chunk) = row[i..].first_chunk::<32>() {
                    // SAFETY: only detect() and the feature-checked tests select
                    // a SIMD variant. The typed chunk contains all 32 inputs.
                    let mut mask = unsafe {
                        match self.0 {
                            Arch::Avx512 => x86::wide(h, hi, chunk, d),
                            Arch::Avx2 => x86::narrow(h, hi, chunk, d),
                            Arch::Scalar => unreachable!(),
                        }
                    };
                    while mask != 0 {
                        let bit = mask.trailing_zeros() as usize;
                        if !accept(offset + i + bit, tail_hash(h, hi, chunk[bit])) {
                            return false;
                        }
                        mask &= mask - 1;
                    }
                    i += 32;
                }
            }
            while let Some(chunk) = row[i..].first_chunk::<4>() {
                let hashes = chunk.map(|v| tail_hash(h, hi, v));
                let yes = hashes.map(|seed| d.accepts(seed));
                for lane in 0..4 {
                    if yes[lane] && !accept(offset + i + lane, hashes[lane]) {
                        return false;
                    }
                }
                i += 4;
            }
            for (j, &v) in row[i..].iter().enumerate() {
                let seed = tail_hash(h, hi, v);
                if d.accepts(seed) && !accept(offset + i + j, seed) {
                    return false;
                }
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Dice;
    #[test]
    fn intervals_and_first_outputs_match_reference() {
        let mut rng = Dice::new(732);
        for rounded in [false, true] {
            for n in [2, 9, 10, 19, 32, 64] {
                for k in 0..n {
                    let d = Draw::new("NEOW", 2, n, k, rounded).unwrap();
                    let end = d.lo.wrapping_add(d.size);
                    for x in [
                        0,
                        u64::MAX,
                        d.lo,
                        d.lo.wrapping_sub(1),
                        end.wrapping_sub(1),
                        end,
                    ] {
                        assert_eq!(
                            x.wrapping_sub(d.lo) < d.size,
                            crate::rng::rank_for(x, n, rounded) == k
                        );
                    }
                    for _ in 0..1024 {
                        let seed = rng.draw();
                        assert_eq!(
                            d.accepts(seed),
                            Dice::stream(seed.wrapping_add(2), "NEOW")
                                .rounded(rounded)
                                .index(n)
                                == k
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn every_lane_and_partial_row_matches_scalar_scan() {
        let block = SeedBlock::new(*b"35M8X97P00Z1");
        let backends = [Backend::default(), Backend::detect()];
        for n in [2, 9, 10] {
            for k in 0..n {
                let draw = Draw::new("NEOW", 7, n, k, true);
                for (from, len) in [(0, 31), (1, 32), (15, 33), (1155, 2991), (10000, 8192)] {
                    let expected: Vec<_> = (from..from + len)
                        .filter_map(|idx| {
                            let seed = block.at(idx).unwrap();
                            (Dice::stream(seed.wrapping_add(7), "NEOW")
                                .rounded(true)
                                .index(n)
                                == k)
                                .then_some((idx, seed))
                        })
                        .collect();
                    for backend in backends {
                        let mut actual = Vec::new();
                        backend.visit(block, from, len, draw, |idx, seed| {
                            actual.push((idx, seed));
                            true
                        });
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
    }
}
