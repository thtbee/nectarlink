// SPDX-License-Identifier: GPL-3.0-or-later

import Foundation

/// One entry of the notices file: a crate or a part of the app, with its licence.
struct LicenceNotice: Identifiable, Equatable, Sendable {
    let id: Int
    let title: String
    let text: String

    /// The notices file `cargo xtask notices` writes: underlined sections, and in the one about
    /// crates a line "name version  ·  licence" for each. A text several crates share is there
    /// once, by number, and is put back into each of them here.
    static func parse(_ text: String) -> [LicenceNotice] {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        var parts: [(title: String, lines: [String])] = []
        var shared: [String: [String]] = [:]
        var number: String?
        for (index, line) in lines.enumerated() {
            let isRule = line.count >= 3 && line.allSatisfy { $0 == "-" || $0 == "=" }
            if isRule { continue }
            let next = lines.indices.contains(index + 1) ? lines[index + 1] : ""
            if line.hasPrefix("--- License text ") {
                number = line.split(separator: " ").dropFirst(3).first.map(String.init)
            } else if (next.count >= 3 && next.allSatisfy { $0 == "-" || $0 == "=" }) || line.contains("  ·  ") {
                number = nil
                parts.append((line.trimmingCharacters(in: .whitespaces), []))
            } else if let number {
                shared[number, default: []].append(line)
            } else if !parts.isEmpty {
                parts[parts.count - 1].lines.append(line)
            }
        }
        return parts.enumerated().compactMap { index, part in
            let body = part.lines.map { line -> String in
                guard line.hasSuffix(", below ---"), let place = line.range(of: ": license text ") else { return line }
                let number = String(line[place.upperBound...].prefix { $0.isNumber })
                return shared[number]?.joined(separator: "\n") ?? line
            }
            .joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            return body.isEmpty ? nil : LicenceNotice(id: index, title: part.title, text: body)
        }
    }
}
