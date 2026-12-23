#!/bin/sh
set -eu
binary=${1:?Pass the CLI binary}
output=${GITHUB_OUTPUT:?Requires GitHub Actions}
if [ -z "${APPLE_CERTIFICATE_P12:-}${APPLE_CERTIFICATE_PASSWORD:-}${APPLE_SIGNING_IDENTITY:-}${APPLE_NOTARY_KEY:-}${APPLE_NOTARY_KEY_ID:-}${APPLE_NOTARY_ISSUER:-}" ]; then
    printf '%s\n' 'signing=unsigned' >> "$output"
    exit 0
fi
: "${APPLE_CERTIFICATE_P12:?}" "${APPLE_CERTIFICATE_PASSWORD:?}" "${APPLE_SIGNING_IDENTITY:?}"
: "${APPLE_NOTARY_KEY:?}" "${APPLE_NOTARY_KEY_ID:?}" "${APPLE_NOTARY_ISSUER:?}"

temp=$(mktemp -d)
keychain="$temp/build.keychain-db"
cleanup() {
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
    rm -rf "$temp"
}
trap cleanup EXIT
pass=$(uuidgen)
printf '%s' "$APPLE_CERTIFICATE_P12" | base64 -D > "$temp/certificate.p12"
printf '%s' "$APPLE_NOTARY_KEY" | base64 -D > "$temp/AuthKey.p8"
security create-keychain -p "$pass" "$keychain"
security unlock-keychain -p "$pass" "$keychain"
security import "$temp/certificate.p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pass" "$keychain"
codesign --keychain "$keychain" --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$binary"
codesign --verify --strict "$binary"
ditto -c -k --keepParent "$binary" "$temp/notarize.zip"
xcrun notarytool submit "$temp/notarize.zip" --key "$temp/AuthKey.p8" --key-id "$APPLE_NOTARY_KEY_ID" \
    --issuer "$APPLE_NOTARY_ISSUER" --wait --timeout 18m --output-format json > "$temp/result.json"
jq -e '.status == "Accepted"' "$temp/result.json"
printf '%s\n' 'signing=notarized' >> "$output"
