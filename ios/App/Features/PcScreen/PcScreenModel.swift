// SPDX-License-Identifier: GPL-3.0-or-later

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
        case failed
        /// The PC stopped it.
        case ended
        case tooOld
    }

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
    let video: ScreenVideo

    @ObservationIgnored private let news: News
    @ObservationIgnored private var node: NectarlinkNode?
    @ObservationIgnored private var requests: Task<Void, Never>?
    @ObservationIgnored private var formats = 0
    @ObservationIgnored private var isOverInternet = false
    /// Starts count up, so an answer to an old one changes nothing any more.
    @ObservationIgnored private var round = 0

    /// Lets the video tell a model that's made after it.
    @MainActor
    private final class News {
        weak var model: PcScreenModel?
    }

    init(pcID: String, source: Source = .screen, quality: ScreenQuality = .usual) {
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

    var aspect: Double {
        if let size, size.width > 0, size.height > 0 { return size.width / size.height }
        if displays.indices.contains(index), displays[index].height > 0 { return Double(displays[index].width) / Double(displays[index].height) }
        return 16.0 / 9
    }

    /// Fingers reach the PC: its picture is here and nothing covers its screen.
    var takesInput: Bool { source.takesInput && isShowing && trouble == nil && coveredByLock == nil }

    // MARK: Running

    /// Streams until cancelled. It runs while the PC is connected and the app is on screen.
    func run(_ node: NectarlinkNode, overInternet: Bool) async {
        self.node = node
        isOverInternet = overInternet
        ask()
        // Until there's a picture the PC is reminded that a whole one is wanted.
        while !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(1500))
            if Task.isCancelled { break }
            if !isShowing, trouble == nil { askForWholePicture() }
            if isShowing, source == .screen, displays.isEmpty { await readDisplays(node) }
        }
        stop(node)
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
        guard let node else { return }
        let id = pcID
        if let found = try? await node.pcDisplays(pcId: id, wantPreviews: true), !found.isEmpty { displays = found }
    }

    private func readDisplays(_ node: NectarlinkNode) async {
        let id = pcID
        if let found = try? await node.pcDisplays(pcId: id, wantPreviews: false), !Task.isCancelled { displays = found }
    }

    private func ask() {
        guard let node else { return }
        round += 1
        let (round, id, source, display, sound) = (round, pcID, source, source == .screen ? display : nil, hasSound)
        let quality = quality.through(internet: isOverInternet)
        isShowing = false
        trouble = nil
        coveredByLock = nil
        video.begin(display)
        enqueue { [weak self] in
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
        round += 1
        isShowing = false
        self.node = nil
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
        case NectarlinkError.Denied: .notAllowed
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
        guard node != nil else { return }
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
