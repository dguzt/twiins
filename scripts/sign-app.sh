#!/bin/zsh
# Signs dist/Twiins.app from the inside out with the hardened runtime.
# TWIINS_SIGNING_IDENTITY names a Developer ID Application certificate; without it the signature is ad hoc.
set -euo pipefail

repo="${0:A:h:h}"
app="$repo/dist/Twiins.app"
helper="$app/Contents/Resources/Twiins Link Helper.app"
identity="${TWIINS_SIGNING_IDENTITY:--}"

timestamp=(--timestamp)
[[ "$identity" == "-" ]] && timestamp=(--timestamp=none)

for code in "$helper/Contents/MacOS/twiins" "$helper/Contents/MacOS/twiins-icon-badge" "$helper" "$app"; do
  codesign --force --options runtime "${timestamp[@]}" --sign "$identity" "$code"
done
codesign --verify --deep --strict "$app"
echo "Signed $app"
