// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// What an extension leaves for the app to send. Format version 1:
///
/// ```text
/// <group>/outbox/<uuid>/manifest.json
///                      /items/<n>          the bytes; names are in the manifest
/// <group>/outbox/.<uuid>.part/             still being written
/// <group>/outbox/.<uuid>.sending/          an extension sends it itself (`Claim`)
///                              /alive      touched every second while it does
///                              /through    which items the PC has, as JSON
/// <group>/outbox-state/<uuid>.json         what the app did with it
/// ```
///
/// An item appears whole or not at all: it's written under another name first and renamed at
/// the end. Whoever renames it next has it, the app or the extension, and the other finds
/// nothing. No file is ever locked: iOS ends a process that's suspended with a lock on a shared file.
public struct OutboxManifest: Codable, Equatable, Sendable {
    public static let currentVersion = 1

    public enum Source: String, Codable, Sendable {
        case share, shortcut, control
    }

    public enum Kind: String, Codable, Sendable {
        case file, text, link
    }

    public struct Item: Codable, Equatable, Sendable {
        public var kind: Kind
        /// What the PC should call it. For a text or a link, a title or nothing.
        public var name: String
        /// Uniform type identifier.
        public var type: String
        public var size: Int64
        /// `items/<n>`, for a file.
        public var file: String?
        /// The text, or the link's address.
        public var text: String?
        /// The folder it's in, when a folder was shared: `Trip/Day 1`.
        public var folder: String?

        public init(
            kind: Kind, name: String, type: String, size: Int64,
            file: String? = nil, text: String? = nil, folder: String? = nil
        ) {
            self.kind = kind
            self.name = name
            self.type = type
            self.size = size
            self.file = file
            self.text = text
            self.folder = folder
        }
    }

    public var version: Int
    public var id: UUID
    /// Unix milliseconds.
    public var createdMs: Int64
    /// The PC it's for, or none when the app should ask.
    public var pc: String?
    public var source: Source
    public var items: [Item]

    enum CodingKeys: String, CodingKey {
        case version, id, pc, source, items
        case createdMs = "created_ms"
    }

    public init(id: UUID, createdMs: Int64, pc: String?, source: Source, items: [Item]) {
        version = Self.currentVersion
        self.id = id
        self.createdMs = createdMs
        self.pc = pc
        self.source = source
        self.items = items
    }

    /// Whether every item is something the app may read: a file's path can only name one of
    /// this item's own files.
    var isSound: Bool {
        guard !items.isEmpty else { return false }
        return items.allSatisfy { item in
            switch item.kind {
            case .file:
                guard let file = item.file, file.hasPrefix("items/") else { return false }
                let number = file.dropFirst("items/".count)
                return !number.isEmpty && number.allSatisfy { ("0"..."9").contains($0) } && item.size >= 0
            case .text, .link:
                return !(item.text ?? "").isEmpty
            }
        }
    }
}

public enum OutboxError: Error, Equatable, Sendable {
    /// The app and its extensions have no folder in common: a broken installation.
    case noGroup
    /// The iPhone is full.
    case noSpace
    /// Nothing that can be sent was shared.
    case empty
    /// Written by a newer version of NectarLink.
    case newerVersion(Int)
    /// What's in it makes no sense, or half of it is missing.
    case damaged
    /// It can't be read now, while the iPhone is locked: it stays where it is.
    case unreadable
}

/// What became of an item the app took, for the extension that's still on screen.
public struct OutboxState: Codable, Equatable, Sendable {
    public enum Phase: String, Codable, Sendable {
        /// The app has it and is on it.
        case taken
        /// The PC has it.
        case sent
        /// It goes once the PC is back.
        case waiting
        case failed
    }

    public var version = 1
    public var state: Phase
    public var pcName: String?
    /// Why it failed, in words for the user.
    public var reason: String?

    enum CodingKeys: String, CodingKey {
        case version, state, reason
        case pcName = "pc_name"
    }

    public init(_ state: Phase, pcName: String? = nil, reason: String? = nil) {
        self.state = state
        self.pcName = pcName
        self.reason = reason
    }
}

public struct Outbox: Sendable {
    /// A text above this goes as a file: the PC's clipboard takes no more (`CLIP_MAX_BYTES`).
    public static let maxTextBytes = 512 * 1024
    /// Most files in one transfer (`docs/protocol/files.md`).
    public static let maxFiles = 5000
    static let partLifetime: TimeInterval = 24 * 60 * 60
    static let stateLifetime: TimeInterval = 60 * 60
    /// An extension that gave no sign of life for this long isn't sending any more.
    public static let claimLifetime: TimeInterval = 15

