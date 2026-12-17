#include <cuda_runtime.h>
#include "../worker.hpp"

__global__ void select_seeds(const Word *job,const Word *pairs,Index *out) {
    const Index i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < job[4] && sl_filter(job,pairs,i))
        atomicOr(out + i / 32, Index(1) << (i%32));
}

namespace {
struct Device {
    Word *params = nullptr, *pairs = nullptr;
    Index *bits = nullptr;
    bool init() {
        const auto table=spire::pairs();
        return cudaMalloc(&params,sizeof(spire::Job))==cudaSuccess &&
            cudaMalloc(&pairs,sizeof(table))==cudaSuccess &&
            cudaMalloc(&bits,1048576/8)==cudaSuccess &&
            cudaMemcpy(pairs,table.data(),sizeof(table),cudaMemcpyHostToDevice)==cudaSuccess;
    }
    bool run(const spire::Job &job, spire::Bits &dst) {
        const auto bytes=dst.size()*sizeof(Index);
        if (cudaMemcpy(params,job.data(),sizeof(job),cudaMemcpyHostToDevice)!=cudaSuccess ||
            cudaMemset(bits,0,bytes)!=cudaSuccess) return false;
        select_seeds<<<unsigned((job[4]+255)/256),256>>>(params,pairs,bits);
        return cudaGetLastError()==cudaSuccess &&
            cudaDeviceSynchronize()==cudaSuccess &&
            cudaMemcpy(dst.data(),bits,bytes,cudaMemcpyDeviceToHost)==cudaSuccess;
    }
    ~Device(){
        if(bits) cudaFree(bits);
        if(params) cudaFree(params);
        if(pairs) cudaFree(pairs);
    }
};
}
int main() {
    Device gpu;
    if(!gpu.init()) return 5;
    return spire::serve([&](const spire::Job &job, spire::Bits &out) {return gpu.run(job,out);});
}
