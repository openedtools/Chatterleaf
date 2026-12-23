#!/usr/bin/env bash
# Makes the update signing key once (plan Phase U, UP2). The private key and its password stay
# on this computer, outside the repository; only the public key goes into tauri.conf.json.
# Nothing in the key names anyone. Keep one backup of the key file and its password somewhere
# safe: if it is lost, installed apps can no longer accept updates.
# Usage: scripts/updater-key.sh
set -euo pipefail

KEY_DIR="$HOME/.config/quire"
KEY_FILE="$HOME/.config/quire/updater.key"

if [ -e "$KEY_FILE" ]; then
  echo "updater-key: $KEY_FILE already exists; refusing to replace it (apps trust the old key)." >&2
  exit 1
fi

mkdir -p "$KEY_DIR"
chmod 700 "$KEY_DIR"
cd "$(dirname "$0")/../desktop"
echo "Choose a password for the update key. Keep it with the backup of the key file."
bun tauri signer generate --write-keys "$KEY_FILE"
chmod 600 "$KEY_FILE"
echo
echo "Private key: $KEY_FILE (never commit it; back it up with its password)."
echo "Public key, for plugins.updater.pubkey in desktop/src-tauri/tauri.conf.json:"
cat "$KEY_FILE.pub"
echo
