// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import NectarlinkShared
import SwiftUI

struct ShareView: View {
    @Bindable var model: ShareModel

    var body: some View {
        NLSheet(String(localized: "share.title", defaultValue: "Send to PC"), height: .full, onClose: model.finish) {
            content
        } actions: {
            actions
        }
        .nlTheme(NLAppearance.shared)
    }

    @ViewBuilder private var content: some View {
        switch model.phase {
        case .choosing where model.pcs.isEmpty:
            NLEmpty(String(localized: "share.not_paired", defaultValue: "Open NectarLink to pair a PC first."), icon: .pair)
                .accessibilityIdentifier("share.not_paired")
        case .choosing:
            NLText(String(localized: "share.items", defaultValue: "\(model.count) items", comment: "How many things are shared, 1 or more"), .body)
            NLSection {
                ForEach(model.pcs) { pc in
                    NLRow(pc.name, icon: .pc, accessory: .selected(pc.id == model.chosen)) { model.chosen = pc.id }
                }
            }
        case .copying(let done):
            NLCard(padding: 0) {
                NLProgressRow(
                    String(localized: "send.preparing", defaultValue: "Getting ready"),
                    detail: String(localized: "send.preparing_of", defaultValue: "\(min(done + 1, model.count)) of \(model.count)", comment: "The third of twelve: 3 of 12"),
                    icon: .send, value: Double(done) / Double(max(1, model.count))
                )
            }
        case .sendingHere(let part):
            NLCard(padding: 0) {
                NLProgressRow(
                    String(localized: "transfer.sending_to", defaultValue: "Sending to \(model.pc?.name ?? "")"),
                    detail: part.formatted(.percent.precision(.fractionLength(0))), icon: .send, value: part
                )
            }
            NLNotice(String(localized: "share.keep_open", defaultValue: "Keep this open. If you close it, NectarLink sends the rest the next time it's open."))
        case .sending:
            state(String(localized: "share.sending", defaultValue: "NectarLink is sending it."), .send)
        case .sent:
            state(String(localized: "share.sent", defaultValue: "Sent"), .check)
        case .waiting(let pc):
            state(String(localized: "share.waiting", defaultValue: "\(pc) isn't there now. It's sent when it's back and NectarLink is open."), .waiting)
        case .tapNotification:
            state(String(localized: "share.tap_notification", defaultValue: "Ready. Tap the notification to send."), .waiting)
        case .openApp:
            state(String(localized: "share.open_app", defaultValue: "Ready. Open NectarLink to send."), .waiting)
        case .failed(let why):
            NLNotice(why, kind: .error)
        }
        if model.skipped > 0, model.phase != .choosing {
            NLNotice(
                String(localized: "send.skipped", defaultValue: "\(model.skipped) files couldn't be opened and stay here.", comment: "1 or more"),
                kind: .warning
            )
        }
    }

    @ViewBuilder private var actions: some View {
        switch model.phase {
        case .choosing where !model.pcs.isEmpty:
            NLButton(String(localized: "send.send", defaultValue: "Send"), icon: .send, fills: true) { model.send() }
                .disabled(model.pc == nil)
                .accessibilityIdentifier("share.send")
        case .copying, .sendingHere:
            NLButton(String(localized: "send.cancel", defaultValue: "Cancel"), kind: .secondary, fills: true) { model.finish() }
        default:
            NLButton(String(localized: "send.done", defaultValue: "Done"), fills: true) { model.finish() }
        }
    }

    /// What became of it, in the middle of the page: there's nothing else on it.
    private func state(_ text: String, _ icon: NLIcon) -> some View {
        NLEmpty(text, icon: icon)
            .containerRelativeFrame(.vertical, alignment: .center) { height, _ in height * 0.6 }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("share.state")
    }
}

private extension NLAppearance {
    /// The look chosen in the app, which keeps it where its extensions can read it.
    static var shared: NLAppearance {
        UserDefaults(suiteName: AppGroup.identifier)?.data(forKey: "appearance")
            .flatMap { try? JSONDecoder().decode(NLAppearance.self, from: $0) } ?? NLAppearance()
    }
}
