#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puts the app's logic into a Swift package that builds on Linux, with small stand-ins for
# Apple's frameworks, and runs its tests.
set -euo pipefail
gen=$1
root=$PWD
here=$root/.github/ios-shell-check
p=$(mktemp -d)
mkdir -p "$p"/Sources/{NectarlinkCoreFFI/include,NectarlinkCore,NectarlinkShared,NectarlinkDesign,os,CryptoKit,Security,NectarLink} "$p/Tests/AppTests"
cp "$here/Package.swift" "$p/"
cp "$gen"/*FFI.h "$p/Sources/NectarlinkCoreFFI/include/"
header=$(basename "$gen"/*FFI.h)
ffi=${header%.h}
echo "module $ffi { header \"$header\" export * }" >"$p/Sources/NectarlinkCoreFFI/include/module.modulemap"
echo "" >"$p/Sources/NectarlinkCoreFFI/empty.c"
sed -i "s/FFI_MODULE/$ffi/" "$p/Package.swift"
mv "$p/Sources/NectarlinkCoreFFI" "$p/Sources/$ffi" 2>/dev/null || true
cp "$gen"/*.swift "$p/Sources/NectarlinkCore/"
cp ios/Packages/NectarlinkCore/Sources/NectarlinkCore/*.swift "$p/Sources/NectarlinkCore/"
cp ios/Packages/NectarlinkShared/Sources/NectarlinkShared/{AppGroup,Snapshot,CapabilityID,SecretStore}.swift "$p/Sources/NectarlinkShared/"
cp "$here"/stubs/os.swift "$p/Sources/os/"
cp "$here"/stubs/CryptoKit.swift "$p/Sources/CryptoKit/"
cp "$here"/stubs/Security.swift "$p/Sources/Security/"
cp "$here"/stubs/NectarlinkDesign.swift "$p/Sources/NectarlinkDesign/"
cp "$here"/stubs/SharedLinux.swift "$p/Sources/NectarlinkShared/"
cp "$here"/stubs/App.swift "$p/Sources/NectarLink/"
a=ios/App
cp $a/App/{PC,AppModel,EventBridge,Router,PairingLink,Problem,LinkInbox,NodeLifecycle,Arrivals,SnapshotWriter,PreviewModel}.swift \
  $a/Features/Pairing/{PairingFlow,PairingTrouble}.swift $a/Platform/KeyVault.swift "$p/Sources/NectarLink/"
cp ios/Tests/shell/{AppModelTests,RouterTests,PairingTests,NodeLifecycleTests,KeyVaultTests}.swift "$p/Tests/AppTests/"
# The keychain itself is Apple's.
python3 - "$p" <<'PY'
import re, sys
root = sys.argv[1]
def edit(path, change):
    s = open(f"{root}/{path}").read()
    s = change(s)
    open(f"{root}/{path}", "w").write(s)
edit("Sources/NectarlinkShared/SecretStore.swift", lambda s: s[:s.index("/// The keychain, readable")])
edit("Sources/NectarlinkShared/Snapshot.swift", lambda s: s.replace(", .completeFileProtectionUntilFirstUserAuthentication", ""))
edit("Sources/NectarlinkShared/AppGroup.swift", lambda s: s.replace("FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: identifier)", "nil"))
edit("Tests/AppTests/KeyVaultTests.swift", lambda s: s[:s.index("    /// The simulator's own keychain.")] + "}\n")
states = open("ios/App/Features/ScreenStates.swift").read()
screens = states[states.index("/// What the made-up core has for the screens."):states.index("/// A report service that isn't there.")]
start = screens.index("        let size = CGSize(width: 320")
end = screens.index("    }()", start)
screens = screens[:start] + "        return Data()\n" + screens[end:]
open(f"{root}/Sources/NectarLink/PreviewScreens.swift", "w").write("import Foundation\nimport NectarlinkCore\n" + screens)
PY
cd "$p"
export LD_LIBRARY_PATH=$root/target/debug
swift build --build-tests -Xlinker -L"$root/target/debug" -Xlinker -lnectarlink_ffi 2>&1 | grep -v "^\[" | tail -150
swift test --skip-build -Xlinker -L"$root/target/debug" -Xlinker -lnectarlink_ffi 2>&1 | tail -150
