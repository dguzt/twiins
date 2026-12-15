#!/bin/zsh
# Packs dist/Twiins.app for the in-app updater: a signed archive and the latest.json that points at it.
# Needs TAURI_SIGNING_PRIVATE_KEY set to the contents of the update-signing key.
set -euo pipefail

repo="${0:A:h:h}"
dist="$repo/dist"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)"
archive="Twiins.app.tar.gz"
download="https://github.com/dguzt/twiins/releases/download/v$version/$archive"

[[ -d "$dist/Twiins.app" ]] || "$repo/scripts/build-app.sh"
# Without COPYFILE_DISABLE, tar adds ._ files that the updater unpacks into the app, breaking its signature.
COPYFILE_DISABLE=1 tar -czf "$dist/$archive" -C "$dist" Twiins.app
(cd "$repo/app" && npx --yes @tauri-apps/cli@2 signer sign "$dist/$archive" >/dev/null)

python3 -I - "$version" "$download" "$dist/$archive.sig" "$dist/latest.json" <<'PY'
import datetime, json, pathlib, sys
version, url, signature, out = sys.argv[1:]
platform = {"signature": pathlib.Path(signature).read_text().strip(), "url": url}
pathlib.Path(out).write_text(json.dumps({
    "version": version,
    "pub_date": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
    "platforms": {"darwin-aarch64": platform},
}, indent=2))
PY
echo "Built $dist/$archive and $dist/latest.json for $version"
