// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI

/// "Show my screen": what it means, then Apple's window, then a way to stop.
struct ShowScreenSheet: View {
    let pcID: String
    @State private var center: MirrorCenter
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    init(pcID: String, center: MirrorCenter = .shared) {
        self.pcID = pcID
        _center = State(initialValue: center)
    }

    private var name: String {
        model.pc(pcID)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
    }

    var body: some View {
        NLSheet(String(localized: "mirror.title", defaultValue: "Show my screen"), onClose: close) {
            content
        } actions: {
            actions
        }
        .onChange(of: center.phase) { old, new in
            // Stopped, on either side, with nothing more to say.
            if new == .idle, old != .idle { dismiss() }
        }
    }

    @ViewBuilder private var content: some View {
        if !center.isAvailable {
            NLNotice(String(localized: "mirror.unavailable", defaultValue: "Showing the screen on a PC needs iOS 27 or later."))
        } else {
            switch center.phase {
            case .showing:
                NLText(String(localized: "mirror.showing", defaultValue: "\(name) sees your screen."), .headline)
                    .accessibilityIdentifier("mirror.showing")
                NLText(String(localized: "mirror.showing_hint", defaultValue: "You can leave NectarLink. It goes on until you stop it here or in the status bar."), .body)
            case .asking, .starting:
                HStack(spacing: NLSpace.sm) {
                    NLSpinner()
                    NLText(String(localized: "mirror.starting", defaultValue: "Asking \(name)…"), .body)
                }
                .accessibilityElement(children: .combine)
            case .asked:
                NLText(String(localized: "mirror.asked", defaultValue: "\(name) would like to see your iPhone's screen."), .headline)
                warning
            case .ended(_, let why):
                NLNotice(why, kind: .error)
                warning
            case .idle:
                warning
            }
        }
    }

    private var warning: some View {
        VStack(alignment: .leading, spacing: NLSpace.sm) {
            NLText(String(localized: "mirror.warning", defaultValue: "Your PC sees everything on your screen until you stop: messages, codes and passwords you type too."), .body)
            NLText(String(localized: "mirror.watch_only", defaultValue: "It can only watch. Nobody can tap or type on your iPhone from there."), .body)
        }
    }

    @ViewBuilder private var actions: some View {
        switch center.phase {
        case .showing:
            NLButton(String(localized: "mirror.stop", defaultValue: "Stop"), kind: .danger, fills: true) { stop() }
                .accessibilityIdentifier("mirror.stop")
        case .asking, .starting:
            NLButton(String(localized: "send.cancel", defaultValue: "Cancel"), kind: .secondary, fills: true) { stop() }
        case .asked:
            choose { await center.accept() }
            NLButton(String(localized: "received.not_now", defaultValue: "Not now"), kind: .plain, fills: true) { stop() }
        case .idle, .ended:
            if center.isAvailable { choose { await center.show(on: pcID) } }
        }
    }

    private func choose(_ start: @escaping @MainActor () async -> Void) -> some View {
        NLButton(String(localized: "mirror.choose", defaultValue: "Choose what to share"), icon: .pc, fills: true) { Task { await start() } }
            .disabled(model.pc(pcID)?.isConnected != true)
            .accessibilityIdentifier("mirror.choose")
    }

    private func stop() {
        Task { await center.stop() }
    }

    /// Closing the sheet doesn't stop what's being shown, only a question.
    private func close() {
        if case .asked = center.phase { stop() }
        if case .ended = center.phase { stop() }
        dismiss()
    }
}

/// For Home and the PC's page while the screen is shown: what's going on, and Stop.
struct MirrorNotice: View {
    @State private var center = MirrorCenter.shared
    @Environment(AppModel.self) private var model

    var body: some View {
        if case .showing(let pc, _) = center.phase {
            let name = model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
            NLNotice(
                String(localized: "mirror.showing", defaultValue: "\(name) sees your screen."),
                button: String(localized: "mirror.stop", defaultValue: "Stop")
            ) { Task { await center.stop() } }
        }
    }
}
