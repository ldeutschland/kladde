set -eu
: "${APPLE_SIGNING_IDENTITY:?Code signing identity required}"
directory=${1:?Signing folder required}
cd "$(dirname "$0")/.."
sources=apps/kladde/src-tauri
bundle="$directory/KladdeDrive.appex"
test -f "$bundle/Contents/Info.plist"
test -f "$directory/finder.entitlements"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
xcrun actool "$sources/finder-extension/Assets.xcassets" --compile "$bundle/Contents/Resources" \
  --platform macosx --minimum-deployment-target "${MACOSX_DEPLOYMENT_TARGET:-26.0}" \
  --errors --warnings --output-format human-readable-text
test -f "$bundle/Contents/Resources/Assets.car"
xcrun --sdk macosx swiftc -swift-version 5 -parse-as-library -O -application-extension \
  -module-name KladdeDrive \
  -target "$(uname -m)-apple-macos${MACOSX_DEPLOYMENT_TARGET:-26.0}" \
  -sdk "$(xcrun --sdk macosx --show-sdk-path)" \
  "$sources/src/native/finder_trust.swift" "$sources"/finder-extension/*.swift \
  -Xlinker -e -Xlinker _NSExtensionMain \
  -o "$bundle/Contents/MacOS/KladdeDrive"
if [ -f "$directory/drive.provisionprofile" ]; then
  cp "$directory/drive.provisionprofile" "$bundle/Contents/embedded.provisionprofile"
  chmod 644 "$bundle/Contents/embedded.provisionprofile"
fi
codesign --force --options runtime --sign "$APPLE_SIGNING_IDENTITY" \
  --entitlements "$directory/finder.entitlements" "$bundle"
codesign --verify --strict "$bundle"
