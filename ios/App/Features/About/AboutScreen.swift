// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkDesign
import SwiftUI

struct AboutScreen: View {
    @Environment(Router.self) private var router
    @Environment(\.openURL) private var openURL
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        NLScreen(String(localized: "about.title", defaultValue: "About")) {
            NLCard {
                (typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: NLSpace.sm)) : AnyLayout(HStackLayout(spacing: NLSpace.md))) {
                    NLMark(size: 56)
                    VStack(alignment: .leading, spacing: 2) {
                        NLText("NectarLink", .title, isName: true)
                        NLText(String(localized: "about.version", defaultValue: "Version \(AppVersion.shown)"), .callout)
                            .foregroundStyle(theme.ink(.card).secondary)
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
                NLRow(String(localized: "about.source", defaultValue: "Source of NectarLink"), subtitle: "github.com/offhive/nectarlink", icon: .code, accessory: .external) { openURL(AppVersion.source) }
                    .accessibilityIdentifier("about.source")
                NLRow(String(localized: "about.licences", defaultValue: "Licenses"), icon: .licences, accessory: .forward) { router.open(.licences) }
                    .accessibilityIdentifier("about.licences")
            }
            NLSection {
                NLRow(String(localized: "about.privacy", defaultValue: "Privacy policy"), icon: .privacy, accessory: .external) { openURL(WebPages.privacy) }
                NLRow("nectarlink.org", icon: .language, accessory: .external) { openURL(WebPages.home) }
            }
        }
    }
}

enum AppVersion {
    static let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "0"
    static var shown: String { "\(ThisDevice.appVersion) (\(build))" }
    static let source = URL(string: "https://github.com/offhive/nectarlink")!
}

/// The licences of NectarLink and of everything built into it.
struct LicencesScreen: View {
    @State private var notices: [LicenceNotice] = []
    @State private var search = ""

    var body: some View {
        List {
            Section {
                paragraph(String(localized: "licences.app", defaultValue: "NectarLink for iPhone is free software under the GNU General Public License, version 3 or later, with an additional permission for app stores. Its core is under the Mozilla Public License 2.0."))
                paragraph(String(localized: "licences.no_warranty", defaultValue: "It comes without any warranty. You may pass it on and change it under the terms of its license."))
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
        .nlTitle(String(localized: "about.licences", defaultValue: "Licenses"))
        .searchable(text: $search, prompt: Text(verbatim: String(localized: "history.search", defaultValue: "Search")))
        .task { notices = await Self.read() }
    }

    private func paragraph(_ text: String) -> some View { NLText(text, .callout) }

    @concurrent
    nonisolated private static func read() async -> [LicenceNotice] {
        guard let url = Bundle.main.url(forResource: "ThirdPartyNotices", withExtension: "txt"),
              let text = try? String(contentsOf: url, encoding: .utf8) else { return [] }
        return LicenceNotice.parse(text)
    }
}

private struct LicenceText: View {
    let notice: LicenceNotice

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
