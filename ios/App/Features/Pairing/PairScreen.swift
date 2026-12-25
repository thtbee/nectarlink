// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// Pairing in a sheet: first why iOS will ask about the network, once, then the camera and
/// the PCs nearby, the code to compare, and the end.
struct PairScreen: View {
    /// A link opened from outside, to ask about first.
    var link: PairingLink?

    @Environment(AppModel.self) private var model
    @Environment(PairingFlow.self) private var flow
    @Environment(\.dismiss) private var dismiss
    @State private var explained = false
    @State private var agreed = false

    var body: some View {
        NLSheet(title, height: .full) {
            Group {
                if let link, !agreed {
                    LinkQuestion(link: link)
                } else if !flow.mayFindPCs, !explained {
                    NetworkQuestion()
                } else {
                    PairSteps()
                }
            }
            .frame(maxWidth: .infinity)
        } actions: {
            if let link, !agreed {
                NLButton(String(localized: "pair.pair", defaultValue: "Pair"), fills: true) {
                    agreed = true
                    if flow.mayFindPCs { flow.join(link) }
                }
                .accessibilityIdentifier("pair.agree")
                NLButton(String(localized: "action.cancel", defaultValue: "Cancel"), kind: .plain, fills: true) { dismiss() }
            } else if !flow.mayFindPCs, !explained {
                NLButton(String(localized: "action.continue", defaultValue: "Continue"), fills: true) {
                    explained = true
                    if let link { flow.join(link) }
                }
                .accessibilityIdentifier("pair.continue")
            } else {
                PairActions { dismiss() }
            }
        }
        .onDisappear { flow.close() }
        .interactiveDismissDisabled(isComparing)
    }

    /// The question is on the PC too: a slip of the finger mustn't end it.
    private var isComparing: Bool {
        switch flow.step {
        case .comparing, .confirming: true
        default: false
        }
    }

    private var title: String {
        String(localized: "pair.title", defaultValue: "Pair a PC")
    }
}

/// "Pair with Studio PC?", for a link from the Camera app, a web page or another app.
private struct LinkQuestion: View {
    let link: PairingLink
    @Environment(\.nlTheme) private var theme

    var body: some View {
        VStack(spacing: NLSpace.md) {
            NLIcon.pc.image.font(.system(size: 52)).foregroundStyle(theme.colors.primary).accessibilityHidden(true)
            NLText(question, .title).multilineTextAlignment(.center).accessibilityAddTraits(.isHeader)
            NLText(String(localized: "pair.link_text", defaultValue: "You'll compare six digits on both screens."), .body)
                .foregroundStyle(theme.colors.textSecondary)
                .multilineTextAlignment(.center)
        }
        .modifier(PairWords())
        .padding(.top, NLSpace.xl)
    }

    private var question: String {
        if let name = link.name {
            String(localized: "pair.link_question", defaultValue: "Pair with \(name)?")
        } else {
            String(localized: "pair.link_question_unnamed", defaultValue: "Pair with this PC?")
        }
    }
}

/// Before iOS asks: why.
private struct NetworkQuestion: View {
    @Environment(\.nlTheme) private var theme

    var body: some View {
        VStack(spacing: NLSpace.md) {
            NLIcon.wifi.image.font(.system(size: 52)).foregroundStyle(theme.colors.primary).accessibilityHidden(true)
            NLText(
                String(
                    localized: "pair.network_question",
                    defaultValue: "iPhone will ask if NectarLink may find devices on your network. Without it, it can't reach your PC."
                ), .body
            )
            .multilineTextAlignment(.center)
        }
        .modifier(PairWords())
        .padding(.top, NLSpace.xl)
    }
}

/// Words in the middle of a page keep away from its edges. The largest text sizes need the room.
private struct PairWords: ViewModifier {
    @Environment(\.dynamicTypeSize) private var typeSize

    func body(content: Content) -> some View {
        content.padding(.horizontal, typeSize.isAccessibilitySize ? 0 : NLSpace.lg)
    }
}

