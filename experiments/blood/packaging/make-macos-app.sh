#!/bin/bash
# Build a side-by-side test application. No install or start of either app.
set -euo pipefail
if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "This experimental packaging script targets macOS Apple Silicon." >&2
    exit 2
fi
cd "$(dirname "$0")/.."
if ! command -v blood >/dev/null 2>&1 || ! blood --version | grep -Eq '^blood 0\.0\.30([[:space:]]|$)'; then
    echo "Install the pinned official Blood 0.0.30 toolchain first (see README)." >&2
    exit 2
fi
xcrun --find clang >/dev/null
mkdir -p target
app="target/Prime Photos Blood Experiment.app"
if [ -e "$app" ] || [ -L "$app" ]; then
    echo "Refusing to overwrite an existing bundle: $app" >&2
    exit 3
fi
stage="$(mktemp -d target/.blood-app.XXXXXXXX)"
trap 'rm -rf -- "$stage"' EXIT
bundle="$stage/Prime Photos Blood Experiment.app"
mkdir -p "$bundle/Contents/MacOS"
blood --frozen build prime_desktop.main -o "$bundle/Contents/MacOS/prime-desktop"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Prime Photos Blood Experiment</string>
  <key>CFBundleDisplayName</key><string>Prime Photos Blood Experiment</string>
  <key>CFBundleIdentifier</key><string>de.reisinger.prime-photos.blood-experiment</string>
  <key>CFBundleExecutable</key><string>prime-desktop</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.0.1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
if [ -e "$app" ] || [ -L "$app" ]; then
    echo "Bundle destination appeared during build; not overwriting." >&2
    exit 3
fi
mv "$bundle" "$app"
printf 'Built separate test bundle: %s\n' "$app"
