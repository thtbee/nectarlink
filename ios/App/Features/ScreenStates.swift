// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import Foundation
import NectarlinkCore
import NectarlinkDesign
import UIKit

/// More made-up states, for the screens on top of `PreviewModel.State`. UI tests add
/// `-nl-ui-state <state>` (several, divided by commas), `-nl-ui-open <place>` and
/// `-nl-ui-look <graphite|bloom>-<light|dark>` to `-nl-ui-test <state>`.
@MainActor
enum ScreenStates {
    enum State: String, CaseIterable {
        /// Things in the Timeline, the clipboard history and the chat.
        case history
        case historyOff = "history-off"
        /// In the chat: notes that wait or can't go, and files that wait.
        case chatWaiting = "chat-waiting"
        /// Files under way, waiting and failed.
        case busy
        /// The PC takes no input from this iPhone yet, or is too old for it.
        case remoteDenied = "remote-denied"
        case remoteTooOld = "remote-too-old"
        /// The PC runs no commands for this iPhone.
        case commandsOff = "commands-off"
        case noDeck = "no-deck"
        case bigDeck = "big-deck"
        case locked
        case removed
        case noWifi = "no-wifi"
        case muted
        case crash
        case reports
        /// The report service can't be reached.
        case reportsOffline = "reports-offline"
        /// Two things play, one without a cover or a length.
        case twoPlayers = "two-players"
        case nothingOffered = "nothing-offered"
        /// Several outputs. The PC can't switch, or is too old to tell each one's volume.
        case outputs
        case outputsRefused = "outputs-refused"
        case outputsOld = "outputs-old"
        /// The PC doesn't share its folders with this iPhone.
        case foldersOff = "folders-off"
        /// The PC lacks the driver for a controller, or can't zoom.
        case gamepadDriver = "gamepad-driver"
        case noZoom = "no-zoom"
        /// The PC doesn't let this iPhone see its screen yet, or can't show it, or is locked.
        case screenDenied = "screen-denied"
        case screenFailed = "screen-failed"
        case screenLocked = "screen-locked"
        /// The PC is connected over the internet.
        case screenAway = "screen-away"
        /// The desk clock with a list, one of it due, and at night.
        case deskTasks = "desk-tasks"
        case deskDue = "desk-due"
        case deskNight = "desk-night"
        /// The PC's Bluetooth connection to this iPhone.
        case bridgeOn = "bridge-on"
        case bridgeSetup = "bridge-setup"
        case bridgeBlocked = "bridge-blocked"
        /// The PC backs up the photos and is through, never turned it on, or has no room left.
        case backupDone = "backup-done"
        case backupOff = "backup-off"
        case backupFull = "backup-full"
        /// The PC may wake this app, setting that up takes its time, or the PC's Bluetooth is off.
        case doorbellOn = "doorbell-on"
        case doorbellSetup = "doorbell-setup"
        case doorbellNoBluetooth = "doorbell-no-bluetooth"
    }

    nonisolated static var isActive: Bool { ProcessInfo.processInfo.arguments.contains("-nl-ui-test") }

