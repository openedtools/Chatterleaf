#!/usr/bin/env bash
# Builds the Mac and Windows installers from the current commit and publishes them as the latest
# GitHub release. Each release has its own version number (set with
# `node frontend/scripts/lint/versions.mjs set 0.5.0` and committed first): the tag is v0.5.0, the
# release is titled "Chatterleaf 0.5.0", and the installers are named with it:
#   Chatterleaf-0.5.0-mac-arm64.dmg and Chatterleaf-0.5.0-windows-x64-setup.exe
# Copies with fixed names are attached too, so these links always fetch the newest build:
#   https://github.com/openedtools/Quire/releases/latest/download/Chatterleaf-mac-arm64.dmg
#   https://github.com/openedtools/Quire/releases/latest/download/Chatterleaf-windows-x64-setup.exe
# The release also carries FFmpeg's licence, its matching source code and build notes, because
# both installers bundle a GPL build of FFmpeg.
# Usage: frontend/scripts/release.sh [--windows-tested]   (set the flag after testing on the PC)
# To check the packaging steps without building or publishing (testing the script only; never for
# a real release, whose installers must be built from the commit it is tagged on):
#   QUIRE_SKIP_BUILD=1 QUIRE_DRY_RUN=1 frontend/scripts/release.sh
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
FFMPEG_SRC="${QUIRE_FFMPEG_SRC:-$HOME/Developer/cargo-target/ffmpeg-src}"
MAC_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/Developer/cargo-target/quire}"
WIN_TARGET_DIR="${QUIRE_WIN_TARGET_DIR:-$HOME/Developer/cargo-target/quire-win}"
WINDOWS_TESTED=no
[ "${1:-}" = "--windows-tested" ] && WINDOWS_TESTED=yes

cd "$REPO"
if [ -n "$(git status --porcelain)" ]; then
  echo "Commit or stash your changes first: a release is built from a commit." >&2
  exit 1
fi
commit="$(git rev-parse HEAD)"
short="$(git rev-parse --short HEAD)"
git fetch -q origin
if [ -z "$(git branch -r --contains "$commit")" ]; then
  echo "Push $short first: the release tag points at a commit on GitHub." >&2
  exit 1
fi
(cd frontend && node scripts/lint/versions.mjs)
version="$(node -p "require('./frontend/src-tauri/tauri.conf.json').version")"
tag="v$version"
# A version is released once: the number must be raised for a new release
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null || [ -n "$(git ls-remote --tags origin "refs/tags/$tag")" ]; then
  echo "Version $version is already released (tag $tag). Raise it first:" >&2
  echo "  node frontend/scripts/lint/versions.mjs set <new version>, then commit and push." >&2
  exit 1
fi
mac_name="Chatterleaf-$version-mac-arm64.dmg"
win_name="Chatterleaf-$version-windows-x64-setup.exe"
for f in ffmpeg-8.0.tar.xz ffmpeg-8.0.1.tar.xz; do
  [ -f "$FFMPEG_SRC/$f" ] || { echo "Missing $FFMPEG_SRC/$f (download it from https://ffmpeg.org/releases/)" >&2; exit 1; }
done

# Installed apps accept an update only when it is signed with this key (plan Phase U, UP2).
# The key and its password live outside the repository.
UPDATER_KEY="$HOME/.config/quire/updater.key"
UPDATER_PASS="$HOME/.config/quire/updater.pass"
[ -f "$UPDATER_KEY" ] && [ -f "$UPDATER_PASS" ] || { echo "Missing the update signing key ($UPDATER_KEY and $UPDATER_PASS). Make it once with frontend/scripts/updater-key.sh." >&2; exit 1; }
# The Tauri tool reads the key itself from this variable (its _PATH form is not honoured by this version)
TAURI_SIGNING_PRIVATE_KEY="$(cat "$UPDATER_KEY")"
export TAURI_SIGNING_PRIVATE_KEY
TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$UPDATER_PASS")"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD

BREW="$(brew --prefix)"
export PATH="$BREW/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
# Binaries must not carry this computer's home folder (it names the owner)
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
export CFLAGS="-ffile-prefix-map=$HOME=~" CXXFLAGS="-ffile-prefix-map=$HOME=~"
(cd frontend && node scripts/lint/privacy.mjs)

if [ -z "${QUIRE_SKIP_BUILD:-}" ]; then
  echo "== Mac build of $short"
  CARGO_TARGET_DIR="$MAC_TARGET_DIR" cargo build --release -p llama-helper --features metal
  mkdir -p frontend/src-tauri/binaries
  cp "$MAC_TARGET_DIR/release/llama-helper" frontend/src-tauri/binaries/llama-helper-aarch64-apple-darwin
  (cd frontend && pnpm install --frozen-lockfile && CARGO_TARGET_DIR="$MAC_TARGET_DIR" pnpm tauri:build)

  echo "== Windows build of $short"
  # RUSTFLAGS would override the Windows target flags (portable CPU, path remap) set by that script
  env -u RUSTFLAGS -u CXXFLAGS QUIRE_WIN_TARGET_DIR="$WIN_TARGET_DIR" frontend/scripts/build-windows-on-mac.sh
