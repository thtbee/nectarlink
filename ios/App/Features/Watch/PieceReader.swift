// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// Reads a file that lies on a PC as the player asks for it: in pieces, a few ahead of where it
/// plays, and keeping the latest, so playing on doesn't wait for the network and going back is quick.
actor PieceReader {
    typealias Read = @Sendable (_ offset: UInt64, _ length: UInt64) async throws -> Data

    struct Broken: Error {}

    static let piece: UInt64 = 1 << 20
    private static let ahead: UInt64 = 3
    private static let kept = 24

    nonisolated let size: UInt64
    private let read: Read
    private var pieces: [UInt64: Task<Data, any Error>] = [:]
    /// The least recently used first.
    private var order: [UInt64] = []

    init(size: UInt64, read: @escaping Read) {
        self.size = size
        self.read = read
    }

    /// Some of the file from `offset` on, at most `length` bytes and never across a piece. Empty at its end.
    func data(at offset: UInt64, length: Int) async throws -> Data {
        guard offset < size, length > 0 else { return Data() }
        let index = offset / Self.piece
        let wanted = piece(index)
        for next in 1...Self.ahead where (index + next) * Self.piece < size { _ = piece(index + next) }
        let whole: Data
        do {
            whole = try await wanted.value
        } catch {
            try Task.checkCancellation()
            // Reading ahead may have failed a while ago, when the PC was gone: once more, now.
            forget(index)
            whole = try await piece(index).value
        }
        let start = Int(offset - index * Self.piece)
        guard start < whole.count else { throw Broken() }
        return whole.subdata(in: whole.startIndex + start..<whole.startIndex + min(start + length, whole.count))
    }

    func close() {
        for task in pieces.values { task.cancel() }
        pieces = [:]
        order = []
    }

    private func forget(_ index: UInt64) {
        pieces[index] = nil
        order.removeAll { $0 == index }
    }

    private func piece(_ index: UInt64) -> Task<Data, any Error> {
        order.removeAll { $0 == index }
        order.append(index)
        if let known = pieces[index] { return known }
        let (read, length) = (read, min(Self.piece, size - index * Self.piece))
        let task = Task { try await read(index * Self.piece, length) }
        pieces[index] = task
        while order.count > Self.kept { pieces[order.removeFirst()] = nil }
        return task
    }
}
