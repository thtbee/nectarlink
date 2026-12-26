#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Archives the app for iPhones, as it goes to the store.
#
#   ios/scripts/archive.sh                    only archives: no Apple account needed
#   ios/scripts/archive.sh --upload <number>  signs it too, sends it to TestFlight as
#                                             build <number>, and makes a copy to install
#                                             over USB (docs/technical/releasing-ios.md)
#   ios/scripts/archive.sh --forget           removes the keychain and key --upload made
#
# Run scripts/build-ios-core.sh --device first. OUT is the folder for the results
# (default: ios/build). --upload reads the certificate and the App Store Connect key
# from IOS_CERT_P12 and APPLE_API_KEY (both base64), IOS_CERT_PASSWORD,
# APPLE_API_KEY_ID and APPLE_API_ISSUER.
set -euo pipefail

self=$(cd "$(dirname "$0")" && pwd)/${0##*/}
cd "$(dirname "$0")/.."
out=${OUT:-build}
secrets=${RUNNER_TEMP:-${TMPDIR:-/tmp}}/nectarlink-ios-signing
keychain=$secrets/signing.keychain-db

upload=false
number=1
case "${1:-}" in
    "") ;;
    --upload)
        upload=true
        number=${2:?--upload needs the build number}
        ;;
    --forget)
        security delete-keychain "$keychain" 2>/dev/null || true
        rm -rf "${secrets:?}"
        exit 0
        ;;
    *)
        sed -n '4,16s/^# \{0,1\}//p' "$self" >&2
        exit 2
        ;;
esac

mkdir -p "$out"
archive=$out/NectarLink.xcarchive
rm -rf "${archive:?}"
xcodegen --quiet

# The log names the certificate's owner, by their legal name: it stays in a file, and
# only errors are shown, without the names.
names=()
quietly() {
    local log=$1
    shift
    if "$@" >"$out/$log.log" 2>&1; then return; fi
    local shown
    shown=$(grep -E 'error|warning: Signing|FAILED|Undefined symbols|", referenced from' "$out/$log.log" | tail -40 || true)
    for name in ${names[@]+"${names[@]}"}; do shown=${shown//"$name"/***}; done
    printf '%s\n' "$shown" >&2
    return 1
}

# Signed with no identity: that keeps the entitlements in the archive, and the export
# below signs it again, with the profiles it makes.
quietly archive xcodebuild archive \
    -project NectarLink.xcodeproj -scheme NectarLink -destination 'generic/platform=iOS' \
    -archivePath "$archive" -derivedDataPath "$out/DerivedData" \
    CURRENT_PROJECT_VERSION="$number" \
    CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- AD_HOC_CODE_SIGNING_ALLOWED=YES

app=$archive/Products/Applications/NectarLink.app
{
    echo "### App for iPhones (release)"
    echo
    echo "| | Size |"
    echo "| :-- | --: |"
    echo "| App | $(du -sh "$app" | cut -f1) |"
    echo "| Program, with the core in it | $(du -h "$app/NectarLink" | cut -f1) |"
    zip -qry "$out/size.zip" "$app"
    echo "| Compressed, about what is downloaded | $(du -h "$out/size.zip" | cut -f1) |"
    rm -f "$out/size.zip"
} | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
entitlements=$(codesign -d --entitlements - --xml "$app" 2>/dev/null)
[[ $entitlements == *group.app.nectarlink.shared* ]] || {
    echo "The archived app lost its app group." >&2
    exit 1
}
python3 scripts/check-ios-store-build.py "$app"
# The release build names no folder of the machine that built it.
programs=("$app/NectarLink")
for part in "$app"/PlugIns/*.appex; do programs+=("$part/$(basename "$part" .appex)"); done
python3 ../scripts/check-build-paths.py "${programs[@]}"

$upload || exit 0

mkdir -p "$secrets"
chmod 700 "$secrets"
password=$(openssl rand -hex 24)
printf '%s' "$IOS_CERT_P12" | base64 --decode >"$secrets/certificate.p12"
printf '%s' "$APPLE_API_KEY" | base64 --decode >"$secrets/AuthKey.p8"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$secrets/certificate.p12" -P "$IOS_CERT_PASSWORD" -T /usr/bin/codesign -t cert -f pkcs12 -k "$keychain" >/dev/null
rm -f "$secrets/certificate.p12"
security set-key-partition-list -S apple-tool:,apple: -k "$password" "$keychain" >/dev/null
# shellcheck disable=SC2046 # one word per keychain
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')

# "Apple Distribution: <name> (<team>)"
identity=$(security find-identity -v -p codesigning "$keychain" | sed -n 's/.*"\(Apple Distribution: .*\)"$/\1/p' | head -1)
team=$(sed -n 's/.*(\([A-Z0-9]\{10\}\))$/\1/p' <<<"$identity")
if [ -z "$team" ]; then
    echo "IOS_CERT_P12 holds no valid Apple Distribution certificate with its key." >&2
    exit 1
fi
owner=${identity#Apple Distribution: }
names=("$identity" "${owner% (*}" "$team")
if [ -n "${GITHUB_ACTIONS:-}" ]; then
    for name in "${names[@]}"; do echo "::add-mask::$name"; done
fi

# export <method> <destination>: into $out/<method>
export_as() {
    local options=$secrets/$1.plist
    plutil -create xml1 "$options"
    plutil -insert method -string "$1" "$options"
    plutil -insert destination -string "$2" "$options"
    plutil -insert teamID -string "$team" "$options"
    plutil -insert signingStyle -string automatic "$options"
    plutil -insert signingCertificate -string "Apple Distribution" "$options"
    plutil -insert manageAppVersionAndBuildNumber -bool false "$options"
    quietly "export-$1" xcodebuild -exportArchive \
        -archivePath "$archive" -exportPath "$out/$1" -exportOptionsPlist "$options" \
        -allowProvisioningUpdates -authenticationKeyPath "$secrets/AuthKey.p8" \
        -authenticationKeyID "$APPLE_API_KEY_ID" -authenticationKeyIssuerID "$APPLE_API_ISSUER"
}

# First the one that stays here: when signing doesn't work, nothing was sent yet.
export_as release-testing export
openssl enc -aes-256-cbc -pbkdf2 -iter 600000 -salt -pass env:IOS_CERT_PASSWORD \
    -in "$(find "$out/release-testing" -name '*.ipa' | head -1)" -out "$out/NectarLink-usb.ipa.enc"
(cd "$archive" && zip -qry - dSYMs) >"$out/dSYMs.zip"
export_as app-store-connect upload
echo "Build $number is on its way to TestFlight: it shows up there once Apple has processed it."
