// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import UIKit

/// The PC in use, what to do with it, and what's going on between the two.
struct HomeScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.reportService) private var reports
    @State private var message: NLMessage?
    @State private var queue: [FfiQueueItem] = []
    @State private var crash = CrashOffer()

    var body: some View {
        NLScreen(String(localized: "home.title", defaultValue: "Home"), large: true) {
            MirrorNotice()
            WebcamNotice()
            SoundNotice()
            HomeNotices()
            if crash.card != nil { CrashCardView(crash: crash) { message = $0 } }
            if let pc = model.pc {
                PCCard(pc: pc)
                // A PC that removed this iPhone takes nothing from it: only pairing again helps.
                if !pc.removedByPeer {
                    SendCard(pc: pc) { message = NLMessage($0) }
                    HomeTiles(pc: pc)
                }
                if pc.isConnected, !pc.players.isEmpty {
                    NLSectionTitle(String(localized: "home.playing", defaultValue: "Playing on your PC"))
                    NowPlaying(pc: pc, isCompact: true)
                }
                ActivitySection(queue: queue)
                RecentSection()
            } else if [.idle, .running].contains(model.status) {
                // In every other state the notice above says what to do first.
                NoPCHome()
            }
        }
        .toolbar { PCSwitchItem() }
        .refreshable { await model.perform { await $0.refresh() } }
        .nlToast($message)
        .onAppear { ChatMove.shared.attach(model) }
        .task { await crash.look(reports) }
        .task(id: model.queueRevision) {
            guard let items = try? await model.attempt({ try $0.sendQueue(peerId: nil) }), !Task.isCancelled else { return }
            queue = items
        }
    }
}

/// What stops everything, over all else: no network, no permission, a core that didn't start.
private struct HomeNotices: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router

    var body: some View {
        switch model.status {
        case .failed:
            NLNotice(
                String(localized: "home.start_failed", defaultValue: "NectarLink couldn't start. Close it and open it again, or report the problem."),
                kind: .error, button: String(localized: "home.report", defaultValue: "Report the problem")
            ) { router.open(.report) }
            .accessibilityIdentifier("home.start_failed")
        case .needsPairingAgain:
            NLNotice(
                String(localized: "home.pair_again", defaultValue: "This iPhone needs to pair again. For your safety, its keys didn't come along from the old one."),
                kind: .warning, button: String(localized: "pc.pair", defaultValue: "Pair a PC")
            ) { router.sheet = .pair }
            .accessibilityIdentifier("home.pair_again")
        case .waitingForUnlock:
            NLNotice(String(localized: "home.locked", defaultValue: "Unlock your iPhone once so NectarLink can read its keys."), kind: .info)
        case .idle, .starting, .running:
            if !model.pcs.isEmpty { network }
        }
    }

    @ViewBuilder private var network: some View {
        switch model.localNetwork {
        case .ok: EmptyView()
        case .refused:
            NLNotice(
                String(localized: "home.network_refused", defaultValue: "NectarLink can't see your network. In Settings, turn on Local Network for NectarLink."),
                kind: .warning, button: String(localized: "settings.open_ios", defaultValue: "Open Settings")
            ) { PhoneSettings.open() }
            .accessibilityIdentifier("home.network_refused")
        case .noWifi:
            // On mobile data a PC may still be reached: only one that isn't is worth a line.
            if model.pc?.isConnected != true {
                NLNotice(String(localized: "home.no_wifi", defaultValue: "Your iPhone isn't on Wi-Fi. Connect it to the same network as your PC."), kind: .info)
                    .accessibilityIdentifier("home.no_wifi")
            }
        }
    }
}

@MainActor
enum PhoneSettings {
    static func open() { open(UIApplication.openSettingsURLString) }
    static func openNotifications() { open(UIApplication.openNotificationSettingsURLString) }

    private static func open(_ address: String) {
        if let url = URL(string: address) { UIApplication.shared.open(url) }
    }
}

