#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Sets the workspace's version (a nightly's, say 0.1.5-nightly.7, or a
# canary's, the last nightly's with +canary.<commit>) in
# Cargo.toml: the [workspace.package] version and our own crates' entries in
# [workspace.dependencies], which must match it. Nothing else changes.
set -euo pipefail

new="${1:?usage: set-version.sh <version>}"
if ! [[ "${new}" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-nightly\.[0-9]+(\+canary\.[0-9a-f]{7,40})?)?$ ]]; then
    echo "error: ${new} is neither a release, a nightly nor a canary version" >&2
    exit 1
fi
manifest="$(dirname "$0")/../../Cargo.toml"
old="$(awk -F'"' '/^version = "/ { print $2; exit }' "${manifest}")"
if [[ -z "${old}" ]]; then
    echo "error: no version in ${manifest}" >&2
    exit 1
fi
[[ "${old}" == "${new}" ]] && exit 0
# Dots in the old version are matched literally.
pattern="${old//./\\.}"
# -i with its suffix attached works in GNU and BSD (macOS) sed alike.
sed -i.orig -e "s/^version = \"${pattern}\"/version = \"${new}\"/" \
    -e "/path = /s/version = \"${pattern}\"/version = \"${new}\"/" "${manifest}"
rm -f "${manifest}.orig"
grep -c "\"${new}\"" "${manifest}" >/dev/null
# The phone app's version for F-Droid's update checker (android/app/version.properties),
# which can't run build.gradle.kts: the same version and the code Gradle gives it.
plain="${new%%+*}"
IFS=. read -r major minor patch <<<"${plain%%-*}"
case "${plain}" in
    *-nightly.*) build="${plain##*-nightly.}" ;;
    *) build=999 ;;
esac
code=$((major * 10000000 + minor * 100000 + patch * 1000 + 10#${build}))
properties="$(dirname "$0")/../../android/app/version.properties"
{
    echo "# The phone app's version, written out for F-Droid's update checker"
    echo "# (android/fdroid/app.nectarlink.yml), which can't run build.gradle.kts. It follows"
    echo "# Cargo.toml: .github/scripts/set-version.sh writes both, and the build stops"
    echo "# when a release's don't match."
    echo "versionName=${new}"
    echo "versionCode=${code}"
} >"${properties}"
# The iPhone app's (ios/project.yml), where Apple takes only the three numbers.
sed -i.orig -e "s/^\( *MARKETING_VERSION:\) .*/\1 ${plain%%-*}/" "$(dirname "$0")/../../ios/project.yml"
rm -f "$(dirname "$0")/../../ios/project.yml.orig"
# The widget for KDE Plasma's, which Plasma shows (desktop/plasma/pack.py checks it matches).
widget="$(dirname "$0")/../../desktop/plasma/package/metadata.json"
sed -i.orig -e "s/^\( *\"Version\": \"\)[^\"]*\"/\1${new}\"/" "${widget}"
rm -f "${widget}.orig"
grep -c "\"Version\": \"${new}\"" "${widget}" >/dev/null
# Our own crates' entries in Cargo.lock follow, so `--locked` builds still
# pass; no dependency changes version.
(cd "$(dirname "${manifest}")" && { cargo update --workspace --offline 2>/dev/null || cargo update --workspace; })
echo "version ${old} -> ${new}"
