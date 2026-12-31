// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import CryptoKit
import dnssd
import Foundation
import NectarlinkCore
import NectarlinkShared
import Network
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import NectarLink

@Suite("Discovery")
struct DiscoveryTests {
    @Test func aBonjourNameIsTheSameIDInAnotherAlphabet() {
        // The 32 bytes 0…31 in both alphabets.
        let base32 = "aaaqeayeaudaocajbifqydiob4ibceqtcqkrmfyydenbwha5dypq"
        let zBase32 = "yyyoryarywdyqnyjbefoadeqbhebnrounoktcfaadrpbs8y7daxo"
        #expect(Discovery.deviceID(base32) == zBase32)
        #expect(Discovery.deviceID(base32.uppercased()) == zBase32)
    }

    @Test func addressesAreWrittenAsText() throws {
        var v4 = sockaddr_in()
        v4.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        v4.sin_family = sa_family_t(AF_INET)
        inet_pton(AF_INET, "192.168.1.20", &v4.sin_addr)
        let text = withUnsafePointer(to: &v4) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { BonjourResolver.text($0) }
        }
        #expect(text == "192.168.1.20")
    }

    @Test func aRefusalIsToldFromOtherErrors() {
        #expect(Discovery.isRefusal(.dns(DNSServiceErrorType(-65570))))
        #expect(!Discovery.isRefusal(.dns(DNSServiceErrorType(-65563))))
        #expect(!Discovery.isRefusal(.posix(.ENETDOWN)))
    }

    /// A PC on this Mac's network, played by the system's own Bonjour.
    @Test(.timeLimit(.minutes(1))) func findsAServiceWithItsNameAndAddresses() async throws {
        let id = "aaaqeayeaudaocajbifqydiob4ibceqtcqkrmfyydenbwha5dypq"
        let listener = try NWListener(using: .udp)
        listener.service = NWListener.Service(
            name: id, type: Discovery.service, txtRecord: NWTXTRecord([Discovery.nameKey: "Studio PC"])
        )
        listener.newConnectionHandler = { $0.cancel() }
        listener.start(queue: .global())
        defer { listener.cancel() }

        let (events, continuation) = AsyncStream.makeStream(of: Discovery.Event.self)
        let discovery = Discovery { continuation.yield($0) }
        discovery.start()
        defer { discovery.stop() }
        for await event in events {
            // The name can come a moment after the address, as a sighting of its own. One that
            // never comes ends this test by its time limit.
            guard case .seen(let pc) = event, pc.id == id, let name = pc.name else { continue }
            #expect(name == "Studio PC")
            #expect(pc.port == listener.port?.rawValue)
            #expect(!pc.addresses.isEmpty)
            break
        }
    }
}

@Suite("Announcer")
struct AnnouncerTests {
    @Test func aRecordHasTheLengthBeforeEachString() {
        #expect(Announcer.record(["a=b", "é"]) == Data([3, 0x61, 0x3D, 0x62, 2, 0xC3, 0xA9]))
        #expect(Announcer.record([]) == Data([0]))
        #expect(Announcer.record([String(repeating: "x", count: 256)]) == nil)
    }

    /// Found by the app's own search, through the system: as a PC would see it, then gone.
    @Test(.timeLimit(.minutes(1))) func theIPhoneIsThereOnlyWhileItsAnnounced() async throws {
        let id = "aeaqeayeaudaocajbifqydiob4ibceqtcqkrmfyydenbwha5dypq"
        let (events, continuation) = AsyncStream.makeStream(of: Discovery.Event.self)
        let discovery = Discovery { continuation.yield($0) }
        discovery.start()
        defer { discovery.stop() }
        let announcer = Announcer()
        announcer.announce(.init(service: Discovery.service, instance: id, port: 41_234, txt: ["user-data=My iPhone"]))
        var wasNamed = false
        for await event in events {
            // As above: the name may follow the address.
            if case .seen(let phone) = event, phone.id == id, let name = phone.name {
                #expect(name == "My iPhone")
                #expect(phone.port == 41_234)
                wasNamed = true
                announcer.announce(nil)
            }
            if event == .lost(id) { break }
        }
        // Gone because it was taken back, and not before anyone could read its name.
        #expect(wasNamed)
    }
}

/// One after the other: there's only one clipboard.
@Suite("Platform", .serialized)
struct PlatformTests {
    @Test func theRingIsASoundThatPlays() throws {
        let player = try AVAudioPlayer(data: Ringer.tone())
        #expect(abs(player.duration - 1) < 0.01)
    }

    @Test func aClipLandsOnTheClipboard() {
        let board = Pasteboard()
        #expect(board.write("plain", html: "<b>plain</b>", rtf: "{\\rtf1 plain}"))
        #expect(UIPasteboard.general.hasStrings)
        #expect(UIPasteboard.general.types.contains("public.html"))
    }

    /// Byte for byte, so a PC knows it when it's sent back.
    @Test @MainActor func aPCsPictureLandsAsItCame() throws {
        let board = Pasteboard()
        for (type, mime) in [(UTType.png, "image/png"), (.jpeg, "image/jpeg")] {
            let file = try CopiedPictureTests.file(type)
            #expect(board.writeImage(file, mime: mime))
            #expect(PCActionRunner.read(.general) == .image(file))
        }
    }

