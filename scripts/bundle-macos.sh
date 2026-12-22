#!/bin/sh
# Builds dist/Audis.app. macOS only gives microphone access to an app that states why it needs it,
# so the Info.plist below is required, not decoration.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release

app=dist/Audis.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/audis "$app/Contents/MacOS/audis"
cp LICENSE assets/*-OFL.txt "$app/Contents/Resources/"

icons=$(mktemp -d)/Audis.iconset
mkdir -p "$icons"
for s in 16 32 128 256 512; do
  sips -z $s $s build/icon-macos.png --out "$icons/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) build/icon-macos.png --out "$icons/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Audis.icns"
rm -r "$(dirname "$icons")"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Audis</string>
  <key>CFBundleDisplayName</key><string>Audis</string>
  <key>CFBundleIdentifier</key><string>app.audis.desktop</string>
  <key>CFBundleExecutable</key><string>audis</string>
  <key>CFBundleIconFile</key><string>Audis</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Audis records your voice while you hold the talk key and turns it into text.</string>
</dict></plist>
PLIST
# macOS ties the Accessibility permission to the signature. With a certificate the permission
# survives updates; an ad-hoc signature is different for every build, so it has to be given again.
# Name the certificate in AUDIS_SIGN_IDENTITY or in a .sign-identity file (not committed).
identity=${AUDIS_SIGN_IDENTITY:-$(cat .sign-identity 2>/dev/null || true)}
if [ -n "$identity" ]; then
  codesign --force --options runtime --timestamp --entitlements scripts/audis.entitlements --sign "$identity" "$app"
else
  echo "No certificate set: macOS will ask for Accessibility again after this build."
  codesign --force --sign - "$app"
fi
echo "Built $app"
