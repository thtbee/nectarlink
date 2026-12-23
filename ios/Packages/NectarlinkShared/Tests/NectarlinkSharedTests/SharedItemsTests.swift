// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import NectarlinkShared

/// What other apps hand to the share sheet, as they hand it over.
@MainActor
@Suite struct SharedItemsTests {
    let folder: URL
    let outbox: Outbox

    init() throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "shared-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        outbox = Outbox(group: folder)
    }

    func share(_ providers: [NSItemProvider]) async throws -> (items: [OutboxManifest.Item], place: URL) {
        var draft = try outbox.begin(pc: "pc", source: .share)
        for provider in providers { try await SharedItems.add(provider, to: &draft) }
        try draft.commit()
        let entry = try #require(outbox.waiting().first { $0.id == draft.id })
        return (try entry.manifest.get().items, entry.folder)
    }

    func write(_ text: String, to path: String) throws -> URL {
        let url = folder.appending(path: path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
        return url
    }

    @Test func aFileGoesAsAFileAlsoWhenItsAText() async throws {
        let file = try write("milk", to: "Shopping list.txt")
        let provider = try #require(NSItemProvider(contentsOf: file))
        // Files and the share sheet give the name without its ending.
        provider.suggestedName = "Shopping list"
        let (items, place) = try await share([provider])
        #expect(items.map(\.kind) == [.file])
        #expect(items[0].name == "Shopping list.txt")
        #expect(items[0].size == 4)
        #expect(try Data(contentsOf: place.appending(path: "items/0")) == Data("milk".utf8))
        // It's the other app's, and stays there.
        #expect(FileManager.default.fileExists(atPath: file.path))
    }

    /// An app that forgot the name still gave the file, or its address.
    @Test func aFileWithoutANameIsCalledWhatItsCalledWhereItLies() async throws {
        let file = try write("milk", to: "Shopping list.txt")
        let lent = NSItemProvider()
        lent.registerFileRepresentation(for: .plainText, visibility: .all, openInPlace: true) { done in
            done(file, false, nil)
            return nil
        }
        let addressed = NSItemProvider()
        addressed.registerFileRepresentation(for: .pdf, visibility: .all) { done in
            done(file, false, nil)
            return nil
        }
        addressed.registerDataRepresentation(for: .fileURL, visibility: .all) { done in
            done(URL(filePath: "/Documents/Invoice 7.pdf").dataRepresentation, nil)
            return nil
        }
        #expect(await SharedItems.fileName(of: lent) == "Shopping list.txt")
        #expect(await SharedItems.fileName(of: addressed) == "Invoice 7.pdf")
        #expect(FileManager.default.fileExists(atPath: file.path))
    }

    /// iOS doesn't always tell the name: then the kind of file is still right.
    @Test func aFileNobodyNamedStillHasItsEnding() async throws {
        let provider = try #require(NSItemProvider(contentsOf: write("milk", to: "Shopping list.txt")))
        let types = provider.registeredTypeIdentifiers.joined(separator: ","), lent = provider.registeredTypeIdentifiers(fileOptions: .openInPlace)
        let address: Int = await withCheckedContinuation { found in
            _ = provider.loadDataRepresentation(for: .fileURL) { data, _ in found.resume(returning: data?.count ?? -1) }
        }
        let (items, _) = try await share([provider])
        print("NL-MEASURED unnamed_file \(items[0].name) types=\(types) lent=\(lent) address_bytes=\(address)")
        #expect(items.map(\.kind) == [.file])
        #expect((items[0].name as NSString).pathExtension == "txt")
    }

    @Test func aWebPageIsALinkAndASentenceIsAText() async throws {
        let page = NSItemProvider(object: URL(string: "https://nectarlink.org/a?b=c")! as NSURL)
        let sentence = NSItemProvider(object: "Hello there" as NSString)
        let (items, _) = try await share([page, sentence])
        #expect(items.map(\.kind) == [.link, .text])
        #expect(items.map(\.text) == ["https://nectarlink.org/a?b=c", "Hello there"])
    }

    @Test func anAddressThePCWouldntOpenIsAText() async throws {
        let (items, _) = try await share([NSItemProvider(object: URL(string: "mailto:a@b.c")! as NSURL)])
        #expect(items.map(\.kind) == [.text])
        #expect(items[0].text == "mailto:a@b.c")
    }

    @Test func aScreenshotWithoutAFileIsAPicture() async throws {
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 40, height: 40)).image { $0.fill(CGRect(x: 0, y: 0, width: 40, height: 40)) }
        let (items, place) = try await share([NSItemProvider(object: picture)])
        #expect(items.map(\.kind) == [.file])
        #expect(UTType(items[0].type)?.conforms(to: .image) == true)
        #expect(!(items[0].name as NSString).pathExtension.isEmpty)
        #expect(try UIImage(data: Data(contentsOf: place.appending(path: "items/0"))) != nil)
    }

    @Test func aFolderComesWithEverythingAndItsPlace() async throws {
        _ = try write("1", to: "Trip/one.txt")
        _ = try write("22", to: "Trip/Day 1/two.txt")
        let provider = NSItemProvider()
        let trip = folder.appending(path: "Trip", directoryHint: .isDirectory)
        provider.registerFileRepresentation(for: .folder, visibility: .all, openInPlace: true) { done in
            done(trip, false, nil)
            return nil
        }
        let (items, _) = try await share([provider])
        #expect(Dictionary(uniqueKeysWithValues: items.map { ($0.name, $0.folder) }) == ["one.txt": "Trip", "two.txt": "Trip/Day 1"])
        #expect(FileManager.default.fileExists(atPath: trip.appending(path: "one.txt").path))
    }

    @Test func onlyARealEndingMakesAFileName() {
        #expect(SharedItems.isFileName("Shopping list.txt"))
        #expect(!SharedItems.isFileName("Version 1.2"))
        #expect(!SharedItems.isFileName("A title"))
        #expect(!SharedItems.isFileName(nil))
    }

    @Test func whatCantBeReadIsAnErrorAndNotNothing() async throws {
        let broken = NSItemProvider()
        broken.registerFileRepresentation(for: .png, visibility: .all) { done in
            done(nil, false, CocoaError(.fileReadCorruptFile))
            return nil
        }
        var draft = try outbox.begin(pc: nil, source: .share)
        await #expect(throws: (any Error).self) { try await SharedItems.add(broken, to: &draft) }
        await #expect(throws: (any Error).self) { try await SharedItems.add(NSItemProvider(), to: &draft) }
        #expect(draft.manifest.items.isEmpty)
        draft.discard()
    }
}
