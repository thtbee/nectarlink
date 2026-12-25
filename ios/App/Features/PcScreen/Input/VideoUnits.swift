// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

enum VideoCodec: String, Sendable {
    case h264, h265
}

/// A picture as a PC sends it (Annex B: units divided by start codes), taken apart for iOS, which
/// wants each unit after its length and the codec's parameters on their own.
struct VideoUnits: Equatable, Sendable {
    /// The units of the picture itself, without start codes and without parameter sets.
    private(set) var picture: [Range<Int>] = []
    /// SPS and PPS; with H.265 the VPS comes first.
    private(set) var parameters: [Range<Int>] = []

    /// Bytes the picture takes with a four-byte length before each unit.
    var length: Int { picture.reduce(0) { $0 + 4 + $1.count } }

    init(_ bytes: UnsafeRawBufferPointer, codec: VideoCodec) {
        var start: Int?
        var index = 0
        let count = bytes.count
        while index + 2 < count {
            // Most bytes aren't the end of a start code, and what they are says how far to go on.
            if bytes[index + 2] > 1 {
                index += 3
            } else if bytes[index] == 0, bytes[index + 1] == 0, bytes[index + 2] == 1 {
                if let start { add(start..<Self.trimmed(bytes, start, index), of: bytes, codec) }
                index += 3
                start = index
            } else {
                index += 1
            }
        }
        if let start { add(start..<Self.trimmed(bytes, start, count), of: bytes, codec) }
    }

    /// Without the zeros that belong to the next start code.
    private static func trimmed(_ bytes: UnsafeRawBufferPointer, _ start: Int, _ end: Int) -> Int {
        var end = end
        while end > start, bytes[end - 1] == 0 { end -= 1 }
        return end
    }

    private mutating func add(_ unit: Range<Int>, of bytes: UnsafeRawBufferPointer, _ codec: VideoCodec) {
        guard !unit.isEmpty else { return }
        let first = bytes[unit.lowerBound]
        switch codec {
        case .h264:
            switch first & 0x1F {
            case 7, 8: parameters.append(unit)
            // Marks where a picture starts; iOS has that from the sample.
            case 9: break
            default: picture.append(unit)
            }
        case .h265:
            switch (first >> 1) & 0x3F {
            case 32, 33, 34: parameters.append(unit)
            case 35: break
            default: picture.append(unit)
            }
        }
    }

    /// Writes the picture into `room`, which has `length` bytes.
    func write(from bytes: UnsafeRawBufferPointer, into room: UnsafeMutableRawBufferPointer) {
        guard let source = bytes.baseAddress, let target = room.baseAddress, room.count >= length else { return }
        var place = 0
        for unit in picture {
            var size = UInt32(unit.count).bigEndian
            memcpy(target + place, &size, 4)
            memcpy(target + place + 4, source + unit.lowerBound, unit.count)
            place += 4 + unit.count
        }
    }
}

/// Which pictures of a PC's stream may be shown. After another screen was asked for, those of the
/// one before still arrive; and once a picture is missing, the ones that build on it are wrong
/// until the next whole one.
struct VideoGate: Sendable {
    enum Verdict: Equatable, Sendable {
        case show
        case drop
        /// Dropped, and the PC should send a whole picture.
        case dropAndAsk
    }

    /// A PC that never says which screen it shows is believed after this long.
    static let patience: TimeInterval = 3

    private var formats = 0
    private var formatsBefore = 0
    private var askedAt: TimeInterval = 0
    private var wanted: UInt32?
    private var showing: UInt32?
    private var needsWhole = true
    private var hasAsked = false

    /// A stream was asked for, of `display` when one was picked.
    mutating func begin(_ display: UInt32?, at time: TimeInterval) {
        formatsBefore = formats
        askedAt = time
        wanted = display
        needsWhole = true
        hasAsked = false
    }

    /// The PC said what comes next.
    mutating func format(_ display: UInt32?) {
        formats += 1
        showing = display
        needsWhole = true
        hasAsked = false
    }

    /// Whether what the PC sends now is what was asked for.
    func isCurrent(at time: TimeInterval) -> Bool {
        if time - askedAt >= Self.patience { return true }
        if let showing, let wanted { return showing == wanted }
        return formats > formatsBefore
    }

    mutating func admit(isWhole: Bool, at time: TimeInterval) -> Verdict {
        guard isCurrent(at: time) else { return .drop }
        if isWhole { needsWhole = false }
        guard needsWhole else { return .show }
        defer { hasAsked = true }
        return hasAsked ? .drop : .dropAndAsk
    }

    /// There's a new view for the pictures, which has none yet.
    mutating func restart() {
        needsWhole = true
        hasAsked = false
    }

    /// A picture couldn't be shown: the next ones wait for a whole one.
    mutating func lost() {
        needsWhole = true
        hasAsked = true
    }
}
