#!/bin/sh
set -eu
cd "$(dirname "$0")"
dir=$(mktemp -d)
trap 'rm -f "$dir/shader.inc"; rmdir "$dir"' EXIT
{
    printf '%s\n' 'R"SPIRELENS('
    cat ../filter.h select.metal
    printf '%s\n' ')SPIRELENS"'
} > "$dir/shader.inc"
xcrun clang++ -O3 -fobjc-arc -std=c++17 -I "$dir" -framework Foundation -framework Metal main.mm -o spirelens-metal