/// What's on screen at each step.
private struct PairSteps: View {
    @Environment(PairingFlow.self) private var flow
    @Environment(\.nlTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: NLSpace.md) {
            switch flow.step {
            case .looking: LookForPC()
            case .connecting(let name): connecting(name)
            case .comparing(let comparison): compare(comparison, waiting: false)
            case .confirming(let comparison): compare(comparison, waiting: true)
            case .paired(_, let name): paired(name)
            case .failed(let trouble): failed(trouble)
            }
        }
        .task { await flow.open() }
        .nlAnimation(.standard, value: flow.step)
    }

    private func connecting(_ name: String?) -> some View {
        VStack(spacing: NLSpace.md) {
            NLSpinner()
            NLText(
                name.map { String(localized: "pair.connecting_to", defaultValue: "Connecting to \($0)…") }
                    ?? String(localized: "pair.connecting", defaultValue: "Connecting…"),
                .headline
            )
            .multilineTextAlignment(.center)
            if flow.isSlow {
                NLText(
                    String(
                        localized: "pair.slow",
                        defaultValue: "This takes longer than usual. Check that both are on the same Wi-Fi and that NectarLink is open on your PC."
                    ), .callout
                )
                .foregroundStyle(theme.colors.textSecondary)
                .multilineTextAlignment(.center)
            }
        }
        .modifier(PairWords())
        .frame(maxWidth: .infinity)
        .padding(.top, NLSpace.xl)
        .accessibilityElement(children: .combine)
    }

    private func compare(_ comparison: PairingFlow.Comparison, waiting: Bool) -> some View {
        VStack(spacing: NLSpace.lg) {
            NLText(
                String(localized: "pair.compare_question", defaultValue: "Does \(comparison.name) show the same code?"), .title
            )
            .multilineTextAlignment(.center)
            .accessibilityAddTraits(.isHeader)
            .modifier(PairWords())
            NLCodeDigits(comparison.code).accessibilityIdentifier("pair.code")
            NLText("\(comparison.name) · \(comparison.system)", .callout, isName: true)
                .foregroundStyle(theme.colors.textSecondary)
            if waiting {
                HStack(spacing: NLSpace.xs) {
                    NLSpinner()
                    NLText(String(localized: "pair.waiting_for_pc", defaultValue: "Now confirm it on \(comparison.name)."), .callout)
                }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.top, NLSpace.lg)
    }

    private func paired(_ name: String) -> some View {
        VStack(spacing: NLSpace.md) {
            NLMark(size: 72)
            NLText(String(localized: "pair.done", defaultValue: "\(name) is paired."), .title)
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
            NotificationOffer()
        }
        .modifier(PairWords())
        .frame(maxWidth: .infinity)
        .padding(.top, NLSpace.xl)
    }

    private func failed(_ trouble: PairingTrouble) -> some View {
        VStack(spacing: NLSpace.md) {
            NLIcon.warning.image.font(.system(size: 44)).foregroundStyle(theme.colors.warning).accessibilityHidden(true)
            NLText(trouble.text, .body).multilineTextAlignment(.center).accessibilityIdentifier("pair.trouble")
        }
        .modifier(PairWords())
        .frame(maxWidth: .infinity)
        .padding(.top, NLSpace.xl)
    }
}

/// The one thing offered after pairing, unless it was answered before.
private struct NotificationOffer: View {
    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme

    var body: some View {
        if model.notifier.permission == .undecided {
            NLText(String(localized: "pair.notify_question", defaultValue: "Get notified when your PC sends something?"), .body)
                .foregroundStyle(theme.colors.textSecondary)
                .multilineTextAlignment(.center)
        }
    }
}

