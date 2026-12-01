#!/bin/bash
# Fetches the official ONNX Runtime library (Microsoft's NuGet package, built for glibc 2.28, so
# it runs on Ubuntu 20.04 and newer) and puts it into a folder:
#   packaging/onnxruntime.sh <linux-x64|linux-arm64|osx-arm64> <folder>
# The version and its checksum are fixed here; the server loads the library when it first runs
# a model (it looks in ../lib/halden next to the program, see server/src/ai/onnx.rs).
set -euo pipefail
version=1.31.1
sha256=6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a
platform=$1
folder=$2
case $platform in
  linux-x64 | linux-arm64) name=libonnxruntime.so ;;
  osx-arm64) name=libonnxruntime.dylib ;;
  *) echo "unknown platform $platform" >&2; exit 1 ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 5 -o "$work/ort.nupkg" \
  "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/$version/microsoft.ml.onnxruntime.$version.nupkg"
if command -v sha256sum >/dev/null; then
  actual=$(sha256sum "$work/ort.nupkg" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$work/ort.nupkg" | cut -d' ' -f1)
fi
[ "$actual" = "$sha256" ] || { echo "ONNX Runtime package: wrong checksum ($actual)" >&2; exit 1; }
unzip -p "$work/ort.nupkg" "runtimes/$platform/native/$name" > "$work/$name"
[ -s "$work/$name" ] || { echo "ONNX Runtime package: $name for $platform is missing" >&2; exit 1; }
mkdir -p "$folder"
install -m 644 "$work/$name" "$folder/$name"
echo "ONNX Runtime $version → $folder/$name"
