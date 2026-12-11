#!/bin/zsh
# Builds dist/Twiins.app: the menu bar app with the link helper and the twiins tool inside.
set -euo pipefail

repo="${0:A:h:h}"
helper="$repo/helper/build/Twiins Link Helper.app"
built="$repo/target/release/bundle/macos/Twiins.app"
dist="$repo/dist/Twiins.app"

"$repo/helper/build.sh" release
(cd "$repo/app" && npx --yes @tauri-apps/cli@2 build --bundles app)

rm -rf "$dist"
mkdir -p "$repo/dist"
cp -R "$built" "$dist"
cp -R "$helper" "$dist/Contents/Resources/"
codesign --force -s - "$dist/Contents/Resources/Twiins Link Helper.app"
codesign --force -s - "$dist"
echo "Built $dist"
