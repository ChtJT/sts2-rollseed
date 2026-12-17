// SpireLens worker protocol 1. Shared by Metal, CUDA and the CPU wire test.
// All arithmetic is unsigned and wraps at 64 bits. No fast math is needed.
#if defined(__METAL_VERSION__)
#include <metal_stdlib>
typedef ulong Word;
typedef uint Index;
#define SL_FN inline
#define SL_WORDS constant Word *
#else
#include <stdint.h>
typedef uint64_t Word;
typedef uint32_t Index;
#define SL_WORDS const Word *
#if defined(__CUDACC__)
#define SL_FN __host__ __device__ __forceinline__
#else
#define SL_FN inline
#endif
#endif

SL_FN Word sl_rot(Word x, Index n) { return (x << n) | (x >> (64 - n)); }
SL_FN Word sl_mix(Word x) {
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9UL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebUL;
    return x ^ (x >> 31);
}
SL_FN Word sl_roll(Word x) { return sl_rot(x * 5, 7) * 9; }
// n is at most 64. Taking the upper bits in two steps avoids 128-bit types.
SL_FN Index sl_index(Word x, Index n, bool rounded) {
    if (rounded) {
        // Binary64 multiplication may round to the next integer. The
        // half-ulp just below that integer, in units of 2^-53, is the
        // largest power of two <= q. Exact ties round up to an even value.
        const Word p = (x >> 11) * n;
        const Index q = Index(p >> 53);
        const Index half_step = q >= 32 ? 32 : q >= 16 ? 16 : q >= 8 ? 8 :
                                q >= 4 ? 4 : q >= 2 ? 2 : q;
        return Index((p + half_step) >> 53);
    }
    return Index((((x >> 32) * n) + (((x & 0xffffffffUL) * n) >> 32)) >> 32);
}
SL_FN Word sl_tail(Word prefix, Word sum) {
    const Word q = 14029467366897019727UL, r = 1609587929392839161UL;
    Word h = sl_rot(prefix ^ sum, 23) * q + r;
    h = (h ^ (h >> 33)) * q;
    h = (h ^ (h >> 29)) * r;
    return h ^ (h >> 32);
}
SL_FN bool sl_filter(SL_WORDS job, SL_WORDS table, Index offset) {
    const Index digit = Index(job[3]) + offset;
    const Word seed = sl_tail(job[2], table[digit / 1156] + table[1156 + digit % 1156]);
    Index p = 8;
    for (Index test = 0; test < job[5]; ++test, p += 3) {
        const Word value = sl_roll(sl_mix(seed + job[p]));
        if (value - job[p + 1] >= job[p + 2]) return false;
    }
    if (!job[6]) return true;
    const Word step = 0x9e3779b97f4a7c15UL;
    const Word parent = seed + job[7];
    Word a = sl_mix(parent + step), b = sl_mix(parent + step * 2);
    Word c = sl_mix(parent + step * 3), d = sl_mix(parent + step * 4);
    Word child = 0;
    Index next = 0;
    for (Index test = 0; test < job[6]; ++test, p += 3) {
        while (next <= job[p]) {
            child = sl_roll(b);
            const Word u = a ^ c, v = d ^ b;
            a ^= v;
            c = u ^ (b << 17);
            b ^= u;
            d = sl_rot(v, 45);
            ++next;
        }
        const Index n = Index(job[p + 1] & 255);
        const Index slots = Index((job[p + 1] >> 8) & 7);
        const bool rounded = (job[p + 1] & 2048) != 0;
        const Word mask = job[p + 2];
        const Word y = sl_mix(child + step * 2);
        const Index i = sl_index(sl_roll(y), n, rounded);
        if ((slots & 1) && ((mask >> i) & 1)) continue;
        if (slots == 1) return false;
        const Word x = sl_mix(child + step);
        const Word z = y ^ x ^ sl_mix(child + step * 3);
        const Index j = sl_index(sl_roll(z), n - 1, rounded);
        if ((slots & 2) && ((mask >> (j == i ? n - 1 : j)) & 1)) continue;
        if (!(slots & 4)) return false;
        const Word third = x ^ sl_mix(child + step * 4) ^ (y << 17);
        const Index k = sl_index(sl_roll(third), n - 2, rounded);
        const Index before = k == j ? n - 2 : k;
        if (!((mask >> (before == i ? n - 1 : before)) & 1)) return false;
    }
    return true;
}
#undef SL_FN
#undef SL_WORDS
