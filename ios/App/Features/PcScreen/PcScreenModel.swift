// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Observation

/// A PC's screen to open: which PC's, and what of it.
struct ScreenRequest: Hashable, Identifiable, Sendable {
    var pc: String
    var source = PcScreenModel.Source.screen

    var id: Self { self }
}

/// A PC's screen on this iPhone: what is shown of it, whether it comes, and what stands in the way.
@MainActor
@Observable
final class PcScreenModel {
    enum Source: Hashable, Sendable {
        /// The PC's whole screen, the one picked.
        case screen
        /// One app's window: only to look at.
        case window(id: String, title: String)
        case camera
        /// What a player on the PC plays, with its sound (Play on phone).
        case player(String)

        /// Whether fingers do something on the PC.
        var takesInput: Bool { self == .screen }
    }

    enum Trouble: Equatable, Sendable {
        /// The PC asks its user whether this iPhone may look.
        case notAllowed
        /// Its user said no, or nobody answered.
        case declined
        case failed
        /// The PC stopped it.
        case ended
        case tooOld
        /// It's reached over the internet, and PC screen needs the same network.
        case away
    }

    /// PC screen shows a PC only on its own network, or a private one. This and
    /// `isAllowed(by:)` are all there is to it; with false here it works from anywhere.
    private static let needsSameNetwork = true
    /// At home a connection often starts over the internet and finds the short way a moment later. Only
    /// after so long is it worth a line; until then the page waits, and the PC isn't asked for anything.
    static let patience = Duration.seconds(2)

    let pcID: String
    private(set) var source: Source
    private(set) var displays: [PcDisplay] = []
    /// The screen asked for, or nil for the PC's main one.
    private(set) var display: UInt32?
    /// The picture's size in the stream.
    private(set) var size: CGSize?
    private(set) var isShowing = false
    private(set) var trouble: Trouble?
    /// Windows shows a question of its own on the PC, or (true) its lock screen.
    private(set) var coveredByLock: Bool?
    private(set) var quality: ScreenQuality
    private(set) var hasSound = false
    /// The PC may be asked for its picture, and what goes with it: it's on the same network.
    private(set) var isNear = false
    /// It was somewhere else at the last look. The line about it, `Trouble.away`, comes a little later.
    private(set) var isAway = false
    let video: ScreenVideo

    @ObservationIgnored private let news: News
    @ObservationIgnored private var node: NectarlinkNode?
    @ObservationIgnored private var requests: Task<Void, Never>?
    @ObservationIgnored private var formats = 0
    @ObservationIgnored private var isOverInternet = false
    @ObservationIgnored private var isReadingDisplays = false
    /// Since when every look found it somewhere else.
    @ObservationIgnored private var awaySince: ContinuousClock.Instant?
    @ObservationIgnored private let now: @MainActor () -> ContinuousClock.Instant
    /// Starts count up, so an answer to an old one changes nothing any more.
    @ObservationIgnored private var round = 0

    /// Lets the video tell a model that's made after it.
    @MainActor
    private final class News {
        weak var model: PcScreenModel?
    }

    init(
        pcID: String, source: Source = .screen, quality: ScreenQuality = .usual, now: @escaping @MainActor () -> ContinuousClock.Instant = { .now }
    ) {
        self.now = now
        self.pcID = pcID
        self.source = source
        self.quality = quality
        let news = News()
        self.news = news
        video = ScreenVideo(pc: pcID) { news.model?.heard($0) }
        news.model = self
    }

    // MARK: What the screen asks

    /// The screen on show: the one asked for, or the PC's main one.
    var index: Int {
        (display.map { id in displays.firstIndex { $0.id == id } } ?? displays.firstIndex(where: \.primary)) ?? 0
    }

    /// What to call it, as the PC's own settings do.
    var number: Int { displays.indices.contains(index) ? Int(displays[index].number) : index + 1 }

    var aspect: Double {
        if let size, size.width > 0, size.height > 0 { return size.width / size.height }
        if displays.indices.contains(index), displays[index].height > 0 { return Double(displays[index].width) / Double(displays[index].height) }
        return 16.0 / 9
    }

    /// Fingers reach the PC: its picture is here and nothing covers its screen.
    var takesInput: Bool { source.takesInput && isShowing && trouble == nil && coveredByLock == nil }

    // MARK: Running

    /// Streams until cancelled. It runs while the PC is connected and the app is on screen.
    func run(_ node: NectarlinkNode, overInternet: Bool = false) async {
        self.node = node
        isOverInternet = overInternet
        if trouble == .away { trouble = nil }
        isAway = false
        awaySince = nil
        var reminded = now()
        while !Task.isCancelled {
            // The way to the PC can change at any time, and nobody says so.
            look(node)
            // Which way it is takes a moment after connecting.
            try? await Task.sleep(for: .milliseconds(isNear || trouble == .away ? 500 : 100))
            if Task.isCancelled { break }
            guard isNear, now() - reminded >= .milliseconds(1500) else { continue }
            reminded = now()
            // Until there's a picture the PC is reminded that a whole one is wanted.
            if !isShowing, trouble == nil { askForWholePicture() }
            if isShowing, source == .screen, displays.isEmpty { readDisplays(node) }
        }
        stop(node)
    }

    /// Whether the PC may be asked for its picture now, or nil while it isn't known yet.
    private func isAllowed(by node: NectarlinkNode) -> Bool? {
        guard Self.needsSameNetwork else { return true }
        // Watch plays what the PC sent here, from anywhere.
        if case .player = source { return true }
        return try? node.isNear(id: pcID)
    }

