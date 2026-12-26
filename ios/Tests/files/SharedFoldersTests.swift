// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Testing
@testable import NectarLink

/// The folders a PC may open: what it sees and may change, and that nothing leads out of them.
@Suite("Shared folders")
struct SharedFoldersTests {
    private let place: URL
    private let own: URL
    private let work: URL
    private let outside: URL
    private let folders: SharedFolders

    init() throws {
        place = URL.temporaryDirectory.appending(path: "folders-\(UUID().uuidString)", directoryHint: .isDirectory)
        own = place.appending(path: "Documents", directoryHint: .isDirectory)
        work = place.appending(path: "Work", directoryHint: .isDirectory)
        outside = place.appending(path: "Outside", directoryHint: .isDirectory)
        for folder in [own, work, outside] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        try Data("secret".utf8).write(to: outside.appending(path: "secret.txt"))
        folders = SharedFolders(own: own, list: place.appending(path: "list/shared.json"))
    }

    private func make(_ path: String, _ text: String = "text", in folder: URL) throws {
        let url = folder.appending(path: path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }

    private func staged(_ text: String) throws -> String {
        let url = place.appending(path: "staged-\(UUID().uuidString)")
        try Data(text.utf8).write(to: url)
        return url.path
    }

    private func text(_ path: String, in folder: URL) -> String? { try? String(contentsOf: folder.appending(path: path), encoding: .utf8) }

    private func names(_ path: String) throws -> Set<String> { Set(try folders.list(path).map(\.name)) }

    // MARK: Looking

    @Test func atTheTopAreTheSharedFolders() throws {
        try folders.add(work)
        try make("Received/a.txt", "four", in: own)
        try make("Received/.nectarlink-part-1", in: own)
        try make(".Trash/old.txt", in: own)
        try make("plan.txt", "12345", in: work)
        #expect(try names("") == ["NectarLink", "Work"])
        #expect(try folders.list("").allSatisfy(\.isDir))
        // What's half here, and what was thrown away, isn't shown.
        #expect(try names("NectarLink") == ["Received"])
        #expect(try names("NectarLink/Received") == ["a.txt"])
        let plan = try #require(try folders.list("Work").first)
        #expect(plan.size == 5 && !plan.isDir && plan.modified > 1_700_000_000_000)
        #expect(throws: StorageFailure.NotFound) { try folders.list("Nobody") }
        #expect(throws: StorageFailure.NotFound) { try folders.list("Work/plan.txt") }
    }

    @Test func aFileIsReadWhole() throws {
        try make("Received/Ünïcode 100 %.txt", "hello there", in: own)
        let file = try folders.read("NectarLink/Received/Ünïcode 100 %.txt")
        #expect(file.size == 11)
        guard case .uri(let name, let address, _) = file.source else {
            Issue.record("it should be an address")
            return
        }
        #expect(name == "Ünïcode 100 %.txt")
        let descriptor = try #require(folders.open(address))
        let handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
        #expect(try handle.readToEnd() == Data("hello there".utf8))
        #expect(throws: StorageFailure.NotFound) { try folders.read("NectarLink/Received") }
        #expect(folders.open("nectarlink-folder:NectarLink/Received") == nil)
        #expect(folders.open("nectarlink-folder:../Outside/secret.txt") == nil)
        #expect(folders.open("nectarlink-out:1/2") == nil)
    }

    // MARK: Nothing leads out

    @Test(arguments: [
        "..", ".", "/", "/etc", "NectarLink/..", "NectarLink/../Outside", "NectarLink/./x", "NectarLink//x", "NectarLink/", "a\\b", "a\u{0}b", "a\nb",
        Array(repeating: "a", count: 33).joined(separator: "/"), String(repeating: "a", count: 256), Array(repeating: String(repeating: "a", count: 200), count: 6).joined(separator: "/"),
    ])
    func aCrookedPathIsRefused(_ path: String) throws {
        let staged = try staged("x")
        for ask in [
            { _ = try folders.list(path) }, { _ = try folders.read(path) }, { _ = try folders.write(path, staged: staged, modified: nil) },
            { try folders.makeFolder(path) }, { try folders.rename(path, to: "NectarLink/x", replace: true) },
            { try folders.rename("NectarLink/x", to: path, replace: true) }, { try folders.delete(path, confirmed: true) }, { try folders.removeEmptyFolder(path) },
        ] as [() throws -> Void] {
            #expect(throws: StorageFailure.Invalid(reason: "not a path")) { try ask() }
        }
        #expect(text("secret.txt", in: outside) == "secret")
    }

    @Test func aLinkThatLeadsOutIsNoWayOut() throws {
        try FileManager.default.createSymbolicLink(at: own.appending(path: "door"), withDestinationURL: outside)
        try FileManager.default.createSymbolicLink(at: own.appending(path: "peek.txt"), withDestinationURL: outside.appending(path: "secret.txt"))
        try FileManager.default.createSymbolicLink(at: own.appending(path: "nowhere"), withDestinationURL: outside.appending(path: "new.txt"))
        try make("real.txt", "ours", in: own)
        try FileManager.default.createSymbolicLink(at: own.appending(path: "inside.txt"), withDestinationURL: own.appending(path: "real.txt"))

        #expect(try names("NectarLink") == ["real.txt", "inside.txt"])
        #expect(throws: StorageFailure.Denied) { try folders.list("NectarLink/door") }
        #expect(throws: StorageFailure.Denied) { try folders.read("NectarLink/peek.txt") }
        #expect(folders.open("nectarlink-folder:NectarLink/peek.txt") == nil)
        #expect(folders.open("nectarlink-folder:NectarLink/door/secret.txt") == nil)
        let mine = try staged("theirs")
        #expect(throws: StorageFailure.Denied) { try folders.write("NectarLink/door/secret.txt", staged: mine, modified: nil) }
        #expect(throws: StorageFailure.Denied) { try folders.write("NectarLink/door/new/deep.txt", staged: mine, modified: nil) }
        #expect(throws: StorageFailure.Denied) { try folders.write("NectarLink/nowhere", staged: mine, modified: nil) }
        #expect(throws: StorageFailure.Denied) { try folders.makeFolder("NectarLink/door/new") }
        #expect(throws: StorageFailure.Denied) { try folders.rename("NectarLink/real.txt", to: "NectarLink/door/real.txt", replace: true) }
        #expect(throws: StorageFailure.Denied) { try folders.delete("NectarLink/door/secret.txt", confirmed: true) }
        // Deleting the link deletes the link.
        try folders.delete("NectarLink/door", confirmed: true)
        #expect(!FileManager.default.fileExists(atPath: own.appending(path: "door").path))
        #expect(text("secret.txt", in: outside) == "secret")
        #expect(try FileManager.default.contentsOfDirectory(atPath: outside.path) == ["secret.txt"])
        // One that stays inside is read like any file.
        let descriptor = try #require(folders.open("nectarlink-folder:NectarLink/inside.txt"))
        #expect(try FileHandle(fileDescriptor: descriptor, closeOnDealloc: true).readToEnd() == Data("ours".utf8))
    }

    @Test func theSharedFoldersThemselvesStay() throws {
        try folders.add(work)
        for name in ["NectarLink", "Work"] {
            #expect(throws: StorageFailure.Denied) { try folders.delete(name, confirmed: true) }
            #expect(throws: StorageFailure.Denied) { try folders.removeEmptyFolder(name) }
            #expect(throws: StorageFailure.Denied) { try folders.rename(name, to: "\(name)/x", replace: false) }
        }
        #expect(throws: StorageFailure.NotFound) { try folders.makeFolder("New at the top") }
        #expect(try names("") == ["NectarLink", "Work"])
    }

    // MARK: Changing

    @Test func aFileComesWithItsFoldersAndItsDate() throws {
        let done = try folders.write("NectarLink/New/Deep/a.txt", staged: staged("first"), modified: 1_700_000_000_000)
        #expect(done.size == 5 && done.modified == 1_700_000_000_000)
        #expect(try folders.list("NectarLink/New/Deep").first?.modified == done.modified)
        // Over the file that's there, and never over a folder.
        _ = try folders.write("NectarLink/New/Deep/a.txt", staged: staged("second one"), modified: nil)
        #expect(text("New/Deep/a.txt", in: own) == "second one")
        let left = try staged("x")
        #expect(throws: (any Error).self) { try folders.write("NectarLink/New", staged: left, modified: nil) }
        #expect(try names("NectarLink/New") == ["Deep"])
    }

    @Test func aRenameReplacesOnlyWhenAsked() throws {
        try folders.add(work)
        try make("a.txt", "a", in: own)
        try make("b.txt", "b", in: own)
        try make("Folder/c.txt", "c", in: own)
        #expect(throws: (any Error).self) { try folders.rename("NectarLink/a.txt", to: "NectarLink/b.txt", replace: false) }
        #expect(text("b.txt", in: own) == "b")
        try folders.rename("NectarLink/a.txt", to: "NectarLink/b.txt", replace: true)
        #expect(text("b.txt", in: own) == "a" && text("a.txt", in: own) == nil)
        #expect(throws: (any Error).self) { try folders.rename("NectarLink/b.txt", to: "NectarLink/Folder", replace: true) }
        #expect(throws: (any Error).self) { try folders.rename("NectarLink/Folder", to: "NectarLink/b.txt", replace: true) }
        #expect(throws: StorageFailure.Denied) { try folders.rename("NectarLink/Folder", to: "NectarLink/Folder/Inside", replace: false) }
        #expect(throws: (any Error).self) { try folders.rename("NectarLink/b.txt", to: "Work/b.txt", replace: false) }
        try folders.rename("NectarLink/Folder", to: "NectarLink/Moved/Here", replace: false)
        #expect(text("Moved/Here/c.txt", in: own) == "c")
        #expect(text("b.txt", in: own) == "a")
    }

    @Test func deletingAsksFirstOrGoesToTheBin() throws {
        try make("a.txt", in: own)
        try make("Folder/b.txt", in: own)
        do {
            try folders.delete("NectarLink/a.txt", confirmed: false)
            #expect(try names("NectarLink") == ["Folder"])
        } catch {
            // No bin here: the PC asks its user, and nothing is gone yet.
            #expect(error as? StorageFailure == .Denied)
            #expect(text("a.txt", in: own) == "text")
            try folders.delete("NectarLink/a.txt", confirmed: true)
        }
        #expect(throws: (any Error).self) { try folders.removeEmptyFolder("NectarLink/Folder") }
        #expect(text("Folder/b.txt", in: own) == "text")
        try folders.delete("NectarLink/Folder/b.txt", confirmed: true)
        try folders.removeEmptyFolder("NectarLink/Folder")
        #expect(try names("NectarLink").isEmpty)
        #expect(throws: StorageFailure.NotFound) { try folders.delete("NectarLink/a.txt", confirmed: true) }
    }

    @Test func noPathIsInAnError() throws {
        try make("private name.txt", in: own)
        do {
            try folders.makeFolder("NectarLink/private name.txt/x")
            Issue.record("a file isn't a folder")
        } catch {
            #expect(!String(describing: error).contains("private name"))
        }
    }

    // MARK: Which folders

    @Test func aPickedFolderIsStillThereAfterARestart() throws {
        try folders.add(work)
        try make("plan.txt", in: work)
        let again = SharedFolders(own: own, list: place.appending(path: "list/shared.json"))
        #expect(again.folders.map(\.name) == ["Work"])
        #expect(try again.list("Work").map(\.name) == ["plan.txt"])
        try again.remove(again.folders[0].id)
        #expect(throws: StorageFailure.NotFound) { try again.list("Work") }
        #expect(SharedFolders(own: own, list: place.appending(path: "list/shared.json")).folders.isEmpty)
        #expect(text("plan.txt", in: work) == "text")
    }

    @Test func stoppingHoldsAlsoWhenItCantBeWrittenDown() throws {
        let folder = try folders.add(work)
        try make("plan.txt", in: work)
        let file = try folders.read("Work/plan.txt")
        guard case .uri(_, let address, _) = file.source else { return }
        // Nothing can be written where the list is.
        let place = place.appending(path: "list")
        try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: place.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: place.path) }
        #expect(throws: (any Error).self) { try folders.remove(folder.id) }
        #expect(try names("") == ["NectarLink"])
        #expect(throws: StorageFailure.NotFound) { try folders.list("Work") }
        #expect(folders.open(address) == nil, "an address the PC still has is no way in")
        // With room again, it's written down.
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: place.path)
        try folders.settle()
        #expect(SharedFolders(own: own, list: place.appending(path: "shared.json")).folders.isEmpty)
    }

    @Test func nothingIsSharedTwice() throws {
        let inside = work.appending(path: "Inside", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: inside, withIntermediateDirectories: true)
        try folders.add(work)
        for again in [work, inside, own, place] {
            #expect(throws: SharedFolders.AddFailure.sharedAlready) { try folders.add(again) }
        }
        #expect(folders.folders.count == 1)
    }

    @Test func aFolderThatIsGoneIsntShown() throws {
        try folders.add(work)
        try FileManager.default.removeItem(at: work)
        #expect(try names("") == ["NectarLink"])
        #expect(throws: StorageFailure.NotFound) { try folders.list("Work") }
    }

    @Test func eachHasANameOfItsOwn() {
        #expect(SharedFolders.freeName("Work", among: ["NectarLink"]) == "Work")
        #expect(SharedFolders.freeName("work", among: ["Work", "Work (2)"]) == "work (3)")
        #expect(SharedFolders.freeName("NectarLink", among: ["NectarLink"]) == "NectarLink (2)")
        #expect(SharedFolders.freeName("a/b\\c\n", among: []) == "abc")
        #expect(SharedFolders.freeName("..", among: []) == "Folder")
        #expect(SharedFolders.freeName(String(repeating: "ü", count: 300), among: []).utf8.count <= 200)
    }
}
