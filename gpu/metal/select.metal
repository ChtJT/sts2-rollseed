// filter.h is embedded directly before this kernel by build.sh.
using namespace metal;
kernel void select_seeds(constant ulong *job [[buffer(0)]],
                         constant ulong *pairs [[buffer(1)]],
                         device atomic_uint *out [[buffer(2)]],
                         uint i [[thread_position_in_grid]]) {
    if (i < job[4] && sl_filter(job,pairs,i)) {
        atomic_fetch_or_explicit(out + i/32,1u << (i%32),memory_order_relaxed);
    }
}
