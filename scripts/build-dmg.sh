#!/bin/zsh
# Packs dist/Twiins.app into dist/Twiins.dmg with a link to Applications.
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
echo "Built $dmg"
