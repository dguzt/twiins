#!/bin/zsh
# Notarizes a signed app or disk image, staples the ticket and fails unless Apple accepts it.
# Usage: notarize.sh <path>. Needs APPLE_API_KEY_PATH, APPLE_API_KEY_ID and APPLE_API_ISSUER_ID.
set -euo pipefail

target="$1"
credentials=(--key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID")
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

upload="$target"
if [[ -d "$target" ]]; then
  upload="$work/${target:t}.zip"
  ditto -c -k --keepParent "$target" "$upload"
fi

xcrun notarytool submit "$upload" "${credentials[@]}" --wait --timeout 1h --output-format json > "$work/result.json" || { cat "$work/result.json"; exit 1 }
submission="$(plutil -extract id raw "$work/result.json")"
outcome="$(plutil -extract status raw "$work/result.json")"
echo "Notarization of ${target:t}: $outcome ($submission)"
xcrun notarytool log "$submission" "${credentials[@]}" || true
[[ "$outcome" == "Accepted" ]]

xcrun stapler staple "$target"
xcrun stapler validate "$target"
