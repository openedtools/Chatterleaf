#!/usr/bin/env bash
# Releases the new desktop app (plan AE6) the way frontend/scripts/release.sh releases the earlier
# one, so installed copies of the earlier app update to it: the same version number (both apps
# carry it; raise it with `node frontend/scripts/lint/versions.mjs set 0.15.0`), tag v<version>,
# title "Chatterleaf <version>", the same installer names and fixed-name "latest" copies, the
# signed update files and latest.json on the same release address, and FFmpeg's licence, source
# and notice.
#
# It does nothing unless asked: without --publish it is a dry run, which checks what it can
# without the network, builds nothing, publishes nothing, and prints every step it would take.
#   desktop/scripts/release.sh                 dry run (the default)
#   desktop/scripts/release.sh --publish [--windows-tested]
# A real release needs the owner's yes (plan AE6: after a week of his own meetings on the test
# build), the update signing key, a Windows installer built and signed on the PC
# (CHATTERLEAF_WIN_INSTALLER and its .sig beside it), and FFmpeg's sources.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
DESKTOP="$REPO/desktop"
PUBLISH=no
WINDOWS_TESTED=no
for arg in "$@"; do
  case "$arg" in
    --publish) PUBLISH=yes ;;
    --windows-tested) WINDOWS_TESTED=yes ;;
    --dry-run) PUBLISH=no ;;
    *) echo "Unknown option: $arg (use --publish, --windows-tested or --dry-run)" >&2; exit 2 ;;
  esac
done

TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/Developer/cargo-target/chatterleaf-desktop}"
FFMPEG_SRC="${CHATTERLEAF_FFMPEG_SRC:-$HOME/Developer/cargo-target/ffmpeg-src}"
# The FFmpeg program bundled beside the app: a GPL build for Apple silicon (the earlier app's)
FFMPEG_BIN="${CHATTERLEAF_FFMPEG_BIN:-$REPO/frontend/src-tauri/binaries/ffmpeg-aarch64-apple-darwin}"
# The one FFmpeg program that was looked at and may go into a release
FFMPEG_SHA256=77d2c853f431318d55ec02676d9b2f185ebfdddb9f7677a251fbe453affe025a
WIN_INSTALLER="${CHATTERLEAF_WIN_INSTALLER:-}"
WIN_SHOWN="${WIN_INSTALLER:-<the Windows installer>}"
OUT_ROOT="${CHATTERLEAF_RELEASE_OUT:-$HOME/Developer/cargo-target/release}"
UPDATER_KEY="$HOME/.config/quire/updater.key"
UPDATER_PASS="$HOME/.config/quire/updater.pass"
TRIPLE=aarch64-apple-darwin

problems=0
say() { echo "$@"; }
# A check that fails: the dry run notes it and goes on, a real release stops
refuse() {
  if [ "$PUBLISH" = yes ]; then
    echo "Not releasing: $*" >&2
    exit 1
  fi
  echo "   would stop here: $*"
  problems=$((problems + 1))
}
# A step that changes something: printed in a dry run, run in a real release
step() {
  if [ "$PUBLISH" = yes ]; then
    "$@"
  else
    echo "   would run: $*"
  fi
}

cd "$REPO"
if [ "$PUBLISH" = yes ]; then say "== Releasing the new desktop app"; else say "== Dry run: nothing is built or published (pass --publish for a real release)"; fi

say "== The commit"
[ -z "$(git status --porcelain)" ] || refuse "the working tree has changes; a release is built from a commit"
commit="$(git rev-parse HEAD)"
short="$(git rev-parse --short HEAD)"
if [ "$PUBLISH" = yes ]; then
  git fetch -q origin
  [ -n "$(git branch -r --contains "$commit")" ] || refuse "push $short first: the tag points at a commit on GitHub"
else
  say "   would check that $short is pushed (git fetch, then git branch -r --contains)"
fi

say "== The version (both apps carry one number)"
version="$(node frontend/scripts/lint/versions.mjs print)" || { echo "Not releasing: the versions disagree (node frontend/scripts/lint/versions.mjs)." >&2; exit 1; }
tag="v$version"
say "   version $version, tag $tag, title \"Chatterleaf $version\""
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  refuse "version $version is already released (tag $tag); raise it with node frontend/scripts/lint/versions.mjs set <version>"
fi
if [ "$PUBLISH" = yes ]; then
  [ -z "$(git ls-remote --tags origin "refs/tags/$tag")" ] || refuse "version $version is already released on GitHub (tag $tag)"
else
  say "   would check GitHub has no tag $tag (git ls-remote)"
fi
mac_name="Chatterleaf-$version-mac-arm64.dmg"
win_name="Chatterleaf-$version-windows-x64-setup.exe"
mac_update_name="Chatterleaf-$version-mac-arm64.app.tar.gz"

say "== What the release needs"
for f in ffmpeg-8.0.tar.xz ffmpeg-8.0.1.tar.xz; do
  [ -f "$FFMPEG_SRC/$f" ] || refuse "missing FFmpeg's source $FFMPEG_SRC/$f (from https://ffmpeg.org/releases/)"
