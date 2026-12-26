// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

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
        func isRule(_ index: Int) -> Bool {
            lines.indices.contains(index) && lines[index].count >= 3 && lines[index].allSatisfy { $0 == "-" || $0 == "=" }
        }
        for (index, line) in lines.enumerated() {
            if isRule(index) { continue }
            // A line between two rules is a licence's own title, not a section here.
            let isHeading = !line.isEmpty && isRule(index + 1) && !isRule(index - 1)
            if line.hasPrefix("--- License text ") {
                number = line.split(separator: " ").dropFirst(3).first.map(String.init)
            } else if isHeading || line.contains("  ·  ") {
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
