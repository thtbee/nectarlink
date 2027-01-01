// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import Foundation
import NectarlinkCore
import Synchronization

/// Made-up states for Xcode's previews and the UI tests. The app you install has none of it.
///
/// UI tests start the app with `-nl-ui-test <state>`; the states are `PreviewModel.State`.
enum PreviewModel {
    enum State: String, CaseIterable, Sendable {
        /// Just installed: the welcome pages.
        case firstRun = "first-run"
        /// Looked around first: Home without a PC.
        case noPC = "no-pc"
        case connected
        case connecting
        case offline
        case twoPCs = "two-pcs"
        /// Files going both ways, one waiting, one that failed.
        case transfers
        case networkRefused = "network-refused"
        case pcTooOld = "pc-too-old"
        case needsPairingAgain = "needs-pairing-again"
        case startFailed = "start-failed"
        /// Restarted and not unlocked since.
        case locked
        /// Pairing, at each of its steps.
        case pair
        case pairConnecting = "pair-connecting"
        case pairCompare = "pair-compare"
        /// A PC started it.
        case pairAsked = "pair-asked"
        case paired
        case pairNoAnswer = "pair-no-answer"
        case pairNoNetwork = "pair-no-network"
        case pairNetworkRefused = "pair-network-refused"
        case pairTooOld = "pair-too-old"
        /// A link from the Camera app.
        case pairLink = "pair-link"
        /// The PC looks for this iPhone.
        case ringing
        case linkArrived = "link-arrived"
        case unlockAsked = "unlock-asked"
    }

    /// The state asked for on the command line.
    static func requested(in arguments: [String] = ProcessInfo.processInfo.arguments) -> State? {
        guard let flag = arguments.firstIndex(of: "-nl-ui-test"), arguments.indices.contains(flag + 1) else { return nil }
        return State(rawValue: arguments[flag + 1])
    }

    static let studio = "studio-pc"
    static let laptop = "laptop"

    @MainActor
    static func make(_ state: State = .connected) -> AppModel {
        // A store of its own, empty each time: a test never sees what another one left.
        let suite = "app.nectarlink.preview"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        let model = AppModel(defaults: defaults)
        switch state {
        case .firstRun, .noPC:
            model.setStatus(.idle)
        case .connected:
            model.preview(PreviewNode(), pcs: [pc()])
        case .connecting:
            model.preview(PreviewNode(), pcs: [pc(connection: .connecting)])
        case .offline:
            model.preview(PreviewNode(), pcs: [pc(connection: .offline(lastSeen: .now.addingTimeInterval(-3600)))])
        case .twoPCs:
            let second = PC(id: laptop, name: "Laptop", kind: .laptop, os: "linux", pairedAt: .now, connection: .offline(lastSeen: .now))
            model.preview(PreviewNode(), pcs: [pc(), second])
        case .transfers:
            model.preview(PreviewNode(), pcs: [pc()])
            model.apply(transfers.map { .transfer(transfer: $0) })
        case .networkRefused:
            model.preview(PreviewNode(), pcs: [pc(connection: .offline(lastSeen: nil))])
            model.localNetwork = .refused
        case .pcTooOld:
            var old = pc(connection: .offline(lastSeen: nil))
            old.needsUpdate = true
            old.reconnect = false
            model.preview(PreviewNode(), pcs: [old])
        case .needsPairingAgain:
            model.setStatus(.needsPairingAgain)
        case .startFailed:
            model.setStatus(.failed)
        case .locked:
            model.setStatus(.waitingForUnlock)
        case .pair, .pairAsked, .pairConnecting, .pairCompare, .paired, .pairNoAnswer, .pairNoNetwork, .pairTooOld:
            model.startPreview()
        case .pairNetworkRefused:
            model.startPreview()
            model.localNetwork = .refused
        case .pairLink:
            break
        case .ringing:
            model.preview(PreviewNode(), pcs: [pc()])
            model.apply([.ring(id: studio, on: true)])
        case .linkArrived:
            model.preview(PreviewNode(), pcs: [pc()])
            if let url = URL(string: "https://nectarlink.org/guide") {
                model.arrivals.add(Arrival(id: "link", pc: studio, pcName: "Studio PC", kind: .link(url)))
            }
        case .unlockAsked:
            model.preview(PreviewNode(), pcs: [pc()])
            let desk = model.unlockDesk
            Task { _ = await desk.ask(UnlockQuestion(.unlock, pc: studio, pcName: "Studio PC", accountName: "Alex")) }
        }
        model.welcomeSeen = state != .firstRun
        return model
    }

