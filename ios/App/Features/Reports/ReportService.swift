// SPDX-License-Identifier: GPL-3.0-or-later

import Foundation
import NectarlinkCore
import os
import StoreKit
import SwiftUI
import UIKit
import UserNotifications

/// Making and sending problem reports. The report itself is made in the core; it goes to our own
/// address, and its answers come from the public issue it becomes.
protocol ReportService: Sendable {
    /// What a crash or failure on this iPhone points to, as the core names it; nil for no idea.
    func guessArea() async -> String?
    /// The report's exact text; empty when it couldn't be made.
    func prepare(_ draft: ReportDraft, facts: ReportFacts) async -> String
    /// Sends the report made last.
    func send() async -> ReportOutcome
    func conversations() async -> [ReportConversation]
    /// The answers on one; nil when they couldn't be loaded.
    func answers(_ conversation: ReportConversation) async -> [ReportAnswer]?
    func reply(_ rid: String, _ text: String) async -> ReportReplyOutcome
    /// The crash to offer a report about, once for each crash and version.
    func crash() async -> CrashCard?
    /// The version that fixes that crash, when there's a newer one.
    func crashFix() async -> String?
    func sendCrash(_ card: CrashCard, facts: ReportFacts) async -> Bool
    func crashAnswered(neverAgain: Bool) async
}

/// What the person says, and what they let the report have.
struct ReportDraft: Equatable, Sendable {
    enum Area: String, CaseIterable, Identifiable, Sendable {
        case connection, clipboard, files, audio, other

        var id: Self { self }
        /// The core's name for it.
        var name: String { rawValue }

        var title: String {
            switch self {
            case .connection: String(localized: "report.area_connection", defaultValue: "Connection")
            case .clipboard: String(localized: "report.area_clipboard", defaultValue: "Clipboard")
            case .files: String(localized: "report.area_files", defaultValue: "Files and photos")
            case .audio: String(localized: "report.area_audio", defaultValue: "Sound and music")
            case .other: String(localized: "report.area_other", defaultValue: "Something else")
            }
        }
    }

    /// The parts a report can leave out, by their bit in `report_prepare`.
    struct Parts: OptionSet, Hashable, Sendable {
        let rawValue: Int32
        static let devices = Parts(rawValue: 1)
        static let checks = Parts(rawValue: 2)
        static let health = Parts(rawValue: 4)
        static let crashes = Parts(rawValue: 8)
        static let log = Parts(rawValue: 16)
        static let all: Parts = [.devices, .checks, .health, .crashes, .log]
    }

    /// The longest description the core keeps.
    static let longest = 4_000
    static let longestArea = 60

    var area: Area?
    var otherArea = ""
    var text = ""
    var justNow = true
    var parts = Parts.all

    var canGoOn: Bool {
        !text.allSatisfy(\.isWhitespace) || (area != nil && area != .other)
    }
}

/// What a report says about the iPhone and its PCs: versions and models, never names.
struct ReportFacts: Sendable {
    var phone: ReportDevice
    var others: [ReportDevice]

    /// Reads them. `install` is where the app came from.
    @MainActor
    static func read(_ model: AppModel) async -> ReportFacts {
        let notifications = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
        let device = UIDevice.current
        let network = switch model.localNetwork {
        case .ok: "granted"
        case .refused: "denied"
        case .noWifi: "no_wifi"
        }
        let phone = ReportDevice(
            role: "Phone", appVersion: AppVersion.number, channel: "stable", install: await install(),
            os: "iOS \(device.systemVersion)", arch: "arm64", hardware: [machine()],
            extra: [
                pair("low power mode", ProcessInfo.processInfo.isLowPowerModeEnabled ? "on" : "off"),
                pair("build", AppVersion.build),
            ],
            checks: [
                pair("local_network", network),
                pair("post_notifications", notifications == .authorized ? "granted" : notifications == .notDetermined ? "not_asked" : "denied"),
                pair("background_refresh", UIApplication.shared.backgroundRefreshStatus == .available ? "on" : "off"),
                pair("mobile_data", model.usesMobileData ? "on" : "off"),
            ]
        )
        let others = model.pcs.map { pc in
            ReportDevice(
                id: pc.id, role: "PC", appVersion: "", channel: "", install: "", os: pc.systemName, arch: "",
                hardware: pc.model.map { [$0] } ?? [],
                extra: [pair("link", pc.isConnected ? "online" : pc.connection == .connecting ? "connecting" : "offline")], checks: []
            )
        }
        return ReportFacts(phone: phone, others: others)
    }

    private static func pair(_ name: String, _ value: String) -> ReportPair { ReportPair(name: name, value: value) }

    private static func install() async -> String {
        #if DEBUG
        return "debug"
        #else
        guard case let .verified(app)? = try? await AppTransaction.shared else { return "appstore" }
        return app.environment == .sandbox ? "testflight" : "appstore"
        #endif
    }

    /// "iPhone17,1".
    private static func machine() -> String {
        var info = utsname()
        uname(&info)
        return withUnsafeBytes(of: &info.machine) { bytes in
            String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
        }
    }
}

/// The real one: the core's functions, and requests to the report service.
struct CoreReportService: ReportService {
    private static let http = ReportHTTP()

    func guessArea() async -> String? {
        let area = await Self.off { reportGuessArea() }
        return area == "other" ? nil : area
    }

    func prepare(_ draft: ReportDraft, facts: ReportFacts) async -> String {
        await Self.off {
            reportPrepare(
                area: (draft.area ?? .other).name, other: draft.otherArea, text: draft.text, justNow: draft.justNow,
                parts: draft.parts.rawValue, phone: facts.phone, others: facts.others
            )
        }
    }

