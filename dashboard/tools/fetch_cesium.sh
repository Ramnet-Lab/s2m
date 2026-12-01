#!/bin/sh
# Fetch CesiumJS (the 3D map at /3d) into vendor/cesium. About 20 MB, so it
# is not in git. Run from anywhere; needs curl and tar.
set -eu
VER="${CESIUM_VERSION:-1.120.0}"
DIR="$(cd "$(dirname "$0")/.." && pwd)/vendor/cesium"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -fsSL "https://registry.npmjs.org/cesium/-/cesium-$VER.tgz" -o "$TMP/cesium.tgz"
tar xzf "$TMP/cesium.tgz" -C "$TMP" package/Build/Cesium package/LICENSE.md
rm -rf "$DIR"
mkdir -p "$DIR"
cp -R "$TMP/package/Build/Cesium/." "$DIR/"
cp "$TMP/package/LICENSE.md" "$DIR/"
echo "$VER" > "$DIR/VERSION"
echo "CesiumJS $VER in $DIR"
