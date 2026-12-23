// SPDX-License-Identifier: GPL-3.0-or-later

import NectarlinkDesign
import SwiftUI

struct AboutScreen: View {
    @Environment(Router.self) private var router
    @Environment(\.openURL) private var openURL

    var body: some View {
        NLScreen(String(localized: "about.title", defaultValue: "About")) {
            NLCard {
                HStack(spacing: NLSpace.md) {
                    NLMark(size: 56)
                    VStack(alignment: .leading, spacing: 2) {
                        NLText("NectarLink", .title, isName: true)
                        NLText(String(localized: "about.version", defaultValue: "Version \(AppVersion.shown)"), .callout)
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("about.version")
                NLText(String(localized: "about.what", defaultValue: "Links your iPhone and your PC directly. No account, no cloud, and nothing about you collected."), .callout)
            }
            // The licence asks that everyone who gets the app from a store is told where its source is.
            NLSection(
                String(localized: "about.source_title", defaultValue: "Source code"),
                footer: String(localized: "about.source_why", defaultValue: "NectarLink is free software. This is where you get the exact source of every version, free of charge.")
            ) {
                NLRow(String(localized: "about.source", defaultValue: "Source of NectarLink"), subtitle: "github.com/thtbee/nectarlink", icon: .code, accessory: .external) { openURL(AppVersion.source) }
                    .accessibilityIdentifier("about.source")
                NLRow(String(localized: "about.licences", defaultValue: "Licences"), icon: .licences, accessory: .forward) { router.open(.licences) }
                    .accessibilityIdentifier("about.licences")
            }
            NLSection {
                NLRow(String(localized: "about.privacy", defaultValue: "Privacy policy"), icon: .privacy, accessory: .external) { openURL(WebPages.privacy) }
                NLRow("nectarlink.org", icon: .open, accessory: .external) { openURL(WebPages.home) }
            }
        }
    }
}

enum AppVersion {
    static let number = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    static let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "0"
    static var shown: String { "\(number) (\(build))" }
    static let source = URL(string: "https://github.com/thtbee/nectarlink")!
}

/// The licences of NectarLink and of everything built into it.
struct LicencesScreen: View {
    @State private var notices: [Notice] = []
    @State private var search = ""

    struct Notice: Identifiable, Equatable, Sendable {
        let id: Int
        let title: String
        let text: String
    }

    var body: some View {
        List {
            Section {
                paragraph(String(localized: "licences.app", defaultValue: "NectarLink for iPhone is free software under the GNU General Public License, version 3 or later, with an additional permission for app stores. Its core is under the Mozilla Public License 2.0."))
                paragraph(String(localized: "licences.no_warranty", defaultValue: "It comes without any warranty. You may pass it on and change it under the terms of its licence."))
            }
            .nlListRow()
            let shown = search.isEmpty ? notices : notices.filter { $0.title.localizedStandardContains(search) }
            Section {
                ForEach(shown) { notice in
                    NavigationLink { LicenceText(notice: notice) } label: { NLText(notice.title, .callout, isName: true) }
                }
            } header: {
                if !notices.isEmpty { NLSectionTitle(String(localized: "licences.others", defaultValue: "Built with")) }
            }
            .nlListRow()
        }
        .nlList()
        .nlTitle(String(localized: "about.licences", defaultValue: "Licences"))
        .searchable(text: $search, prompt: Text(verbatim: String(localized: "history.search", defaultValue: "Search")))
        .task { notices = await Self.read() }
    }

    private func paragraph(_ text: String) -> some View { NLText(text, .callout) }

    @concurrent
    nonisolated private static func read() async -> [Notice] {
        guard let url = Bundle.main.url(forResource: "ThirdPartyNotices", withExtension: "txt"),
              let text = try? String(contentsOf: url, encoding: .utf8) else { return [] }
        return parse(text)
    }

    /// The notices file `cargo xtask notices` writes: underlined sections, and in the one about
    /// crates a line "name version  ·  licence" for each. A text several crates share is there
    /// once, by number, and is put back into each of them here.
    nonisolated static func parse(_ text: String) -> [Notice] {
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
            return body.isEmpty ? nil : Notice(id: index, title: part.title, text: body)
        }
    }
}

private struct LicenceText: View {
    let notice: LicencesScreen.Notice

    var body: some View {
        ScrollView {
            Text(verbatim: notice.text)
                .font(.footnote.monospaced())
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(NLSpace.page)
        }
        .nlPage()
        .nlTitle(notice.title)
        // Licence texts are English, left to right.
        .environment(\.layoutDirection, .leftToRight)
    }
}
