#pragma once
// Binary stdio. stdin and stdout are reserved for messages, diagnostics go to stderr.
#include <algorithm>
#include <array>
#include <cstdio>
#include <vector>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif
#include "filter.h"

namespace spire {
using Job = std::array<Word,32>;
using Table = std::array<Word,2 * 1156>;
using Bits = std::vector<Index>;
static_assert(sizeof(Word) == 8 && sizeof(Index) == 4, "Need fixed-width integers");
inline Table pairs() {
    const char alphabet[] = "0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    Table data{};
    for (Index i = 0; i < 1156; ++i) {
        const Word v = Word(alphabet[i/34]) | (Word(alphabet[i%34]) << 8);
        data[i] = v * 11400714785074694791ULL;
        data[i + 1156] = data[i] << 16;
    }
    return data;
}
inline bool valid(const Job &j) {
    if (j[0] != 0x31464c53 || j[1] > 0xffffffffUL ||
        j[3] >= 1336336 || j[4] == 0 || j[4] > 1048576 || j[3] + j[4] > 1336336 ||
        j[5] > 8 || j[6] > 8 || j[5] + j[6] > 8 || ! (j[5] + j[6])) return false;
    size_t p = 8;
    for (Index i=0; i<j[5]; ++i,p+=3) if (!j[p+2]) return false;
    for (Index i=0; i<j[6]; ++i,p+=3) {
        const Word n = j[p+1] & 255;
        const Word slots = (j[p+1] >> 8) & 7;
        if (j[p] > 37 || (i && j[p] < j[p-3]) || n < 2 || n > 64 ||
            slots == 0 || (j[p+1] >> 12) || (n<3 && slots>=4) ||
            !j[p+2] || (n < 64 && j[p+2] >> n)) return false;
    }
    return std::all_of(j.begin()+p, j.end(), [](Word v){return v==0;});
}

template<class Kernel>
int serve(Kernel kernel) {
#ifdef _WIN32
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
#endif
    const Index endian=1;
    if (*reinterpret_cast<const unsigned char*>(&endian)!=1) return 2;
    Job job{};
    for (;;) {
        const size_t got=std::fread(job.data(),1,sizeof(job),stdin);
        if (!got && std::feof(stdin)) return 0;
        if (got!=sizeof(job) || !valid(job)) return 2;
        Bits bits((job[4]+31)/32,0);
        const bool ok=kernel(job,bits);
        const Index header[]={0x314d4c53,Index(job[1]),Index(job[4]),Index(!ok)};
        if (std::fwrite(header,1,sizeof(header),stdout)!=sizeof(header)) return 3;
        if (ok && std::fwrite(bits.data(),sizeof(Index),bits.size(),stdout)!=bits.size()) return 3;
        if (std::fflush(stdout)!=0 || !ok) return 4;
    }
}
} // namespace spire