/// The PC in use: its name, system, state and battery.
private struct PCCard: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var isWaking = false

    var body: some View {
        let ink = theme.ink(.hero)
        NLCard(.hero) {
            Button {
                if model.pcs.count > 1 { router.sheet = .pcPicker } else { router.open(.pc(pc.id)) }
            } label: {
                HStack(alignment: .top, spacing: NLSpace.sm) {
                    // The largest text needs the whole width for its words.
                    if !typeSize.isAccessibilitySize { NLIconView(pc.kind == .laptop ? .laptop : .pc, .large) }
                    VStack(alignment: .leading, spacing: NLSpace.xxs) {
                        NLText(pc.name, .title, isName: true)
                        NLText(pc.systemName, .callout, isName: true).foregroundStyle(ink.secondary)
                        NLWrap(spacing: NLSpace.sm) {
                            NLStateLine(state, detail: pc.route?.relayed == true ? String(localized: "pc.over_internet", defaultValue: "over the internet") : nil)
                            if pc.isConnected, let battery = pc.battery { NLBattery(level: Int(battery.level), charging: battery.charging) }
                        }
                        .padding(.top, 2)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    NLIconView(model.pcs.count > 1 ? .choose : .forward, .small).foregroundStyle(ink.secondary)
                }
                .contentShape(.rect)
                .opacity(state == .offline ? 0.72 : 1)
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("home.pc")
            trouble
        }
        .nlAnimation(.standard, value: pc.connection)
        .contextMenu {
            Button(String(localized: "home.pc_page", defaultValue: "About this PC"), systemImage: NLIcon.about.systemName) { router.open(.pc(pc.id)) }
            if model.pcs.count > 1 {
                Button(String(localized: "home.choose_pc", defaultValue: "Choose another PC"), systemImage: NLIcon.choose.systemName) { router.sheet = .pcPicker }
            }
            Button(String(localized: "pc.pair_another", defaultValue: "Pair another PC"), systemImage: NLIcon.pair.systemName) { router.sheet = .pair }
        }
    }

    private var state: NLLinkState {
        switch pc.connection {
        case .connected: .connected
        case .connecting: .connecting
        case .offline: .offline
        }
    }

    @ViewBuilder private var trouble: some View {
        if pc.removedByPeer {
            line(String(localized: "home.removed", defaultValue: "\(pc.name) removed this iPhone. Pair it again to use it."))
            NLButton(String(localized: "home.pair_it_again", defaultValue: "Pair again"), size: .compact) { router.sheet = .pair }
        } else if pc.needsUpdate {
            line(String(localized: "pc.too_old", defaultValue: "Update NectarLink on \(pc.name), then try again."))
                .accessibilityIdentifier("home.too_old")
            NLButton(String(localized: "pc.try_again", defaultValue: "Try again"), size: .compact) { Task { await model.reconnect(pc) } }
        } else if state == .offline {
            line(String(localized: "home.offline", defaultValue: "\(pc.name) is offline. What you send waits until it's back."))
                .accessibilityIdentifier("home.offline")
            NLWrap { offlineButtons }
        }
    }

    @ViewBuilder private var offlineButtons: some View {
        // Without the network nothing reaches it.
        if pc.canWake, model.localNetwork == .ok {
            NLButton(String(localized: "pc.wake", defaultValue: "Wake"), icon: .wake, kind: .secondary, size: .compact, isLoading: isWaking) {
                isWaking = true
                Task {
                    await model.wake(pc.id)
                    // It takes a PC a while to start: the button rests meanwhile.
                    try? await Task.sleep(for: .seconds(4))
                    isWaking = false
                }
            }
            .accessibilityIdentifier("home.wake")
        }
        if pc.reconnect {
            NLButton(String(localized: "home.fix", defaultValue: "Fix connection"), icon: .doctor, kind: .secondary, size: .compact) { router.open(.doctor) }
                .accessibilityIdentifier("home.fix")
        } else {
            NLButton(String(localized: "pc.reconnect", defaultValue: "Reconnect"), kind: .secondary, size: .compact) { Task { await model.reconnect(pc) } }
        }
    }

    private func line(_ text: String) -> some View { NLText(text, .callout) }
}

extension PC {
    /// It streams its screen to a phone (Windows and Linux).
    var showsItsScreen: Bool { offers("mirror.capture") }

    var route: Route? {
        if case let .connected(route) = connection { route } else { nil }
    }
}

/// Sending: what was copied, files, photos.
private struct SendCard: View {
    let pc: PC
    let say: (String) -> Void
    @Environment(Router.self) private var router

    var body: some View {
        VStack(spacing: 0) {
            PasteCard(pc: pc, say: say)
            NLDivider().padding(.horizontal, NLSpace.md)
            NLWrap(.fills) { buttons }
                .padding(NLSpace.md)
        }
        .nlCardBackground()
    }

    @ViewBuilder private var buttons: some View {
        NLButton(String(localized: "home.send_files", defaultValue: "Send files"), icon: .files, kind: .secondary, fills: true) { router.sheet = .sendFiles }
            .accessibilityIdentifier("home.send_files")
        NLButton(String(localized: "home.send_photos", defaultValue: "Send photos"), icon: .photos, kind: .secondary, fills: true) { router.sheet = .sendPhotos }
            .accessibilityIdentifier("home.send_photos")
    }
}

private struct HomeTiles: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @State private var isLocking = false
    @State private var lockFailed = false

    var body: some View {
        NLTileGrid {
            tile("remote", String(localized: "remote.title", defaultValue: "Remote"), .remote, needsPC: true) { router.jump(to: .remote) }
            tile("deck", String(localized: "deck.title", defaultValue: "Deck"), .deck) { router.open(.deck(pc.id)) }
            tile("scan", String(localized: "home.scan", defaultValue: "Scan"), .scan) { router.sheet = .scan }
            if pc.canBeUnlocked {
                tile("unlock", PC.unlockTitle, .unlock) { Task { await model.unlock(pc.id) } }
            } else if PowerAction.lock.isOffered(by: pc) || !pc.isConnected {
                NLTile(PowerAction.lock.title, icon: .lock, state: !pc.isConnected ? .unavailable : isLocking ? .loading : lockFailed ? .failed : .normal) { lock() }
                    .accessibilityIdentifier("home.tile.lock")
            }
            if pc.offers(CapabilityID.storageRead) {
                tile("pcfiles", PCFilesWords.title, .folder, needsPC: true) { router.open(.pcFiles(pc: pc.id, path: "")) }
            }
            tile("chat", String(localized: "chat.title", defaultValue: "Chat"), .chat) { router.open(.chat(pc.id)) }
            if pc.showsItsScreen {
                tile("screen", ScreenWords.title, .pcScreen, needsPC: true) { router.viewer = ScreenRequest(pc: pc.id) }
            }
            tile("controls", String(localized: "home.controls", defaultValue: "Controls"), .volume, needsPC: true) { router.open(.pcControls(pc.id)) }
            if pc.offers("camera.virtual") {
                tile("webcam", WebcamScreen.title, .webcam, needsPC: true) { router.open(.webcam(pc.id)) }
            }
            if pc.offers("mic.listen") || pc.offers("pc.audio") {
                tile("sound", SoundScreen.title, .mic, needsPC: true) { router.open(.sound(pc.id)) }
            }
            // Records without the PC too.
            if pc.offers("recorder") { tile("recorder", RecorderScreen.title, .recording) { router.open(.recorder(pc.id)) } }
            tile("desk", String(localized: "desk.title", defaultValue: "Desk clock"), .deskClock) { router.showsDesk = true }
        }
        .sensoryFeedback(.success, trigger: isLocking) { was, isNow in was && !isNow && !lockFailed }
    }

    private func tile(_ id: String, _ title: String, _ icon: NLIcon, needsPC: Bool = false, action: @escaping () -> Void) -> some View {
        NLTile(title, icon: icon, state: needsPC && !pc.isConnected ? .unavailable : .normal, action: action)
            .accessibilityIdentifier("home.tile.\(id)")
    }

    private func lock() {
        isLocking = true
        lockFailed = false
        let id = pc.id
        Task {
            lockFailed = await model.perform(pc: id) { try await PowerAction.lock.run($0, id) } == nil
            isLocking = false
            guard lockFailed else { return }
            try? await Task.sleep(for: .seconds(3))
            lockFailed = false
        }
    }
}

