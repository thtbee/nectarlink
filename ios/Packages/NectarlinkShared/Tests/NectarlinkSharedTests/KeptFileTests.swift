// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Testing
@testable import NectarlinkShared

@Suite("A small file kept whole")
struct KeptFileTests {
    private let folder = FileManager.default.temporaryDirectory.appending(path: "kept-\(UUID().uuidString)", directoryHint: .isDirectory)
    private var file: URL { folder.appending(path: "list.json", directoryHint: .notDirectory) }

    private func kept() -> KeptFile<[String]> { KeptFile(file, empty: []) }
    private var names: Set<String> { Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []) }

    @Test func noFileIsAnEmptyList() throws {
        let list = kept()
        #expect(try list.read().isEmpty && list.value == [])
        #expect(names.isEmpty)
        try list.change { $0.append("a") }
        #expect(try list.read() == ["a"] && kept().read() == ["a"])
    }

    @Test func nothingIsWrittenBeforeItCouldBeRead() throws {
        try kept().change { $0 = ["a", "b"] }
        let away = folder.appending(path: "away")
        try FileManager.default.moveItem(at: file, to: away)
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false)
        let list = kept()
        #expect(list.value == nil)
        #expect(throws: KeptFileUnreadable()) { try list.read() }
        #expect(throws: KeptFileUnreadable()) { try list.change { $0.append("c") } }
        #expect(names == ["list.json", "away"])
        // Later, in the same process, it's all there.
        try FileManager.default.removeItem(at: file)
        try FileManager.default.moveItem(at: away, to: file)
        try list.change { $0.append("c") }
        #expect(try kept().read() == ["a", "b", "c"])
    }

    @Test(arguments: ["", "nonsense", #"{"another":"shape"}"#])
    func aDamagedOneIsPutAside(text: String) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for name in ["list.json.damaged", "list.json.damaged2"] {
            try Data(text.utf8).write(to: file)
            let list = kept()
            #expect(try list.read().isEmpty)
            try list.change { $0 = ["new"] }
            #expect(try Data(contentsOf: folder.appending(path: name)) == Data(text.utf8))
            #expect(try kept().read() == ["new"])
        }
    }

    @Test func whatCantBeWrittenIsntPretended() throws {
        struct No: Error {}
        let list = kept()
        try list.change { $0 = ["a"] }
        #expect(throws: No.self) {
            try list.change { value in
                value = []
                throw No()
            }
        }
        #expect(list.value == ["a"])
        // A folder in the way of the next write: here and on disk it stays what it was.
        try FileManager.default.removeItem(at: folder)
        try Data().write(to: URL(filePath: folder.path))
        #expect(throws: (any Error).self) { try list.change { $0.append("b") } }
        #expect(list.value == ["a"])
        try FileManager.default.removeItem(at: folder)
    }

    @Test func withoutAFileItsKeptInMemory() throws {
        let list = KeptFile<[String]>(nil, empty: ["x"])
        try list.change { $0.append("y") }
        #expect(try list.read() == ["x", "y"])
    }

    /// The iPhone is locked, and the app goes on in the background: nothing shared is thrown away.
    @Test func anItemInTheOutboxThatCantBeReadNowIsntDamaged() throws {
        let id = UUID(), item = folder.appending(path: id.uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: item.appending(path: "manifest.json"), withIntermediateDirectories: true)
        #expect(throws: OutboxError.unreadable) { try Outbox.manifest(in: item, id: id).get() }
        #expect(throws: OutboxError.damaged) { try Outbox.manifest(in: folder.appending(path: "none"), id: id).get() }
    }
}