/// The camera on top, the PCs nearby below.
private struct LookForPC: View {
    @Environment(AppModel.self) private var model
    @Environment(PairingFlow.self) private var flow
    @Environment(\.nlTheme) private var theme
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.openURL) private var openURL
    @State private var camera = CameraAccess()

    var body: some View {
        Group {
            NLText(
                String(localized: "pair.instructions", defaultValue: "On your PC, open NectarLink and choose Pair a phone."), .body
            )
            if let ask = flow.ask {
                NLNotice(
                    String(localized: "pair.asked", defaultValue: "\(ask.name) wants to pair with this iPhone."),
                    button: String(localized: "pair.compare_codes", defaultValue: "Compare codes"),
                    secondButton: String(localized: "pair.ignore", defaultValue: "Ignore"),
                    action: flow.compareAsk, second: flow.ignoreAsk
                )
                .accessibilityIdentifier("pair.asked")
            }
            picture
            if flow.scannedSomethingElse {
                NLErrorLine(PairingTrouble.notOurCode.text)
            }
            if model.localNetwork == .refused {
                NLNotice(
                    PairingTrouble.networkRefused.text, kind: .warning,
                    button: String(localized: "action.open_settings", defaultValue: "Open Settings"), action: openSettings
                )
                .accessibilityIdentifier("pair.network_refused")
            }
            NLSection(String(localized: "pair.nearby", defaultValue: "PCs nearby")) {
                if flow.nearby.isEmpty {
                    NLRow(
                        String(localized: "pair.nearby_looking", defaultValue: "Looking for PCs…"),
                        subtitle: String(localized: "pair.nearby_hint", defaultValue: "A PC shows here while its pairing page is open."),
                        isLoading: true
                    )
                } else {
                    ForEach(flow.nearby, id: \.id) { device in
                        NLRow(device.name ?? "", icon: .pc, accessory: .forward) { flow.pick(device) }
                            .accessibilityIdentifier("pair.nearby.\(device.id)")
                    }
                }
            }
        }
        .task { await camera.ask() }
        .onChange(of: scenePhase) { if scenePhase == .active { camera.refresh() } }
    }

    @ViewBuilder private var picture: some View {
        switch camera.state {
        case .allowed:
            QRScanner(isRunning: scenePhase == .active) { flow.scanned($0) }
                .overlay { NLScanFrame().padding(NLSpace.xl) }
                .aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: theme.shape.hero, style: .continuous))
        case .undecided:
            Color.clear.aspectRatio(1, contentMode: .fit)
        case .refused:
            NLNotice(
                String(localized: "pair.no_camera", defaultValue: "Allow the camera to scan, or pick your PC below."),
                button: String(localized: "action.open_settings", defaultValue: "Open Settings"), action: openSettings
            )
        case .missing:
            NLNotice(String(localized: "pair.camera_missing", defaultValue: "There's no camera to scan with. Pick your PC below."))
        }
    }

    private func openSettings() {
        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
    }
}

/// The buttons at the bottom for each step.
private struct PairActions: View {
    let close: () -> Void
    @Environment(AppModel.self) private var model
    @Environment(PairingFlow.self) private var flow
    @Environment(\.openURL) private var openURL

    var body: some View {
        switch flow.step {
        case .looking: EmptyView()
        case .connecting:
            NLButton(String(localized: "action.cancel", defaultValue: "Cancel"), kind: .plain, fills: true) { flow.reset() }
        case .comparing:
            NLButton(String(localized: "pair.codes_match", defaultValue: "They match"), fills: true) { flow.answer(true) }
                .accessibilityIdentifier("pair.match")
            NLButton(String(localized: "pair.codes_differ", defaultValue: "They don't"), kind: .secondary, fills: true) { flow.answer(false) }
                .accessibilityIdentifier("pair.differ")
        case .confirming:
            NLButton(String(localized: "action.cancel", defaultValue: "Cancel"), kind: .plain, fills: true) { flow.reset() }
        case .paired: paired
        case .failed(let trouble):
            ForEach(Array(trouble.fixes.enumerated()), id: \.offset) { index, fix in
                button(fix, kind: index == 0 ? .primary : .plain)
            }
        }
    }

    @ViewBuilder private var paired: some View {
        if model.notifier.permission == .undecided {
            NLButton(String(localized: "action.allow", defaultValue: "Allow"), fills: true) {
                Task {
                    await model.notifier.ask()
                    close()
                }
            }
            .accessibilityIdentifier("pair.allow_notifications")
            NLButton(String(localized: "action.not_now", defaultValue: "Not now"), kind: .plain, fills: true, action: close)
                .accessibilityIdentifier("pair.not_now")
        } else {
            NLButton(String(localized: "action.done", defaultValue: "Done"), fills: true, action: close)
                .accessibilityIdentifier("pair.done")
        }
    }

    private func button(_ fix: PairingTrouble.Fix, kind: NLButtonKind) -> some View {
        switch fix {
        case .tryAgain:
            NLButton(String(localized: "action.try_again", defaultValue: "Try again"), kind: kind, fills: true) { flow.tryAgain() }
        case .startOver:
            NLButton(String(localized: "pair.start_over", defaultValue: "Scan a code"), kind: kind, fills: true) { flow.reset() }
        case .settings:
            NLButton(String(localized: "action.open_settings", defaultValue: "Open Settings"), kind: kind, fills: true) {
                if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
            }
        }
    }
}
