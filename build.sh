#!/bin/bash
# Builds build/Kept.exe, and with "test" also build/tests.exe.
# Needs Rust with the target x86_64-pc-windows-gnu, and g++-mingw-w64-x86-64-posix.
set -e
cd "$(dirname "$0")"
T=x86_64-pc-windows-gnu
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix
export RUSTFLAGS="-C target-feature=+crt-static"
mkdir -p build
cargo build --release --target $T -p kept-opener
export KEPT_OPENER="$PWD/build/opener.exe"
cmp -s target/$T/release/opener.exe "$KEPT_OPENER" || cp target/$T/release/opener.exe "$KEPT_OPENER"
cargo build --release --target $T --bin Kept $([ "$1" = test ] && echo --bin tests)
cp target/$T/release/Kept.exe build/
if [ "$1" = test ]; then cp target/$T/release/tests.exe build/; fi
ls -la build/*.exe
