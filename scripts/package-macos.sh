#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
version="$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')"
target_dir="${CARGO_TARGET_DIR:-target}"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
stage="$work/stage"
app="$stage/MSPlus.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" "$work/MSPlus.iconset" dist

binary="$contents/MacOS/msplus"
lipo -create "$target_dir/aarch64-apple-darwin/release/msplus" \
  "$target_dir/x86_64-apple-darwin/release/msplus" -output "$binary"
lipo -verify_arch arm64 x86_64 "$binary"
chmod +x "$binary"

python3 - "$work/source.png" <<'PY'
from pathlib import Path
from struct import unpack_from
import sys

ico = Path("MonitorSwitcher.ico").read_bytes()
count, = unpack_from("<H", ico, 4)
for entry in range(6, 6 + count * 16, 16):
    size, offset = unpack_from("<II", ico, entry + 8)
    data = ico[offset:offset + size]
    if ico[entry] == 0 and data.startswith(b"\x89PNG\r\n\x1a\n"):
        Path(sys.argv[1]).write_bytes(data)
        break
else:
    raise SystemExit("Missing the PNG entry in MonitorSwitcher.ico")
PY

for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$work/source.png" --out "$work/MSPlus.iconset/icon_${size}x${size}.png" >/dev/null
  retina=$((size * 2))
  sips -z "$retina" "$retina" "$work/source.png" --out "$work/MSPlus.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$work/MSPlus.iconset" -o "$contents/Resources/MSPlus.icns"

python3 - "$contents/Info.plist" "$version" <<'PY'
import plistlib
import sys

path, version = sys.argv[1:]
with open(path, "wb") as output:
    plistlib.dump({
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": "MSPlus",
        "CFBundleExecutable": "msplus",
        "CFBundleIconFile": "MSPlus.icns",
        "CFBundleIdentifier": "io.github.t1willi.msplus",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": "MSPlus",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version.split("-")[0],
        "CFBundleVersion": version.split("-")[0],
        "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": True,
    }, output)
PY

identity="-"
if [[ "${APPLE_SIGNING_ENABLED:-}" == true ]]; then
  : "${APPLE_SIGNING_IDENTITY:?Required to sign with Apple Developer ID}"
  : "${APPLE_ID:?Required to notarize the release}"
  : "${APPLE_TEAM_ID:?Required to notarize the release}"
  : "${APPLE_APP_PASSWORD:?Required to notarize the release}"
  identity="$APPLE_SIGNING_IDENTITY"
  codesign --force --options runtime --timestamp --sign "$identity" "$app"
else
  codesign --force --sign "$identity" "$app"
fi
codesign --verify --strict "$app"
"$binary" --version

ln -s /Applications "$stage/Applications"
dmg=dist/MSPlus-macos-universal.dmg
hdiutil create -ov -volname MSPlus -srcfolder "$stage" -format UDZO "$dmg"
if [[ "$identity" != "-" ]]; then
  codesign --force --timestamp --sign "$identity" "$dmg"
  xcrun notarytool submit "$dmg" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" --wait
  xcrun stapler staple "$dmg"
fi
hdiutil verify "$dmg"