    /// Opens the pairing sheet at the step `state` is about.
    @MainActor
    static func prepare(_ flow: PairingFlow, _ router: Router, _ state: State) {
        let compared = PairingFlow.Comparison(peer: studio, code: "482913", name: "Studio PC", system: "Windows")
        let trouble = { (failure: PairingFailure, why: PairingUnreached?, network: AppModel.LocalNetwork) in
            PairingFlow.Step.failed(.from(failure, unreached: why, network: network))
        }
        let step: PairingFlow.Step? = switch state {
        case .pair, .pairAsked: .looking
        case .pairConnecting: .connecting(name: "Studio PC")
        case .pairCompare: .comparing(compared)
        case .paired: .paired(id: studio, name: "Studio PC")
        case .pairNoAnswer: trouble(.unreachable, .noAnswer, .ok)
        case .pairNoNetwork: trouble(.unreachable, .noNetwork, .noWifi)
        case .pairNetworkRefused: trouble(.unreachable, .noAnswer, .refused)
        case .pairTooOld: trouble(.tooOld, nil, .ok)
        default: nil
        }
        if let step {
            flow.show(step, ask: state == .pairAsked ? compared : nil)
            router.sheet = .pair
        }
        if state == .pairLink, let link = PairingLink("nectarlink://pair?v=0&id=\(studio)&s=c2VjcmV0&n=Studio%20PC") {
            router.sheet = .pairFromLink(link)
        }
    }

    static func pc(connection: PC.Connection = .connected(.init(roundTrip: 4))) -> PC {
        var pc = PC(id: studio, name: "Studio PC", os: "windows", osVersion: "11", connection: connection)
        pc.canWake = true
        pc.capabilities = Set(CoreSnapshot.asked)
        pc.features = [
            "device.find_phone", "device.battery", "device.pc_actions", "device.pc_hibernate", "device.pc_shutdown",
            "device.pc_restart", "device.pc_screen_off", "device.links_to_pc", "device.links_to_phone", "clipboard.pc_to_phone",
            "files.send", "media.pc_control", "media.pc_audio", "input.remote", "input.gestures", "input.deck", "input.gamepad", "input.magnifier",
            "mirror.windows", "mirror.camera",
        ].map { Feature(id: $0, status: .available) }
        if pc.isConnected {
            pc.battery = Battery(level: 82, charging: true, plugged: "ac")
            pc.players = [
                MediaPlayer(
                    id: "player", app: "Music", title: "Morning Light", artist: "The Example Band", album: nil,
                    playing: true, duration: 214_000, position: 61_000,
                    actions: [.play, .pause, .next, .previous, .seek], artKey: nil, art: nil
                ),
            ]
        }
        pc.deck = DeckLayout(pages: [
            DeckPage(id: "1", name: "Main", tiles: [
                DeckTile(id: "mute", label: "Mute", icon: "volume_off", color: "primary", kind: "toggle", image: nil),
                DeckTile(id: "lock", label: "Lock", icon: "lock", color: "primary", kind: "action", image: nil),
                DeckTile(id: "script", label: "Backup", icon: "terminal", color: "primary", kind: "command", image: nil, needsCommands: true),
            ]),
        ])
        pc.deckState = DeckState(
            playing: true, volume: 40, muted: false, micMuted: false,
            outputDevices: [AudioOutputDevice(id: "speakers", name: "Speakers", isDefault: true)],
            togglesOn: [], wifi: true, bluetooth: true, locked: false
        )
        return pc
    }

    static func backup(_ step: PhotoBackupStep, left: UInt32 = 0, held: UInt32 = 0) -> PhotoBackup {
        PhotoBackup(
            step: step, videos: true, left: left, copied: 1204, held: held, finished: Int64(Date.now.timeIntervalSince1970) - 26 * 3600
        )
    }

    static var transfers: [Transfer] {
        [
            transfer("1", .outgoing, ["Holiday.mov"], total: 2_400_000_000, done: 900_000_000, .running),
            transfer("2", .incoming, ["Invoice.pdf"], total: 240_000, done: 240_000, .done(saved: ["Invoice.pdf"])),
            transfer("3", .outgoing, ["Photo.heic"], total: 3_100_000, done: 0, .waiting),
            transfer("4", .outgoing, ["Notes.txt"], total: 900, done: 0, .failed(reason: "noSpace")),
        ]
    }

