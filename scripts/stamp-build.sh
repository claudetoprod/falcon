#!/bin/sh
# Stamp the workspace version in the release runner's checkout.
set -eu
cd "$(dirname "$0")/.."

case "${FALCON_BUILD_NUMBER:-}" in
    ''|*[!0-9]*|0*) echo "Invalid Falcon build number" >&2; exit 1 ;;
esac
version=$(sed -n 's/^version = "\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)"$/\1/p' Cargo.toml)
[ -n "$version" ] || { echo "Missing base workspace version" >&2; exit 1; }
sed "s/^version = \"$version\"$/version = \"$version+build.$FALCON_BUILD_NUMBER\"/" Cargo.toml > Cargo.toml.stamped
mv Cargo.toml.stamped Cargo.toml
