// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared
import Observation

/// A voice recording on this iPhone, and where it went.
struct Recording: Codable, Equatable, Identifiable, Sendable {
    /// A moment worth finding again.
    struct Marker: Codable, Equatable, Sendable {
        var atMs: UInt64
        var label: String?
    }

    enum Delivery: String, Codable, Sendable {
        case no, waiting, sending, sent, denied, failed
    }

    var id = UUID()
    /// Its name in the folder, and on the PC.
    var file: String
    var created: Date
    var seconds: Double
    var bytes: Int64
    var markers: [Marker] = []
    /// The PC it's for.
    var pc: String?
    /// The core's transfer.
    var transfer: String?
    var delivery = Delivery.no
}

/// The recordings, with their markers and how far they got.
///
/// While one is made it's a `.part.aac`, which plays up to where it stops, with a note beside
/// it that says whose it is. `finish` makes the `.m4a` of it. One the app never came to finish
/// (no battery, or iOS closed the app) is finished at the next start.
@MainActor
@Observable
final class RecordingStore {
    /// Makes an `.m4a` of a part and says how many seconds it has. Nil when there's no sound in it.
    typealias Wrap = @Sendable (_ part: URL, _ whole: URL) async throws -> Double?
    typealias Measure = @Sendable (URL) async -> Double?

    enum Failure: Error { case noSound }

    /// Newest first. Nil until it was read.
    private(set) var items: [Recording]?

    let folder: URL
    @ObservationIgnored private let kept: KeptFile<[Recording]>
    @ObservationIgnored private let wrap: Wrap
    @ObservationIgnored private let measure: Measure
    /// Being recorded now: not left over.
    @ObservationIgnored private var underway: Set<String> = []

    private struct Note: Codable {
        var pc: String?
        var markers: [Recording.Marker]
    }

    nonisolated private static let part = ".part.aac", note = ".note", half = ".half", gone = ".gone"

    init(folder: URL, wrap: @escaping Wrap, measure: @escaping Measure) {
        self.folder = folder
        kept = KeptFile(folder.appending(path: "recordings.json", directoryHint: .notDirectory), empty: [])
        self.wrap = wrap
        self.measure = measure
    }

    func url(_ recording: Recording) -> URL { url(recording.file) }
    private func url(_ name: String) -> URL { folder.appending(path: name, directoryHint: .notDirectory) }

    // MARK: Reading

    /// Reads the list, and finishes what an earlier run left behind.
    func open() async {
        guard items == nil else { return }
        try? makeFolder()
        // When it can't be read now, it's tried again the next time.
        guard var items = kept.value else { return }
        items.removeAll { !FileManager.default.fileExists(atPath: url($0).path) }
        self.items = items.sorted { $0.created > $1.created }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        for name in names where name.hasSuffix(Self.gone) || name.hasSuffix(Self.half) { remove(name) }
        for name in names where name.hasSuffix(Self.part) {
            let whole = String(name.dropLast(Self.part.count))
            guard !underway.contains(whole) else { continue }
            let made = date(of: name)
            _ = try? await finish(whole, at: made)
        }
        for name in names where name.hasSuffix(".m4a") && !isListed(name) && !underway.contains(name) {
            // Finished, but the app was gone before it was listed.
            if let seconds = await measure(url(name)), seconds > 0 { list(entry(name, at: date(of: name), seconds: seconds, note: readNote(name))) }
        }
        save()
    }

    private func isListed(_ name: String) -> Bool { items?.contains { $0.file == name } == true }