else
  echo "== Skipping the builds (QUIRE_SKIP_BUILD): using the installers already built"
fi

out="$HOME/Developer/cargo-target/release/$tag"
rm -rf "$out"
mkdir -p "$out"
# The installers of this version only: older builds can be left in the same folders
mac_built="$(ls "$MAC_TARGET_DIR"/release/bundle/dmg/Chatterleaf_"$version"_*.dmg 2>/dev/null | head -1)"
win_built="$(ls "$WIN_TARGET_DIR"/x86_64-pc-windows-msvc/release/bundle/nsis/Chatterleaf_"$version"_*-setup.exe 2>/dev/null | head -1)"
[ -n "$mac_built" ] && [ -n "$win_built" ] || { echo "No Chatterleaf $version installer found in the build folders (Mac: '$mac_built', Windows: '$win_built')." >&2; exit 1; }
cp "$mac_built" "$out/$mac_name"
cp "$win_built" "$out/$win_name"
# The update files: the Mac app packed as a tarball and the Windows installer itself, each with its signature
mac_update_name="Chatterleaf-$version-mac-arm64.app.tar.gz"
mac_update_built="$MAC_TARGET_DIR/release/bundle/macos/Chatterleaf.app.tar.gz"
[ -f "$mac_update_built" ] && [ -f "$mac_update_built.sig" ] && [ -f "$win_built.sig" ] || { echo "Missing the signed update files (is createUpdaterArtifacts on and the key set?): $mac_update_built(.sig), $win_built.sig" >&2; exit 1; }
cp "$mac_update_built" "$out/$mac_update_name"
cp "$mac_update_built.sig" "$out/$mac_update_name.sig"
cp "$win_built.sig" "$out/$win_name.sig"
# The fixed-name copies the "latest" links point at
cp "$out/$mac_name" "$out/Chatterleaf-mac-arm64.dmg"
cp "$out/$win_name" "$out/Chatterleaf-windows-x64-setup.exe"
cp "$FFMPEG_SRC/ffmpeg-8.0.tar.xz" "$out/ffmpeg-8.0-source.tar.xz"
cp "$FFMPEG_SRC/ffmpeg-8.0.1.tar.xz" "$out/ffmpeg-8.0.1-source.tar.xz"
tar -xJOf "$FFMPEG_SRC/ffmpeg-8.0.tar.xz" ffmpeg-8.0/COPYING.GPLv2 > "$out/FFMPEG-LICENSE-GPLv2.txt"
tar -xJOf "$FFMPEG_SRC/ffmpeg-8.0.1.tar.xz" ffmpeg-8.0.1/COPYING.GPLv3 > "$out/FFMPEG-LICENSE-GPLv3.txt"
mac_config="$(frontend/src-tauri/binaries/ffmpeg-aarch64-apple-darwin -version 2>&1 | grep '^configuration:' || true)"

# Refuse to publish an installer that still names this computer's home folder
leak_check="$(mktemp -d)"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$leak_check/mac" "$out/$mac_name"
mac_leaks="$(find "$leak_check/mac" -type f -perm +111 -exec strings {} \; 2>/dev/null | grep -c "$HOME" || true)"
hdiutil detach -quiet "$leak_check/mac"
7zz x -y -o"$leak_check/win" "$out/$win_name" >/dev/null
win_leaks="$(find "$leak_check/win" -type f \( -name '*.exe' -o -name '*.dll' \) -exec strings {} \; 2>/dev/null | grep -c "$HOME" || true)"
rm -rf "$leak_check"
if [ "$mac_leaks" != "0" ] || [ "$win_leaks" != "0" ]; then
  echo "Not publishing: the installers still contain this computer's home folder ($mac_leaks Mac, $win_leaks Windows)." >&2
  exit 1
fi

cat > "$out/FFMPEG-NOTICE.txt" <<EOF
FFmpeg in Chatterleaf

Chatterleaf runs FFmpeg as a separate program for audio conversion. Chatterleaf's own code is under the GNU
AGPL version 3; FFmpeg is not part of it and keeps its own licence. FFmpeg is a trademark of Fabrice Bellard.