    /// Something in the outbox. `manifest` fails for one this version can't read.
    public struct Entry: Sendable {
        public let id: UUID
        public let folder: URL
        public let manifest: Result<OutboxManifest, OutboxError>
    }

    let boxes: URL
    let states: URL

    /// `group` is the folder the app and its extensions share.
    public init(group: URL) {
        boxes = group.appending(path: "outbox", directoryHint: .isDirectory)
        states = group.appending(path: "outbox-state", directoryHint: .isDirectory)
    }

    // MARK: Writing, in an extension

    /// Starts an item. Nothing of it can be seen by the app before `commit`.
    public func begin(pc: String?, source: OutboxManifest.Source, id: UUID = UUID(), now: Date = .now) throws -> Draft {
        let part = boxes.appending(path: ".\(id.uuidString).part", directoryHint: .isDirectory)
        do {
            try FileManager.default.createDirectory(
                at: part.appending(path: "items", directoryHint: .isDirectory),
                withIntermediateDirectories: true,
                attributes: Self.protection(.completeUnlessOpen)
            )
        } catch {
            throw Self.explain(error)
        }
        return Draft(
            part: part,
            whole: folder(id),
            manifest: OutboxManifest(id: id, createdMs: Int64(now.timeIntervalSince1970 * 1000), pc: pc, source: source, items: [])
        )
    }

    /// An item being written. Not shared between tasks: one after the other.
    public struct Draft: Sendable {
        let part: URL
        let whole: URL
        public private(set) var manifest: OutboxManifest

        public var id: UUID { manifest.id }

        /// Adds a file by moving it here, when it's a temporary one made for us, or by copying
        /// it. On the iPhone's own storage a copy shares its blocks with the original, so
        /// neither takes memory, and seldom space.
        public mutating func add(file url: URL, name: String, type: String, folder: String? = nil, move: Bool) throws {
            guard manifest.items.count < Outbox.maxFiles else { throw OutboxError.damaged }
            let path = "items/\(manifest.items.count)"
            let target = part.appending(path: path)
            do {
                if move {
                    try FileManager.default.moveItem(at: url, to: target)
                } else {
                    try FileManager.default.copyItem(at: url, to: target)
                }
                try FileManager.default.setAttributes(Outbox.protection(.completeUnlessOpen), ofItemAtPath: target.path)
                let size = try target.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
                manifest.items.append(.init(kind: .file, name: name, type: type, size: Int64(size), file: path, folder: folder))
            } catch {
                try? FileManager.default.removeItem(at: target)
                throw Outbox.explain(error)
            }
        }

        /// Adds bytes an app handed over without a file, a picture usually.
        public mutating func add(data: Data, name: String, type: String) throws {
            guard manifest.items.count < Outbox.maxFiles else { throw OutboxError.damaged }
            let path = "items/\(manifest.items.count)"
            let target = part.appending(path: path)
            do {
                try data.write(to: target, options: [.completeFileProtectionUnlessOpen])
            } catch {
                try? FileManager.default.removeItem(at: target)
                throw Outbox.explain(error)
            }
            manifest.items.append(.init(kind: .file, name: name, type: type, size: Int64(data.count), file: path))
        }

        /// Adds text. One that's too long for a clipboard becomes a text file.
        public mutating func add(text: String, title: String = "", fileName: String) throws {
            guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
            let size = text.utf8.count
            guard size <= Outbox.maxTextBytes else {
                return try add(data: Data(text.utf8), name: fileName, type: "public.utf8-plain-text")
            }
            manifest.items.append(.init(kind: .text, name: title, type: "public.utf8-plain-text", size: Int64(size), text: text))
        }

        public mutating func add(link: URL, title: String = "") {
            let address = link.absoluteString
            manifest.items.append(.init(kind: .link, name: title, type: "public.url", size: Int64(address.utf8.count), text: address))
        }

        /// Hands it over. After this it's the app's.
        public func commit() throws {
            guard !manifest.items.isEmpty else {
                discard()
                throw OutboxError.empty
            }
            do {
                let encoder = JSONEncoder()
                encoder.outputFormatting = [.sortedKeys]
                try encoder.encode(manifest).write(
                    to: part.appending(path: "manifest.json"),
                    options: [.completeFileProtectionUnlessOpen]
                )
                try FileManager.default.moveItem(at: part, to: whole)
            } catch {
                discard()
                throw Outbox.explain(error)
            }
        }

