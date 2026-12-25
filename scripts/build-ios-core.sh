#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds the Rust core for the iPhone app: the static library, as an XCFramework,
# and the Swift generated from it, both into ios/Packages/NectarlinkCore. Also the
# notices of the third-party code in it (ios/Resources/ThirdPartyNotices.txt).
#
#   scripts/build-ios-core.sh               for iPhones and the simulator, as released
#   scripts/build-ios-core.sh --device      only for iPhones
#   scripts/build-ios-core.sh --simulator   only for the simulator
#   ... --fast                              without the slow last optimizations (tests)
#
# Needs a Mac with Apple silicon, Xcode and rustup.
set -euo pipefail

self=$(cd "$(dirname "$0")" && pwd)/${0##*/}
cd "$(dirname "$0")/.."

device=false
simulator=false
profile=()
for arg in "$@"; do
    case "$arg" in
        --device) device=true ;;
        --simulator) simulator=true ;;
        --fast) profile=(--config 'profile.ios.lto="off"' --config profile.ios.codegen-units=16) ;;
        *)
            sed -n '4,13s/^# \{0,1\}//p' "$self" >&2
            exit 2
            ;;
    esac
done
if ! $device && ! $simulator; then
    device=true
    simulator=true
fi

# The app's deployment target (ios/project.yml). The C code in the core (SQLite,
# aws-lc, ring) is compiled for it too.
export IPHONEOS_DEPLOYMENT_TARGET=26.0

package=ios/Packages/NectarlinkCore
work=target/ios-core
rm -rf "$work"
mkdir -p "$work/swift" "$work/headers"

targets=()
if $device; then targets+=(aarch64-apple-ios); fi
if $simulator; then targets+=(aarch64-apple-ios-sim); fi
rustup target add "${targets[@]}"

libraries=()
for target in "${targets[@]}"; do
    # Only the static library: the crate's cdylib is Android's. And without the
    # features only Android has a use for.
    cargo rustc --locked -p nectarlink-ffi --no-default-features --lib --crate-type staticlib \
        --profile ios --target "$target" ${profile[@]+"${profile[@]}"}
    libraries+=(-library "target/$target/ios/libnectarlink_ffi.a" -headers "$work/headers")
done

# The Swift and the C header are the same for every target.
cargo run --quiet --locked -p nectarlink-ffi --features bindgen --bin uniffi-bindgen -- \
    generate --library "target/${targets[0]}/ios/libnectarlink_ffi.a" \
    --language swift --no-format --out-dir "$work/swift"
mv "$work/swift/NectarlinkCoreFFI.h" "$work/headers/"
mv "$work/swift/NectarlinkCoreFFI.modulemap" "$work/headers/module.modulemap"

rm -rf "$package/NectarlinkCoreFFI.xcframework"
xcodebuild -create-xcframework "${libraries[@]}" -output "$package/NectarlinkCoreFFI.xcframework"
mkdir -p "$package/Sources/NectarlinkCore/Generated"
mv "$work/swift/NectarlinkCore.swift" "$package/Sources/NectarlinkCore/Generated/"
rm -rf "$work"

# What About shows: the license of every crate in the library, and of the fonts.
cargo run --quiet --locked -p xtask -- notices ios/Resources/ThirdPartyNotices.txt --target aarch64-apple-ios

du -sh "$package/NectarlinkCoreFFI.xcframework"/*/
