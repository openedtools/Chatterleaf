#!/usr/bin/env bash
# Prints the path of a minimal Vulkan SDK folder for cross-building the Windows graphics-card
# summary engine on a Mac (plan Q4), creating it first if needed. llama.cpp's Vulkan build wants
# VULKAN_SDK with Include (headers), Bin/glslc (the shader compiler) and Lib/vulkan-1.lib (the
# import library for Windows' Vulkan loader). Headers and glslc come from Homebrew
# (`brew install shaderc vulkan-headers`); the import library is generated from the headers with
# llvm-dlltool. The folder lives outside the repository and holds no personal data.
set -euo pipefail

BREW="$(brew --prefix)"
SDK="${QUIRE_VULKAN_SDK:-$HOME/Developer/cargo-target/vulkan-sdk-win}"
HEADERS="$BREW/opt/vulkan-headers/include"
GLSLC="$BREW/bin/glslc"

[ -d "$HEADERS/vulkan" ] || { echo "Missing Vulkan headers: brew install vulkan-headers" >&2; exit 1; }
[ -x "$GLSLC" ] || { echo "Missing glslc: brew install shaderc" >&2; exit 1; }

mkdir -p "$SDK/Lib" "$SDK/Bin"
ln -sfn "$HEADERS" "$SDK/Include"
ln -sf "$GLSLC" "$SDK/Bin/glslc"
if [ ! -s "$SDK/Lib/vulkan-1.lib" ] || [ "$HEADERS/vulkan/vulkan_core.h" -nt "$SDK/Lib/vulkan-1.lib" ]; then
  {
    echo "LIBRARY vulkan-1.dll"
    echo "EXPORTS"
    grep -oE 'VKAPI_CALL vk[A-Za-z0-9]+\(' "$HEADERS/vulkan/vulkan_core.h" | sed -E 's/VKAPI_CALL (vk[A-Za-z0-9]+)\(/\1/' | sort -u
  } > "$SDK/Lib/vulkan-1.def"
  "$BREW/opt/llvm/bin/llvm-dlltool" -m i386:x86-64 -d "$SDK/Lib/vulkan-1.def" -l "$SDK/Lib/vulkan-1.lib"
fi
echo "$SDK"