done
[ -x "$FFMPEG_BIN" ] || refuse "missing the FFmpeg program to bundle ($FFMPEG_BIN; set CHATTERLEAF_FFMPEG_BIN)"
if [ "$PUBLISH" = yes ]; then
  [ "$(shasum -a 256 "$FFMPEG_BIN" | cut -d' ' -f1)" = "$FFMPEG_SHA256" ] || refuse "the FFmpeg program to bundle is not the one that was checked ($FFMPEG_BIN)"
else
  say "   would check that FFmpeg is the program that was looked at (its sha256)"
fi
if [ -f "$UPDATER_KEY" ] && [ -f "$UPDATER_PASS" ]; then
  say "   the update signing key is there (its contents are not read in a dry run)"
else
  refuse "missing the update signing key ($UPDATER_KEY and $UPDATER_PASS); installed copies accept only updates signed with it"
fi
if [ -n "$WIN_INSTALLER" ] && [ -f "$WIN_INSTALLER" ] && [ -f "$WIN_INSTALLER.sig" ]; then
  say "   the Windows installer: $WIN_INSTALLER"
  # Its program must be a shipped build of this version (read from the installer, not run)
  if win_problems="$(node "$DESKTOP/scripts/check-bundle.mjs" --windows "$WIN_INSTALLER" "$version" 2>&1)"; then
    say "   the Windows installer holds a shipped build of $version"
  else
    refuse "the Windows installer: $(echo "$win_problems" | tr '\n' ' ')"
  fi
else
  refuse "no Windows installer (build it on the PC with the release configuration, then set CHATTERLEAF_WIN_INSTALLER to the -setup.exe with its .sig beside it; it is checked with 7zz)"
fi
(cd frontend && node scripts/lint/privacy.mjs >/dev/null) || refuse "the privacy check failed"

if [ "$PUBLISH" = yes ]; then
  TAURI_SIGNING_PRIVATE_KEY="$(cat "$UPDATER_KEY")"
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$UPDATER_PASS")"
  export TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
  BREW="$(brew --prefix)"
  export PATH="$BREW/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
  # Programs must not carry this computer's home folder (it names the owner)
  export RUSTFLAGS="--remap-path-prefix=$HOME=~"
  export CFLAGS="-ffile-prefix-map=$HOME=~" CXXFLAGS="-ffile-prefix-map=$HOME=~"
fi

say "== The Mac build of $short (shipped, from tauri.release.conf.json)"
step mkdir -p "$DESKTOP/src-tauri/binaries"
step bash -c "cd '$DESKTOP/model-runner' && CARGO_TARGET_DIR='$TARGET_DIR' cargo build --release --features metal"
step cp "$TARGET_DIR/release/chatterleaf-model" "$DESKTOP/src-tauri/binaries/chatterleaf-model-$TRIPLE"
step cp "$FFMPEG_BIN" "$DESKTOP/src-tauri/binaries/ffmpeg-$TRIPLE"
step bash -c "cd '$DESKTOP' && bun install --frozen-lockfile"
step bash -c "cd '$DESKTOP' && CARGO_TARGET_DIR='$TARGET_DIR' bun tauri build --config src-tauri/tauri.release.conf.json"
app="$TARGET_DIR/release/bundle/macos/Chatterleaf.app"
say "== The bundle is checked before anything else (a shipped build, the earlier app's name)"
step node "$DESKTOP/scripts/check-bundle.mjs" "$app" "$version"

out="$OUT_ROOT/$tag"
say "== The release files, in $out"
mac_built="$TARGET_DIR/release/bundle/dmg/Chatterleaf_${version}_aarch64.dmg"
mac_update_built="$TARGET_DIR/release/bundle/macos/Chatterleaf.app.tar.gz"
step rm -rf "$out"
step mkdir -p "$out"
step cp "$mac_built" "$out/$mac_name"
step cp "$mac_update_built" "$out/$mac_update_name"
step cp "$mac_update_built.sig" "$out/$mac_update_name.sig"
step cp "$WIN_SHOWN" "$out/$win_name"
step cp "$WIN_SHOWN.sig" "$out/$win_name.sig"
step cp "$out/$mac_name" "$out/Chatterleaf-mac-arm64.dmg"
step cp "$out/$win_name" "$out/Chatterleaf-windows-x64-setup.exe"
step cp "$FFMPEG_SRC/ffmpeg-8.0.tar.xz" "$out/ffmpeg-8.0-source.tar.xz"
step cp "$FFMPEG_SRC/ffmpeg-8.0.1.tar.xz" "$out/ffmpeg-8.0.1-source.tar.xz"
step bash -c "tar -xJOf '$FFMPEG_SRC/ffmpeg-8.0.tar.xz' ffmpeg-8.0/COPYING.GPLv2 > '$out/FFMPEG-LICENSE-GPLv2.txt'"
step bash -c "tar -xJOf '$FFMPEG_SRC/ffmpeg-8.0.1.tar.xz' ffmpeg-8.0.1/COPYING.GPLv3 > '$out/FFMPEG-LICENSE-GPLv3.txt'"