    private func look(_ node: NectarlinkNode) {
        switch isAllowed(by: node) {
        case true?:
            isAway = false
            awaySince = nil
            guard !isNear else { return }
            isNear = true
            ask()
        case false?:
            isAway = true
            if isNear { leave(node) }
            let since = awaySince ?? now()
            awaySince = since
            if trouble != .away, now() - since >= Self.patience { trouble = .away }
        // Not known just now: what was true before stays, and the wait for the line starts over.
        case nil: awaySince = nil
        }
    }

    /// The PC is somewhere else now: nothing of it stays on the screen, and it stops sending.
    private func leave(_ node: NectarlinkNode) {
        video.pause()
        halt(node)
        size = nil
        coveredByLock = nil
        trouble = nil
    }

    func tryAgain() { ask() }

    func show(display id: UInt32) {
        guard source != .screen || display != id || trouble != nil else { return }
        source = .screen
        display = id
        size = nil
        ask()
    }

    func show(_ next: Source) {
        guard next != source || trouble != nil else { return }
        source = next
        size = nil
        ask()
    }

    func set(_ next: ScreenQuality) {
        guard next != quality else { return }
        quality = next
        ask()
    }

    /// Before `run`: whether the sound comes along.
    func prepare(sound: Bool) { hasSound = sound }

    func setSound(_ isOn: Bool) {
        guard isOn != hasSound else { return }
        hasSound = isOn
        ask()
    }

    /// With small pictures of the screens, for picking one.
    func readPreviews() async {
        guard let node, isNear else { return }
        let id = pcID
        if let found = try? await node.pcDisplays(pcId: id, wantPreviews: true), !found.isEmpty, isNear { displays = found }
    }

    /// Beside the loop: a PC that answers slowly doesn't hold up its look at the way.
    private func readDisplays(_ node: NectarlinkNode) {
        guard !isReadingDisplays else { return }
        isReadingDisplays = true
        let id = pcID
        Task {
            let found = try? await node.pcDisplays(pcId: id, wantPreviews: false)
            isReadingDisplays = false
            if let found, isNear { displays = found }
        }
    }

    private func ask() {
        guard let node, isNear else { return }
        round += 1
        let (round, id, source, display, sound) = (round, pcID, source, source == .screen ? display : nil, hasSound)
        let quality = quality.through(internet: isOverInternet)
        isShowing = false
        trouble = nil
        coveredByLock = nil
        video.begin(display)
        enqueue { [weak self] in
            // Something else was asked for meanwhile, or nothing at all any more.
            guard self?.round == round else { return }
            var window: String?
            var watch: String?
            if case let .window(id, _) = source { window = id }
            if case let .player(id) = source { watch = id }
            do {
                try await node.startPcMirror(
                    pcId: id, maxSize: watch == nil ? quality.longSide : min(quality.longSide, 1920), fps: UInt32(watch == nil ? quality.rate : min(quality.rate, 60)),
                    bitrate: quality.bitrate, watch: watch, display: display, sound: sound && source == .screen, window: window, camera: source == .camera
                )
            } catch {
                self?.failed(error, round)
            }
        }
    }

    private func stop(_ node: NectarlinkNode) {
        halt(node)
        self.node = nil
    }

    private func halt(_ node: NectarlinkNode) {
        round += 1
        isShowing = false
        // Never asked, it has nothing to stop.
        guard isNear else { return }
        isNear = false
        let id = pcID
        enqueue { try? await node.mirrorStop(pcId: id, session: 0) }
    }

    /// One request after the other, so a view that comes back can't overtake its stop.
    private func enqueue(_ work: @escaping @MainActor @Sendable () async -> Void) {
        let before = requests
        requests = Task {
            await before?.value
            await work()
        }
    }

    private func failed(_ error: any Error, _ asked: Int) {
        guard asked == round, !isShowing else { return }
        trouble = switch error {
        // The no can be here before the answer to the request is.
        case NectarlinkError.Denied: trouble == .declined ? .declined : .notAllowed
        case NectarlinkError.Unsupported: .tooOld
        // The screen says itself that the PC is away.
        case NectarlinkError.Offline: nil
        default: .failed
        }
    }

    private func askForWholePicture() {
        guard let node else { return }
        let id = pcID
        Task { try? await node.requestPcMirrorKeyframe(pcId: id) }
    }

    // MARK: What the PC sends

    private func heard(_ news: ScreenVideo.News) {
        // What was on its way when the PC went out of reach doesn't count.
        guard node != nil, isNear else { return }
        switch news {
        case let .format(width, height, _):
            formats += 1
            if width > 0, height > 0 { size = CGSize(width: width, height: height) }
            // Refused at first, then allowed on the PC: here it is after all.
            trouble = nil
        case .shows:
            isShowing = true
            trouble = nil
        case .needsWholePicture: askForWholePicture()
        case .failed:
            isShowing = false
            coveredByLock = nil
            trouble = .failed
        case .declined:
            isShowing = false
            coveredByLock = nil
            trouble = .declined
        case let .covered(isLocked): coveredByLock = isLocked
        case .uncovered: coveredByLock = nil
        case .ended:
            // The stream before a switch ends too: only when no other follows is it over.
            let (before, round) = (formats, round)
            Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(1500))
                guard let self, self.node != nil, self.formats == before, self.round == round, self.trouble == nil else { return }
                self.isShowing = false
                self.coveredByLock = nil
                self.trouble = .ended
            }
        }
    }
}
