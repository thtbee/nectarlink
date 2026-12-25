#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Installs the XcodeGen release the project is made with, for CI: into
# $RUNNER_TEMP, and onto the PATH of the steps after this one.
set -euo pipefail

version=2.49.1
sha256=85a9fc411a8d0c1679093b9cd56f6cc4d6b360758eb8a0819cc730e10730f63b
folder=${RUNNER_TEMP:?}

curl -fsSL --retry 3 -o "$folder/xcodegen.zip" \
    "https://github.com/yonaskolb/XcodeGen/releases/download/$version/xcodegen.zip"
echo "$sha256  $folder/xcodegen.zip" | shasum -a 256 -c -
unzip -q -o "$folder/xcodegen.zip" -d "$folder"
echo "$folder/xcodegen/bin" >>"${GITHUB_PATH:?}"
"$folder/xcodegen/bin/xcodegen" --version
