#!/bin/zsh
# Packs dist/Twiins.app into dist/Twiins.dmg with a link to Applications.
# Signs the disk image too when TWIINS_SIGNING_IDENTITY is set.
set -euo pipefail

repo="${0:A:h:h}"
app="$repo/dist/Twiins.app"
dmg="$repo/dist/Twiins.dmg"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

[[ -d "$app" ]] || "$repo/scripts/build-app.sh"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
rm -f "$dmg"
hdiutil create -volname Twiins -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg"
[[ -z "${TWIINS_SIGNING_IDENTITY:-}" ]] || codesign --force --timestamp --sign "$TWIINS_SIGNING_IDENTITY" "$dmg"
echo "Built $dmg"
