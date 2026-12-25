// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A report on its way from the first word to being sent.
@MainActor
@Observable
final class ReportModel {
    enum Sending: Equatable {
        case no
        case going
        case done(ReportOutcome)

        /// Whether Send is there: not again once it went.
        var canSend: Bool {
            switch self {
            case .no, .done(.limited), .done(.failed): true
            case .going, .done: false
            }
        }
    }

    var draft = ReportDraft()
    private(set) var isReading = false
    private(set) var text = ""
    private(set) var isMaking = false
    private(set) var couldNotMake = false
    private(set) var sending = Sending.no
    /// What became of asking each PC for its part, by its ID.
    private(set) var peers: [String: ReportPeer] = [:]

    @ObservationIgnored private let service: any ReportService
    @ObservationIgnored private let model: AppModel
    @ObservationIgnored private var making: Task<Void, Never>?
    @ObservationIgnored private var asking: Task<Void, Never>?

    init(service: any ReportService, model: AppModel) {
        self.service = service
        self.model = model
    }

    func start() async {
        guard draft.area == nil, let guess = await service.guessArea(), draft.area == nil else { return }
        // Areas an iPhone has no part in aren't in the list.
        draft.area = ReportDraft.Area(rawValue: guess)
    }

    /// On to the report itself. The PCs that are there are asked for their part of it.
    func next() {
        isReading = true
        sending = .no
        askPCs()
        make()
    }

    func back() {
        isReading = false
        making?.cancel()
    }

    func toggle(_ part: ReportDraft.Parts) {
        if draft.parts.contains(part) { draft.parts.remove(part) } else { draft.parts.insert(part) }
        sending = .no
        make()
    }

    /// A PC's log came, or its user said no: the report is made again with what there is.
    func logArrived(from pc: String) {
        peers[pc] = nil
        if isReading, sending.canSend { make() }
    }

    private func askPCs() {
        asking?.cancel()
        let (pcs, log, justNow) = (model.pcs, draft.parts.contains(.log), draft.justNow)
        asking = Task {
            await Task.detached { reportStart() }.value
            var said: [String: ReportPeer] = [:]
            for pc in pcs {
                let id = pc.id
                said[id] = pc.isConnected
                    ? (try? await model.attempt { await $0.reportAsk(id: id, log: log, justNow: justNow) }) ?? .offline
                    : .offline
            }
            if !Task.isCancelled { peers = said }
        }
    }

    private func make() {
        making?.cancel()
        isMaking = true
        couldNotMake = false
        let asked = asking
        making = Task {
            await asked?.value
            let facts = await ReportFacts.read(model)
            guard !Task.isCancelled else { return }
            let made = await service.prepare(draft, facts: facts)
            guard !Task.isCancelled else { return }
            text = made
            couldNotMake = made.isEmpty
            isMaking = false
        }
    }

    func send() {
        guard sending.canSend, !text.isEmpty, !isMaking else { return }
        sending = .going
        Task { sending = .done(await service.send()) }
    }
}

struct ReportScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.reportService) private var service
    @State private var report: ReportModel?

    var body: some View {
        Group {
            if let report {
                if report.isReading { ReportReading(report: report) } else { ReportWriting(report: report) }
            } else {
                Color.clear.nlPage()
            }
        }
        .task {
            if report == nil { report = ReportModel(service: service, model: model) }
            await report?.start()
        }
        .task {
            for await event in model.bridge.events() {
                if case let .reportLogArrived(id, _) = event { report?.logArrived(from: id) }
            }
        }
    }
}

private struct ReportWriting: View {
    @Bindable var report: ReportModel
    @Environment(Router.self) private var router
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        NLScreen(String(localized: "report.title", defaultValue: "Report a problem")) {
            NLSection(String(localized: "report.about", defaultValue: "What is it about?")) {
                ForEach(ReportDraft.Area.allCases) { area in
                    NLRow(area.title, accessory: .selected(report.draft.area == area)) { report.draft.area = area }
                        .accessibilityIdentifier("report.area.\(area.rawValue)")
                }
            }
            if report.draft.area == .other {
                NLField(String(localized: "report.other", defaultValue: "What part of NectarLink?"), text: limited($report.draft.otherArea, ReportDraft.longestArea))
            }
            NLField(
                String(localized: "report.what", defaultValue: "What happened?"), text: limited($report.draft.text, ReportDraft.longest),
                prompt: String(localized: "report.what_hint", defaultValue: "What you did, what you expected, and what happened instead."), lines: 5...14
            )
            .accessibilityIdentifier("report.text")
            NLSection {
                NLToggleRow(String(localized: "report.just_now", defaultValue: "It happened just now"), isOn: $report.draft.justNow)
            }
            NLText(String(localized: "report.nothing_yet", defaultValue: "Next you see the whole report. Nothing is sent before you tap Send."), .footnote)
                .foregroundStyle(theme.colors.textSecondary)
            NLButton(String(localized: "report.next", defaultValue: "Next"), fills: true) { report.next() }
                .disabled(!report.draft.canGoOn)
                .accessibilityIdentifier("report.next")
        }
        .scrollDismissesKeyboard(.interactively)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                // The largest text leaves no room for the words beside the page's own title.
                if typeSize.isAccessibilitySize {
                    Button(String(localized: "reports.title", defaultValue: "Your reports"), systemImage: NLIcon.timeline.systemName) { router.open(.yourReports) }
                } else {
                    Button(String(localized: "reports.title", defaultValue: "Your reports")) { router.open(.yourReports) }
                }
            }
        }
    }

    private func limited(_ text: Binding<String>, _ longest: Int) -> Binding<String> {
        Binding(get: { text.wrappedValue }, set: { text.wrappedValue = String($0.prefix(longest)) })
    }
}

