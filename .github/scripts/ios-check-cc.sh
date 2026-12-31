#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Stands in for Apple's C compiler while ios.yml checks the Rust core on Linux:
# nothing is linked there, so C code only has to look compiled. Questions about the
# compiler itself go to clang.
set -euo pipefail

out=
compiles=false
previous=
for arg in "$@"; do
    [ "$previous" != -o ] || out=$arg
    case "$arg" in
        -c | -S) compiles=true ;;
        -o?*) out=${arg#-o} ;;
    esac
    previous=$arg
done
if $compiles || [ -n "$out" ]; then
    [ -z "$out" ] || { mkdir -p "$(dirname "$out")" && : >"$out"; }
    exit 0
fi
exec clang "$@"
