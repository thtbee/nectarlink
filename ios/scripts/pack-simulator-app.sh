#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Packs the app built for the simulator into one file to install on a hosted
# iPhone or a Mac's simulator, and refuses one that isn't whole.
#
#   ios/scripts/pack-simulator-app.sh <NectarLink.app> <folder>
#
# Writes <folder>/NectarLink-iPhone-simulator-<commit>.zip. In CI, its path is
# the step's output `zip`.
set -euo pipefail

app=${1:?the app}
folder=${2:?the folder}

missing=()
# The program of the app and of each extension it carries.
[ -d "$app" ] || missing+=("$app")
for bundle in "$app" "$app"/PlugIns/NectarLinkShare.appex "$app"/PlugIns/NectarLinkWidgets.appex; do
    name=$(basename "${bundle%.*}")
    [ -s "$bundle/Info.plist" ] || missing+=("$name: Info.plist")
    if [ ! -x "$bundle/$name" ]; then
        missing+=("$name: its program")
    elif [[ " $(lipo -archs "$bundle/$name") " != *" arm64 "* ]]; then
        missing+=("$name: a program for Apple silicon, where hosted iPhones run")
    # Xcode keeps a debug build's code in a library beside a small starter.
    elif [[ $(otool -L "$bundle/$name") == *"$name.debug.dylib"* ]] && [ ! -s "$bundle/$name.debug.dylib" ]; then
        missing+=("$name: its code ($name.debug.dylib)")
    fi
done
[ -s "$app/ThirdPartyNotices.txt" ] || missing+=("the third-party notices")
if [ ${#missing[@]} -gt 0 ]; then
    echo "This app isn't whole, so it isn't packed. Missing:" >&2
    printf '  %s\n' "${missing[@]}" >&2
    exit 1
fi

commit=${GITHUB_SHA:-$(git -C "$(dirname "$0")" rev-parse HEAD)}
zip=$folder/NectarLink-iPhone-simulator-${commit:0:9}.zip
ditto -c -k --keepParent "$app" "$zip"
ls -lh "$zip"
[ -z "${GITHUB_OUTPUT:-}" ] || echo "zip=$zip" >>"$GITHUB_OUTPUT"
