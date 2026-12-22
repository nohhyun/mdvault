#!/bin/sh
# Makes an installer from the built app: target/release/bundle/pkg/mdvault-<version>.pkg
# Run `ui/node_modules/.bin/tauri build` first.
set -eu
bundle=$(cd "$(dirname "$0")/.." && pwd)/target/release/bundle
app=$bundle/macos/mdvault.app
info() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Contents/Info.plist"; }
version=$(info CFBundleShortVersionString)
id=$(info CFBundleIdentifier)
oldest=$(info LSMinimumSystemVersion)
arch=$(lipo -archs "$app/Contents/MacOS/mdvault" | tr ' ' ',')
codesign --verify --strict "$app"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/root" "$bundle/pkg" 2>/dev/null || mkdir -p "$work/root"
ditto --noextattr --norsrc "$app" "$work/root/mdvault.app"

# By default the installer updates whichever copy of the app it finds, such as the one in
# the build folder, instead of putting it in /Applications.
pkgbuild --analyze --root "$work/root" "$work/parts.plist" >/dev/null
plutil -replace 0.BundleIsRelocatable -bool NO "$work/parts.plist"
# Lets an older version be put back.
plutil -replace 0.BundleIsVersionChecked -bool NO "$work/parts.plist"
pkgbuild --root "$work/root" --component-plist "$work/parts.plist" --install-location /Applications \
  --identifier "$id" --version "$version" "$work/app.pkg" >/dev/null

cat > "$work/distribution.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
  <title>mdvault $version</title>
  <options customize="never" require-scripts="false" hostArchitectures="$arch"/>
  <domains enable_localSystem="true" enable_anywhere="false" enable_currentUserHome="false"/>
  <os-version min="$oldest"/>
  <choices-outline><line choice="app"/></choices-outline>
  <choice id="app" title="mdvault"><pkg-ref id="$id"/></choice>
  <pkg-ref id="$id" version="$version">app.pkg</pkg-ref>
</installer-gui-script>
XML
productbuild --distribution "$work/distribution.xml" --package-path "$work" "$bundle/pkg/mdvault-$version.pkg" >/dev/null
echo "$bundle/pkg/mdvault-$version.pkg"
