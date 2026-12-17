#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <cstring>
#include "../worker.hpp"

static const char source[] =
#include "shader.inc"
;

int main() {
    @autoreleasepool {
        id<MTLDevice> gpu=MTLCreateSystemDefaultDevice();
        if(!gpu) return 5;
        NSError *error=nil;
        id<MTLLibrary> library=[gpu newLibraryWithSource:[NSString stringWithUTF8String:source]
            options:nil error:&error];
        id<MTLFunction> kernel=[library newFunctionWithName:@"select_seeds"];
        if(!kernel) {
            NSLog(@"Cannot compile SpireLens Metal filter: %@",error);
            return 5;
        }
        id<MTLComputePipelineState> pipe=[gpu newComputePipelineStateWithFunction:kernel error:&error];
        id<MTLCommandQueue> queue=[gpu newCommandQueue];
        const auto table=spire::pairs();
        id<MTLBuffer> pairs=[gpu newBufferWithBytes:table.data() length:sizeof(table) options:MTLResourceStorageModeShared];
        id<MTLBuffer> bits=[gpu newBufferWithLength:1048576/8 options:MTLResourceStorageModeShared];
        if(!pipe || !queue || !pairs || !bits) return 5;
        return spire::serve([&](const spire::Job &job, spire::Bits &dst) -> bool {
            @autoreleasepool {
                const auto bytes=dst.size()*sizeof(Index);
                std::memset(bits.contents,0,bytes);
                id<MTLCommandBuffer> cmd=[queue commandBuffer];
                id<MTLComputeCommandEncoder> dispatch=[cmd computeCommandEncoder];
                if (!cmd || !dispatch) return false;
                [dispatch setComputePipelineState:pipe];
                [dispatch setBytes:job.data() length:sizeof(job) atIndex:0];
                [dispatch setBuffer:pairs offset:0 atIndex:1];
                [dispatch setBuffer:bits offset:0 atIndex:2];
                NSUInteger size=std::min<NSUInteger>(256,pipe.maxTotalThreadsPerThreadgroup);
                [dispatch dispatchThreadgroups:MTLSizeMake((job[4]+size-1)/size,1,1)
                       threadsPerThreadgroup:MTLSizeMake(size,1,1)];
                [dispatch endEncoding];
                [cmd commit];
                [cmd waitUntilCompleted];
                if (cmd.status!=MTLCommandBufferStatusCompleted) return false;
                std::memcpy(dst.data(),bits.contents,bytes);
                return true;
            }
        });
    }
}