    static func transfer(
        _ id: String, _ direction: TransferDirection, _ names: [String], total: UInt64, done: UInt64, _ status: TransferStatus
    ) -> Transfer {
        Transfer(
            id: id, deviceId: studio, direction: direction, names: names, files: UInt32(names.count), total: total, done: done,
            status: status, recording: false, markers: [], openOnArrival: false, shareOnArrival: false
        )
    }
}

/// A core that isn't there: it answers what a screen reads with something believable and
/// takes what a screen asks for without doing it. A call that isn't overridden here would
/// crash, so a screen that starts to use one adds it.
final class PreviewNode: NectarlinkNode, @unchecked Sendable {
    /// What the screens read, and how the PC answers them.
    let screens = Mutex(PreviewScreens())

    /// Where its events go. Set before anything else uses it.
    nonisolated(unsafe) var send: (@MainActor @Sendable ([Event]) -> Void)?

    convenience init() { self.init(noHandle: .init()) }

    private static let studioInfo = DeviceInfo(
        name: "Studio PC", kind: .desktop, os: "windows", osVersion: "11", model: nil, accent: nil
    )

    override func deviceId() -> String { "this-iphone" }
    override func pairedDevices() throws -> [PairedDevice] { [] }
    override func replacedDevices() throws -> [ReplacedDevice] { [] }
    override func discoveredDevices() -> [DiscoveredDevice] { [DiscoveredDevice(id: PreviewModel.studio, name: "Studio PC")] }
    override func peerOffers(id: String, capability: String) throws -> Bool { true }
    override func capabilities(id: String) throws -> [Feature] { [] }
    override func setReconnect(id: String, on: Bool) throws {}
    override func unpair(id: String) async throws {}
    override func wake(id: String, network: UInt64?) async throws {}
    override func ring(id: String, on: Bool) async throws {}
    override func refresh() async {}
    override func networkChanged() async {}
    override func shutdown() async {}
    override func suspend(deadlineMs: UInt32) async {}
    override func resume() async {}
    override func stopRinging() async throws {}
    override func photoBackupNow(peer: String) async throws {}
    override func reportLogAnswer(id: String, share: Bool) async throws {}
    override func unlockFromPhone(id: String) async throws {}
    override func setAwayMode(enabled: Bool) {}
    override func updateDeviceInfo(info: DeviceInfo) async {}
    override func mirrorRefused(pcId: String) async throws {}

    override func setDiscoveryFast(fast: Bool) {}
    override func pairingStartQr() async throws -> String { "" }
    override func pairingJoin(link: String) async throws {}
    override func pairingJoinCompared(link: String) async throws { await showCode() }
    override func pairingStartNearby(peer: String) async throws { await showCode() }
    override func pairingUnreached() -> PairingUnreached? { nil }
    override func pairingAnswer(peer: String, code: String, codesMatch: Bool) throws {
        guard codesMatch else { return }
        let device = PairedDevice(
            id: PreviewModel.studio, info: Self.studioInfo, pairedAt: 1, link: .online(relayed: false, rttMs: 4),
            canWake: true, reconnect: true
        )
        Task { await send?([.deviceAdded(device: device), .paired(device: device)]) }
    }

    private func showCode() async {
        await send?([.pairingCode(peer: PreviewModel.studio, code: "482913", device: Self.studioInfo, asked: false)])
    }

    override func pairingCancel() {}

    // MARK: Screens

    /// Counts the call, and fails it when the state says so.
    private func note(_ call: String) throws {
        let error = screens.withLock { screens in
            screens.calls.append(call)
            return screens.errors[call]
        }
        if let error { throw error }
    }

    private func change(_ edit: (inout PreviewScreens) -> Void, _ events: [Event]) {
        screens.withLock { edit(&$0) }
        Task { await send?(events) }
    }

    override func sendQueue(peerId: String?) throws -> [FfiQueueItem] { screens.withLock { $0.queue } }
    override func cancelQueueItem(id: String) throws -> Bool {
        change({ $0.queue.removeAll { $0.id == id } }, [.queueChanged])
        return true
    }
    override func retryQueueItem(id: String) throws -> Bool {
        change({ screens in
            guard let index = screens.queue.firstIndex(where: { $0.id == id }) else { return }
            screens.queue[index].status = .waiting
        }, [.queueChanged])
        return true
    }
    override func cancelQueuedFile(id: String, index: UInt32, name: String) throws -> Bool {
        let isThere = screens.withLock { screens in
            screens.queue.contains { $0.id == id && !$0.started && $0.files.indices.contains(Int(index)) && $0.files[Int(index)].name == name }
        }
        guard isThere else { return false }
        change({ screens in
            guard let item = screens.queue.firstIndex(where: { $0.id == id }) else { return }
            screens.queue[item].bytesTotal -= screens.queue[item].files.remove(at: Int(index)).size
            screens.queue[item].filesTotal -= 1
        }, [.queueChanged])
        return true
    }
    override func sendFiles(id: String, files: [FileToSend]) async throws -> String { await take(files, for: id) }
    override func sendFilesFromApp(id: String, files: [FileToSend]) async throws -> String { await take(files, for: id) }
    override func sendClipboard(id: String, text: String) async throws { try note("clipboard") }