        /// Throws away what was written so far.
        public func discard() {
            try? FileManager.default.removeItem(at: part)
        }
    }

    // MARK: Sending, in an extension

    /// An item an extension sends by itself, because the app isn't there. It's the
    /// extension's for as long as it gives a sign of life every second.
    public struct Claim: Sendable {
        public let id: UUID
        public let manifest: OutboxManifest
        let folder: URL
        let whole: URL

        /// The bytes of a file in it.
        public func file(_ item: OutboxManifest.Item) -> URL? { item.file.map { folder.appending(path: $0) } }

        /// Still at it. False when the app has taken it over meanwhile: then it's the app's.
        public func beat(now: Date = .now) -> Bool {
            let sign = folder.appending(path: "alive")
            if !FileManager.default.fileExists(atPath: sign.path) {
                guard (try? Data().write(to: sign, options: [.completeFileProtectionUnlessOpen])) != nil else { return false }
            }
            return (try? FileManager.default.setAttributes([.modificationDate: now], ofItemAtPath: sign.path)) != nil
        }

        /// The PC has these items, by their place in the manifest. Whoever goes on leaves them out.
        public func through(_ items: Set<Int>) {
            let known = Outbox.through(in: folder).union(items)
            guard let data = try? JSONEncoder().encode(known.sorted()) else { return }
            try? data.write(to: folder.appending(path: "through"), options: [.atomic, .completeFileProtectionUnlessOpen])
        }

        /// It didn't work out: the app sends the rest when it runs.
        public func giveBack() {
            try? FileManager.default.moveItem(at: folder, to: whole)
        }

        /// The PC has all of it.
        public func finish() {
            try? FileManager.default.removeItem(at: folder)
        }
    }

    /// Takes an item to send it from here. Nothing when the app was faster.
    public func claim(_ id: UUID, now: Date = .now) -> Claim? {
        let mine = boxes.appending(path: Self.claimed(id), directoryHint: .isDirectory)
        guard (try? FileManager.default.moveItem(at: folder(id), to: mine)) != nil else { return nil }
        guard let manifest = try? Self.manifest(in: mine, id: id).get() else {
            try? FileManager.default.moveItem(at: mine, to: folder(id))
            return nil
        }
        let claim = Claim(id: id, manifest: manifest, folder: mine, whole: folder(id))
        guard claim.beat(now: now) else {
            claim.giveBack()
            return nil
        }
        return claim
    }

    private static func claimed(_ id: UUID) -> String { ".\(id.uuidString).sending" }

    /// What of an item the PC has already, wherever the item was moved to.
    public static func through(in folder: URL) -> Set<Int> {
        let data = try? Data(contentsOf: folder.appending(path: "through"))
        return Set(data.flatMap { try? JSONDecoder().decode([Int].self, from: $0) } ?? [])
    }

    /// Whether an extension ever began to send it, wherever the item was moved to. Then the PC
    /// may have more of it than is known here, and has to be asked under the same IDs.
    public static func wasBegun(in folder: URL) -> Bool {
        FileManager.default.fileExists(atPath: folder.appending(path: "alive").path)
    }

    /// Takes back what an extension was sending when iOS ended it. True while one still is at it:
    /// then it's worth looking again.
    public func takeBack(now: Date = .now) -> Bool {
        let folders = (try? FileManager.default.contentsOfDirectory(at: boxes, includingPropertiesForKeys: nil)) ?? []
        var isBusy = false
        for found in folders {
            let name = found.lastPathComponent
            guard name.hasPrefix("."), name.hasSuffix(".sending"), let id = UUID(uuidString: String(name.dropFirst().dropLast(8))) else { continue }
            let sign = (try? FileManager.default.attributesOfItem(atPath: found.appending(path: "alive").path))?[.modificationDate] as? Date
            // A sign from the future is no sign: the clock was set back.
            if let sign, abs(now.timeIntervalSince(sign)) < Self.claimLifetime {
                isBusy = true
            } else {
                try? FileManager.default.moveItem(at: found, to: folder(id))
            }
        }
        return isBusy
    }

    // MARK: Reading, in the app

    /// What's waiting, oldest first.
    public func waiting() -> [Entry] {
        let folders = (try? FileManager.default.contentsOfDirectory(at: boxes, includingPropertiesForKeys: nil)) ?? []
        return folders
            .compactMap { folder in UUID(uuidString: folder.lastPathComponent).map { (id: $0, folder: folder) } }
            .map { Entry(id: $0.id, folder: $0.folder, manifest: Self.manifest(in: $0.folder, id: $0.id)) }
            .sorted { Self.created($0) < Self.created($1) }
    }