    nonisolated static func value(after flag: String, in arguments: [String] = ProcessInfo.processInfo.arguments) -> String? {
        guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1) else { return nil }
        return arguments[index + 1]
    }

    nonisolated static var asked: Set<State> {
        Set((value(after: "-nl-ui-state") ?? "").split(separator: ",").compactMap { State(rawValue: String($0)) })
    }

    nonisolated static let reports: (any ReportService)? = isActive ? PreviewReports(asked) : nil

    static var doorbell: Doorbell {
        let asked = asked
        let shows: PreviewDoorbell.Shows = asked.contains(.doorbellOn) ? .on
            : asked.contains(.doorbellSetup) ? .waits : asked.contains(.doorbellNoBluetooth) ? .noBluetooth : .off
        return PreviewDoorbell.make(shows, pc: PreviewModel.studio, name: "Studio PC")
    }

    static func prepare(_ model: AppModel, _ router: Router) {
        // What an earlier test chose on a screen isn't this one's business.
        for key in [
            "remote.mode", "gamepad.hides_by_itself", RemoteSettings.speedKey, "screen.height", "screen.rate", "screen.sound", "screen.knows_pointer",
            "screen.knows_swipe", "desk.style", "screen.setup.\(PreviewModel.studio)",
        ] { UserDefaults.standard.removeObject(forKey: key) }
        // Day by day and by night: what a picture shows doesn't hang on when it's taken.
        var style = DeskStyle()
        style.dimsAtNight = asked.contains(.deskNight)
        if style.dimsAtNight { (style.nightFrom, style.nightTo) = (0, 24 * 60) }
        style.save()
        for state in asked { apply(state, model) }
        if let place = value(after: "-nl-ui-open") { open(place, router) }
        if let look = value(after: "-nl-ui-look")?.split(separator: "-"), look.count == 2 {
            model.appearance = NLAppearance(look: look[0] == "graphite" ? .graphite : .bloom, mode: look[1] == "dark" ? .dark : .light)
        }
    }

    private static func open(_ place: String, _ router: Router) {
        let pc = PreviewModel.studio
        switch place {
        case "remote": router.jump(to: .remote)
        case "settings": router.jump(to: .settings)
        case "timeline": router.jump(to: .home, .timeline)
        case "clipboard": router.jump(to: .home, .clipboard)
        case "chat": router.jump(to: .home, .chat(pc))
        case "pcfiles": router.jump(to: .home, .pcFiles(pc: pc, path: ""))
        case "pcfiles-documents": router.jump(to: .home, .pcFiles(pc: pc, path: "Documents"))
        case "controls": router.jump(to: .home, .pcControls(pc))
        case "deck": router.jump(to: .home, .deck(pc))
        case "pc": router.jump(to: .settings, .pc(pc))
        case "appearance": router.jump(to: .settings, .appearance)
        case "connection": router.jump(to: .settings, .connection)
        case "files": router.jump(to: .settings, .files)
        case "shortcuts": router.jump(to: .settings, .shortcuts)
        case "help": router.jump(to: .settings, .help)
        case "doctor": router.jump(to: .settings, .doctor)
        case "report": router.jump(to: .settings, .report)
        case "reports": router.jump(to: .settings, .yourReports)
        case "backup": router.jump(to: .settings, .backup)
        case "about": router.jump(to: .settings, .about)
        case "licences": router.jump(to: .settings, .licences)
        case "bluetooth": router.jump(to: .settings, .bluetooth(pc))
        case "sound": router.jump(to: .home, .sound(pc))
        case "recorder": router.jump(to: .home, .recorder(pc))
        case "webcam": router.jump(to: .home, .webcam(pc))
        case "doorbell": router.jump(to: .settings, .doorbell(pc))
        case "desk": router.showsDesk = true
        case "watch": router.watch = WatchOffer(pc: pc, pcName: "Studio PC", player: "music", title: "A talk about bees")
        case "screen": router.viewer = ScreenRequest(pc: pc)
        case "screen-window": router.viewer = ScreenRequest(pc: pc, source: .window(id: "w1", title: "Holiday plans"))
        case "picker": router.sheet = .pcPicker
        default: break
        }
    }

    private static func apply(_ state: State, _ model: AppModel) {
        guard let node = model.node as? PreviewNode else { return }
        switch state {
        case .history:
            let isAway = !model.pcs.contains { $0.isConnected }
            node.screens.withLock {
                $0.fill()
                $0.isAway = isAway
            }
            model.apply([.timelineChanged, .clipboardHistoryChanged])
        case .chatWaiting:
            node.screens.withLock {
                $0.isAway = true
                $0.timeline = PreviewScreens.waitingNotes
                $0.queue = PreviewScreens.waitingFiles
            }
            model.apply([.timelineChanged, .queueChanged])
        case .historyOff:
            node.screens.withLock { $0.keepsClips = false }
        case .busy:
            node.screens.withLock { $0.queue = PreviewScreens.waiting }
            model.apply(PreviewModel.transfers.map { .transfer(transfer: $0) } + [.queueChanged])
        case .remoteDenied:
            node.screens.withLock { $0.errors["check"] = .Denied }
        case .remoteTooOld:
            node.screens.withLock { $0.errors["check"] = .Unsupported }
        case .commandsOff:
            node.screens.withLock { $0.errors["deck"] = .Denied }
        case .noDeck: model.edit { $0.deck = nil }
        case .bigDeck: model.edit { $0.deck = PreviewScreens.bigDeck }
        case .locked:
            model.edit {
                $0.deckState?.locked = true
                $0.features += [Feature(id: "device.unlock_from_phone", status: .available), Feature(id: "device.unlock", status: .available)]
            }
        case .removed: model.edit { $0.removedByPeer = true }
        case .noWifi: model.localNetwork = .noWifi
        case .muted: model.edit { $0.deckState?.muted = true }
        case .twoPlayers:
            model.edit {
                $0.players.append(MediaPlayer(
                    id: "player", app: "Browser", title: "A talk about bees", artist: nil, album: nil, playing: false,
                    duration: nil, position: nil, actions: [.play], artKey: nil, art: nil
                ))
            }
        case .nothingOffered:
            model.edit {
                $0.features = []
                $0.capabilities = []
                $0.players = []
            }
        case .outputs, .outputsRefused, .outputsOld:
            node.screens.withLock {
                $0.outputs = PreviewScreens.severalOutputs
                if state == .outputsRefused { $0.errors["output"] = .Internal(reason: "refused") }
            }
            model.edit {
                $0.deckState = PreviewScreens.deckState(with: PreviewScreens.severalOutputs)
                if state == .outputsOld { $0.capabilities.remove("pc.audio.outputs") }
            }
        case .gamepadDriver:
            node.screens.withLock { $0.errors["plug"] = .Unsupported }
        case .foldersOff:
            node.screens.withLock { $0.errors["folder"] = .Denied }
        case .noZoom:
            node.screens.withLock { $0.errors["magnify"] = .Unsupported }
        case .screenDenied:
            node.screens.withLock { $0.errors["screen"] = .Denied }
        case .screenFailed:
            node.screens.withLock { $0.errors["screen"] = .NotFound }
        case .screenLocked:
            node.screens.withLock { $0.isCovered = true }
        case .screenAway:
            node.screens.withLock { $0.isNear = false }
        case .bridgeOn: node.screens.withLock { $0.bridge = "on" }
        case .bridgeSetup: node.screens.withLock { $0.bridge = "setup" }
        case .bridgeBlocked: node.screens.withLock { $0.bridge = "blocked" }
        case .backupDone, .backupOff, .backupFull:
            model.access.pretend(.photos, state == .backupFull ? .limited : .allowed)
            let step: PhotoBackupStep = state == .backupDone ? .done : state == .backupOff ? .off : .full
            model.apply([.photoBackup(id: PreviewModel.studio, backup: PreviewModel.backup(step, held: state == .backupFull ? 3 : 0))])
        case .deskTasks:
            let store = DeskTaskStore.shared
            store.add("Water the plants")
            store.add("Send the invoice", due: WallTime(.now.addingTimeInterval(1800)))
            store.add("Call the dentist", due: WallTime(.now.addingTimeInterval(90_000)))
            store.add("Book the train")
            if let last = store.tasks.last { store.toggle(last.id) }
        case .deskDue: DeskTaskStore.shared.add("Take the bread out", due: WallTime(.now.addingTimeInterval(-120)), rings: true)
        case .crash, .reports, .reportsOffline, .deskNight, .doorbellOn, .doorbellSetup, .doorbellNoBluetooth: break
        }
    }
}

