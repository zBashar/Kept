#!/bin/bash
# Builds build/<name>.exe, and with "test" also build/tests.exe. Needs only g++-mingw-w64-x86-64-posix.
set -e
cd "$(dirname "$0")"
mkdir -p build
X=x86_64-w64-mingw32
NAME=$(sed -n 's/#define APP_NAME "\(.*\)"/\1/p' src/version.h)
$X-windres -c 65001 -Isrc -Ires res/app.rc -O coff -o build/res.o
FLAGS="-std=c++20 -Os -municode -D_WIN32_WINNT=0x0A00 -DNTDDI_VERSION=0x0A000007 -DUNICODE -D_UNICODE -ffunction-sections -fdata-sections -Wall -Wno-unknown-pragmas -Wno-missing-field-initializers -Wno-cast-function-type"
LIBS="-static -s -Wl,--gc-sections -ld2d1 -ldwrite -ldwmapi -lole32 -loleaut32 -luuid -lshell32 -lshlwapi -lcomctl32 -luxtheme -lgdi32 -ladvapi32 -lwinhttp -lbcrypt"
# Only what changed. A changed header rebuilds everything.
for f in src/*.cpp; do
  o=build/$(basename "$f" .cpp).o
  [ -f "$o" ] && [ -z "$(find "$f" src/*.h build.sh -newer "$o")" ] || echo "$X-g++-posix $FLAGS -c $f -o $o"
done | xargs -r -P "$(nproc)" -I{} sh -c "{}"
OBJECTS=$(ls src/*.cpp | grep -v main.cpp | sed 's|src/\(.*\)\.cpp|build/\1.o|')
$X-g++-posix -municode -mwindows build/main.o $OBJECTS build/res.o -o "build/$NAME.exe" $LIBS
if [ "$1" = test ]; then
  $X-g++-posix $FLAGS -Isrc tests/tests.cpp $OBJECTS build/res.o -municode -mconsole -o build/tests.exe $LIBS
fi
ls -la build/*.exe