    func send() async -> ReportOutcome {
        // Proving it isn't spam takes about a second.
        guard let outgoing = await Self.off({ reportOutgoing(crashSig: nil) }) else { return .failed }
        return await deliver(outgoing)
    }

    private func deliver(_ outgoing: OutgoingReport) async -> ReportOutcome {
        let answer = await Self.http.service("/v1/report", body: outgoing.body, proof: outgoing.proof)
        return await Self.off { reportAnswer(outgoing: outgoing, status: answer.status, body: answer.body, follow: true) }
    }

    func conversations() async -> [ReportConversation] {
        await catchUp()
        return await Self.off { reportConversations() }
    }

    /// Sends the report that couldn't go before, and asks what became of the waiting ones.
    private func catchUp() async {
        if let waiting = await Self.off({ reportPending() }) { _ = await deliver(waiting) }
        for rid in await Self.off({ reportQueued() }) {
            let answer = await Self.http.service("/v1/report/\(rid)")
            guard answer.status != 0 else { return }
            await Self.off { reportQueuedAnswer(rid: rid, status: answer.status, body: answer.body) }
        }
        for followed in await Self.off({ reportFollowed() }) {
            let answer = await Self.http.get(followed.url)
            _ = await Self.off { reportIssueAnswer(rid: followed.rid, status: answer.status, body: answer.body) }
        }
    }

    func answers(_ conversation: ReportConversation) async -> [ReportAnswer]? {
        guard let url = conversation.commentsUrl else { return nil }
        let answer = await Self.http.get(url, limit: 1024 * 1024)
        guard answer.status != 0 else { return nil }
        let rid = conversation.rid
        return await Self.off { reportThread(rid: rid, status: answer.status, body: answer.body) }
    }

    func reply(_ rid: String, _ text: String) async -> ReportReplyOutcome {
        guard let request = await Self.off({ reportReplyRequest(rid: rid, text: text) }) else { return .refused }
        let answer = await Self.http.service(request.path, body: request.body, proof: request.proof)
        return await Self.off {
            let outcome = reportReplyAnswer(status: answer.status)
            if outcome == .sent { reportReplySent(rid: rid) }
            return outcome
        }
    }

    func crash() async -> CrashCard? {
        await Self.off { crashCard(version: AppVersion.number) }
    }

    func crashFix() async -> String? {
        let answer = await Self.http.get(knownCrashesUrl(), limit: 256 * 1024)
        guard answer.status == 200 else { return nil }
        return await Self.off { crashCardFixedIn(list: answer.body) }
    }

    func sendCrash(_ card: CrashCard, facts: ReportFacts) async -> Bool {
        let outgoing = await Self.off { () -> OutgoingReport? in
            // Nothing a PC sent for an earlier report, and never the log.
            reportStart()
            let parts: ReportDraft.Parts = [.devices, .checks, .health, .crashes]
            _ = reportPrepare(area: card.area, other: "", text: "", justNow: false, parts: parts.rawValue, phone: facts.phone, others: facts.others)
            return reportOutgoing(crashSig: card.sig)
        }
        guard let outgoing else { return false }
        return switch await deliver(outgoing) {
        case .filed, .queued, .later: true
        case .limited, .failed: false
        }
    }

    func crashAnswered(neverAgain: Bool) async {
        await Self.off { if neverAgain { crashCardOff() } else { crashCardDone() } }
    }

    /// The core's functions here read files and prove work: never on the main thread.
    private static func off<T: Sendable>(_ work: @escaping @Sendable () -> T) async -> T {
        await Task.detached(operation: work).value
    }
}

/// HTTPS to the report service and GitHub's public answers. Nothing is kept: no cookies, no cache.
private actor ReportHTTP {
    struct Answer: Sendable {
        /// 0 when nobody could be reached.
        var status: UInt16 = 0
        var body = Data()
    }

    private let session: URLSession
    /// The address that answered last goes first, so a network that blocks one costs its time only once.
    private var preferred = 0

    init() {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.httpCookieStorage = nil
        config.urlCache = nil
        config.httpAdditionalHeaders = ["User-Agent": "NectarLink/\(AppVersion.number) (iOS)", "Accept": "application/json"]
        session = URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
    }

    func service(_ path: String, body: String? = nil, proof: String? = nil) async -> Answer {
        let hosts = reportServices()
        for offset in hosts.indices {
            let index = (preferred + offset) % hosts.count
            let answer = await request(hosts[index] + path, body: body, proof: proof, limit: 16 * 1024)
            if answer.status != 0 {
                preferred = index
                return answer
            }
        }
        return Answer()
    }

    func get(_ url: String, limit: Int = 16 * 1024) async -> Answer {
        await request(url, body: nil, proof: nil, limit: limit)
    }

    private func request(_ address: String, body: String?, proof: String?, limit: Int) async -> Answer {
        guard let url = URL(string: address), url.scheme == "https" else { return Answer() }
        var request = URLRequest(url: url)
        if let body {
            request.httpMethod = "POST"
            request.httpBody = Data(body.utf8)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.setValue(proof ?? "", forHTTPHeaderField: "X-Proof")
        }
        do {
            let (data, response) = try await session.data(for: request)
            guard let status = (response as? HTTPURLResponse)?.statusCode, (100...599).contains(status) else { return Answer() }
            return Answer(status: UInt16(status), body: data.prefix(limit))
        } catch {
            return Answer()
        }
    }

    private final class NoRedirects: NSObject, URLSessionTaskDelegate {
        func urlSession(
            _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest
        ) async -> URLRequest? { nil }
    }
}

extension EnvironmentValues {
    @Entry var reportService: any ReportService = CoreReportService()
}
