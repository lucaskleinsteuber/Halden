#!/bin/bash
# Builds halden-imagegen, the program the server runs for editing photos by text: Leejet's
# stable-diffusion.cpp (MIT), at a fixed version, for the processor only. The processor code is
# built in several variants (plain x86-64 up to AVX-512) and the right one is chosen when it
# runs, so it works on a Celeron as well as on a fast desktop processor.
#   packaging/imagegen.sh <folder>        (puts halden-imagegen and its libraries there)
set -euo pipefail
commit=f93d45bb33bccf15ccfd8df63202b63431c7dc83
folder=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git -C "$work" init -q src
git -C "$work/src" remote add origin https://github.com/leejet/stable-diffusion.cpp
git -C "$work/src" fetch -q --depth 1 origin "$commit"
git -C "$work/src" checkout -q FETCH_HEAD
git -C "$work/src" submodule update -q --init --recursive --depth 1
# x86: every variant, chosen when it runs. ARM: one plain build (Ubuntu 22.04's compiler doesn't
# know the newest ARM variants), which runs on any 64-bit ARM server.
variants=(-DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON)
if [ "$(uname -m)" = aarch64 ] || [ "$(uname -m)" = arm64 ]; then
  variants=(-DGGML_CPU_ARM_ARCH=armv8-a)
fi
cmake -S "$work/src" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
  -DBUILD_SHARED_LIBS=ON -DSD_BUILD_SHARED_GGML_LIB=ON -DGGML_NATIVE=OFF "${variants[@]}" \
  -DCMAKE_BUILD_RPATH='$ORIGIN' -DCMAKE_INSTALL_RPATH='$ORIGIN' >/dev/null
cmake --build "$work/build" --config Release -j "$(nproc 2>/dev/null || sysctl -n hw.ncpu)" --target sd-cli >/dev/null
mkdir -p "$folder"
install -m 755 "$work/build/bin/sd-cli" "$folder/halden-imagegen"
find "$work/build" -name '*.so' -exec install -m 644 {} "$folder/" \;
cp "$work/src/LICENSE" "$folder/LICENSE.stable-diffusion.cpp"
"$folder/halden-imagegen" --help >/dev/null
echo "halden-imagegen (stable-diffusion.cpp ${commit:0:7}) → $folder"