    /// Moves an item to `folder`, a place of the app's own, where it can be read while the
    /// iPhone is locked: a large send goes on then, and has to open its next file.
    @discardableResult
    public func take(_ entry: Entry, to folder: URL) throws -> OutboxManifest {
        let manifest = try entry.manifest.get()
        do {
            try FileManager.default.createDirectory(at: folder.deletingLastPathComponent(), withIntermediateDirectories: true)
            try FileManager.default.moveItem(at: entry.folder, to: folder)
            try Self.protect(folder, as: .completeUntilFirstUserAuthentication)
        } catch {
            throw Self.explain(error)
        }
        return manifest
    }

    /// Deletes an item that the user gave up, or that can't be read.
    public func discard(_ id: UUID) {
        try? FileManager.default.removeItem(at: folder(id))
    }

    /// Reads the manifest in `folder`, wherever the item was moved to.
    public static func manifest(in folder: URL, id: UUID) -> Result<OutboxManifest, OutboxError> {
        let data: Data
        do {
            data = try Data(contentsOf: folder.appending(path: "manifest.json"))
        } catch {
            return .failure(FileTrouble.isNoFile(error) ? .damaged : .unreadable)
        }
        struct Version: Decodable { let version: Int }
        guard let version = try? JSONDecoder().decode(Version.self, from: data).version else { return .failure(.damaged) }
        guard version <= OutboxManifest.currentVersion else { return .failure(.newerVersion(version)) }
        guard let manifest = try? JSONDecoder().decode(OutboxManifest.self, from: data), manifest.id == id, manifest.isSound else {
            return .failure(.damaged)
        }
        return .success(manifest)
    }

    // MARK: What became of it

    /// Tells the extension, if it's still there.
    public func report(_ state: OutboxState, for id: UUID) {
        guard let data = try? JSONEncoder().encode(state) else { return }
        try? FileManager.default.createDirectory(at: states, withIntermediateDirectories: true)
        try? data.write(to: stateFile(id), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        DarwinSignal.outboxState.post()
    }

    public func state(of id: UUID) -> OutboxState? {
        (try? Data(contentsOf: stateFile(id))).flatMap { try? JSONDecoder().decode(OutboxState.self, from: $0) }
    }

    /// Removes what an extension left half written when it was stopped, and old answers.
    public func cleanUp(now: Date = .now) {
        Self.removeOld(in: boxes, olderThan: Self.partLifetime, now: now) { $0.hasPrefix(".") && $0.hasSuffix(".part") }
        Self.removeOld(in: states, olderThan: Self.stateLifetime, now: now) { $0.hasSuffix(".json") }
    }

    // MARK: Inside

    func folder(_ id: UUID) -> URL {
        boxes.appending(path: id.uuidString, directoryHint: .isDirectory)
    }

    private func stateFile(_ id: UUID) -> URL {
        states.appending(path: "\(id.uuidString).json")
    }

    private static func created(_ entry: Entry) -> Int64 {
        (try? entry.manifest.get().createdMs) ?? 0
    }

    private static func removeOld(in folder: URL, olderThan age: TimeInterval, now: Date, where matches: (String) -> Bool) {
        let found = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        for url in found where matches(url.lastPathComponent) {
            let changed = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
            if now.timeIntervalSince(changed) > age { try? FileManager.default.removeItem(at: url) }
        }
    }

    static func protection(_ type: FileProtectionType) -> [FileAttributeKey: Any] {
        [.protectionKey: type]
    }

    /// Sets the protection of a folder and everything in it: what's moved keeps what it had.
    static func protect(_ folder: URL, as type: FileProtectionType) throws {
        let files = FileManager.default
        try files.setAttributes(protection(type), ofItemAtPath: folder.path)
        guard let inside = files.enumerator(at: folder, includingPropertiesForKeys: nil) else { return }
        for case let url as URL in inside {
            try files.setAttributes(protection(type), ofItemAtPath: url.path)
        }
    }

    static func explain(_ error: any Error) -> any Error {
        if error is OutboxError { return error }
        let cocoa = error as NSError
        let under = cocoa.userInfo[NSUnderlyingErrorKey] as? NSError
        let full = (cocoa.domain == NSCocoaErrorDomain && cocoa.code == CocoaError.Code.fileWriteOutOfSpace.rawValue)
            || [cocoa, under].contains { $0?.domain == NSPOSIXErrorDomain && $0?.code == Int(ENOSPC) }
        return full ? OutboxError.noSpace : error
    }
}