    /// Files are on their way, or there already, as `FilesPreview` says.
    private func take(_ files: [FileToSend], for pc: String) async -> String {
        let transfer = FilesPreview.transfer(of: files, for: pc)
        await send?([.transfer(transfer: transfer)])
        return transfer.id
    }

    /// The PC asks for the picture as soon as it's told that there's one.
    override func askPcToShowScreen(id: String) async throws {
        await MainActor.run { MirrorCenter.shared.requested(MirrorRequest(pc: id)) }
    }
    override func mirrorOpenRun(pcId: String, session: UInt32, audio: Bool, run: UInt64?) async throws -> MirrorStream {
        MirrorPreview.stream()
    }

    override func listRemoteStorage(peer: String, path: String) throws -> [RemoteStorageEntry] {
        try note("folder")
        return try PCFilesPreview.list(path)
    }
    override func saveRemoteStorage(peer: String, remotePath: String, saveDir: String) async throws -> String {
        try note("download")
        let transfer = try PCFilesPreview.save(remotePath, in: saveDir)
        await send?([.transfer(transfer: transfer)])
        return transfer.id
    }
    override func sendCameraCaptureResult(
        pcId: String, requestId: String, mode: String, fileName: String, mime: String, width: UInt32, height: UInt32, data: Data
    ) async throws {
        try note("capture")
    }
    override func cancelCameraCapture(peerId: String, requestId: String, reason: String?) async throws {}

    override func pauseTransfer(transferId: String) {}
    override func resumeTransfer(transferId: String) {}
    override func cancelTransfer(transferId: String) {}

    override func timelinePage(kind: TimelineKind?, deviceId: String?, search: String?, offset: UInt32, limit: UInt32) throws -> TimelinePage {
        let found = screens.withLock { $0.timeline }.filter { entry in
            (kind == nil || entry.kind == kind) && (deviceId == nil || entry.deviceId == deviceId)
                && (search == nil || (entry.title + entry.detail).localizedStandardContains(search ?? ""))
        }
        let page = Array(found.dropFirst(Int(offset)).prefix(Int(limit)))
        return TimelinePage(items: page, hasMore: found.count > Int(offset) + page.count, total: UInt32(found.count))
    }
    override func deleteTimelineEntry(id: Int64) throws -> Bool {
        change({ $0.timeline.removeAll { $0.id == id } }, [.timelineChanged])
        return true
    }
    override func clearTimeline() throws { change({ $0.timeline.removeAll { $0.kind != .message } }, [.timelineChanged]) }
    override func timelineRetention() throws -> TimelineRetention { TimelineRetention(maxDays: 30, maxEntries: 5_000) }
    override func setTimelineRetention(maxDays: UInt32, maxEntries: UInt32) throws {}
    override func clearAllLocalData() throws {
        change({
            $0.timeline = []
            $0.clips = []
        }, [.timelineChanged, .clipboardHistoryChanged])
    }

    override func clipboardHistoryEnabled() -> Bool { screens.withLock { $0.keepsClips } }
    override func setClipboardHistoryEnabled(enabled: Bool) throws { change({ $0.keepsClips = enabled }, [.clipboardHistoryChanged]) }
    override func clipboardHistory(query: String?) -> [ClipboardHistoryEntry] { screens.withLock { $0.clips } }
    override func clipboardHistoryImage(id: String) -> Data? { screens.withLock { $0.pictures[id] } }
    override func pinClipboardHistory(id: String, pinned: Bool) -> Bool {
        change({ screens in
            guard let index = screens.clips.firstIndex(where: { $0.id == id }) else { return }
            screens.clips[index].pinned = pinned
        }, [.clipboardHistoryChanged])
        return true
    }
    override func deleteClipboardHistory(id: String) -> Bool {
        change({ $0.clips.removeAll { $0.id == id } }, [.clipboardHistoryChanged])
        return true
    }
    override func clearClipboardHistory() throws { change({ $0.clips = [] }, [.clipboardHistoryChanged]) }
    override func copyClipboardHistory(id: String) throws { try note("copy") }
    override func resendClipboardHistory(clipId: String, deviceId: String) async throws { try note("resend") }
    override func sendClipboardRich(id: String, text: String, html: String?, rtf: String?) async throws { try note("clipboard") }
    override func sendClipboardImage(id: String, mime: String, bytes: Data) async throws { try note("clipboard") }
    override func openLink(id: String, url: String) async throws { try note("link") }

