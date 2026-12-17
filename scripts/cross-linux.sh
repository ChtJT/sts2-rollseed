#!/bin/sh
# For the Linux development host, using preinstalled official LLVM-MinGW and Zig.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
MINGW=${MINGW:-"$PWD/.tools/llvm-mingw-20261215-ucrt-ubuntu-22.04-x86_64"}
ZIG=${ZIG:-"$PWD/.tools/zig-x86_64-linux-0.14.1"}
export PATH="$MINGW/bin:$PATH"
test -f "$ZIG/lib/libc/darwin/libSystem.tbd"
test -f "$MINGW/x86_64-w64-mingw32/lib/libunwind.a"
mkdir -p .tools/static
ln -sf "$MINGW/x86_64-w64-mingw32/lib/libunwind.a" .tools/static/libunwind.a
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-L native=$PWD/.tools/static -C link-arg=-static -C target-feature=+crt-static"
cargo build --release --locked --target x86_64-pc-windows-gnullvm
exe=target/x86_64-pc-windows-gnullvm/release/spirelens.exe
llvm-objdump -p "$exe" > .tools/windows-headers.txt
if grep -i 'DLL Name:.*libunwind' .tools/windows-headers.txt; then
    echo "Unexpected external runtime dependency" >&2
    exit 1
fi
export SDKROOT="$ZIG/lib/libc/darwin"
export MACOSX_DEPLOYMENT_TARGET=11.0
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="-C linker-flavor=ld64.lld -C linker=$PWD/scripts/mac-link.py -L native=$SDKROOT"
export CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS="$CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS"
cargo build --locked --release --target aarch64-apple-darwin --target x86_64-apple-darwin
for arch in aarch64 x86_64; do
    llvm-objdump --macho --dylibs-used "target/$arch-apple-darwin/release/spirelens"
done
