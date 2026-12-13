#!/usr/bin/env bash
# Wraps a built kopling-desktop in Kopling.app, on macOS. macOS shows
# notifications only from an app with a bundle, and sends their clicks
# back only to it: see src/notifications.rs. Signed ad hoc. The release
# workflow packs the app with it too.
#
#     dev/bundle.sh [BINARY] [OUT_DIR]
#
# BINARY defaults to this checkout's debug build, OUT_DIR to target.
# Start it with `open OUT_DIR/Kopling.app --args REPO`, or run
# OUT_DIR/Kopling.app/Contents/MacOS/kopling-desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="${1:-target/debug/kopling-desktop}"
out="${2:-target}"
app="$out/Kopling.app"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/kopling-desktop"

# The icon, at the sizes macOS asks for.
set_dir="$(mktemp -d)/kopling.iconset"
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
  sips -z $size $size icon/kopling.png --out "$set_dir/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double icon/kopling.png --out "$set_dir/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/kopling.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>io.github.stjerna.kopling</string>
  <key>CFBundleName</key><string>kopling</string>
  <key>CFBundleDisplayName</key><string>kopling</string>
  <key>CFBundleExecutable</key><string>kopling-desktop</string>
  <key>CFBundleIconFile</key><string>kopling</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

codesign --force --sign - "$app" >/dev/null
echo "bundled: $app"