Mac installer ($mac_name)
  FFmpeg 8.0, a third-party static build for Apple silicon, configured with --enable-gpl, so it is
  distributed under the GNU General Public License version 2 or later (FFMPEG-LICENSE-GPLv2.txt).
  Source code: ffmpeg-8.0-source.tar.xz (from https://ffmpeg.org/releases/).
  $mac_config

Windows installer ($win_name)
  FFmpeg 8.0.1, the "essentials" build from https://www.gyan.dev/ffmpeg/builds/, distributed under the
  GNU General Public License version 3 (FFMPEG-LICENSE-GPLv3.txt).
  Source code: ffmpeg-8.0.1-source.tar.xz (from https://ffmpeg.org/releases/).

Both builds link further open-source libraries (for example x264, x265, libvpx, opus, lame), listed in
the configuration above and on the builders' pages, whose source is published by each project. For
three years from this release, a copy of the complete corresponding source for either build is
available on request: open an issue at https://github.com/openedtools/Quire/issues.
EOF

(cd "$out" && shasum -a 256 "$mac_name" "$win_name" "$mac_update_name" Chatterleaf-mac-arm64.dmg Chatterleaf-windows-x64-setup.exe ffmpeg-8.0-source.tar.xz ffmpeg-8.0.1-source.tar.xz > SHA256SUMS.txt)

# The release before this one: tags are v0.5.0 and up; older ones were quire-v0.4.1-<commit>
previous="$(git tag --list 'v[0-9]*' 'quire-v*' --sort=-creatordate | head -1)"
# People see these in the update message. A release can say them in its own words
# (frontend/release-notes/<version>.md); otherwise they are the changes to this app alone, never
# those to the new desktop app beside it or the iPhone app
own_notes="frontend/release-notes/$version.md"
if [ -f "$own_notes" ]; then
  changes="$(cat "$own_notes")"
elif [ -n "$previous" ]; then
  changes="$(git log --no-merges --format='- %s' "$previous..$commit" -- frontend llama-helper Cargo.toml Cargo.lock)"
else
  changes="$(git log --format='- %s' -15 "$commit")"
fi
if [ "$WINDOWS_TESTED" = yes ]; then
  windows_line="The Windows installer is cross-built on a Mac and has been tested on Windows."
else
  windows_line="The Windows installer is cross-built on a Mac and has not been tested on Windows yet."
fi

cat > "$out/NOTES.md" <<EOF
**Chatterleaf $version**, built from commit $short on $(date -u +%Y-%m-%d).

**Downloads** (the version is in the file name and shows in Chatterleaf, in the sidebar's foot and under About)
- Mac (Apple silicon): $mac_name
- Windows (64-bit): $win_name

The same files without the version in the name (Chatterleaf-mac-arm64.dmg, Chatterleaf-windows-x64-setup.exe)
are attached so the "latest" download links stay the same from release to release.

From this version on, Chatterleaf can update itself: open About and press Check for updates (the first
install of this version is still by hand, and an update that Chatterleaf downloads itself shows no
security prompt).

Neither installer is code-signed. On a Mac, open Chatterleaf, choose Done, then in
System Settings, Privacy & Security, choose Open Anyway. On
Windows, choose More info, then Run anyway. $windows_line

For personal use only. Recording and transcription rules differ by
place: tell people when you record them and get a clear yes. This is not legal advice.

Chatterleaf runs FFmpeg as a separate program
under the GNU GPL; the FFmpeg licence, the matching source code and build notes are attached
(FFMPEG-NOTICE.txt). Checksums: SHA256SUMS.txt.

**Changes in this build**
$changes
EOF

# What an installed Chatterleaf fetches to learn there is a newer version
node frontend/scripts/make-latest-json.mjs "$version" "$out/NOTES.md" "$out/$mac_update_name" "$out/$mac_update_name.sig" "$out/$win_name" "$out/$win_name.sig" > "$out/latest.json"
if grep -q "$HOME" "$out/latest.json"; then echo "Not publishing: latest.json names this computer's home folder." >&2; exit 1; fi

if [ -n "${QUIRE_DRY_RUN:-}" ]; then
  echo "== Dry run: would publish $tag as \"Chatterleaf $version\" with:"
  ls -l "$out" | awk 'NR>1 {print "   " $5 "  " $9}'
  echo "Notes: $out/NOTES.md"
  exit 0
fi

echo "== Publishing $tag"
gh release create "$tag" --repo openedtools/Quire --target "$commit" --latest \
  --title "Chatterleaf $version" --notes-file "$out/NOTES.md" \
  "$out/$mac_name" "$out/$win_name" "$out/Chatterleaf-mac-arm64.dmg" "$out/Chatterleaf-windows-x64-setup.exe" "$out/SHA256SUMS.txt" \
  "$out/latest.json" "$out/$mac_update_name" "$out/$mac_update_name.sig" "$out/$win_name.sig" \
  "$out/FFMPEG-NOTICE.txt" "$out/FFMPEG-LICENSE-GPLv2.txt" "$out/FFMPEG-LICENSE-GPLv3.txt" \
  "$out/ffmpeg-8.0-source.tar.xz" "$out/ffmpeg-8.0.1-source.tar.xz"
git fetch -q --tags origin
echo
echo "Published: https://github.com/openedtools/Quire/releases/tag/$tag"
echo "Latest Mac link:     https://github.com/openedtools/Quire/releases/latest/download/Chatterleaf-mac-arm64.dmg"
echo "Latest Windows link: https://github.com/openedtools/Quire/releases/latest/download/Chatterleaf-windows-x64-setup.exe"
