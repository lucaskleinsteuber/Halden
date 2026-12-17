#!/bin/sh
# ONNX Runtime for iOS, which runs the face models. Taken from Microsoft's package on NuGet,
# checked against its checksum and unpacked into ios/HaldenFaces/Vendor (not committed, 80 MB).
set -eu
version=1.31.1
checksum=6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a
vendor="$(cd "$(dirname "$0")" && pwd)/HaldenFaces/Vendor"

[ "$(cat "$vendor/version" 2>/dev/null)" = "$version" ] && exit 0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# A copy fetched before (by path) saves the download.
if [ -n "${HALDEN_ONNXRUNTIME_NUPKG:-}" ]; then
    cp "$HALDEN_ONNXRUNTIME_NUPKG" "$work/ort.nupkg"
else
    echo "Fetching ONNX Runtime $version (150 MB)…"
    curl -fsSL --retry 3 -o "$work/ort.nupkg" \
        "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/$version/microsoft.ml.onnxruntime.$version.nupkg"
fi
echo "$checksum  $work/ort.nupkg" | shasum -a 256 -c - >/dev/null
unzip -q "$work/ort.nupkg" runtimes/ios/native/onnxruntime.xcframework.zip LICENSE -d "$work"
unzip -q "$work/runtimes/ios/native/onnxruntime.xcframework.zip" -d "$work/framework"
mkdir -p "$vendor"
rm -rf "$vendor/onnxruntime.xcframework"
mv "$work/framework/onnxruntime.xcframework" "$vendor/"
mv "$work/LICENSE" "$vendor/LICENSE"
echo "$version" > "$vendor/version"
