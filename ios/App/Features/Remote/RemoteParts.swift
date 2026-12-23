// SPDX-License-Identifier: GPL-3.0-or-later

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// What a screen about a PC shows while none is paired.
struct NoPCYet: View {
    let title: String
    let icon: NLIcon
    @Environment(Router.self) private var router

    init(_ title: String, icon: NLIcon) {
        self.title = title
        self.icon = icon
    }

    var body: some View {
        NLEmpty(title, icon: icon) {
            NLButton(String(localized: "pc.pair", defaultValue: "Pair a PC"), icon: .pair) { router.sheet = .pair }
                .accessibilityIdentifier("pair")
        }
    }
}

/// "Studio PC is offline." with what helps: connecting again, or waking it.
struct PCOfflineNotice: View {
    let pc: PC
    /// Said after the first sentence, where a screen has more to say.
    var more: String?

    @Environment(AppModel.self) private var model
    @State private var isTrying = false

    var body: some View {
        let isConnecting = pc.connection == .connecting
        VStack(alignment: .leading, spacing: NLSpace.sm) {
            NLStateLine(isConnecting ? .connecting : .offline)
            NLText(isConnecting ? String(localized: "pc.connecting", defaultValue: "Connecting to \(pc.name).") : offline, .callout)
            HStack(spacing: NLSpace.xs) {
                if !isConnecting {
                    NLButton(String(localized: "pc.reconnect", defaultValue: "Reconnect"), kind: .secondary, size: .compact, isLoading: isTrying) {
                        run { await model.reconnect(pc) }
                    }
                    .accessibilityIdentifier("reconnect")
                }
                if pc.canWake {
                    NLButton(String(localized: "pc.wake", defaultValue: "Wake"), icon: .wake, kind: .outline, size: .compact) {
                        run { await model.wake(pc.id) }
                    }
                    .accessibilityIdentifier("wake")
                }
            }
        }
        .padding(NLSpace.md)
        .frame(maxWidth: .infinity, alignment: .leading)
        .nlCardBackground()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("pc.offline")
    }

    private var offline: String {
        let text = String(localized: "pc.offline", defaultValue: "\(pc.name) is offline.")
        return more.map { "\(text) \($0)" } ?? text
    }

    private func run(_ work: @escaping @MainActor () async -> Void) {
        isTrying = true
        Task {
            await work()
            isTrying = false
        }
    }
}

extension AppModel {
    /// Dials a PC now. One whose reconnecting was turned off gets it back.
    func reconnect(_ pc: PC) async {
        let id = pc.id
        let isOff = !pc.reconnect
        await perform(pc: id) { node in
            if isOff { try node.setReconnect(id: id, on: true) }
            await node.refresh()
        }
    }
}

/// The PC in use, in the bar, when there are several to pick from.
struct PCSwitchItem: ToolbarContent {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router

    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            if model.pcs.count > 1, let pc = model.pc {
                Button { router.sheet = .pcPicker } label: {
                    Label { Text(verbatim: pc.name) } icon: { (pc.kind == .laptop ? NLIcon.laptop : .pc).image }
                }
                .accessibilityLabel(String(localized: "pc.switch", defaultValue: "\(pc.name), choose another PC"))
                .accessibilityIdentifier("pc.switch")
            }
        }
    }
}

extension View {
    /// Keeps the screen on while `isOn` and this view shows.
    func keepsScreenOn(_ isOn: Bool) -> some View { modifier(KeepsScreenOn(isOn: isOn)) }
}

private struct KeepsScreenOn: ViewModifier {
    let isOn: Bool
    @State private var isCounted = false
    /// How many views want it now: one that goes must not end it for the next.
    @MainActor private static var wanted = 0

    func body(content: Content) -> some View {
        content
            .onAppear { count(isOn) }
            .onDisappear { count(false) }
            .onChange(of: isOn) { _, isOn in count(isOn) }
    }

    private func count(_ wants: Bool) {
        guard wants != isCounted else { return }
        isCounted = wants
        Self.wanted += wants ? 1 : -1
        UIApplication.shared.isIdleTimerDisabled = Self.wanted > 0
    }
}
