#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puts the app's logic into a Swift package that builds on Linux, with small stand-ins for
# Apple's frameworks, and runs its tests.
set -euo pipefail
gen=$1
root=$PWD
here=$root/.github/ios-doorbell-check
# Always the same place, so what a run before compiled of the core's Swift is still good.
p=/tmp/doorbell-pkg
rm -rf "$p/Sources" "$p/Tests" "$p/Package.swift"
mkdir -p "$p"/Sources/{NectarlinkCoreFFI/include,NectarlinkCore,NectarlinkShared,NectarlinkDesign,os,AVFoundation,AVFAudio,NectarLink} "$p/Tests/AppTests"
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
cp ios/Packages/NectarlinkShared/Sources/NectarlinkShared/{AppGroup,Snapshot,CapabilityID}.swift "$p/Sources/NectarlinkShared/"
find "$p/Sources" -type f -exec touch -d 2026-01-01T00:00:00Z {} +
cp "$here"/stubs/os.swift "$p/Sources/os/"
cp "$here"/stubs/NectarlinkDesign.swift "$p/Sources/NectarlinkDesign/"
cp "$here"/stubs/AVFoundation.swift "$p/Sources/AVFoundation/"
cp "$here"/stubs/App.swift "$p/Sources/NectarLink/"
a=ios/App
cp $a/App/{PC,AppModel,EventBridge,Router,PairingLink,Problem,Arrivals,SnapshotWriter,PreviewModel}.swift \
  $a/Features/Pairing/{PairingFlow,PairingTrouble}.swift "$p/Sources/NectarLink/"