/// Home before anything is paired: what to do, and what it's good for.
private struct NoPCHome: View {
    @Environment(Router.self) private var router
    @Environment(\.openURL) private var openURL
    @State private var showsWhatItCanDo = false

    var body: some View {
        NLCard(.hero) {
            NLEmpty(
                String(localized: "home.no_pc", defaultValue: "Pair your PC to start."),
                message: String(localized: "home.no_pc_why", defaultValue: "Your iPhone and your PC, linked directly. No account, no cloud."),
                icon: .pc
            ) {
                NLButton(String(localized: "pc.pair", defaultValue: "Pair a PC"), icon: .pair, fills: true) { router.sheet = .pair }
                    .accessibilityIdentifier("home.pair")
                NLButton(String(localized: "home.get_pc_app", defaultValue: "Get NectarLink for your PC"), kind: .secondary, fills: true) { openURL(WebPages.home) }
                NLButton(String(localized: "home.what_it_does", defaultValue: "What it can do"), kind: .plain) { showsWhatItCanDo = true }
                    .accessibilityIdentifier("home.what_it_does")
            }
        }
        .sheet(isPresented: $showsWhatItCanDo) { WhatItCanDo() }
    }
}

struct WhatItCanDo: View {
    var body: some View {
        NLSheet(String(localized: "home.what_it_does", defaultValue: "What it can do"), height: .full) {
            NLSection {
                NLRow(String(localized: "can.send", defaultValue: "Send photos, files and links"), subtitle: String(localized: "can.send_how", defaultValue: "From any app, at full size. Big ones go on when you leave."), icon: .send)
                NLRow(String(localized: "can.clipboard", defaultValue: "Copy here, paste there"), subtitle: String(localized: "can.clipboard_how", defaultValue: "One tap sends what you copied. What you copy on the PC arrives when you open the app."), icon: .clipboard)
                NLRow(String(localized: "can.remote", defaultValue: "Control your PC"), subtitle: String(localized: "can.remote_how", defaultValue: "Touchpad, keyboard, slides, and a Deck of buttons you make yourself."), icon: .remote)
                NLRow(String(localized: "can.power", defaultValue: "Lock, wake or shut it down"), subtitle: String(localized: "can.power_how", defaultValue: "Its sound and music too. Also from Control Center."), icon: .lock)
                NLRow(String(localized: "can.scan", defaultValue: "Scan paper to it"), subtitle: String(localized: "can.scan_how", defaultValue: "All pages in one PDF."), icon: .scan)
            }
            NLSection(String(localized: "can.not_title", defaultValue: "What iPhone doesn't allow")) {
                NLRow(String(localized: "can.not_background", defaultValue: "Staying connected in the background"), subtitle: String(localized: "can.not_background_how", defaultValue: "iPhone pauses the app when you leave it. Your PC keeps what it sends until you're back: files for two weeks, copied text for a day."), icon: .sleep)
            }
        }
    }
}

