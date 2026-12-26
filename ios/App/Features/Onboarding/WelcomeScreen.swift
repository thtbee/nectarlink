// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI
import UIKit

/// The first thing after installing: what it is, how it works on an iPhone, and where the
/// PC's part is.
struct WelcomeScreen: View {
    /// `true` to pair right away, `false` to look around first.
    let finish: (Bool) -> Void

    @State private var page: Page? = .what
    @Environment(\.nlTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    enum Page: Int, CaseIterable, Identifiable {
        case what, how, pc

        var id: Self { self }

        var title: String {
            switch self {
            case .what: String(localized: "welcome.what_title", defaultValue: "NectarLink")
            case .how: String(localized: "welcome.how_title", defaultValue: "How it works on iPhone")
            case .pc: String(localized: "welcome.pc_title", defaultValue: "Your PC needs it too")
            }
        }

        var text: String {
            switch self {
            case .what:
                String(localized: "welcome.what_text", defaultValue: "Your iPhone and your PC, linked directly. No account, no cloud.")
            case .how:
                String(
                    localized: "welcome.how_text",
                    defaultValue: "iPhone pauses NectarLink when you leave it. What your PC sends waits for you: files for two weeks, copied text for a day. Large files you send keep going."
                )
            case .pc:
                String(localized: "welcome.pc_text", defaultValue: "Get NectarLink for your PC at nectarlink.org.")
            }
        }
    }

    var body: some View {
        VStack(spacing: NLSpace.xxs) {
            ScrollView(.horizontal) {
                LazyHStack(spacing: 0) {
                    ForEach(Page.allCases) { page in
                        WelcomePage(page: page).containerRelativeFrame(.horizontal)
                    }
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.paging)
            .scrollPosition(id: $page)
            .scrollIndicators(.hidden)
            dots
            buttons
                .padding(.horizontal, NLSpace.page)
                .padding(.bottom, NLSpace.md)
        }
        .nlPage()
    }

    private var current: Page { page ?? .what }

    private var dots: some View {
        HStack(spacing: NLSpace.xs) {
            ForEach(Page.allCases) { page in
                Circle()
                    .fill(page == current ? theme.colors.primary : theme.colors.line)
                    .frame(width: 8, height: 8)
            }
        }
        // As tall as anything that can be used: VoiceOver turns the pages here.
        .frame(minWidth: NLSpace.target, minHeight: NLSpace.target)
        .contentShape(Rectangle())
        .accessibilityElement()
        .accessibilityLabel(
            String(localized: "welcome.page", defaultValue: "Page \(current.rawValue + 1) of \(Page.allCases.count)")
        )
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: turn(by: 1)
            case .decrement: turn(by: -1)
            @unknown default: break
            }
        }
    }

    @ViewBuilder private var buttons: some View {
        VStack(spacing: NLSpace.xs) {
            if current == .pc {
                NLButton(String(localized: "pair.title", defaultValue: "Pair a PC"), icon: .pair, fills: true) { finish(true) }
                    .accessibilityIdentifier("welcome.pair")
                NLButton(String(localized: "welcome.look_around", defaultValue: "Look around first"), kind: .plain, fills: true) { finish(false) }
                    .accessibilityIdentifier("welcome.look_around")
            } else {
                NLButton(String(localized: "action.continue", defaultValue: "Continue"), fills: true) { turn(by: 1) }
                    .accessibilityIdentifier("welcome.continue")
                NLButton(String(localized: "welcome.skip", defaultValue: "Skip"), kind: .plain, fills: true) { finish(false) }
                    .accessibilityIdentifier("welcome.skip")
            }
        }
    }

    private func turn(by pages: Int) {
        guard let next = Page(rawValue: current.rawValue + pages) else { return }
        if reduceMotion { page = next } else { withAnimation(.smooth) { page = next } }
    }
}

private struct WelcomePage: View {
    let page: WelcomeScreen.Page
    @State private var copied = false
    @Environment(\.nlTheme) private var theme

    var body: some View {
        ScrollView {
            VStack(spacing: NLSpace.lg) {
                picture.frame(height: 120)
                NLText(page.title, .display).multilineTextAlignment(.center).accessibilityAddTraits(.isHeader)
                NLText(page.text, .body)
                    .foregroundStyle(theme.colors.textSecondary)
                    .multilineTextAlignment(.center)
                if page == .pc {
                    NLButton(
                        copied ? String(localized: "action.copied", defaultValue: "Copied") : String(localized: "action.copy_link", defaultValue: "Copy link"),
                        icon: copied ? .check : .copy, kind: .secondary
                    ) {
                        UIPasteboard.general.url = Links.website
                        copied = true
                    }
                    .accessibilityIdentifier("welcome.copy_link")
                }
            }
            .frame(maxWidth: 420)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, NLSpace.lg)
            .padding(.top, NLSpace.xl * 2)
        }
        .scrollBounceBehavior(.basedOnSize)
    }

    @ViewBuilder private var picture: some View {
        switch page {
        case .what: NLMark(size: 112)
        case .how: symbol(.phone)
        case .pc: symbol(.pc)
        }
    }

    private func symbol(_ icon: NLIcon) -> some View {
        icon.image.font(.system(size: 76, weight: .light)).foregroundStyle(theme.colors.primary).accessibilityHidden(true)
    }
}

/// Addresses the app shows.
enum Links {
    static let website = URL(string: "https://nectarlink.org")
}
