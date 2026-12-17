#!/usr/bin/env python3
"""Link this project's Darwin targets on an x86-64 Linux host.

Zig provides a unified libSystem stub. Do not request separate libc/libm
stubs or the unused iconv dependency. Any unresolved import still fails.
"""
import os
import subprocess
import sys

root = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
linker = root + "/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
args = [arg for arg in sys.argv[1:] if arg not in {"-lm", "-lc", "-liconv"}]
os.execv(linker, [linker, *args])