    @Test func aPasswordGoesUnlessSomethingWasCopiedSince() {
        let board = Pasteboard()
        #expect(board.writePrivate("hunter2"))
        board.clearPrivate()
        #expect(UIPasteboard.general.numberOfItems == 0)

        #expect(board.writePrivate("hunter2"))
        #expect(board.write("mine"))
        board.clearPrivate()
        #expect(UIPasteboard.general.hasStrings)
    }

    @Test func onlyWebLinksAreShown() async throws {
        let shown = Box<[URL]>([])
        let records = UnlockRecords(file: try temporaryFolder().appending(path: "keys"))
        let platform = IOSPlatform(
            screens: .init(ring: { _ in }, link: { _, url in shown.value.append(url) }, task: { _, _ in }, photosAskedFor: {}),
            unlock: UnlockKeys(chip: FakeChip(), records: records, prompter: UnlockPrompter(desk: await UnlockDesk())),
            photos: PhotoLibrary(exports: .temporaryDirectory), book: ContactBook(), isShared: { _ in false },
            openFile: { _ in nil }, facts: { nil }
        )
        // Turned off, nothing is read, whatever iOS allows.
        #expect(throws: ReadFailure.self) { try platform.photoAlbums() }
        #expect(throws: ReadFailure.self) { try platform.contacts(query: nil, offset: 0, limit: 10) }
        #expect(platform.backupContacts(after: 0, limit: 10, seen: nil)?.readable == false)
        #expect(platform.openLink(fromId: "pc", url: "https://nectarlink.org"))
        #expect(!platform.openLink(fromId: "pc", url: "tel:123"))
        #expect(!platform.openLink(fromId: "pc", url: "javascript:alert(1)"))
        try await eventually { shown.value.count == 1 }
    }

    @Test func aNewIPhoneIsCalledByItsHardwareName() {
        #expect(ThisDevice.model("iPhone17,1") == "iPhone 16 Pro")
        #expect(ThisDevice.model("iPhone99,1") == "iPhone99,1")
        #expect(!ThisDevice.identifier.isEmpty)
    }

    @Test @MainActor func aNotificationKnowsWhatItOpens() throws {
        let url = try #require(URL(string: "https://nectarlink.org/a?b=c:d"))
        for target in [Notifier.Target.link(url), .chat("pc:1"), .received, .home] {
            #expect(Notifier.Target(["nl.open": target.text]) == target)
        }
        #expect(Notifier.Target(["nl.open": "outbox"]) == .home)
        #expect(Notifier.Target([:]) == .home)
    }

    @Test @MainActor func arrivalsReplaceTheirEarlierSelves() throws {
        let arrivals = Arrivals()
        let url = try #require(URL(string: "https://nectarlink.org"))
        let link = Arrival(id: "1", pc: "a", pcName: "A", kind: .link(url))
        arrivals.add(link)
        arrivals.add(Arrival(id: "2", pc: "b", pcName: "B", kind: .logRequest))
        arrivals.add(link)
        #expect(arrivals.items.map(\.id) == ["1", "2"])
        arrivals.forget(pc: "a")
        #expect(arrivals.first?.id == "2")
    }
}

@Suite("Snapshot")
struct SnapshotTests {
    @Test func readsBackWhatItWrote() async throws {
        let file = try temporaryFolder().appending(path: "snapshot.json")
        let changes = NodeLifecycleTests.Counter()
        let writer = SnapshotWriter(file: file) { changes.up() }
        let pc = PreviewModel.pc()
        let snapshot = Snapshot(pcs: [.init(pc)], selected: pc.id, connectedOnce: true, at: Date(timeIntervalSince1970: 5))
        await writer.write(snapshot)
        #expect(Snapshot.read(from: file) == snapshot)
        #expect(snapshot.selectedPC?.link == .connected)
        #expect(snapshot.selectedPC?.deck.first?.page == "Main")

        // Only the time differs: nothing to write, nothing to refresh.
        await writer.write(Snapshot(pcs: [.init(pc)], selected: pc.id, connectedOnce: true, at: Date(timeIntervalSince1970: 9)))
        #expect(changes.value == 1)
        #expect(Snapshot.read(from: file)?.writtenMs == 5000)
    }

    @Test func aFileFromANewerAppIsLeftAlone() throws {
        let file = try temporaryFolder().appending(path: "snapshot.json")
        try Data(#"{"version":2,"written_ms":1,"connected_once":true,"pcs":[]}"#.utf8).write(to: file)
        #expect(Snapshot.read(from: file) == nil)
        #expect(Snapshot.read(from: file.appending(path: "none")) == nil)
    }

    @Test func theKeysAreTheOnesTheExtensionsRead() throws {
        let snapshot = Snapshot(
            writtenMs: 1, connectedOnce: false, selected: nil,
            pcs: [.init(id: "a", name: "A", os: "linux", link: .offline, lastSeenMs: 2, canWake: true)]
        )
        let json = try #require(String(data: JSONEncoder().encode(snapshot), encoding: .utf8))
        for key in ["written_ms", "connected_once", "last_seen_ms", "can_wake"] { #expect(json.contains("\"\(key)\"")) }
    }
}