/// Pages of ours outside the app.
enum WebPages {
    static let home = URL(string: "https://nectarlink.org")!
    static let privacy = URL(string: "https://nectarlink.org/privacy")!
}

// MARK: - What's going on

/// Transfers under way and what waits to be sent.
private struct ActivitySection: View {
    let queue: [FfiQueueItem]
    @Environment(AppModel.self) private var model
    @State private var showsAll = false

    private static let shownAtFirst = 4

    var body: some View {
        let list = HomeActivity.list(transfers: model.transfers, queue: queue)
        Group {
            if !list.isEmpty {
                NLSection(String(localized: "home.on_its_way", defaultValue: "On its way")) {
                    ForEach(showsAll ? list : Array(list.prefix(Self.shownAtFirst))) { item in ActivityRow(item: item) }
                    if list.count > Self.shownAtFirst, !showsAll {
                        NLRow(String(localized: "home.show_more", defaultValue: "Show \(list.count - Self.shownAtFirst) more")) { showsAll = true }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("home.activity")
            }
        }
        .nlAnimation(.standard, value: list.map(\.id))
    }
}

private struct ActivityRow: View {
    let item: HomeActivity
    @Environment(AppModel.self) private var model

    var body: some View {
        let pc = model.pc(item.pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
        switch item {
        case let .transfer(transfer): row(transfer, pc)
        case let .waiting(waiting): row(waiting, pc)
        }
    }

    private static var cancel: String { String(localized: "transfer.cancel", defaultValue: "Cancel") }

    @ViewBuilder
    private func row(_ transfer: Transfer, _ pc: String) -> some View {
        let id = transfer.id
        let center = TransferCenter.shared
        let amount = TransferWords.progress(done: Int64(clamping: transfer.done), of: Int64(clamping: transfer.total))
        let isPaused = transfer.status == .paused
        let stoppedByPhone = center.paused.contains(id)
        let detail: String = switch transfer.status {
        case _ where stoppedByPhone: TransferWords.pausedNotice
        case .running: "\(TransferWords.heading(incoming: transfer.direction == .incoming, pc: pc)) · \(amount)"
        case .paused: String(localized: "transfer.paused", defaultValue: "Paused · \(amount)")
        case .waiting where transfer.reading != nil: String(localized: "transfer.preparing", defaultValue: "Getting ready")
        default: String(localized: "transfer.waiting", defaultValue: "Waiting for \(pc).")
        }
        let button: (icon: NLIcon, label: String) = isPaused
            ? (icon: .play, label: String(localized: "transfer.resume", defaultValue: "Go on with \(transfer.shownName)"))
            : (icon: .pause, label: String(localized: "transfer.pause", defaultValue: "Pause \(transfer.shownName)"))
        VStack(alignment: .leading, spacing: 0) {
            NLProgressRow(
                transfer.shownName, detail: detail, icon: transfer.direction == .outgoing ? .send : .receive,
                value: transfer.fraction, state: isPaused || stoppedByPhone ? .paused : .running,
                button: button
            ) {
                run { if isPaused { $0.resumeTransfer(transferId: id) } else { $0.pauseTransfer(transferId: id) } }
            }
            if center.canKeepGoing(transfer) {
                KeepGoing(transfer: transfer, center: center)
                    .padding(.horizontal, NLSpace.md)
                    .padding(.bottom, NLSpace.sm)
            }
        }
        .contextMenu {
            Button(Self.cancel, systemImage: NLIcon.close.systemName, role: .destructive) { run { $0.cancelTransfer(transferId: id) } }
        }
        .accessibilityAction(named: Self.cancel) { run { $0.cancelTransfer(transferId: id) } }
    }

    @ViewBuilder
    private func row(_ item: FfiQueueItem, _ pc: String) -> some View {
        let id = item.id
        let problem: String? = switch item.status {
        case .waiting, .sending: nil
        case let .failed(why): QueueWords.reason(why, pc: pc)
        case let .expired(why): QueueWords.reason(why, pc: pc)
        }
        let title = QueueWords.title(item)
        let dismiss = String(localized: "transfer.dismiss", defaultValue: "Take off the list")
        let button: (icon: NLIcon, label: String) = problem == nil
            ? (icon: .close, label: String(localized: "transfer.cancel_named", defaultValue: "Cancel \(title)"))
            : (icon: .retry, label: String(localized: "transfer.retry", defaultValue: "Try again"))
        NLProgressRow(
            title, detail: problem ?? String(localized: "transfer.waiting", defaultValue: "Waiting for \(pc)."),
            icon: QueueWords.icon(item.kind), value: 0, state: problem == nil ? .paused : .failed,
            button: button
        ) {
            run { if problem == nil { _ = try $0.cancelQueueItem(id: id) } else { _ = try $0.retryQueueItem(id: id) } }
        }
        .contextMenu {
            Button(problem == nil ? Self.cancel : dismiss, systemImage: NLIcon.close.systemName, role: .destructive) { run { _ = try $0.cancelQueueItem(id: id) } }
        }
        .accessibilityAction(named: problem == nil ? Self.cancel : dismiss) {
            run { _ = try $0.cancelQueueItem(id: id) }
        }
    }

    private func run(_ work: @escaping @Sendable (NectarlinkNode) throws -> Void) {
        let pc = item.pc
        Task { await model.perform(pc: pc) { try work($0) } }
    }
}

/// The core's fixed words about the send queue, in the iPhone's language.
enum QueueWords {
    static func title(_ item: FfiQueueItem) -> String {
        switch item.kind {
        case .clipboardImage: return String(localized: "queue.picture", defaultValue: "Copied picture")
        case .clipboard where SecretText.looksSecret(item.title): return HistoryText.hidden
        case .files where item.filesTotal > 1:
            return TransferWords.title(names: item.files.map(\.name), files: Int(item.filesTotal))
        default:
            return item.title.isEmpty ? String(localized: "queue.something", defaultValue: "Something to send") : item.title
        }
    }

    static func icon(_ kind: FfiQueueKind) -> NLIcon {
        switch kind {
        case .clipboard, .clipboardImage: .clipboard
        case .link: .link
        case .folder: .folder
        case .recording: .recording
        case .files, .handoffDocument, .taskNotify, .cameraRequest: .send
        }
    }

    /// Why it wasn't sent.
    static func reason(_ why: FfiNotSent, pc: String) -> String {
        switch why {
        case .refused: TransferWords.failure("denied", incoming: false, pc: pc)
        case .sharingOff: String(localized: "transfer.failed_off_here", defaultValue: "Files are turned off for \(pc).")
        case .unreachable: TransferWords.failure("unreachable", incoming: false, pc: pc)
        case .peerFull: TransferWords.failure("noSpace", incoming: false, pc: pc)
        case .interrupted: TransferWords.failure("interrupted", incoming: false, pc: pc)
        case .damaged: TransferWords.failure("integrity", incoming: false, pc: pc)
        case .fileChanged: String(localized: "transfer.failed_changed", defaultValue: "The file changed before it was sent. Send it again.")
        case .fileGone, .fileUnreadable, .filesUnreadable, .shareAgain:
            String(localized: "transfer.failed_gone", defaultValue: "The file can't be opened any more.")
        case .noRoomToKeep: String(localized: "send.no_space", defaultValue: "Not enough space on this iPhone to get them ready.")
        case .noAnswer: String(localized: "queue.no_answer", defaultValue: "Sent, but \(pc) didn't answer.")
        case .expiredRequest, .expiredDay, .expiredWeek, .expiredTwoWeeks:
            String(localized: "transfer.failed_expired", defaultValue: "It waited too long for \(pc) and was dropped.")
        case .gaveUp, .pausedOlder, .failed: TransferWords.failure("other", incoming: false, pc: pc)
        }
    }
}

/// The last three things from the Timeline, and the ways to the rest.
private struct RecentSection: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @State private var entries: [TimelineEntry] = []

    var body: some View {
        NLSection(String(localized: "home.recent", defaultValue: "Lately")) {
            ForEach(entries, id: \.id) { entry in
                let isConcealed = entry.looksSecret
                Button { router.open(entry.kind == .message ? .chat(entry.deviceId) : .timeline) } label: {
                    HistoryRow(
                        icon: entry.icon, title: isConcealed ? HistoryText.hidden : entry.shownTitle,
                        meta: entry.meta(dayShown: false, concealed: false), titleLines: 1
                    )
                    .padding(.horizontal, NLSpace.md)
                    .padding(.vertical, NLSpace.sm)
                }
                .buttonStyle(NLRowStyle())
            }
            NLRow("Timeline", icon: .timeline, accessory: .forward) { router.open(.timeline) }
                .accessibilityIdentifier("home.timeline")
            NLRow(String(localized: "clipboard.title", defaultValue: "Clipboard history"), icon: .clipboard, accessory: .forward) { router.open(.clipboard) }
                .accessibilityIdentifier("home.clipboard")
            NLRow(String(localized: "home.received", defaultValue: "Received files"), icon: .receive, accessory: .forward) { router.open(.received) }
                .accessibilityIdentifier("home.received")
        }
        .task(id: model.timelineRevision) {
            let page = try? await model.attempt { try $0.timelinePage(kind: nil, deviceId: nil, search: nil, offset: 0, limit: 3) }
            guard let page, !Task.isCancelled else { return }
            entries = page.items
        }
    }
}

// MARK: - Choosing a PC

struct PCPicker: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NLSheet(String(localized: "picker.title", defaultValue: "Your PCs")) {
            NLSection {
                ForEach(model.pcs) { pc in
                    NLRow(
                        pc.name, subtitle: "\(pc.systemName) · \(pc.stateText)", icon: pc.kind == .laptop ? .laptop : .pc,
                        accessory: .selected(pc.id == model.pc?.id)
                    ) {
                        model.select(pc.id)
                        dismiss()
                    }
                    .accessibilityIdentifier("picker.\(pc.id)")
                }
            }
        } actions: {
            NLButton(String(localized: "pc.pair_another", defaultValue: "Pair another PC"), icon: .pair, kind: .secondary, fills: true) { router.sheet = .pair }
        }
    }
}

extension PC {
    var stateText: String {
        switch connection {
        case .connected: NLLinkState.connected.text
        case .connecting: NLLinkState.connecting.text
        case .offline: NLLinkState.offline.text
        }
    }
}