    private func date(of name: String) -> Date {
        (try? url(name).resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .now
    }

    // MARK: Making one

    /// Where a new one is recorded to, and what it's called.
    func begin(at now: Date = .now, for pc: String?) throws -> (name: String, part: URL) {
        try makeFolder()
        let name = Self.name(at: now) { [folder] name in
            [name, name + Self.part, name + Self.gone].contains {
                FileManager.default.fileExists(atPath: folder.appending(path: $0, directoryHint: .notDirectory).path)
            }
        }
        underway.insert(name)
        note(name, pc: pc, markers: [])
        return (name, url(name + Self.part))
    }

    /// The same on every device, whatever its language: "Recording 2026-10-07 14.32.m4a".
    nonisolated static func name(at date: Date, calendar: Calendar = .current, isTaken: (String) -> Bool) -> String {
        var calendar = Calendar(identifier: .gregorian).with(calendar.timeZone)
        calendar.locale = Locale(identifier: "en_US_POSIX")
        let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        func two(_ value: Int?) -> String { let value = value ?? 0; return value < 10 ? "0\(value)" : "\(value)" }
        let stem = "Recording \(parts.year ?? 0)-\(two(parts.month))-\(two(parts.day)) \(two(parts.hour)).\(two(parts.minute))"
        var number = 1
        while true {
            let name = number == 1 ? "\(stem).m4a" : "\(stem) (\(number)).m4a"
            if !isTaken(name) { return name }
            number += 1
        }
    }

    /// Whose it is and its markers so far, for when the app never comes to finish it.
    func note(_ name: String, pc: String?, markers: [Recording.Marker]) {
        try? JSONEncoder().encode(Note(pc: pc, markers: markers)).write(to: url(name + Self.note), options: .atomic)
    }

    private func readNote(_ name: String) -> Note? {
        (try? Data(contentsOf: url(name + Self.note))).flatMap { try? JSONDecoder().decode(Note.self, from: $0) }
    }

    /// Makes the recording of its part and lists it. When it can't be written, the part stays for
    /// the next start.
    @discardableResult
    func finish(_ name: String, at made: Date = .now) async throws -> Recording {
        defer { underway.remove(name) }
        let half = url(name + Self.half)
        remove(name + Self.half)
        guard let seconds = try await wrap(url(name + Self.part), half), seconds > 0 else {
            for end in [Self.half, Self.part, Self.note] { remove(name + end) }
            throw Failure.noSound
        }
        try FileManager.default.moveItem(at: half, to: url(name))
        let recording = entry(name, at: made, seconds: seconds, note: readNote(name))
        remove(name + Self.part)
        await open()
        // Without the list, the next `open` finds the file and its note.
        guard items != nil else { return recording }
        list(recording)
        save()
        remove(name + Self.note)
        return recording
    }

    /// Never recorded into.
    func discard(_ name: String) {
        for end in [Self.part, Self.note] { remove(name + end) }
        underway.remove(name)
    }

    private func entry(_ name: String, at made: Date, seconds: Double, note: Note?) -> Recording {
        let size = (try? url(name).resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        return Recording(file: name, created: made, seconds: seconds, bytes: Int64(size), markers: note?.markers ?? [], pc: note?.pc)
    }

    private func list(_ recording: Recording) {
        items = ((items ?? []) + [recording]).sorted { $0.created > $1.created }
    }

    // MARK: Changing

    func update(_ id: UUID, _ change: (inout Recording) -> Void) {
        guard let at = items?.firstIndex(where: { $0.id == id }), var item = items?[at] else { return }
        change(&item)
        guard item != items?[at] else { return }
        items?[at] = item
        save()
    }

    /// Off the list at once, and its file when `purge` comes: until then it can be put back.
    func delete(_ id: UUID) -> Recording? {
        guard let at = items?.firstIndex(where: { $0.id == id }), let item = items?.remove(at: at) else { return nil }
        try? FileManager.default.moveItem(at: url(item), to: url(item.file + Self.gone))
        save()
        return item
    }

    func restore(_ recording: Recording) {
        guard !isListed(recording.file), (try? FileManager.default.moveItem(at: url(recording.file + Self.gone), to: url(recording))) != nil else { return }
        items = ((items ?? []) + [recording]).sorted { $0.created > $1.created }
        save()
    }

    func purge(_ recording: Recording) { remove(recording.file + Self.gone) }

    // MARK: Disk

    private func remove(_ name: String) { try? FileManager.default.removeItem(at: url(name)) }

    private func save() {
        guard let items else { return }
        _ = try? kept.change { $0 = items }
    }

    private func makeFolder() throws {
        // Written and sent while the iPhone is locked, too.
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: Self.protection)
    }
}

private extension Calendar {
    func with(_ timeZone: TimeZone) -> Calendar {
        var calendar = self
        calendar.timeZone = timeZone
        return calendar
    }
}
