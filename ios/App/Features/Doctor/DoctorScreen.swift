// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// Goes through what a connection needs, one after the other, with one fix for what's wrong.
struct DoctorScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.scenePhase) private var phase
    @State private var isWaiting = true
    @State private var refreshes = true
    /// Goes up to look again.
    @State private var round = 0

    /// How long a PC on the network gets to answer before it counts as silent.
    private static let patience: Duration = .seconds(8)

    var body: some View {
        let results = DoctorCheck.results(facts)
        NLScreen(String(localized: "doctor.title", defaultValue: "Connection Doctor")) {
            if DoctorCheck.isAllFine(results) {
                NLNotice(String(localized: "doctor.all_fine", defaultValue: "Everything works."), kind: .done)
                    .accessibilityIdentifier("doctor.all_fine")
            }
            NLSection(model.pc?.name) {
                ForEach(DoctorCheck.allCases) { check in
                    CheckRow(title: title(check), result: results[check] ?? .unknown) { fix($0) }
                        .accessibilityIdentifier("doctor.\(check.rawValue)")
                }
            }
            NLButton(String(localized: "doctor.again", defaultValue: "Check again"), icon: .retry, kind: .secondary, isLoading: isWaiting, fills: true) { round += 1 }
                .accessibilityIdentifier("doctor.again")
            NLSection {
                NLRow(String(localized: "report.title", defaultValue: "Report a problem"), subtitle: String(localized: "doctor.report_why", defaultValue: "If none of this helps"), icon: .report, accessory: .forward) { router.open(.report) }
            }
        }
        .nlAnimation(.fade, value: results)
        .task(id: round) { await look() }
        .onChange(of: phase) { _, phase in
            // Back from Settings, perhaps with something changed there.
            if phase == .active { round += 1 }
        }
        .onChange(of: model.pc?.isConnected) { _, isConnected in if isConnected == true { isWaiting = false } }
    }

    private var facts: DoctorFacts {
        let network: DoctorFacts.Network = switch model.localNetwork {
        case .ok: .ok
        case .noWifi: .noWifi
        case .refused: .refused
        }
        return DoctorFacts(
            network: network,
            pc: model.pc.map { pc in
                DoctorFacts.PC(
                    name: pc.name, isConnected: pc.isConnected, isNearby: model.isNearby(pc.id), needsUpdate: pc.needsUpdate,
                    wasRemoved: pc.removedByPeer, canWake: pc.canWake, reconnects: pc.reconnect, isRelayed: pc.route?.relayed ?? false
                )
            },
            usesMobileData: model.usesMobileData,
            refreshesInBackground: refreshes,
            isWaiting: isWaiting
        )
    }

    private func look() async {
        refreshes = UIApplication.shared.backgroundRefreshStatus == .available
        guard model.pc?.isConnected == false else {
            isWaiting = false
            return
        }
        isWaiting = true
        _ = try? await model.attempt { await $0.refresh() }
        try? await Task.sleep(for: Self.patience)
        if !Task.isCancelled { isWaiting = false }
    }

    private func title(_ check: DoctorCheck) -> String {
        switch check {
        case .wifi: String(localized: "word.wifi", defaultValue: "Wi-Fi")
        case .permission: String(localized: "doctor.network", defaultValue: "Local network")
        case .found: String(localized: "problem.your_pc", defaultValue: "Your PC")
        case .answers: String(localized: "doctor.answer", defaultValue: "Answer")
        case .version: String(localized: "doctor.versions", defaultValue: "Versions")
        case .refresh: String(localized: "doctor.refresh", defaultValue: "Background refresh")
        }
    }

    private func fix(_ fix: DoctorFix) {
        switch fix {
        case .openSettings: PhoneSettings.open()
        case .pair, .pairAgain: router.sheet = .pair
        case .wake:
            guard let pc = model.pc else { return }
            Task {
                await model.wake(pc.id)
                round += 1
            }
        case .tryAgain:
            guard let pc = model.pc else { return }
            Task {
                await model.reconnect(pc)
                round += 1
            }
        }
    }
}

private struct CheckRow: View {
    let title: String
    let result: DoctorResult
    let fix: (DoctorFix) -> Void
    @Environment(\.nlTheme) private var theme
    @ScaledMetric(relativeTo: .body) private var iconWidth: CGFloat = 26

    var body: some View {
        let ink = theme.ink(.card)
        let size: NLIconView.Size = iconWidth > 48 ? .large : .medium
        HStack(alignment: .firstTextBaseline, spacing: NLSpace.sm) {
            Group {
                switch result {
                case .checking: NLSpinner().foregroundStyle(ink.secondary)
                case .fine: NLIconView(.check, size).foregroundStyle(ink.accent)
                case .hint: NLIconView(.about, size).foregroundStyle(ink.secondary)
                case .problem: NLIconView(.warning, size).foregroundStyle(ink.danger)
                case .unknown: NLIconView(.more, size).foregroundStyle(ink.secondary)
                }
            }
            .frame(width: min(iconWidth, 60))
            // Its middle at the middle of the first line's letters, at every size of text.
            .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + iconWidth * 0.23 }
            VStack(alignment: .leading, spacing: NLSpace.xs) {
                VStack(alignment: .leading, spacing: 2) {
                    NLText(title, .body).foregroundStyle(result == .unknown ? ink.secondary : ink.text)
                    if let text { NLText(text, .callout).foregroundStyle(ink.secondary) }
                }
                .accessibilityElement(children: .combine)
                .accessibilityValue(spoken)
                if let button {
                    NLButton(name(button), kind: .secondary, size: .compact) { fix(button) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, NLSpace.md)
        .padding(.vertical, NLSpace.sm)
        .frame(minHeight: 52)
    }

    private var text: String? {
        switch result {
        case let .hint(text, _), let .problem(text, _): text
        case .checking, .fine, .unknown: nil
        }
    }

    private var button: DoctorFix? {
        switch result {
        case let .hint(_, fix), let .problem(_, fix): fix
        case .checking, .fine, .unknown: nil
        }
    }

    private var spoken: String {
        switch result {
        case .checking: String(localized: "doctor.checking", defaultValue: "Checking")
        case .fine: String(localized: "doctor.fine", defaultValue: "Works")
        case .hint, .problem: ""
        case .unknown: String(localized: "doctor.unknown", defaultValue: "Can't tell yet")
        }
    }

    private func name(_ fix: DoctorFix) -> String {
        switch fix {
        case .openSettings: String(localized: "settings.open_ios", defaultValue: "Open Settings")
        case .wake: String(localized: "pc.wake", defaultValue: "Wake")
        case .tryAgain: String(localized: "pc.try_again", defaultValue: "Try again")
        case .pairAgain: String(localized: "home.pair_it_again", defaultValue: "Pair again")
        case .pair: String(localized: "pc.pair", defaultValue: "Pair a PC")
        }
    }
}
