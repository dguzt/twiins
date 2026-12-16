#!/bin/zsh
# Raises the version in Cargo.toml and Cargo.lock and prints the new one.
# Usage: bump-version.sh patch|minor|major
set -euo pipefail

repo="${0:A:h:h}"
current="$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)"
IFS=. read -r major minor patch <<< "$current"

case "${1:-}" in
  patch) next="$major.$minor.$((patch + 1))" ;;
  minor) next="$major.$((minor + 1)).0" ;;
  major) next="$((major + 1)).0.0" ;;
  *) echo "usage: bump-version.sh patch|minor|major" >&2; exit 2 ;;
esac

sed -i.old "s/^version = \"$current\"/version = \"$next\"/" "$repo/Cargo.toml"
rm "$repo/Cargo.toml.old"
(cd "$repo" && cargo update --workspace --quiet)
echo "$next"