    override func sendChat(id: String, text: String) async throws -> String {
        try note("chat")
        let new = UUID().uuidString
        change({ screens in
            screens.timeline.insert(PreviewScreens.note(new, text, incoming: false, at: .now, target: screens.isAway ? "waiting" : ""), at: 0)
        }, [.timelineChanged])
        return new
    }
    override func retryChat(id: String, noteId: String) throws {
        change({ screens in
            guard let index = screens.timeline.firstIndex(where: { $0.refId == "chat:\(noteId)" }) else { return }
            screens.timeline[index].target = "waiting"
        }, [.timelineChanged])
    }
    override func editChat(id: String, noteId: String, text: String) async throws {
        change({ screens in
            guard let index = screens.timeline.firstIndex(where: { $0.refId == "chat:\(noteId)" }) else { return }
            screens.timeline[index].detail = text
        }, [.timelineChanged])
    }
    override func deleteChat(id: String, noteId: String) async throws {
        change({ $0.timeline.removeAll { $0.refId == "chat:\(noteId)" } }, [.timelineChanged])
    }
    override func clearChatNotes(deviceId: String) throws { change({ $0.timeline.removeAll { $0.kind == .message } }, [.timelineChanged]) }

    override func pcPower(id: String, sleep: Bool) async throws { try note(sleep ? "sleep" : "lock") }
    override func pcHibernate(id: String) async throws { try note("hibernate") }
    override func pcScreenOff(id: String) async throws { try note("screenOff") }
    override func pcRestart(id: String) async throws { try note("restart") }
    override func pcShutdown(id: String) async throws { try note("shutDown") }
    override func setPcAudio(id: String, volume: UInt8?, muted: Bool?) async throws { try note("audio") }
    override func setPcAudioOutput(id: String, output: String) async throws {
        try note("output")
        let state = screens.withLock { screens -> DeckState? in
            guard screens.outputs.contains(where: { $0.id == output }) else { return nil }
            for index in screens.outputs.indices { screens.outputs[index].isDefault = screens.outputs[index].id == output }
            return PreviewScreens.deckState(with: screens.outputs)
        }
        if let state { sendOutputs(id, state) }
    }
    override func watchPcOutputs(id: String, on: Bool) async throws {
        try note(on ? "outputs.on" : "outputs.off")
        if on { sendOutputs(id) }
    }
    override func setPcOutput(id: String, output: String, volume: UInt8?, muted: Bool?) async throws {
        try note("output.set")
        screens.withLock { screens in
            guard let index = screens.outputs.firstIndex(where: { $0.id == output }) else { return }
            if let volume { screens.outputs[index].volume = volume }
            if let muted { screens.outputs[index].muted = muted }
        }
        sendOutputs(id)
    }

    private func sendOutputs(_ id: String, _ state: DeckState? = nil) {
        let outputs = screens.withLock { $0.outputs }
        Task { await send?((state.map { [.deckState(id: id, state: $0)] } ?? []) + [.pcOutputs(id: id, outputs: outputs)]) }
    }
    override func setPcRadio(id: String, wifi: Bool?, bluetooth: Bool?) async throws { try note("radio") }
    override func mediaCommand(id: String, player: String, action: MediaAction, position: UInt64?) async throws { try note("media") }

    override func deckImage(id: String, image: String) throws -> Data? { screens.withLock { $0.pictures[image] } }
    override func deckPress(id: String, tile: String) async throws { try note("deck") }

