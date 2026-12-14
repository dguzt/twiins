#!/bin/zsh
# Builds "Twiins Link Helper.app" with the link types of every recipe and a copy of the twiins tool inside.
set -euo pipefail

here="${0:A:h}"
repo="${here:h}"
profile="${1:-debug}"
app="$here/build/Twiins Link Helper.app"

cargo_flags=()
[[ "$profile" == "release" ]] && cargo_flags=(--release)
(cd "$repo" && cargo build -p twiins-cli "${cargo_flags[@]}")

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)"
python3 -I - "$repo/recipes" "$app/Contents" "$version" <<'PY'
import json, pathlib, plistlib, sys, tomllib

recipes_dir, contents, version = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3]
owners = {}
for path in sorted(recipes_dir.glob("*.toml")):
    recipe = tomllib.loads(path.read_text())
    for scheme in recipe.get("links", {}).get("schemes", []):
        owners[scheme] = recipe["bundle_id"]

(contents / "Resources" / "schemes.json").write_text(json.dumps(owners, indent=2))
info = {
    "CFBundleIdentifier": "dev.twiins.linkhelper",
    "CFBundleName": "Twiins Link Helper",
    "CFBundleExecutable": "twiins-link-helper",
    "CFBundlePackageType": "APPL",
    "CFBundleVersion": "1",
    "CFBundleShortVersionString": version,
    "LSUIElement": True,
    "NSAppleEventsUsageDescription": "Twiins hands links to the app window you chose.",
    "CFBundleURLTypes": [{"CFBundleURLName": "Links routed by Twiins", "CFBundleURLSchemes": sorted(owners)}],
}
(contents / "Info.plist").write_bytes(plistlib.dumps(info))
PY

swiftc -O "$here/main.swift" "$here/keychain.swift" -o "$app/Contents/MacOS/twiins-link-helper"
swiftc -O "$here/icon.swift" -o "$app/Contents/MacOS/twiins-icon-badge"
cp "$repo/target/$profile/twiins" "$app/Contents/MacOS/twiins"
codesign --force --deep -s - "$app"
echo "Built $app"