extension AppModel {
    /// Changes the made-up PC in use.
    fileprivate func edit(_ change: (inout PC) -> Void) {
        var pcs = pcs
        guard !pcs.isEmpty else { return }
        change(&pcs[0])
        show(CoreSnapshot(pcs: pcs))
    }
}

/// What the made-up core has for the screens.
struct PreviewScreens: Sendable {
    var timeline: [TimelineEntry] = []
    var clips: [ClipboardHistoryEntry] = []
    var queue: [FfiQueueItem] = []
    var pictures: [String: Data] = [:]
    var keepsClips = true
    /// What each call was, for tests that look at them.
    var calls: [String] = []
    var errors: [String: NectarlinkError] = [:]
    /// The PC's screen shows its lock screen.
    var isCovered = false
    /// It's on this iPhone's network. Nil: not known yet.
    var isNear: Bool? = true
    /// The PC isn't there: what's written waits for it.
    var isAway = false
    /// How often the page looked whether it is.
    var looks = 0
    /// How its Bluetooth connection to this iPhone stands.
    var bridge = "off"
    /// Where it can play, as it tells while someone looks.
    var outputs: [PcOutput] = []
    /// The video file it offers.
    var movie = Data()

    mutating func fill() {
        let now = Date.now
        func ago(_ hours: Double) -> Date { now.addingTimeInterval(-hours * 3600) }
        timeline = [
            Self.note("n3", "Bring the blue folder on Friday", incoming: true, at: ago(0.2)),
            Self.entry(9, .clip, "Meeting moved to 15:30", at: ago(0.5), incoming: true, ref: "c1"),
            Self.entry(8, .clip, "Passw0rd!2026", at: ago(1), incoming: true, ref: "c2"),
            Self.entry(7, .link, "nectarlink.org", at: ago(2), incoming: true, target: "https://nectarlink.org"),
            Self.entry(6, .file, "Holiday photos.zip", at: ago(3), incoming: false, size: 48_200_000),
            Self.note("n2", "The Wi-Fi password is on the fridge", incoming: false, at: ago(26)),
            Self.entry(5, .photo, "IMG_2041.heic", at: ago(27), incoming: false, size: 3_100_000),
            Self.entry(4, .clip, "image", at: ago(28), incoming: true, detail: "image/png", ref: "c3"),
            Self.note("n1", "Notes typed here show on both screens.", incoming: false, at: ago(50)),
            Self.entry(3, .file, "Quarterly report with a rather long name, final version.pdf", at: ago(51), incoming: true, size: 820_000),
        ]
        clips = [
            Self.clip("c0", "14 Honey Lane, Beetown", at: ago(30), pinned: true),
            Self.clip("c1", "Meeting moved to 15:30", at: ago(0.5)),
            Self.clip("c2", "Passw0rd!2026", at: ago(1)),
            Self.clip("c3", "", at: ago(28), kind: .image),
        ]
        pictures["c3"] = Self.picture
    }

