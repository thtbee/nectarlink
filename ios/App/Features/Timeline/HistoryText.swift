// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import NectarlinkDesign

/// How a clip or a timeline entry is written, the same on Home and on its own page.
enum HistoryText {
    /// "From Studio PC", or "Sent to Studio PC".
    static func direction(incoming: Bool, device: String) -> String {
        incoming
            ? String(localized: "history.from", defaultValue: "From \(device)")
            : String(localized: "history.sent_to", defaultValue: "Sent to \(device)")
    }

    /// The time for something from today, else its date, with the year when it's another one.
    static func when(_ seconds: Int64, now: Date = .now, calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(seconds))
        if calendar.isDate(date, inSameDayAs: now) { return time(seconds) }
        let sameYear = calendar.isDate(date, equalTo: now, toGranularity: .year)
        let style = Date.FormatStyle.dateTime.day().month(.abbreviated)
        return date.formatted(sameYear ? style : style.year())
    }

    static func time(_ seconds: Int64) -> String {
        Date(timeIntervalSince1970: TimeInterval(seconds)).formatted(date: .omitted, time: .shortened)
    }

    /// The day something belongs under: today, yesterday, or its date.
    static func day(_ seconds: Int64, now: Date = .now, calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(seconds))
        if calendar.isDate(date, inSameDayAs: now) {
            return String(localized: "history.today", defaultValue: "Today")
        }
        if let before = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: before) {
            return String(localized: "history.yesterday", defaultValue: "Yesterday")
        }
        return date.formatted(date: .abbreviated, time: .omitted)
    }

    static func size(_ bytes: UInt64) -> String {
        Int64(clamping: bytes).formatted(.byteCount(style: .file))
    }

    static func fileCount(_ count: Int) -> String {
        String(localized: "history.files", defaultValue: "\(count) files")
    }

    /// What the core noted about a file, in the iPhone's language; nil when that's only that it's a file.
    static func fileNote(_ detail: TimelineFileDetail) -> String? {
        var parts: [String] = []
        if detail.folder {
            parts.append(String(localized: "history.folder", defaultValue: "Folder"))
        } else if detail.recording {
            parts.append(String(localized: "history.recording", defaultValue: "Voice recording"))
        } else if detail.document {
            parts.append(String(localized: "history.document", defaultValue: "Document"))
        }
        let count = Int(detail.count)
        if let all = detail.partlyOf {
            parts.append(String(localized: "history.partly", defaultValue: "Only \(count) of \(Int(all)) files"))
        } else if !detail.document, !detail.recording, detail.folder || count > 1 {
            parts.append(fileCount(count))
        }
        if detail.localsend { parts.append("LocalSend") }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// What stands in for text that looks secret, until it's tapped.
    static var hidden: String { String(localized: "history.hidden", defaultValue: "Copied text") }
    static var hiddenHint: String { String(localized: "history.hidden_hint", defaultValue: "may be private, tap to show") }
    static var picture: String { String(localized: "history.picture", defaultValue: "Picture") }
}

/// What a file is, going by its name's ending.
enum FileLook: Sendable {
    case picture, video, audio, other

    init(name: String) {
        self = switch (name as NSString).pathExtension.lowercased() {
        case "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "avif", "tiff": .picture
        case "mp4", "mkv", "webm", "mov", "3gp", "avi", "m4v": .video
        case "mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "amr": .audio
        default: .other
        }
    }

    var icon: NLIcon {
        switch self {
        case .picture: .photo
        case .video: .video
        case .audio: .music
        case .other: .file
        }
    }
}

extension TimelineEntry {
    /// A copied picture. The detail names its type, also when it's no longer in the history.
    var isPictureClip: Bool {
        kind == .clip && detail.lowercased().hasPrefix("image")
    }

    var isFile: Bool { kind == .file || kind == .photo || kind == .recording }

    /// The text shown as its title. A note keeps its text in `detail`.
    var shownTitle: String {
        switch kind {
        case .message: detail
        case .clip where isPictureClip: HistoryText.picture
        default: title
        }
    }

    /// The core may title a clip in its own words and keep the text itself in `target`.
    var looksSecret: Bool {
        kind == .clip && !isPictureClip && (SecretText.looksSecret(title) || SecretText.looksSecret(target))
    }

    /// What it is, never which way it went: its second line says that.
    var icon: NLIcon {
        switch kind {
        case .clip: .clipboard
        case .link: .link
        case .message: .chat
        case .photo: .photo
        case .recording: .recording
        case .session: .pc
        case .file: FileLook(name: title).icon
        }
    }

    /// Which way it went. A note that still waits, or couldn't go, wasn't sent to anyone yet.
    private var way: String {
        if kind == .message, !incoming {
            switch NoteState(target: target) {
            case .sent: break
            case .waiting: return String(localized: "chat.waiting", defaultValue: "Waiting for \(deviceName)")
            case .failed: return String(localized: "chat.not_sent", defaultValue: "Not sent")
            }
        }
        return HistoryText.direction(incoming: incoming, device: deviceName)
    }

    /// The second line. The day is over its group on the Timeline, so there only the time is left to say.
    func meta(dayShown: Bool, concealed: Bool) -> String {
        var parts = [
            way,
            dayShown ? HistoryText.time(timestamp) : HistoryText.when(timestamp),
        ]
        if sizeBytes > 0 { parts.append(HistoryText.size(sizeBytes)) }
        if durationSecs > 0 { parts.append(SlideTimer.text(TimeInterval(durationSecs))) }
        if isFile, let note = timelineFileDetail(detail: detail).flatMap(HistoryText.fileNote) { parts.append(note) }
        if concealed { parts.append(HistoryText.hiddenHint) }
        return parts.joined(separator: " · ")
    }
}
