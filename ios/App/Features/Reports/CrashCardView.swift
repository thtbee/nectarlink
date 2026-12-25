// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import Observation
import SwiftUI

/// A crash to offer a report about, once. Nothing goes by itself.
@MainActor
@Observable
final class CrashOffer {
    private(set) var card: CrashCard?
    /// The version that fixes it, when there's a newer one.
    private(set) var fixedIn: String?
    private(set) var isSending = false
    @ObservationIgnored private var hasLooked = false

    func look(_ service: any ReportService) async {
        guard !hasLooked else { return }
        hasLooked = true
        guard let found = await service.crash() else { return }
        card = found
        fixedIn = await service.crashFix()
    }

    func put(away forever: Bool, _ service: any ReportService) {
        card = nil
        Task { await service.crashAnswered(neverAgain: forever) }
    }

    /// Sends it; false when it couldn't go.
    func send(_ service: any ReportService, _ model: AppModel) async -> Bool {
        guard let card, !isSending else { return false }
        isSending = true
        defer { isSending = false }
        let facts = await ReportFacts.read(model)
        guard await service.sendCrash(card, facts: facts) else { return false }
        put(away: false, service)
        return true
    }
}

/// After a crash, on Home.
struct CrashCardView: View {
    let crash: CrashOffer
    let say: (NLMessage) -> Void

    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.reportService) private var service
    @Environment(\.openURL) private var openURL

    var body: some View {
        NLCard {
            NLText(String(localized: "crash.title", defaultValue: "NectarLink closed unexpectedly"), .headline)
            if let fixedIn = crash.fixedIn {
                NLText(String(localized: "crash.fixed", defaultValue: "This is fixed in version \(fixedIn)."), .callout)
                NLWrap {
                    NLButton(String(localized: "crash.update", defaultValue: "Update"), size: .compact) {
                        crash.put(away: false, service)
                        if let store = URL(string: "itms-apps://apps.apple.com/search?term=NectarLink") { openURL(store) }
                    }
                    notNow
                }
            } else {
                NLText(String(localized: "crash.why", defaultValue: "A report helps us fix it. It says where in NectarLink it happened, with versions and models, and becomes public. It has nothing you wrote or sent."), .callout)
                NLWrap { choices }
                NLWrap {
                    notNow
                    NLButton(String(localized: "crash.never", defaultValue: "Don't ask about crashes"), kind: .plain, size: .compact) {
                        crash.put(away: true, service)
                    }
                }
                // Their words start where the text above does.
                .padding(.leading, -NLSpace.sm)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("home.crash")
    }

    @ViewBuilder private var choices: some View {
        NLButton(String(localized: "crash.send", defaultValue: "Send report"), icon: .send, size: .compact, isLoading: crash.isSending) { send() }
            .accessibilityIdentifier("home.crash.send")
        NLButton(String(localized: "crash.look", defaultValue: "Look first"), kind: .secondary, size: .compact) {
            crash.put(away: false, service)
            router.open(.report)
        }
    }

    private var notNow: some View {
        NLButton(String(localized: "crash.not_now", defaultValue: "Not now"), kind: .plain, size: .compact) { crash.put(away: false, service) }
    }

    private func send() {
        Task {
            if await crash.send(service, model) {
                say(NLMessage(String(localized: "crash.sent", defaultValue: "Thanks, the report is sent.")))
            } else {
                say(NLMessage(String(localized: "report.failed", defaultValue: "The report couldn't be sent. Try again in a while."), isError: true))
            }
        }
    }
}