    /// One of them can't be set from here, as many displays.
    static let severalOutputs = [
        PcOutput(id: "display", name: "LG ULTRAWIDE (HDMI)", isDefault: false, volume: nil, muted: nil),
        PcOutput(id: "headphones", name: "Headphones", isDefault: false, volume: 65, muted: true),
        PcOutput(id: "speakers", name: "Speakers", isDefault: true, volume: 40, muted: false),
    ]

    static func deckState(with outputs: [PcOutput]) -> DeckState {
        DeckState(
            playing: true, volume: 40, muted: false, micMuted: false,
            outputDevices: outputs.map { AudioOutputDevice(id: $0.id, name: $0.name, isDefault: $0.isDefault) },
            togglesOn: [], wifi: true, bluetooth: true, locked: false
        )
    }

    static func entry(
        _ id: Int64, _ kind: TimelineKind, _ title: String, at date: Date, incoming: Bool, detail: String = "", target: String = "",
        size: UInt64 = 0, ref: String? = nil
    ) -> TimelineEntry {
        TimelineEntry(
            id: id, kind: kind, deviceId: PreviewModel.studio, deviceName: "Studio PC", incoming: incoming,
            timestamp: Int64(date.timeIntervalSince1970), title: title, detail: detail, target: target, sizeBytes: size,
            durationSecs: 0, refId: ref, clipAvailable: ref != nil && kind == .clip, imageDataUrl: nil
        )
    }

