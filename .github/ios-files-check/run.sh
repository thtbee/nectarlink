#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puts the logic of the file features into a Swift package that builds on Linux, with small
# stand-ins for Apple's frameworks, and runs its tests. Temporary, while Macs are busy.
set -euo pipefail
gen=$(cd "$1" && pwd)
root=$PWD
here=$root/.github/ios-files-check
shell=$root/.github/ios-shell-check/stubs
p=$(mktemp -d)
s="$p/Sources"
mkdir -p "$s"/{NectarlinkCore,NectarlinkShared,NectarlinkDesign,os,CryptoKit,Security,UniformTypeIdentifiers,UIKit,UserNotifications,AppIntents,Photos,BackgroundTasks,NectarLink} "$p/Tests/AppTests"
header=$(basename "$gen"/*FFI.h)
ffi=${header%.h}
mkdir -p "$s/$ffi/include"
cp "$gen/$header" "$s/$ffi/include/"
echo "module $ffi { header \"$header\" export * }" >"$s/$ffi/include/module.modulemap"
echo "" >"$s/$ffi/empty.c"
sed "s/FFI_MODULE/$ffi/" "$here/Package.swift" >"$p/Package.swift"
cp "$gen"/*.swift ios/Packages/NectarlinkCore/Sources/NectarlinkCore/*.swift "$s/NectarlinkCore/"
# shell's stand-ins
for stub in os CryptoKit Security NectarlinkDesign; do cp "$shell/$stub.swift" "$s/$stub/"; done
sed -i "s/public struct OSLogPrivacy {/public struct OSLogPrivacy: Sendable {/" "$s/os/os.swift"
echo 'public enum NLProgressState: Sendable, Equatable { case running, paused, failed, done }' >>"$s/NectarlinkDesign/NectarlinkDesign.swift"
python3 - >>"$s/NectarlinkDesign/NectarlinkDesign.swift" <<'ICONS'
import re
t = open("ios/Packages/NectarlinkDesign/Sources/NectarlinkDesign/NLIcon.swift", encoding="utf-8").read()
print("public enum NLIcon: String, Sendable {\n" + "\n".join(re.findall(r'^    case \w+ = "[^"]+"$', t, re.M)) + "\n}")
ICONS
for stub in UniformTypeIdentifiers UIKit UserNotifications AppIntents; do cp "$here/stubs/$stub.swift" "$s/$stub/"; done
echo '' >"$s/Photos/empty.swift"
echo '' >"$s/BackgroundTasks/empty.swift"
cp ios/Packages/NectarlinkShared/Sources/NectarlinkShared/{AppGroup,Snapshot,CapabilityID,SecretStore,Outbox,ItemTypes,ShareNotice,ControlNotes,DirectSend,ShareKeys,KeptFile}.swift "$here/stubs/SharedLinux.swift" "$s/NectarlinkShared/"
a=ios/App
cp "$shell/App.swift" "$here/stubs/AppFiles.swift" \
  $a/App/{PC,AppModel,EventBridge,Router,PairingLink,Problem,LinkInbox,NodeLifecycle,Arrivals,SnapshotWriter,PreviewModel}.swift \
  $a/Features/Pairing/{PairingFlow,PairingTrouble}.swift $a/Platform/KeyVault.swift \
  $a/Features/Files/{OutgoingSources,PickedItems,WorkLedger,ContinuedRun,TransferWords,TransferNotices,SendJob,TransferCenter,ReceivedStore,ShareKeyKeeper}.swift \
  $a/Platform/Backup/{BackupStatus,BackupRound,BackupCenter}.swift $a/Features/OnPC/BackupWords.swift $a/Platform/Storage/SharedFolders.swift $a/Features/Capture/CaptureCenter.swift $a/Features/PCFiles/{PCFolder,PCFileFetcher,PCFilesPreview}.swift $a/Features/Watch/WatchOffer.swift $a/Features/Shortcuts/PCActionRunner.swift $a/Intents/PCAction.swift "$s/NectarLink/"
cp ios/Tests/files/{WorkLedgerTests,OutgoingSourcesTests,TransferCenterTests,FilesLogicTests,PCFilesTests,CaptureCenterTests,SharedFoldersTests,ShareKeyKeeperTests}.swift ios/Packages/NectarlinkShared/Tests/NectarlinkSharedTests/{Outbox,ItemTypes,ControlNotes,DirectSend,ShareKeys,KeptFile}Tests.swift "$p/Tests/AppTests/"
cat >"$p/Tests/AppTests/Helpers.swift" <<'SWIFT'
import Foundation
@testable import NectarLink
@MainActor func makeModel() -> AppModel { AppModel(defaults: UserDefaults(suiteName: "test-\(UUID().uuidString)") ?? .standard) }
func temporaryFolder() throws -> URL {
    let folder = URL.temporaryDirectory.appending(path: "nl-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
}
SWIFT
cp $a/Features/Mirror/{MirrorCenter,ScreenSource}.swift "$here/stubs/Mirror.swift" "$s/NectarLink/"
cp ios/Tests/mirror/MirrorCenterTests.swift "$p/Tests/AppTests/"
python3 - "$p" <<'PY'
import glob, re, sys
root = sys.argv[1]
def edit(path, change):
    path = f"{root}/{path}"
    text = open(path, encoding="utf-8").read()
    new = change(text)
    open(path, "w", encoding="utf-8").write(new)
def cut(text, start, end):
    a = text.index(start)
    return text[:a] + text[text.index(end, a):]
app, shared = "Sources/NectarLink", "Sources/NectarlinkShared"
edit(f"{shared}/SecretStore.swift", lambda t: t[:t.index("/// The keychain, readable")])
edit(f"{shared}/AppGroup.swift", lambda t: t.replace("FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: identifier)", "nil"))
edit(f"{app}/ContinuedRun.swift", lambda t: t[:t.index("/// `BGContinuedProcessingTask`. It has")])
edit(f"{app}/ReceivedStore.swift", lambda t: cut(cut(t, "    /// Keeps the list as the folder is", "    /// The core saved a transfer's files."), "    /// Adds pictures and videos to the photo library", "    // MARK: Inside"))
def screen(t):
    for name in ("CoreMedia", "CoreVideo", "ImageIO"): t = t.replace(f"import {name}\n", "")
    return t
edit(f"{app}/ScreenSource.swift", screen)
edit(f"{app}/SharedFolders.swift", lambda t: t.replace("try FileManager.default.trashItem(at: url, resultingItemURL: nil)", "throw CocoaError(.featureUnsupported)"))
sheet = open("ios/App/Features/Capture/CaptureSheet.swift", encoding="utf-8").read()
words = sheet[sheet.index("enum CaptureWords {"):sheet.index("/// Apple's camera for one photo.")]
open(f"{root}/{app}/CaptureWords.swift", "w").write('''import Foundation
enum ScanDocument { static func time(at date: Date, in zone: TimeZone) -> String { "" } }
@MainActor enum CaptureCamera { static var now: CaptureCenter.Camera { .missing }; static var isAppOnScreen: Bool { true } }
@MainActor enum CapturePreview { static func center() -> CaptureCenter? { nil } }
''' + words)
words = open("ios/App/Features/PCFiles/PCFilesScreen.swift", encoding="utf-8").read()
open(f"{root}/{app}/PCFilesWords.swift", "w").write("import Foundation\nimport NectarlinkDesign\nimport UniformTypeIdentifiers\n" + words[words.index("enum PCFilesWords {"):])
send = open("ios/App/Features/Files/SendSheets.swift", encoding="utf-8").read()
view = send[send.index("/// The words for a send in each state"):send.index("/// Settings about files")]
open(f"{root}/{app}/SendView.swift", "w").write("import Foundation\nimport NectarlinkCore\nimport NectarlinkDesign\n" + view)
def tests(t):
    t = cut(t, "    @Test func followsTheFolder()", "    @Test func onlyPicturesAndVideos")
    t = cut(t, '@Suite("ScanDocument")', '@MainActor\n@Suite("Send words")')
    t = cut(t, "    @Test func aTileIsKnownByItsPCAndItsOwnID()", "    /// A PC that takes what it's asked to.")
    return t.replace("import PDFKit\n", "")
edit("Tests/AppTests/FilesLogicTests.swift", tests)
edit("Tests/AppTests/OutgoingSourcesTests.swift", lambda t: cut(t, "    @Test func itIsStillFoundAfterTheApp", "    @Test func aFolderGoes"))
states = open("ios/App/Features/ScreenStates.swift", encoding="utf-8").read()
screens = states[states.index("/// What the made-up core has for the screens."):states.index("/// A report service that isn't there.")]
start = screens.index("        let size = CGSize(width: 320")
screens = screens[:start] + "        return Data()\n" + screens[screens.index("    }()", start):]
open(f"{root}/{app}/PreviewScreens.swift", "w").write("import Foundation\nimport NectarlinkCore\n" + screens)
for path in glob.glob(f"{root}/{app}/*.swift") + glob.glob(f"{root}/{shared}/*.swift") + glob.glob(f"{root}/Tests/AppTests/*.swift"):
    t = open(path, encoding="utf-8").read()
    t = re.sub(r"includingPropertiesForKeys: (?!nil)(?:Array\(\w+\)|\[[^\]]*\]|\w+)", "includingPropertiesForKeys: nil", t)
    t = t.replace("resourceValues(forKeys:", "stubValues(forKeys:").replace("setResourceValues(", "setStubValues(")
    t = t.replace("URLResourceValues", "StubValues").replace("URLResourceKey", "StubKey")
    t = re.sub(r",? ?\.completeFileProtection\w*", "", t)
    t = re.sub(r"\[\.protectionKey: [\w.()]+\]", "[:]", t)
    t = re.sub(r"(\w+)\.bookmarkData\(options: \[\], includingResourceValuesForKeys: nil, relativeTo: nil\)", r"\1.stubBookmark()", t)
    t = re.sub(r"URL\(resolvingBookmarkData: (.*?), options: \[\], relativeTo: nil, bookmarkDataIsStale: &stale\)", r"URL(stubBookmark: \1, stale: &stale)", t)
    # Linux lists a folder with whole paths, whatever it's asked for.
    t = t.replace("url.relativePath", "String(url.path.dropFirst(root.path.count + 1))")
    t = t.replace("Darwin.open(", "Glibc.open(").replace("Darwin.rename(", "Glibc.rename(").replace("import Darwin", "import Glibc")
    # Only for the names this script put in: a file that needs the import itself must have it.
    if re.search(r"\bStub(Key|Values)\b|stubValues|stubBookmark|SecurityScopedResource|NSFileCoordinator", t) and "import UniformTypeIdentifiers" not in t:
        t = "import enum UniformTypeIdentifiers.StubKey\nimport struct UniformTypeIdentifiers.StubValues\nimport class UniformTypeIdentifiers.NSFileCoordinator\n" + t
    if "Glibc." in t and "import Glibc" not in t: t = "import Glibc\n" + t
    t = t.replace(".formatted(.byteCount(style: .file))", ".description")
    open(path, "w", encoding="utf-8").write(t)
PY
cd "$p"
export LD_LIBRARY_PATH=$root/target/debug
link=(-Xlinker -L"$root/target/debug" -Xlinker -lnectarlink_ffi)
swift build --build-tests "${link[@]}" >build.log 2>&1 || { grep -E "error|warning: .*(actor|Sendable|race)" -A6 build.log | head -220; exit 1; }
grep -E "warning:" build.log | sort -u | head -40 || true
timeout 300 swift test --skip-build "${link[@]}" 2>&1 | grep -vE "^(◇|↳)|✔ Test (\"|[a-zA-Z_]+\()" | tail -120
