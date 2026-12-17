//! SIMD versions of tail_hash + Draw::accepts. The returned bit order
//! follows the input slice, with the first offset in the low bit.
use super::Draw;
use crate::rng::{MIX_A, MIX_B, Q, R};
use std::arch::x86_64::*;
#[target_feature(enable = "avx512f,avx512dq")]
#[inline]
unsafe fn eight(h: u64, hi: u64, words: &[u64; 8], d: Draw) -> u32 {
    let v = |x: u64| _mm512_set1_epi64(x as i64);
    // SAFETY: words contains a full vector. loadu accepts unaligned input.
    let src = unsafe { _mm512_loadu_si512(words.as_ptr().cast()) };
    let a = _mm512_xor_si512(v(h), _mm512_add_epi64(v(hi), src));
    let mut x = _mm512_add_epi64(_mm512_mullo_epi64(_mm512_rol_epi64::<23>(a), v(Q)), v(R));
    x = _mm512_mullo_epi64(_mm512_xor_si512(x, _mm512_srli_epi64::<33>(x)), v(Q));
    x = _mm512_mullo_epi64(_mm512_xor_si512(x, _mm512_srli_epi64::<29>(x)), v(R));
    x = _mm512_add_epi64(_mm512_xor_si512(x, _mm512_srli_epi64::<32>(x)), v(d.shift));
    x = _mm512_mullo_epi64(_mm512_xor_si512(x, _mm512_srli_epi64::<30>(x)), v(MIX_A));
    x = _mm512_mullo_epi64(_mm512_xor_si512(x, _mm512_srli_epi64::<27>(x)), v(MIX_B));
    x = _mm512_xor_si512(x, _mm512_srli_epi64::<31>(x));
    x = _mm512_rol_epi64::<7>(_mm512_add_epi64(x, _mm512_slli_epi64::<2>(x)));
    x = _mm512_add_epi64(x, _mm512_slli_epi64::<3>(x));
    _mm512_cmplt_epu64_mask(_mm512_sub_epi64(x, v(d.lo)), v(d.size)) as u32
}
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn four(h: u64, hi: u64, words: &[u64; 4], d: Draw) -> u32 {
    let v = |x: u64| _mm256_set1_epi64x(x as i64);
    let mul = |x: __m256i, c: u64| {
        let ll = _mm256_mul_epu32(x, v(c));
        let lh = _mm256_mul_epu32(x, v(c >> 32));
        let hl = _mm256_mul_epu32(_mm256_srli_epi64::<32>(x), v(c));
        _mm256_add_epi64(ll, _mm256_slli_epi64::<32>(_mm256_add_epi64(lh, hl)))
    };
    // SAFETY: words contains a full vector. loadu accepts unaligned input.
    let src = unsafe { _mm256_loadu_si256(words.as_ptr().cast()) };
    let a = _mm256_xor_si256(v(h), _mm256_add_epi64(v(hi), src));
    let rot = _mm256_or_si256(_mm256_slli_epi64::<23>(a), _mm256_srli_epi64::<41>(a));
    let mut x = _mm256_add_epi64(mul(rot, Q), v(R));
    x = mul(_mm256_xor_si256(x, _mm256_srli_epi64::<33>(x)), Q);
    x = mul(_mm256_xor_si256(x, _mm256_srli_epi64::<29>(x)), R);
    x = _mm256_add_epi64(_mm256_xor_si256(x, _mm256_srli_epi64::<32>(x)), v(d.shift));
    x = mul(_mm256_xor_si256(x, _mm256_srli_epi64::<30>(x)), MIX_A);
    x = mul(_mm256_xor_si256(x, _mm256_srli_epi64::<27>(x)), MIX_B);
    x = _mm256_xor_si256(x, _mm256_srli_epi64::<31>(x));
    x = _mm256_add_epi64(x, _mm256_slli_epi64::<2>(x));
    x = _mm256_or_si256(_mm256_slli_epi64::<7>(x), _mm256_srli_epi64::<57>(x));
    x = _mm256_add_epi64(x, _mm256_slli_epi64::<3>(x));
    let sign = 1u64 << 63;
    let unsigned = _mm256_xor_si256(_mm256_sub_epi64(x, v(d.lo)), v(sign));
    _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpgt_epi64(
        v(d.size ^ sign),
        unsigned,
    ))) as u32
}

// Called only after testing the corresponding runtime CPU features.
#[target_feature(enable = "avx512f,avx512dq")]
pub(super) unsafe fn wide(h: u64, hi: u64, inputs: &[u64; 32], d: Draw) -> u32 {
    let mut mask = 0;
    for (i, v) in inputs.as_chunks::<8>().0.iter().enumerate() {
        // SAFETY: same feature set as this entry point.
        mask |= unsafe { eight(h, hi, v, d) } << (i * 8);
    }
    mask
}
#[target_feature(enable = "avx2")]
pub(super) unsafe fn narrow(h: u64, hi: u64, inputs: &[u64; 32], d: Draw) -> u32 {
    let mut mask = 0;
    for (i, v) in inputs.as_chunks::<4>().0.iter().enumerate() {
        // SAFETY: same feature set as this entry point.
        mask |= unsafe { four(h, hi, v, d) } << (i * 4);
    }
    mask
}

#[test]
fn native_lane_masks() {
    let mut rng = crate::rng::Dice::new(335);
    for n in [2, 9, 10] {
        for k in 0..n {
            let d = Draw::new("NEOW", 1, n, k, true).unwrap();
            for _ in 0..512 {
                let h = rng.draw();
                let hi = rng.draw();
                let inputs = std::array::from_fn(|_| rng.draw());
                let expect = inputs.iter().enumerate().fold(0u32, |mask, (i, &lo)| {
                    let hash = crate::rng::tail_hash(h, hi, lo);
                    mask | (u32::from(d.accepts(hash)) << i)
                });
                if is_x86_feature_detected!("avx2") {
                    assert_eq!(unsafe { narrow(h, hi, &inputs, d) }, expect);
                }
                if is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512dq") {
                    assert_eq!(unsafe { wide(h, hi, &inputs, d) }, expect);
                }
            }
        }
    }
}