private struct ReportReading: View {
    let report: ReportModel
    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme
    @State private var message: NLMessage?

    private static let parts: [ReportDraft.Parts] = [.devices, .checks, .health, .crashes, .log]

    var body: some View {
        NLScreen(String(localized: "report.yours", defaultValue: "Your report")) {
            if isSent {
                outcome
                NLButton(String(localized: "history.copy", defaultValue: "Copy"), icon: .copy, kind: .secondary, fills: true) { copy() }
            } else {
                reading
            }
        }
        .navigationBarBackButtonHidden()
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button(String(localized: "report.back", defaultValue: "Back"), systemImage: "chevron.backward") { report.back() }
                    // Like iOS's own, which goes back a page instead of to the writing.
                    .tint(theme.colors.text)
                    .accessibilityIdentifier("report.back")
            }
        }
        .nlToast($message)
    }

    /// It's on its way: nothing on this page can change it any more.
    private var isSent: Bool {
        if case .done = report.sending { !report.sending.canSend } else { false }
    }

    @ViewBuilder private var reading: some View {
        NLText(String(localized: "report.public", defaultValue: "This is everything in the report. It will be public. It has no names, messages, files, numbers or addresses from NectarLink, only what you wrote yourself."), .callout)
        if reportLooksLikeContact(text: report.draft.text) || reportLooksLikeContact(text: report.draft.otherArea) {
            NLNotice(String(localized: "report.contact", defaultValue: "What you wrote looks like it has an email address or phone number in it. Reports are public, so go back and take it out unless you mean to share it."), kind: .warning)
                .accessibilityIdentifier("report.contact")
        }
        NLSection(String(localized: "report.parts", defaultValue: "What's in it")) {
            ForEach(Self.parts, id: \.self) { part in
                NLToggleRow(name(part), isOn: Binding(get: { report.draft.parts.contains(part) }, set: { _ in report.toggle(part) }))
            }
        }
        .disabled(report.sending == .going)
        ForEach(peerNotes, id: \.self) { note in
            NLText(note, .footnote).foregroundStyle(theme.colors.textSecondary)
        }
        if report.couldNotMake {
            NLErrorLine(String(localized: "report.not_made", defaultValue: "The report couldn't be made. Go back and try again."))
        } else {
            NLCard {
                if report.isMaking {
                    NLSpinner().frame(maxWidth: .infinity)
                }
                Text(verbatim: report.text)
                    .font(.caption2.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .environment(\.layoutDirection, .leftToRight)
                    .accessibilityIdentifier("report.preview")
            }
        }
        outcome
        VStack(spacing: NLSpace.xs) {
            NLButton(String(localized: "report.send", defaultValue: "Send"), icon: .send, isLoading: report.sending == .going, fills: true) { report.send() }
                .disabled(!isReady || !(report.sending.canSend || report.sending == .going))
                .accessibilityIdentifier("report.send")
            NLButton(String(localized: "history.copy", defaultValue: "Copy"), icon: .copy, kind: .secondary, fills: true) { copy() }
                .disabled(!isReady)
        }
    }

    private var isReady: Bool { !report.isMaking && !report.text.isEmpty }

    private func name(_ part: ReportDraft.Parts) -> String {
        switch part {
        case .devices: String(localized: "report.part_devices", defaultValue: "About the devices")
        case .checks: String(localized: "report.part_checks", defaultValue: "Checks")
        case .health: String(localized: "report.part_health", defaultValue: "How features have been doing")
        case .crashes: String(localized: "report.part_crashes", defaultValue: "Crashes")
        default: String(localized: "report.part_log", defaultValue: "Activity log")
        }
    }

    private var peerNotes: [String] {
        report.peers.sorted { $0.key < $1.key }.compactMap { id, peer -> String? in
            let pc = model.pc(id)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
            return switch peer {
            case .asking: String(localized: "report.peer_asking", defaultValue: "\(pc) is asking for its log: tap Share on it to add it.")
            case .busy: String(localized: "report.peer_busy", defaultValue: "\(pc) was asked for its log a moment ago. Try again in a minute.")
            case .offline: String(localized: "report.peer_offline", defaultValue: "\(pc) isn't connected, so only what it shared when you paired is included.")
            case .unsupported: String(localized: "report.peer_old", defaultValue: "\(pc) needs an update to add its details.")
            case .included: nil
            }
        }
    }

    @ViewBuilder private var outcome: some View {
        if case let .done(outcome) = report.sending {
            switch outcome {
            case let .filed(issue): done(String(localized: "report.filed", defaultValue: "Sent. This is report #\(String(issue))."))
            case .queued: done(String(localized: "report.queued", defaultValue: "Sent. It will be filed shortly."))
            case .later: done(String(localized: "report.later", defaultValue: "The report service couldn't be reached. NectarLink sends it later by itself."))
            case .limited: NLNotice(String(localized: "report.limited", defaultValue: "Too many reports came from this network today. Send it tomorrow."), kind: .error)
            case .failed: NLNotice(String(localized: "report.failed", defaultValue: "The report couldn't be sent. Try again in a while."), kind: .error)
            }
        }
    }

    private func done(_ text: String) -> some View {
        NLNotice(text, kind: .done).accessibilityIdentifier("report.done")
    }

    private func copy() {
        // Only on this iPhone, and gone after ten minutes.
        UIPasteboard.general.setItems(
            [[UTType.utf8PlainText.identifier: report.text]],
            options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(600)]
        )
        message = NLMessage(HistoryActions.copied)
    }
}
