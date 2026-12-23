#!/usr/bin/env bash
# Builds the Windows installer on a Mac, from the current commit. A build made on a Windows PC stays
# the reference; this one cannot be run or tested here. Set-up and reasons are in CLAUDE.md.
#   desktop/scripts/build-windows-on-mac.sh [output folder]     (the Desktop when left out)
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$HOME/Desktop}"
WORK="${CHATTERLEAF_WIN_WORKTREE:-$HOME/Developer/chatterleaf-win}"
TARGET=x86_64-pc-windows-msvc
BREW="$(brew --prefix)"
XWIN="$HOME/Library/Caches/cargo-xwin/xwin"

export PATH="$BREW/opt/llvm/bin:$BREW/opt/lld/bin:$BREW/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CHATTERLEAF_WIN_TARGET_DIR:-$HOME/Developer/cargo-target/chatterleaf-win}"
# Runs on any 64-bit PC of the last fifteen years, with Microsoft's C++ runtime inside (a new PC does
# not have it), and carries no home folder (it names the owner)
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-cpu=x86-64-v2 -C target-feature=+crt-static --remap-path-prefix=$HOME=~"
# Parts made elsewhere ask for the runtime's separate files; the ones inside answer them. Tauri's own
# half-way setting (only vcruntime inside) is turned off, since it leaves out the maths functions
for lib in msvcrt msvcprt vcruntime ucrt; do
  CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS+=" -C link-arg=/NODEFAULTLIB:$lib.lib"
done
export STATIC_VCRUNTIME=false
export CL_FLAGS="/clang:-ffile-prefix-map=$HOME=~"
# Homebrew's Clang refuses pointer casts in llama.cpp that Microsoft's compiler accepts, and its
# libclang leaves whisper's settings empty, so the bindings are read with Xcode's
export CFLAGS="-Wno-incompatible-pointer-types"
export LIBCLANG_PATH=/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/lib
export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_msvc="--target=$TARGET -isystem $XWIN/crt/include -isystem $XWIN/sdk/include/ucrt -isystem $XWIN/sdk/include/um -isystem $XWIN/sdk/include/shared"
# The installer maker crashes without a UTF-8 locale
export LC_ALL=en_US.UTF-8 LANG=en_US.UTF-8

commit="$(git -C "$REPO" rev-parse --short HEAD)"
[ -d "$WORK" ] && git -C "$REPO" worktree remove --force "$WORK"
git -C "$REPO" worktree add --detach "$WORK" HEAD >/dev/null
export CMAKE_PROJECT_INCLUDE="$WORK/desktop/scripts/any-pc.cmake"
# The engines keep their CMake set-up between builds; started fresh, the settings above reach them
rm -rf "$CARGO_TARGET_DIR/$TARGET/release/build"/{llama-cpp-sys-2,whisper-rs-sys}-* 2>/dev/null || true

# whisper's build looks at the computer building, not the one built for, so on a Mac it always asks
# for the Mac's maths library. An empty one answers it; nothing in the Windows engine uses it
STAND_IN="$CARGO_TARGET_DIR/stand-in"
mkdir -p "$STAND_IN"
echo 'typedef int chatterleaf_nothing;' > "$STAND_IN/nothing.c"
clang --target="$TARGET" -c "$STAND_IN/nothing.c" -o "$STAND_IN/nothing.obj"
rm -f "$STAND_IN/ggml-blas.lib"
llvm-lib "/out:$STAND_IN/ggml-blas.lib" "$STAND_IN/nothing.obj"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="$CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS -L native=$STAND_IN"

"$WORK/desktop/scripts/get-ffmpeg.sh" windows
(cd "$WORK/desktop/model-runner" && cargo xwin build --release --target "$TARGET")
cp "$CARGO_TARGET_DIR/$TARGET/release/chatterleaf-model.exe" "$WORK/desktop/src-tauri/binaries/chatterleaf-model-$TARGET.exe"

# The same program for the graphics card, in a target folder of its own so neither build undoes the
# other. It needs the card's driver to start, so the ordinary one always ships beside it
CARD_TARGET="$CARGO_TARGET_DIR/graphics-card"
rm -rf "$CARD_TARGET/$TARGET/release/build"/llama-cpp-sys-2-* 2>/dev/null || true
VULKAN_SDK="$("$WORK/desktop/scripts/vulkan-for-windows.sh")"
(cd "$WORK/desktop/model-runner" && VULKAN_SDK="$VULKAN_SDK" CARGO_TARGET_DIR="$CARD_TARGET" cargo xwin build --release --features vulkan --target "$TARGET")
cp "$CARD_TARGET/$TARGET/release/chatterleaf-model.exe" "$WORK/desktop/src-tauri/binaries/chatterleaf-model-gpu-$TARGET.exe"

cd "$WORK/desktop"
bun install --frozen-lockfile
# The signing script needs PowerShell. Without the update key there is no update file either
programs='"externalBin":["binaries/ffmpeg","binaries/chatterleaf-model","binaries/chatterleaf-model-gpu"]'
settings="{\"bundle\":{$programs,\"windows\":{\"signCommand\":null}}}"
[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || settings="{\"bundle\":{$programs,\"createUpdaterArtifacts\":false,\"windows\":{\"signCommand\":null}}}"
bun tauri build --runner cargo-xwin --target "$TARGET" --bundles nsis --config src-tauri/tauri.release.conf.json --config "$settings"

version="$(node "$WORK/scripts/lint/versions.mjs" print)"
installer="$CARGO_TARGET_DIR/$TARGET/release/bundle/nsis/Chatterleaf_${version}_x64-setup.exe"
[ -f "$installer" ] || { echo "No installer at $installer" >&2; exit 1; }
node scripts/check-bundle.mjs --windows "$installer" "$version"
inside="$(7zz l "$installer")"
for program in ffmpeg chatterleaf-model chatterleaf-model-gpu; do
  grep -q "[[:space:]]$program\.exe" <<< "$inside" || { echo "The installer has no $program.exe" >&2; exit 1; }
done
# None of them may need Microsoft's runtime installed: a new PC would only show "MSVCP140.dll was not found"
unpacked="$(mktemp -d)"
7zz e -y "-o$unpacked" "$installer" '*.exe' -r >/dev/null
for program in quire chatterleaf-model chatterleaf-model-gpu; do
  if llvm-readobj --coff-imports "$unpacked/$program.exe" | grep -qiE 'Name: (msvcp|vcruntime|concrt|vcomp)'; then
    echo "$program.exe needs Microsoft's C++ runtime installed" >&2; exit 1
  fi
done
rm -rf "$unpacked"
mkdir -p "$OUT"
cp "$installer" "$OUT/Chatterleaf_${version}_x64-setup-$commit.exe"
[ -f "$installer.sig" ] && cp "$installer.sig" "$OUT/Chatterleaf_${version}_x64-setup-$commit.exe.sig"
echo "Windows installer: $OUT/Chatterleaf_${version}_x64-setup-$commit.exe"
