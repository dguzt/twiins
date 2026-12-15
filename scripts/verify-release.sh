#!/bin/zsh
# Checks that the disk image and the update archive in a folder open on any Mac: signed with Developer ID, notarized and stapled.
# Usage: verify-release.sh [folder], dist by default.
set -euo pipefail

repo="${0:A:h:h}"
folder="${1:-$repo/dist}"
work="$(mktemp -d)"
trap 'hdiutil detach "$work/dmg" -quiet 2>/dev/null || true; rm -rf "$work"' EXIT

require_notarized() {
  local target="$1" assessment
  shift
  codesign --verify --deep --strict "$target"
  xcrun stapler validate "$target"
  assessment="$(spctl -a -vv "$@" "$target" 2>&1)" || { echo "$assessment"; return 1 }
  echo "$assessment"
  [[ "$assessment" == *"source=Notarized Developer ID"* ]]
}

require_notarized "$folder/Twiins.dmg" -t open --context context:primary-signature
hdiutil attach "$folder/Twiins.dmg" -mountpoint "$work/dmg" -nobrowse -readonly -quiet
require_notarized "$work/dmg/Twiins.app"

# Python unpacks every entry as a plain file, like the updater does; macOS tar would hide stray ._ files.
python3 -I -c 'import sys, tarfile; tarfile.open(sys.argv[1]).extractall(sys.argv[2], filter="tar")' "$folder/Twiins.app.tar.gz" "$work/update"
require_notarized "$work/update/Twiins.app"
echo "Ready to publish"
