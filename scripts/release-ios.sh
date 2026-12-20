set -eu
: "${APPLE_DEVELOPMENT_TEAM:?Apple Development Team required}"
: "${KLADDE_PROVISIONING_PROFILE:?Path to the App Store provisioning profile required}"
: "${KLADDE_BUILD_NUMBER:?Build number required, it must grow with every upload}"
case "$KLADDE_BUILD_NUMBER" in
  ''|0*|*[!0-9]*) echo "KLADDE_BUILD_NUMBER must be a positive whole number" >&2; exit 2 ;;
esac
test -f "$KLADDE_PROVISIONING_PROFILE"
security cms -D -i "$KLADDE_PROVISIONING_PROFILE" | plutil -extract TeamIdentifier.0 raw - | grep -Fxq -- "$APPLE_DEVELOPMENT_TEAM"
IOS_MOBILE_PROVISION=$(base64 -i "$KLADDE_PROVISIONING_PROFILE")
export IOS_MOBILE_PROVISION
pnpm install --frozen-lockfile
method=${KLADDE_IOS_EXPORT_METHOD:-app-store-connect}
case "$method" in
  app-store-connect|release-testing) ;;
  *) exit 2 ;;
esac
apple=apps/kladde/src-tauri/gen/apple
share_info=$apple/Share/Info.plist
app_entitlements=$apple/kladde_iOS/kladde_iOS.entitlements
app_info=$apple/kladde_iOS/Info.plist
backups=$(mktemp -d)
cp "$share_info" "$backups/share-info"
cp "$app_entitlements" "$backups/entitlements"
cp "$app_info" "$backups/app-info"
trap 'cp "$backups/share-info" "$share_info"; cp "$backups/entitlements" "$app_entitlements"; cp "$backups/app-info" "$app_info"; rm -rf "$backups"' EXIT
plutil -replace CFBundleVersion -string "$KLADDE_BUILD_NUMBER" "$share_info"
if [ -n "${KLADDE_ICLOUD_CONTAINER:-}" ]; then
  printf '%s' "$KLADDE_ICLOUD_CONTAINER" | grep -Eqx 'iCloud\.[A-Za-z0-9.-]{1,120}' || { echo "KLADDE_ICLOUD_CONTAINER must be an iCloud container identifier" >&2; exit 2; }
  security cms -D -i "$KLADDE_PROVISIONING_PROFILE" | plutil -extract 'Entitlements.com\.apple\.developer\.icloud-container-identifiers' json -o - - | grep -Fq "\"$KLADDE_ICLOUD_CONTAINER\"" || { echo "The provisioning profile does not allow $KLADDE_ICLOUD_CONTAINER" >&2; exit 2; }
  plutil -replace 'com\.apple\.developer\.icloud-services' -json '["CloudKit"]' "$app_entitlements"
  plutil -replace 'com\.apple\.developer\.icloud-container-identifiers' -json "[\"$KLADDE_ICLOUD_CONTAINER\"]" "$app_entitlements"
  plutil -replace 'com\.apple\.developer\.icloud-container-environment' -string Production "$app_entitlements"
  plutil -replace aps-environment -string production "$app_entitlements"
  plutil -extract UIBackgroundModes json -o - "$app_info" | grep -Fq '"remote-notification"' || plutil -insert UIBackgroundModes.1 -string remote-notification "$app_info"
  export KLADDE_ICLOUD_CONTAINER
fi
pnpm --filter kladde exec tauri ios build --ci --target aarch64 --export-method "$method" --config "{\"bundle\":{\"iOS\":{\"bundleVersion\":\"$KLADDE_BUILD_NUMBER\"}}}"
