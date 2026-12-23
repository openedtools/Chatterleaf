#!/usr/bin/env bash
# Puts the FFmpeg program that ships beside the app where a build looks for it, and prints its path.
# Both files come from this repository's own `ffmpeg-8.0.1` release and are checked against the
# checksums below, the program itself included.
#   desktop/scripts/get-ffmpeg.sh mac|windows
set -euo pipefail

case "${1:-}" in
  mac)
    archive=ffmpeg80arm.zip program=ffmpeg name=ffmpeg-aarch64-apple-darwin
    archive_sum=0d4efcaf6a098430a708e0af694a84792938921fa126162787ae98c6151d7a95
    program_sum=77d2c853f431318d55ec02676d9b2f185ebfdddb9f7677a251fbe453affe025a ;;
  windows)
    archive=ffmpeg-8.0.1-essentials_build.zip program=ffmpeg.exe name=ffmpeg-x86_64-pc-windows-msvc.exe
    archive_sum=e2aaeaa0fdbc397d4794828086424d4aaa2102cef1fb6874f6ffd29c0b88b673
    program_sum=5af82a0d4fe2b9eae211b967332ea97edfc51c6b328ca35b827e73eac560dc0d ;;
  *) echo "Usage: desktop/scripts/get-ffmpeg.sh mac|windows" >&2; exit 2 ;;
esac

folder="$(cd "$(dirname "$0")/.." && pwd)/src-tauri/binaries"
is() { [ -f "$2" ] && [ "$(shasum -a 256 "$2" | cut -d' ' -f1)" = "$1" ]; }

if ! is "$program_sum" "$folder/$name"; then
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  curl -fsSL --retry 5 --retry-all-errors --retry-delay 5 -o "$work/$archive" "https://github.com/openedtools/Chatterleaf/releases/download/ffmpeg-8.0.1/$archive"
  is "$archive_sum" "$work/$archive" || { echo "$archive is not the file expected; nothing was kept." >&2; exit 1; }
  unzip -qj "$work/$archive" "*$program" -d "$work/out"
  is "$program_sum" "$work/out/$program" || { echo "The FFmpeg inside $archive is not the one expected; nothing was kept." >&2; exit 1; }
  mkdir -p "$folder"
  chmod +x "$work/out/$program"
  mv "$work/out/$program" "$folder/$name"
fi
echo "$folder/$name"
