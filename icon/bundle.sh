#!/bin/sh
# Wrap the release binary in a Recon.app, so macOS has somewhere to read the icon
# and the application name from. `cargo build` alone produces a bare Mach-O: the
# Dock shows it a generic icon and the menu bar calls it "recon", because both of
# those come from Contents/Info.plist and a loose executable has none.
set -eu
cd "$(dirname "$0")/.."

for asset in icon/Info.plist icon/Recon.icns; do
    [ -f "$asset" ] || { echo "missing $asset" >&2; exit 1; }
done

# Local bundles use the faster `bundle` profile; set RELEASE=1 for the shipped build
# (which also writes the zip and checksums). Cargo holds one lock for all of target/,
# so a concurrent cargo test/run makes this wait at the next line without output.
if [ "${RELEASE:-}" = "1" ]; then
    PROFILE=release
    echo "building (release)…"
    cargo build --release --locked
else
    PROFILE=bundle
    echo "building (bundle)…"
    cargo build --profile bundle --locked
fi
APP="target/Recon.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp icon/Info.plist "$APP/Contents/Info.plist"
cp icon/Recon.icns "$APP/Contents/Resources/Recon.icns"
cp "target/$PROFILE/recon" "$APP/Contents/MacOS/recon"

# Keep the bundle version in step with Cargo.toml — the single source of truth —
# so a release never ships a stale Info.plist version.
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" "$APP/Contents/Info.plist"

# Ad-hoc signature. Unsigned bundles are refused outright on Apple silicon, and
# the Dock caches the old icon until the bundle's signature changes.
codesign --force --sign - "$APP"
codesign --verify --deep --strict "$APP"

if [ "${RELEASE:-}" != "1" ]; then
    echo "built $APP"
    exit 0
fi

ARCHIVE="target/Recon-$VERSION-macos.zip"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ARCHIVE"
cp "$ARCHIVE" target/Recon-macos.zip
(cd target && shasum -a 256 "Recon-$VERSION-macos.zip" Recon-macos.zip > SHA256SUMS-macos.txt)
echo "built $APP"