    static func note(_ id: String, _ text: String, incoming: Bool, at date: Date, target: String = "") -> TimelineEntry {
        entry(Int64(date.timeIntervalSince1970), .message, "", at: date, incoming: incoming, detail: text, target: target, ref: "chat:\(id)")
    }

    static var waitingNotes: [TimelineEntry] {
        [
            note("w3", "And the charger, please", incoming: false, at: .now.addingTimeInterval(-60), target: "waiting"),
            note("w2", "Bring the blue folder on Friday", incoming: false, at: .now.addingTimeInterval(-300), target: "failed"),
            note("w1", "Did you get the tickets?", incoming: true, at: .now.addingTimeInterval(-900)),
        ]
    }

    static var waitingFiles: [FfiQueueItem] {
        let soon = Int64(Date.now.timeIntervalSince1970 * 1000)
        var several = item("w-files", 1, .files, "Garden 1.heic", .waiting, files: 3)
        several.createdAt = soon - 30_000
        several.bytesTotal = 9_300_000
        several.files = (1...3).map { file("Garden \($0).heic", size: 3_100_000) }
        var begun = item("w-begun", 2, .files, "Report.pdf", .waiting, files: 2)
        begun.createdAt = soon - 20_000
        begun.started = true
        begun.files = [file("Report.pdf", size: 820_000), file("Notes.txt", size: 2_000)]
        return [several, begun]
    }

    static func file(_ name: String, size: UInt64) -> FfiQueueFile {
        FfiQueueFile(path: "", uri: nil, name: name, folder: nil, size: size, mtimeMs: 0, staged: false)
    }

    static func clip(_ id: String, _ text: String, at date: Date, kind: ClipboardItemKind = .text, pinned: Bool = false) -> ClipboardHistoryEntry {
        ClipboardHistoryEntry(
            id: id, kind: kind, text: text, mime: kind == .image ? "image/png" : nil, deviceName: "Studio PC", incoming: true,
            timestamp: Int64(date.timeIntervalSince1970), pinned: pinned
        )
    }

    /// A small landscape, drawn here.
    static let picture: Data = {
        let size = CGSize(width: 320, height: 180)
        return UIGraphicsImageRenderer(size: size).pngData { context in
            UIColor.systemOrange.setFill()
            context.fill(CGRect(origin: .zero, size: size))
            UIColor.systemBrown.setFill()
            context.cgContext.fillEllipse(in: CGRect(x: 40, y: 90, width: 260, height: 180))
        }
    }()

    static var waiting: [FfiQueueItem] {
        [
            item("q1", 1, .clipboard, "Meeting moved to 15:30", .waiting),
            item("3", 2, .files, "Photo.heic", .waiting, files: 1),
            item("q3", 3, .files, "Scan.pdf", .failed(error: "Not enough storage space on receiving device"), files: 3),
            item("q4", 4, .link, "https://nectarlink.org", .expired(error: "Expired (waited more than 14 days)")),
        ]
    }

    static func item(_ id: String, _ seq: Int64, _ kind: FfiQueueKind, _ title: String, _ status: FfiQueueStatus, files: UInt32 = 0) -> FfiQueueItem {
        FfiQueueItem(
            id: id, seq: seq, deviceId: PreviewModel.studio, deviceName: "Studio PC", kind: kind, status: status, createdAt: 0,
            expiresAt: 0, attempts: 0, title: title, detail: "", bytesTotal: 1_000, bytesDone: 0, filesTotal: files, filesDone: 0, files: []
        )
    }

