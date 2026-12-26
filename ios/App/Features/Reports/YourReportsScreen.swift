// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// The reports this iPhone sent, what was answered, and a field to reply, without an account.
struct YourReportsScreen: View {
    @Environment(\.reportService) private var service
    @Environment(\.nlTheme) private var theme
    @State private var reports: [ReportConversation]?
    /// By report; nil inside when they couldn't be loaded.
    @State private var answers: [String: [ReportAnswer]?] = [:]
    @State private var isLoading = false

    var body: some View {
        NLScreen(String(localized: "reports.title", defaultValue: "Your reports")) {
            if let reports {
                if reports.isEmpty {
                    NLEmpty(String(localized: "reports.empty", defaultValue: "Reports you send show here."), icon: .report)
                        .accessibilityIdentifier("reports.empty")
                } else {
                    NLText(String(localized: "reports.intro", defaultValue: "They stay here for 30 days, with the answers to them. You can reply without an account. Replies are public, like the report."), .callout)
                        .foregroundStyle(theme.colors.textSecondary)
                    ForEach(reports, id: \.rid) { report in
                        ReportThread(report: report, answers: answers[report.rid]) { await load() }
                    }
                }
            } else {
                NLSpinner().frame(maxWidth: .infinity).padding(.top, NLSpace.xl)
            }
        }
        .refreshable { await load() }
        .task { await load() }
    }

    private func load() async {
        guard !isLoading else { return }
        isLoading = true
        defer { isLoading = false }
        let found = await service.conversations()
        reports = found
        for report in found {
            let said = await service.answers(report)
            if Task.isCancelled { return }
            answers[report.rid] = .some(said)
        }
    }
}

private struct ReportThread: View {
    let report: ReportConversation
    /// Outer nil: not asked yet. Inner nil: couldn't be loaded.
    let answers: [ReportAnswer]??
    let reload: () async -> Void

    @Environment(\.reportService) private var service
    @Environment(\.nlTheme) private var theme
    @State private var reply = ""
    @State private var isSending = false
    @State private var outcome: ReportReplyOutcome?

    private static let longest = 2_000

    var body: some View {
        let ink = theme.ink(.card)
        NLCard {
            VStack(alignment: .leading, spacing: 2) {
                NLText(title, .headline)
                NLText(String(localized: "reports.sent_on", defaultValue: "Sent \(day)", comment: "Sent, and the day"), .footnote)
                    .foregroundStyle(ink.secondary)
            }
            .accessibilityElement(children: .combine)
            if report.issue != nil {
                switch answers {
                case nil: NLSpinner().foregroundStyle(ink.secondary)
                case .some(nil):
                    NLText(String(localized: "reports.load_failed", defaultValue: "The answers couldn't be loaded. Check the connection and pull to try again."), .callout).foregroundStyle(ink.secondary)
                case let .some(.some(list)) where list.isEmpty:
                    NLText(String(localized: "reports.no_answers", defaultValue: "No answers yet."), .callout).foregroundStyle(ink.secondary)
                case let .some(.some(list)):
                    ForEach(Array(list.enumerated()), id: \.offset) { _, answer in bubble(answer) }
                }
            }
            if report.canReply { composer }
        }
    }

    private var day: String {
        Date(timeIntervalSince1970: TimeInterval(report.at)).formatted(date: .abbreviated, time: .omitted)
    }

    private var title: String {
        guard let issue = report.issue.map({ String($0) }) else {
            return String(localized: "reports.waiting", defaultValue: "Waiting to be filed")
        }
        return report.closed
            ? String(localized: "reports.closed", defaultValue: "Report #\(issue), closed")
            : String(localized: "reports.number", defaultValue: "Report #\(issue)")
    }

    private func bubble(_ answer: ReportAnswer) -> some View {
        let isMine = answer.who == "you"
        let who = switch answer.who {
        case "you": String(localized: "reports.you", defaultValue: "You")
        case "team": "NectarLink"
        default: answer.login
        }
        let time = (try? Date(answer.at, strategy: .iso8601))?.formatted(date: .abbreviated, time: .shortened)
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        return VStack(alignment: .leading, spacing: NLSpace.xxs) {
            NLText([who, time].compactMap(\.self).joined(separator: " · "), .label, isName: true).opacity(0.8)
            Text(verbatim: answer.text).font(.callout).textSelection(.enabled)
        }
        .foregroundStyle(isMine ? theme.colors.onTile : theme.colors.text)
        .padding(NLSpace.sm)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background { if isMine { shape.fill(theme.colors.tile) } else { shape.strokeBorder(theme.colors.line, lineWidth: 1) } }
    }

    private var composer: some View {
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            NLField(
                String(localized: "reports.reply", defaultValue: "Your reply"),
                text: Binding(get: { reply }, set: { reply = String($0.prefix(Self.longest)) }), lines: 2...8, error: problem
            )
            HStack {
                if outcome == .sent {
                    NLText(String(localized: "reports.reply_sent", defaultValue: "Sent. It's on the report now."), .footnote)
                }
                Spacer()
                NLButton(String(localized: "report.send", defaultValue: "Send"), size: .compact, isLoading: isSending) { send() }
                    .disabled(reply.allSatisfy(\.isWhitespace))
            }
        }
    }

    private var problem: String? {
        switch outcome {
        case .limited: String(localized: "reports.reply_limited", defaultValue: "That's the most replies for today. Try again tomorrow.")
        case .later: String(localized: "reports.reply_later", defaultValue: "It couldn't be sent. Check the connection and try again.")
        case .refused: String(localized: "reports.reply_refused", defaultValue: "This report can't take replies any more.")
        case .sent, nil: nil
        }
    }

    private func send() {
        isSending = true
        outcome = nil
        let text = reply
        Task {
            let result = await service.reply(report.rid, text)
            isSending = false
            outcome = result
            if result == .sent {
                reply = ""
                await reload()
            }
        }
    }
}
