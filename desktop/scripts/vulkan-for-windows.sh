#!/usr/bin/env bash
# Prints a folder with what the summary engine needs to be built for a Windows PC's graphics card on
# a Mac, making it first if needed: Vulkan's headers and shader compiler (both from Homebrew), and an
# import library naming the functions in Windows' own Vulkan loader, made from those headers.
set -euo pipefail

BREW="$(brew --prefix)"
SDK="${CHATTERLEAF_VULKAN_SDK:-$HOME/Developer/cargo-target/vulkan-sdk-win}"
HEADERS="$BREW/opt/vulkan-headers/include"
CORE="$HEADERS/vulkan/vulkan_core.h"
[ -f "$CORE" ] || { echo "Vulkan's headers are missing: brew install vulkan-headers" >&2; exit 1; }
[ -x "$BREW/bin/glslc" ] || { echo "The shader compiler is missing: brew install shaderc" >&2; exit 1; }

mkdir -p "$SDK/Bin" "$SDK/Lib"
ln -sfn "$HEADERS" "$SDK/Include"
ln -sfn "$BREW/bin/glslc" "$SDK/Bin/glslc"
if [ ! -s "$SDK/Lib/vulkan-1.lib" ] || [ "$CORE" -nt "$SDK/Lib/vulkan-1.lib" ]; then
  names="$(grep -oE 'VKAPI_CALL vk[A-Za-z0-9]+' "$CORE" | awk '{print $2}' | sort -u)"
  printf 'LIBRARY vulkan-1.dll\nEXPORTS\n%s\n' "$names" > "$SDK/Lib/vulkan-1.def"
  "$BREW/opt/llvm/bin/llvm-dlltool" -m i386:x86-64 -d "$SDK/Lib/vulkan-1.def" -l "$SDK/Lib/vulkan-1.lib"
fi
echo "$SDK"