    static var bigDeck: DeckLayout {
        let kinds: [(String, String, String)] = [
            ("Play / pause", "play", "media_play_pause"), ("Previous", "skip_previous", "media_previous"), ("Next", "skip_next", "media_next"),
            ("Volume down", "volume_down", "volume_down"), ("Volume up", "volume_up", "volume_up"), ("Mute audio", "volume_off", "volume_mute"),
            ("Mic mute", "mic", "mic_mute"), ("Show desktop", "desktop", "show_desktop"), ("Switch window", "switch_window", "switch_window"),
            ("Screenshot", "screenshot", "screenshot"), ("Lock PC", "lock", "lock_pc"), ("Backup", "terminal", "run_command"),
            ("Shut down", "power", "shut_down_pc"),
        ]
        let main = DeckPage(id: "main", name: "Main", tiles: kinds.enumerated().map { index, tile in
            DeckTile(id: "t\(index)", label: tile.0, icon: tile.1, color: "amber", kind: tile.2, image: nil)
        })
        let work = DeckPage(id: "work", name: "Work", tiles: [
            DeckTile(id: "w1", label: "Focus lights", icon: "bolt", color: "teal", kind: "toggle", image: nil),
            DeckTile(id: "w2", label: "Open the project board", icon: "globe", color: "blue", kind: "open_url", image: nil),
        ])
        return DeckLayout(pages: [main, work])
    }
}

/// A report service that isn't there.
private struct PreviewReports: ReportService {
    let states: Set<ScreenStates.State>

    init(_ states: Set<ScreenStates.State>) { self.states = states }

    func guessArea() async -> String? { nil }

    func prepare(_ draft: ReportDraft, facts: ReportFacts) async -> String {
        """
        NectarLink report 1
        area: \((draft.area ?? .other).name)
        just now: \(draft.justNow)

        \(draft.text)

        [Phone] NectarLink 0.1.8 · iOS 27.2 · iPhone18,3
        [PC] Windows
        """
    }

    func send() async -> ReportOutcome {
        try? await Task.sleep(for: .milliseconds(300))
        return states.contains(.reportsOffline) ? .later : .filed(issue: 1234)
    }

    func conversations() async -> [ReportConversation] {
        guard !states.isDisjoint(with: [.reports, .reportsOffline]) else { return [] }
        let now = UInt64(Date.now.timeIntervalSince1970)
        return [
            ReportConversation(rid: "a", issue: 1234, at: now - 86_400, closed: false, canReply: true, commentsUrl: "a"),
            ReportConversation(rid: "b", issue: 1201, at: now - 864_000, closed: true, canReply: false, commentsUrl: "b"),
            ReportConversation(rid: "c", issue: nil, at: now - 60, closed: false, canReply: false, commentsUrl: nil),
        ]
    }

    func answers(_ conversation: ReportConversation) async -> [ReportAnswer]? {
        if states.contains(.reportsOffline) { return nil }
        guard conversation.rid == "a" else { return [] }
        return [
            ReportAnswer(who: "team", login: "", text: "Thanks. Does it also happen over a cable?", at: "2026-12-23T10:14:26Z"),
            ReportAnswer(who: "you", login: "", text: "No, only over Wi-Fi.", at: "2026-12-23T11:02:00Z"),
        ]
    }

    func reply(_ rid: String, _ text: String) async -> ReportReplyOutcome { .sent }
    func crash() async -> CrashCard? { states.contains(.crash) ? CrashCard(sig: "x", area: "connection") : nil }
    func crashFix() async -> String? { nil }
    func sendCrash(_ card: CrashCard, facts: ReportFacts) async -> Bool { true }
    func crashAnswered(neverAgain: Bool) async {}
}
#endif
