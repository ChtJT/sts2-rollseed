// Standalone CPU worker for protocol checks without an accelerator.
#include "worker.hpp"
int main() {
    const auto table=spire::pairs();
    return spire::serve([&](const spire::Job &job, spire::Bits &out){
        for (Index i=0; i<job[4]; ++i) {
            if (sl_filter(job.data(), table.data(), i)) out[i/32] |= Index(1) << (i%32);
        }
        return true;
    });
}