f=$a/Features
if [ -d $f/Webcam ]; then cp $f/Webcam/{WebcamChoice,WebcamCamera,WebcamCenter}.swift "$here"/stubs/Webcam.swift "$p/Sources/NectarLink/"; fi
cp "$here"/stubs/AVFAudio.swift "$p/Sources/AVFAudio/"
if [ -d $f/Sound ]; then cp $f/Sound/{SoundPlan,MicCenter,PCSpeaker}.swift $f/Recorder/{RecordingStore,Recorder}.swift "$here"/stubs/Sound.swift "$p/Sources/NectarLink/"
sed -n '/^\/\/\/ Where the microphone/,/^}/p' $f/Sound/MicSource.swift 2>/dev/null | cat <(echo "import Foundation") - >"$p/Sources/NectarLink/MicSource.swift"
sed -n '/^\/\/\/ What records/,/^}/p' $f/Recorder/RecorderSource.swift 2>/dev/null | cat <(echo "import Foundation") - >"$p/Sources/NectarLink/RecorderSource.swift"
fi
cp $f/Remote/Input/*.swift $f/PcScreen/Input/*.swift $f/PcScreen/{ScreenQuality,PcScreenModel}.swift $f/Desk/{DeskTask,DeskStyle,DeskTaskStore}.swift $f/Watch/{WatchOffer,PieceReader}.swift $f/Bluetooth/PhoneBridge.swift $f/Timeline/{SecretText,HistoryText,TimelineModel}.swift $f/Clipboard/ClipSearch.swift \
  $f/Chat/{ChatItems,ChatOutbox}.swift $f/Home/HomeActivity.swift $f/PcControls/{PCSwitches,TrackPosition}.swift \
  $f/Deck/{DeckTiles,DeckModel}.swift $f/Doctor/DoctorChecks.swift $f/About/LicenceNotice.swift $f/Reports/ReportDraft.swift \
  $a/Platform/Folders.swift "$p/Sources/NectarLink/"
sed -n '/^\/\/\/ The time in its parts/,/^}/p' $f/Desk/DeskScreen.swift | cat <(echo "import Foundation") - >"$p/Sources/NectarLink/DeskTime.swift"
cp "$here"/stubs/Screens.swift "$p/Sources/NectarLink/"
# The doorbell, the core's life and the key's vault, without the keychain and CryptoKit.
cp $a/App/NodeLifecycle.swift $a/App/Doorbell/*.swift "$here"/stubs/Security.swift "$here"/stubs/Wave2.swift "$p/Sources/NectarLink/"
sed '/^import Security$/d; /^public struct KeychainStore/,$d; /^\/\/\/ The keychain, readable/,$d; s/^public //; s/^    public //' ios/Packages/NectarlinkShared/Sources/NectarlinkShared/SecretStore.swift >"$p/Sources/NectarLink/SecretStore.swift"
sed '/^import CryptoKit$/d; /^\/\/\/ Seals the core.s keys/,$d; s/SymmetricKey(size: .bits256).withUnsafeBytes { Data(\$0) }/Data((0..<32).map { _ in UInt8.random(in: 0...255) })/' $a/Platform/KeyVault.swift >"$p/Sources/NectarLink/KeyVault.swift"
cp ios/Tests/doorbell/*.swift ios/Tests/shell/{AppModelTests,NodeLifecycleTests}.swift "$p/Tests/AppTests/"
sed '/^@Suite("KeyVault")/,$d; /^import CryptoKit$/d; /^import Security$/d' ios/Tests/shell/KeyVaultTests.swift >"$p/Tests/AppTests/Secrets.swift"
if [ -d ios/Tests/sound ]; then cp ios/Tests/sound/SoundTests.swift "$p/Tests/AppTests/"; fi
if [ -d ios/Tests/webcam ]; then cp ios/Tests/webcam/WebcamTests.swift "$p/Tests/AppTests/"; fi
python3 - "$p" <<'PY'
import re, sys
root = sys.argv[1]
def edit(path, change):
    s = open(f"{root}/{path}").read()
    s = change(s)
    open(f"{root}/{path}", "w").write(s)
edit("Sources/NectarlinkShared/Snapshot.swift", lambda s: s.replace(", .completeFileProtectionUntilFirstUserAuthentication", ""))
edit("Sources/NectarlinkShared/AppGroup.swift", lambda s: s.replace("FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: identifier)", "nil"))
edit("Sources/NectarLink/DeckModel.swift", lambda s: s[:s.index("/// The pictures of every PC's Deck")].replace("import ImageIO\n", "").replace("import SwiftUI\n", ""))
edit("Sources/NectarLink/DoorbellRecords.swift", lambda s: s.replace(", .completeFileProtectionUntilFirstUserAuthentication", "").replace("values.isExcludedFromBackup = true", ""))
edit("Sources/NectarLink/ChatOutbox.swift", lambda s: s.replace(", .completeFileProtectionUntilFirstUserAuthentication", ""))
edit("Sources/NectarLink/Folders.swift", lambda s: s.replace("attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]", "attributes: nil"))
icons = open("ios/Packages/NectarlinkDesign/Sources/NectarlinkDesign/NLIcon.swift").read()
icons = icons[:icons.index("/// An icon at one of the design's sizes")].replace("import SwiftUI", "")
icons = "\n".join(l for l in icons.split("\n") if "var image: Image" not in l)
open(f"{root}/Sources/NectarlinkDesign/NLIcon.swift", "w").write(icons)
states = open("ios/App/Features/ScreenStates.swift").read()
screens = states[states.index("/// What the made-up core has for the screens."):states.index("/// A report service that isn't there.")]
start = screens.index("        let size = CGSize(width: 320")
end = screens.index("    }()", start)
screens = screens[:start] + "        return Data()\n" + screens[end:]
open(f"{root}/Sources/NectarLink/PreviewScreens.swift", "w").write("import Foundation\nimport NectarlinkCore\n" + screens)
PY
sed -i "/^import CoreGraphics$/d" "$p"/Sources/NectarLink/*.swift "$p"/Tests/AppTests/*.swift
cd "$p"
export LD_LIBRARY_PATH=$root/target/debug
swift build --build-tests -Xlinker -L"$root/target/debug" -Xlinker -lnectarlink_ffi 2>&1 | grep -v "^\[" | sed "s#$p#pkg#g" | tail -400
swift test --skip-build -Xlinker -L"$root/target/debug" -Xlinker -lnectarlink_ffi 2>&1 | tail -150