    override func isNear(id: String) throws -> Bool? {
        screens.withLock { screens in
            screens.looks += 1
            return screens.isNear
        }
    }
    override func remoteCheck(id: String) async throws { try note("check") }
    override func remoteMove(id: String, dx: Float, dy: Float) async throws { try note("move") }
    override func remoteScroll(id: String, dx: Float, dy: Float, fast: Bool) async throws { try note("scroll") }
    override func remoteLaser(id: String, on: Bool, x: Float, y: Float) async throws { try note(on ? "laser" : "laserOff") }
    override func remoteButton(id: String, button: String, action: String) async throws { try note("button \(button) \(action)") }
    override func remoteGesture(id: String, gesture: String) async throws { try note("gesture \(gesture)") }
    override func remoteText(id: String, text: String) async throws { try note("text \(text)") }
    override func remoteKey(id: String, key: String, mods: [String]) async throws { try note("key \((mods + [key]).joined(separator: "+"))") }
    override func remoteMagnify(id: String, action: String) async throws { try note("magnify") }
    override func remotePad(
        id: String, buttons: UInt16, lt: UInt8, rt: UInt8, lx: Int16, ly: Int16, rx: Int16, ry: Int16, reliable: Bool
    ) async throws {
        try note(reliable ? "plug" : "pad")
    }
    override func remotePadOff(id: String) async throws { try note("padOff") }
    override func remoteSlide(id: String, action: String) async throws { try note("slide \(action)") }

    /// Takes what a real core would send of a PC's screen.
    nonisolated(unsafe) var stream: (@Sendable ([Event]) -> Void)?

    override func startPcMirror(
        pcId: String, maxSize: UInt32, fps: UInt32, bitrate: UInt32, watch: String?, display: UInt32?, sound: Bool, window: String?, camera: Bool
    ) async throws {
        try note("screen")
        stream?(PreviewPicture.events(pc: pcId, display: display, isWindow: window != nil))
        if screens.withLock({ $0.isCovered }) { stream?([.pcMirrorSecureScreen(id: pcId, on: true, locked: true)]) }
    }
    override func stopPcMirror(pcId: String) async throws { try note("screen stop") }
    override func micOpen(pcId: String) async throws -> MirrorStream { MirrorPreview.stream() }
    override func micStop(pcId: String) async throws { try note("mic stop") }
    override func sendRecording(id: String, file: FileToSend, markers: [RecordingMarker]) async throws -> String { "recording" }
    override func webcamOpen(pcId: String) async throws -> MirrorStream { MirrorPreview.stream() }
    override func webcamCodecs(pcId: String) throws -> [String] { ["h264"] }
    override func webcamStop(pcId: String) async throws { try note("webcam stop") }
    override func requestPcMirrorKeyframe(pcId: String) async throws { try note("whole picture") }
    override func pcDisplays(pcId: String, wantPreviews: Bool) async throws -> [PcDisplay] { PreviewPicture.displays }
    override func pcWindows(pcId: String) async throws -> [PcWindow] { PreviewPicture.windows }
    override func watchFileRead(peer: String, offset: UInt64, length: UInt64) throws -> WatchFileChunk {
        try note("file")
        let file = screens.withLock { $0.movie }
        let start = min(Int(offset), file.count)
        return WatchFileChunk(size: UInt64(file.count), data: file.subdata(in: start..<min(start + Int(length), file.count)))
    }
    override func sendPcMirrorInput(pcId: String, input: MirrorInputEvent) async throws { try note("input \(input)") }

    override func bridgeState(id: String) throws -> BridgeState {
        let part = screens.withLock { $0.bridge }
        return BridgeState(notifications: part, media: part == "blocked" ? "on" : part, battery: part == "blocked" ? "on" : part)
    }

    override func deviceToggles(id: String) throws -> [DeviceToggle] {
        ["clipboard_receive", "files", "links"].map { DeviceToggle(name: $0, enabled: true) } + [DeviceToggle(name: "unlock", enabled: false)]
    }
    override func setDeviceToggle(id: String, name: String, enabled: Bool) throws { try note("toggle \(name)") }
    override func reportAsk(id: String, log: Bool, justNow: Bool) async -> ReportPeer { log ? .asking : .included }
}

extension AppModel {
    /// Puts made-up PCs in, connected to a core that does nothing.
    func preview(_ node: NectarlinkNode, pcs: [PC]) {
        (node as? PreviewNode)?.send = { [weak self] events in self?.apply(events) }
        let bridge = bridge
        (node as? PreviewNode)?.stream = { events in events.forEach { bridge.onEvent(event: $0) } }
        setPreviewNode(node)
        show(CoreSnapshot(pcs: pcs))
        setStatus(.running)
    }

    /// Stands in for the core's first start.
    func startPreview() {
        if node == nil { preview(PreviewNode(), pcs: []) }
    }
}
#endif
