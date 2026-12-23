// SPDX-License-Identifier: GPL-3.0-or-later
import NectarlinkDesign
import SwiftUI
import UIKit

/// Says over any screen what a PC just sent: a link, a task that ended, or a question.
struct ArrivalBanner: View {
    let arrival: Arrival
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL

    var body: some View {
        Group {
            switch arrival.kind {
            case .link(let url):
                NLNotice(
                    arrival.text,
                    button: String(localized: "action.open", defaultValue: "Open"),
                    secondButton: String(localized: "action.dismiss", defaultValue: "Dismiss"),
                    action: {
                        dismiss()
                        openURL(url)
                    },
                    second: dismiss
                )
            case .task:
                NLNotice(arrival.text, button: String(localized: "action.ok", defaultValue: "OK"), action: dismiss)
            case .logRequest:
                NLNotice(
                    arrival.text,
                    button: String(localized: "action.share", defaultValue: "Share"),
                    secondButton: String(localized: "action.dont_share", defaultValue: "Don't share"),
                    action: { answer(true) },
                    second: { answer(false) }
                )
            }
        }
        .padding(.horizontal, NLSpace.page)
        .shadow(color: .black.opacity(0.18), radius: 16, y: 6)
        .accessibilityIdentifier("arrival")
    }

    private func dismiss() {
        model.arrivals.dismiss(arrival.id)
    }

    private func answer(_ share: Bool) {
        dismiss()
        let pc = arrival.pc
        Task { await model.perform(pc: pc) { try await $0.reportLogAnswer(id: pc, share: share) } }
    }
}

/// Over everything while a PC makes this iPhone ring.
struct RingingScreen: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme

    var body: some View {
        VStack(spacing: NLSpace.lg) {
            Spacer()
            NLIcon.ring.image
                .font(.system(size: 80))
                .foregroundStyle(theme.colors.primary)
                .accessibilityHidden(true)
            NLText(String(localized: "ringing.title", defaultValue: "\(pc.name) is looking for this iPhone"), .display)
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
            Spacer()
            NLButton(String(localized: "ringing.stop", defaultValue: "Stop"), fills: true) {
                Task { await model.stopRinging() }
            }
            .accessibilityIdentifier("ringing.stop")
        }
        .padding(NLSpace.lg)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background { theme.colors.page.ignoresSafeArea() }
        .accessibilityAddTraits(.isModal)
    }
}

/// Asks before this iPhone unlocks a PC, or is allowed to.
struct UnlockQuestionSheet: View {
    let question: UnlockQuestion
    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme

    var body: some View {
        NLSheet(title, onClose: { answer(.no) }) {
            NLText(text, .body)
            if question.kind == .unlock, !question.accountName.isEmpty {
                NLText(String(localized: "unlock.account", defaultValue: "As \(question.accountName)"), .callout)
                    .foregroundStyle(theme.colors.textSecondary)
            }
        } actions: {
            NLButton(button, icon: .unlock, fills: true) { answer(.yes) }.accessibilityIdentifier("unlock.yes")
            NLButton(String(localized: "action.not_now", defaultValue: "Not now"), kind: .plain, fills: true) { answer(.no) }
                .accessibilityIdentifier("unlock.no")
        }
    }

    private var title: String {
        switch question.kind {
        case .enroll: String(localized: "unlock.enroll_title", defaultValue: "Let \(question.pcName) unlock with this iPhone?")
        case .unlock: String(localized: "unlock.title", defaultValue: "Unlock \(question.pcName)?")
        }
    }

    private var text: String {
        switch question.kind {
        case .enroll:
            String(localized: "unlock.enroll_text", defaultValue: "From now on Face ID or Touch ID can unlock \(question.pcName) for \(question.accountName). It asks every time.")
        case .unlock:
            String(localized: "unlock.text", defaultValue: "Only confirm if you're at this PC right now.")
        }
    }

    private var button: String {
        switch question.kind {
        case .enroll: String(localized: "action.allow", defaultValue: "Allow")
        case .unlock: String(localized: "unlock.button", defaultValue: "Unlock")
        }
    }

    private func answer(_ answer: UnlockDesk.Answer) {
        model.unlockDesk.answer(question.id, answer)
    }
}

/// A new Linux key's fingerprint, to compare before confirming on the PC.
struct UnlockComparisonSheet: View {
    let comparison: UnlockComparison
    @Environment(AppModel.self) private var model

    var body: some View {
        NLSheet(String(localized: "unlock.compare_title", defaultValue: "Compare with your PC"), onClose: close) {
            NLText(
                String(
                    localized: "unlock.compare_text",
                    defaultValue: "Confirm on \(comparison.pcName) only if it shows the same for \(comparison.accountName)."
                ), .body
            )
            NLText(comparison.fingerprint, .code).textSelection(.enabled)
        } actions: {
            NLButton(String(localized: "action.done", defaultValue: "Done"), fills: true, action: close)
        }
    }

    private func close() {
        model.unlockDesk.comparison = nil
    }
}