say "== Refuse an installer that names this computer's home folder"
if [ "$PUBLISH" = yes ]; then
  leak="$(mktemp -d)"
  hdiutil attach -quiet -readonly -nobrowse -mountpoint "$leak/mac" "$out/$mac_name"
  leaks="$(find "$leak/mac" -type f -perm +111 -exec strings {} \; 2>/dev/null | grep -c "$HOME" || true)"
  hdiutil detach -quiet "$leak/mac"
  rm -rf "$leak"
  [ "$leaks" = 0 ] || refuse "the Mac installer contains this computer's home folder ($leaks places)"
else
  say "   would open $mac_name read-only and look for the home folder in every program"
fi

if [ "$WINDOWS_TESTED" = yes ]; then
  windows_line="The Windows installer has been tested on Windows."
else
  windows_line="The Windows installer has not been tested on Windows yet."
fi
say "== The notes, the FFmpeg notice, the checksums and latest.json"
notes() {
  cat <<EOF
**Chatterleaf $version**, built from commit $short on $(date -u +%Y-%m-%d).

This is the new Chatterleaf desktop app. It opens the same library, recordings and settings, and
replaces the earlier app through the usual update.

**Downloads** (the version is in the file name and shows in Chatterleaf, in the sidebar's foot and under About)
- Mac (Apple silicon): $mac_name
- Windows (64-bit): $win_name

The same files without the version in the name (Chatterleaf-mac-arm64.dmg, Chatterleaf-windows-x64-setup.exe)
are attached so the "latest" download links stay the same from release to release.

$windows_line

For personal use only. Recording and transcription rules differ by place: tell people when you
record them and get a clear yes. This is not legal advice.

Chatterleaf runs FFmpeg as a separate program under the GNU GPL; the FFmpeg licence, the matching
source code and build notes are attached (FFMPEG-NOTICE.txt). Checksums: SHA256SUMS.txt.
EOF
}
ffmpeg_notice() {
  cat <<EOF
FFmpeg in Chatterleaf

Chatterleaf runs FFmpeg as a separate program for audio conversion. Chatterleaf's own code is under
the GNU AGPL version 3; FFmpeg is not part of it and keeps its own licence. FFmpeg is a trademark of
Fabrice Bellard.

Mac installer ($mac_name): FFmpeg 8.0 for Apple silicon, configured with --enable-gpl, under the GNU
General Public License version 2 or later (FFMPEG-LICENSE-GPLv2.txt). Source: ffmpeg-8.0-source.tar.xz.

Windows installer ($win_name): FFmpeg 8.0.1 ("essentials" build), under the GNU General Public License
version 3 (FFMPEG-LICENSE-GPLv3.txt). Source: ffmpeg-8.0.1-source.tar.xz.

For three years from this release, a copy of the complete corresponding source for either build is
available on request: open an issue at https://github.com/openedtools/Quire/issues.
EOF
}
if [ "$PUBLISH" = yes ]; then
  notes > "$out/NOTES.md"
  ffmpeg_notice > "$out/FFMPEG-NOTICE.txt"
  (cd "$out" && shasum -a 256 "$mac_name" "$win_name" "$mac_update_name" Chatterleaf-mac-arm64.dmg Chatterleaf-windows-x64-setup.exe ffmpeg-8.0-source.tar.xz ffmpeg-8.0.1-source.tar.xz > SHA256SUMS.txt)
  node "$DESKTOP/scripts/latest-json.mjs" "$version" "$out/NOTES.md" "$out/$mac_update_name" "$out/$mac_update_name.sig" "$out/$win_name" "$out/$win_name.sig" > "$out/latest.json"
  if grep -q "$HOME" "$out/latest.json" "$out/NOTES.md"; then refuse "latest.json or the notes name this computer's home folder"; fi
else
  say "   would write NOTES.md, FFMPEG-NOTICE.txt, SHA256SUMS.txt and latest.json (darwin-aarch64 and windows-x86_64)"
  say "   the notes would begin: $(notes | head -1)"
fi

say "== Publishing $tag"
step gh release create "$tag" --repo openedtools/Quire --target "$commit" --latest \
  --title "Chatterleaf $version" --notes-file "$out/NOTES.md" \
  "$out/$mac_name" "$out/$win_name" "$out/Chatterleaf-mac-arm64.dmg" "$out/Chatterleaf-windows-x64-setup.exe" "$out/SHA256SUMS.txt" \
  "$out/latest.json" "$out/$mac_update_name" "$out/$mac_update_name.sig" "$out/$win_name.sig" \
  "$out/FFMPEG-NOTICE.txt" "$out/FFMPEG-LICENSE-GPLv2.txt" "$out/FFMPEG-LICENSE-GPLv3.txt" \
  "$out/ffmpeg-8.0-source.tar.xz" "$out/ffmpeg-8.0.1-source.tar.xz"

if [ "$PUBLISH" = yes ]; then
  echo "Published: https://github.com/openedtools/Quire/releases/tag/$tag"
else
  echo "== Dry run done: $problems thing(s) would stop a real release; nothing was built or published."
fi
