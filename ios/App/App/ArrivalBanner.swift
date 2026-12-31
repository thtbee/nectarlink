// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI
import UIKit

/// Says over any screen what a PC just sent: a link, a task that ended, or a question.
struct ArrivalBanner: View {
    let arrival: Arrival
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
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
            case .accessRequest(let thing):
                NLNotice(
                    arrival.text,
                    button: String(localized: "action.allow", defaultValue: "Allow"),
                    secondButton: String(localized: "action.not_now", defaultValue: "Not now"),
                    action: {
                        dismiss()
                        Task {
                            // Refused earlier, only Settings can change it: that page says so.
                            if await !model.access.turnOn(thing) { router.jump(to: .settings, .onPC(thing)) }
                        }
                    },
                    second: dismiss
                )
            case .watch(let offer):
                NLNotice(
                    arrival.text,
                    button: String(localized: "watch.open", defaultValue: "Watch"),
                    secondButton: String(localized: "action.not_now", defaultValue: "Not now"),
                    action: {
                        dismiss()
                        router.watch = offer
                    },
                    second: dismiss
                )
            case .foldersRequest:
                NLNotice(
                    arrival.text,
                    button: String(localized: "action.allow", defaultValue: "Allow"),
                    secondButton: String(localized: "action.not_now", defaultValue: "Not now"),
                    action: {
                        dismiss()
                        let pc = arrival.pc
                        Task { await model.perform(pc: pc) { try $0.setDeviceToggle(id: pc, name: "storage", enabled: true) } }
                        // What it may open now, and a way to share more.
                        router.jump(to: .settings, .files)
                    },
                    second: dismiss
                )
            case .capture:
                NLNotice(
                    arrival.text,
                    button: CaptureWords.open,
                    secondButton: String(localized: "action.not_now", defaultValue: "Not now"),
                    action: {
                        router.sheet = .capture
                        CaptureCenter.shared.open()
                    },
                    second: { CaptureCenter.shared.decline() }
                )
            case .webcamRequest:
                NLNotice(
                    arrival.text,
                    button: String(localized: "action.open", defaultValue: "Open"),
                    secondButton: String(localized: "action.not_now", defaultValue: "Not now"),
                    action: {
                        dismiss()
                        router.jump(to: .home, .webcam(arrival.pc))
                    },
                    second: {
                        dismiss()
                        Task { await WebcamCenter.shared.decline(arrival.pc) }
                    }
                )
            case .micRequest:
                NLNotice(
                    arrival.text,
                    button: String(localized: "action.open", defaultValue: "Open"),
                    secondButton: String(localized: "action.not_now", defaultValue: "Not now"),
                    action: {
                        dismiss()
                        router.jump(to: .home, .sound(arrival.pc))
                    },
                    second: {
                        dismiss()
                        Task { await SoundCenter.shared.mic.decline(arrival.pc) }
                    }
                )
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
        .padding(.vertical, NLSpace.xs)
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

/// While a PC looks at the photos. The screen stays on meanwhile, or it would stop.
struct PhotosInUseBanner: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        NLNotice(text, button: String(localized: "ringing.stop", defaultValue: "Stop")) { model.access.turnOff(.photos) }
            .padding(.horizontal, NLSpace.page)
            .padding(.vertical, NLSpace.xs)
            .accessibilityIdentifier("photos_in_use")
    }

    private var text: String {
        let connected = model.pcs.filter(\.isConnected)
        let name = connected.count == 1 ? connected[0].name : String(localized: "problem.your_pc", defaultValue: "Your PC")
        return String(localized: "photos.in_use", defaultValue: "\(name) is looking at your photos.")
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
