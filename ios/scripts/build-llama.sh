#!/bin/bash
# Builds llama.cpp, which runs the built-in summary model, as ios/Frameworks/llama.xcframework.
# Run it once before xcodegen (testflight.sh does it when the result is missing or out of date).
#
# The source is the one the desktop app's model program is built from: the llama-cpp-sys-2 crate
# named in desktop/model-runner/Cargo.lock, taken from Cargo's own download folder and checked
# against the SHA-256 written there. Nothing is downloaded here; when the crate is missing,
# `cargo fetch --locked` in desktop/model-runner gets it. The result is never committed.
#
# Usage: ios/scripts/build-llama.sh             for iPhone, iPad and the simulator (Apple silicon)
#        ios/scripts/build-llama.sh --with-mac  and for the Mac, to time the model without a device
#        ios/scripts/build-llama.sh --if-needed only when the result is missing or out of date
# QUIRE_BUILD_DIR: where build output goes. QUIRE_JOBS: how many at once (4).
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
lock="$here/../desktop/model-runner/Cargo.lock"
work="${QUIRE_BUILD_DIR:-$HOME/Developer/cargo-target}/ios-llama"
out="$here/Frameworks/llama.xcframework"
jobs="${QUIRE_JOBS:-4}"
slices=(iphoneos iphonesimulator)
only_if_needed=0
for option in "$@"; do
  case "$option" in
    --with-mac) slices+=(macosx) ;;
    --if-needed) only_if_needed=1 ;;
    *) echo "Unknown option: $option (see the top of this script)." >&2; exit 1 ;;
  esac
done

version="$(awk '/^name = "llama-cpp-sys-2"$/ {found=1} found && /^version/ {gsub(/"/,"",$3); print $3; exit}' "$lock")"
checksum="$(awk '/^name = "llama-cpp-sys-2"$/ {found=1} found && /^checksum/ {gsub(/"/,"",$3); print $3; exit}' "$lock")"
stamp="$version $(shasum -a 256 "$0" | cut -d' ' -f1)"
if [[ $only_if_needed == 1 && -d "$out" && "$(cat "$here/Frameworks/llama.version" 2>/dev/null)" == "$stamp" ]]; then
  echo "llama.cpp ($version) is already built"
  exit 0
fi

crate="$(ls "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/"llama-cpp-sys-2-$version.crate" 2>/dev/null | head -1 || true)"
[[ -n "$crate" ]] || { echo "llama-cpp-sys-2 $version is not on this Mac. Run: cd desktop/model-runner && cargo fetch --locked" >&2; exit 1; }
[[ "$(shasum -a 256 "$crate" | cut -d' ' -f1)" == "$checksum" ]] || { echo "$(basename "$crate") does not match desktop/model-runner/Cargo.lock, so it is not used." >&2; exit 1; }

mkdir -p "$work"
source="$work/llama-cpp-sys-2-$version/llama.cpp"
[[ -f "$source/CMakeLists.txt" ]] || tar -xzf "$crate" -C "$work"

headers="$work/headers"
rm -rf "$headers" && mkdir -p "$headers"
cp "$source"/include/llama.h "$source"/ggml/include/{ggml,ggml-alloc,ggml-backend,ggml-cpu,ggml-opt,gguf}.h "$headers/"
cat > "$headers/module.modulemap" <<'MAP'
module llama {
    header "llama.h"
    link "c++"
    link framework "Accelerate"
    link framework "Foundation"
    link framework "Metal"
    link framework "MetalKit"
    export *
}
MAP

parts=()
for sdk in "${slices[@]}"; do
  build="$work/$version-$sdk"
  system=(-DCMAKE_SYSTEM_NAME=iOS -DCMAKE_OSX_DEPLOYMENT_TARGET=26.0)
  [[ $sdk == macosx ]] && system=(-DCMAKE_OSX_DEPLOYMENT_TARGET=15.0)
  extras=()
  # The simulator has no graphics processor llama.cpp can use; every Apple silicon Mac has these
  [[ $sdk == iphonesimulator ]] && extras=(-DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16)
  echo "Building llama.cpp $version for $sdk"
  # No processor extras beyond what every arm64 iPhone and iPad with iOS 26 has: the graphics
  # processor does the work, and an A12 stops an app that uses A13 instructions
  {
    cmake -S "$source" -B "$build" "${system[@]}" -DCMAKE_OSX_SYSROOT="$sdk" -DCMAKE_OSX_ARCHITECTURES=arm64 \
      -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DCMAKE_C_FLAGS="-fvisibility=hidden" -DCMAKE_CXX_FLAGS="-fvisibility=hidden" \
      -DGGML_NATIVE=OFF -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON -DGGML_METAL_USE_BF16=ON -DGGML_BLAS=OFF \
      -DGGML_ACCELERATE=ON -DGGML_OPENMP=OFF -DGGML_LLAMAFILE=OFF \
      -DLLAMA_BUILD_COMMON=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_TOOLS=OFF -DLLAMA_BUILD_SERVER=OFF -DLLAMA_OPENSSL=OFF ${extras[@]+"${extras[@]}"}
    nice cmake --build "$build" --target llama -j "$jobs"
  } > "$work/$sdk.log" 2>&1 || { grep -E "error" "$work/$sdk.log" | head -20 >&2; echo "The build failed; full log: $work/$sdk.log" >&2; exit 1; }
  mkdir -p "$build/one"
  libtool -static -no_warning_for_no_symbols -o "$build/one/libllama.a" $(find "$build" -name '*.a' -not -path '*/one/*')
  parts+=(-library "$build/one/libllama.a" -headers "$headers")
done

rm -rf "$out"
mkdir -p "$here/Frameworks"
xcodebuild -create-xcframework "${parts[@]}" -output "$out" > /dev/null
echo "$stamp" > "$here/Frameworks/llama.version"
echo "Made $out"
