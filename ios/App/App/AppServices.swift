// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import BackgroundTasks
import Contacts
import Foundation
import LocalAuthentication
import NectarlinkCore
import NectarlinkShared
import os
import Synchronization
import UIKit
import WidgetKit

/// Puts the app together: the model, the core's life, discovery, and what goes between them.
@MainActor
final class AppServices {
    let model: AppModel
    let router = Router()
    let lifecycle: NodeLifecycle
    let pairing: PairingFlow
    let doorbell: Doorbell

    private let ringer = Ringer()
    private let tasks = TaskActivities()
    private let photos: PhotoLibrary
    private let book = ContactBook()
    private var photoChanges: PhotoChanges?
    private var catchUp: [PCAccess.Thing: Task<Void, Never>] = [:]
    /// Photos up to here were offered to the PCs.
    private var photosSeen = Date.now
    private let snapshots: SnapshotWriter
    /// Calls into the core about what Bonjour finds, in order and off the main thread.
    private let sightings = DispatchQueue(label: "app.nectarlink.sightings")
    private let notes = NotesBox()
    private var discovery: Discovery?
    private let announcer = Announcer()
    /// Tells the PCs when something changes in a folder they look at.
    private let folderWatch = FolderWatch()
    private var networkWatch: NetworkWatch?
    private var networks = NetworkWatch.Networks(local: true, interfaces: [])
    private var networkRefused = false
    private var refusalCheck: Task<Void, Never>?
    private var observers: [any NSObjectProtocol] = []
    private var wasActive = false
    private let launched = ContinuousClock.now
    private let isPreview: Bool
    private static let log = Logger(subsystem: "app.nectarlink", category: "app")

    /// What only the main actor knows, for a report asked for on another thread.
    private final class NotesBox: Sendable {
        let value = Mutex(PhoneReport.Notes())
    }

    /// The app as it is.
    convenience init() {
        let folders = Folders.standard
        do {
            try folders.prepare()
        } catch {
            // The start fails with it, and says so on the screen.
            Self.log.error("can't make the app's folders: \(error.localizedDescription, privacy: .public)")
        }
        self.init(model: AppModel(), folders: folders, isPreview: false)
        startWatching()
    }

    #if DEBUG
    /// Made-up states for previews and UI tests: no core, no network, no files.
    convenience init(preview state: PreviewModel.State) {
        let folder = URL.temporaryDirectory.appending(path: "preview", directoryHint: .isDirectory)
        self.init(model: PreviewModel.make(state), folders: Folders(data: folder, received: folder, diagnostics: folder), isPreview: true)
        // What the made-up core sends, the pairing screen hears too.
        model.observe { [weak self] event in self?.pairing.note(event) }
        PreviewModel.prepare(pairing, router, state)
        // The lifecycle found no keys here and said "idle": back to what this state is about.
        switch state {
        case .needsPairingAgain: model.setStatus(.needsPairingAgain)
        case .startFailed: model.setStatus(.failed)
        case .locked: model.setStatus(.waitingForUnlock)
        default: break
        }
        TransferCenter.shared.attach(model, router: router) {}
        // A PC that copies for as long as the test looks.
        model.backup.attach(pcs: { [model] in model.pcs }, ask: { [model] pc in
            await model.apply([.photoBackup(id: pc, backup: PreviewModel.backup(.copying, left: 12))])
        })
        model.observe { [model] in model.backup.note($0) }
        FilesPreview.prepare(model, router)
        MirrorPreview.prepare(model, router)
        CapturePreview.prepare(model, router)
        model.shareKeys = .preview()
        WebcamPreview.prepare(model, router)
        SoundPreview.prepare(model, router)
    }
    #endif

    private init(model: AppModel, folders: Folders, isPreview: Bool) {
        self.model = model
        self.isPreview = isPreview
        let defaults = model.defaults
        let vault = KeyVault(data: folders.data)
        let desk = model.unlockDesk, arrivals = model.arrivals, notifier = model.notifier
        let access = model.access
        let ringer = ringer, notes = notes, book = book, tasks = tasks
        let backup = model.backup
        let photos = PhotoLibrary(
            exports: .temporaryDirectory.appending(path: "photos", directoryHint: .isDirectory),
            fetched: { fraction in Task { @MainActor in backup.fetched(fraction) } }
        )
        self.photos = photos
        // `UserDefaults` may be read on any thread, only its type doesn't say so.
        nonisolated(unsafe) let sharedDefaults = defaults

        let platform = IOSPlatform(
            screens: .init(
                ring: { on in
                    Task {
                        if on {
                            await ringer.start { Task { @MainActor in await model.stopRinging() } }
                        } else {
                            await ringer.stop()
                        }
                    }
                },
                link: { pc, url in
                    let name = Self.name(of: pc, in: model)
                    let arrival = Arrival(id: "link:\(pc):\(url.absoluteString)", pc: pc, pcName: name, kind: .link(url))
                    arrivals.add(arrival)
                    Self.notify(notifier, arrival, opens: .link(url))
                },
                task: { pc, task in
                    let name = Self.name(of: pc, in: model)
                    let arrival = Arrival(id: "task:\(pc):\(task.id)", pc: pc, pcName: name, kind: .task(task))
                    tasks.note(task, from: pc, named: name)
                    // Without a code, watching was called off.
                    guard !task.active, task.exitCode != nil else { return }
                    arrivals.add(arrival)
                    Self.notify(notifier, arrival, opens: .home)
                },
                // A backup says so itself.
                photosAskedFor: { if !backup.isActive { access.photosWereAskedFor() } },
                mirrorAskedFor: { MirrorCenter.shared.requested($0) },
                mirrorStopped: { await MirrorCenter.shared.stopRequested(by: $0, run: $1) },
                wholePictureAskedFor: { pc in Task { @MainActor in MirrorCenter.shared.wholePictureRequested(by: pc) } },
                captureAskedFor: { CaptureCenter.shared.asked($0) },
                captureCancelled: { CaptureCenter.shared.cancelled(by: $0, id: $1) },
                webcamAskedFor: { WebcamCenter.shared.requested($0) },
                webcamStopped: { await WebcamCenter.shared.stopRequested(by: $0) },
                micAskedFor: { SoundCenter.shared.mic.requested(by: $0) },
                micStopped: { SoundCenter.shared.mic.stopRequested(by: $0) },
                webcamPictureAskedFor: { WebcamCenter.shared.wholePictureRequested(by: $0) },
                watch: { [router] pc, player, title, file in
                    let offer = WatchOffer(pc: pc, pcName: Self.name(of: pc, in: model), player: player, title: title, file: file)
                    // Somebody just asked for it at the PC: it opens, unless that would close something here.
                    if UIApplication.shared.applicationState == .active, router.isClear {
                        router.watch = offer
                        return
                    }
                    let arrival = Arrival(id: offer.id, pc: pc, pcName: offer.pcName, kind: .watch(offer))
                    arrivals.add(arrival)
                    Self.notify(notifier, arrival, opens: .home)
                }
            ),
            unlock: UnlockKeys(
                chip: SecureEnclaveChip(),
                records: UnlockRecords(file: folders.data.appending(path: "unlock-keys.json", directoryHint: .notDirectory)),
                prompter: UnlockPrompter(desk: desk)
            ),
            photos: photos,
            book: book,
            isShared: { PCAccess.isShared($0, in: sharedDefaults) },
            openFile: { [recordings = RecordingStore.shared.folder] address in
                if address.hasPrefix(SharedFolders.scheme + ":") { return SharedFolders.shared.open(address) }
                return RecordingFiles.open(address, in: recordings) ?? OutgoingSources.shared.open(address)
            },
            facts: { PhoneReport.make(notes.value.withLock { $0 }) }
        )

        let start: @Sendable (EventBridge, Bool) async throws -> NectarlinkNode = { bridge, asleep in
            let (name, mobileData, system) = await MainActor.run {
                (model.deviceName, model.usesMobileData, UIDevice.current.systemVersion)
            }
            notes.value.withLock { $0.system = system }
            initLogging(
                filter: "info,iroh=warn,iroh::net_report=error",
                diagDir: folders.diagnostics.path(percentEncoded: false),
                dataDir: folders.data.path(percentEncoded: false),
                version: ThisDevice.appVersion
            )
            let seed = try vault.installSeed()
            let info = await ThisDevice.info(name: name, installID: installIdFrom(platformId: seed))
            return try NectarlinkNode.start(
                options: NodeOptions(
                    dataDir: folders.data.path(percentEncoded: false),
                    device: info,
                    appVersion: ThisDevice.appVersion,
                    power: .notApplicable,
                    awayMode: mobileData,
                    downloadsDir: folders.received.path(percentEncoded: false),
                    // Files stay where they arrive here, so no room is needed for a second copy.
                    copiedOnFrom: "",
                    usbPort: nil,
                    capabilities: Self.capabilities(sharedDefaults),
                    lanDiscovery: false,
                    asleep: asleep
                ),
                platform: platform,
                keyProtector: KeychainKeyProtector(store: vault.store),
                listener: bridge
            )
        }
        let engine = NodeLifecycle.Engine(
            start: { try await start($0, false) },
            startAsleep: { try await start($0, true) },
            setKeyAside: { try setDeviceKeyAside(dataDir: folders.data.path(percentEncoded: false)) }
        )
        let life = NodeLifecycle(model: model, vault: vault, engine: engine, defaults: defaults)
        lifecycle = life
        #if DEBUG
        let pretended = isPreview ? ScreenStates.doorbell : nil
        #else
        let pretended: Doorbell? = nil
        #endif
        doorbell = pretended ?? Doorbell(
            records: DoorbellRecords(file: folders.data.appending(path: "doorbell.json", directoryHint: .notDirectory)),
            radio: AccessoryRadio()
        )
        snapshots = SnapshotWriter(file: isPreview ? nil : AppGroup.snapshot) {
            Task { @MainActor in
                ControlCenter.shared.reloadAllControls()
                WidgetCenter.shared.reloadAllTimelines()
            }
        }
        #if DEBUG
        if isPreview {
            pairing = PairingFlow(model: model, mayStart: { model.node != nil }, start: { model.startPreview() })
            return
        }
        #endif
        pairing = PairingFlow(model: model, mayStart: { life.mayStart }, start: { try await life.begin() })
    }

    /// Whether this iPhone has Face ID or Touch ID, set up or not.
    nonisolated static var hasBiometrics: Bool {
        let context = LAContext()
        _ = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
        return context.biometryType != .none
    }

    nonisolated private static func capabilities(_ defaults: UserDefaults) -> [String] {
        IOSCapabilities.now(
            canUnlock: hasBiometrics,
            photos: PCAccess.isShared(.photos, in: defaults),
            contacts: PCAccess.isShared(.contacts, in: defaults),
            screen: IOSCapabilities.showsScreen,
            camera: CaptureCamera.hasCamera
        )
    }

    private static func name(of pc: String, in model: AppModel) -> String {
        model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
    }

    /// On screen the app's own banner says it.
    private static func notify(_ notifier: Notifier, _ arrival: Arrival, opens target: Notifier.Target) {
        guard UIApplication.shared.applicationState != .active else { return }
        notifier.post(id: arrival.id, title: arrival.pcName, body: arrival.text, opens: target)
    }

    // MARK: Running

    private func startWatching() {
        model.pcsChanged = { [weak self] in self?.writeSnapshot() }
        model.appearanceChanged = { WidgetCenter.shared.reloadAllTimelines() }
        model.observe { [weak self] event in self?.note(event) }
        let transfers = TransferCenter.shared, lifecycle = lifecycle
        transfers.attach(model, router: router) { lifecycle.workEnded() }
        let mirror = MirrorCenter.shared
        let backup = model.backup
        lifecycle.holdsNodeAwake = {
            transfers.holdsNodeAwake || mirror.holdsNodeAwake || WebcamCenter.shared.holdsNodeAwake || SoundCenter.shared.holdsNodeAwake
                || WatchWindow.isOpen || backup.holdsNodeAwake
        }
        backup.attach(
            pcs: { [model] in model.pcs }, ask: { [model] pc in try await model.attempt { try await $0.photoBackupNow(peer: pc) } },
            workBegan: { await lifecycle.workBegan() }, workEnded: { lifecycle.workEnded() }
        )
        backup.planChanged = { [weak self] in self?.planBackup() }
        mirror.attach(
            model, openScreen: { [router] in router.sheet = .showScreen($0) },
            notify: { [notifier = model.notifier] pc, title, text in notifier.post(id: "mirror:\(pc)", title: title, body: text, opens: .home) },
            workEnded: { lifecycle.workEnded() }
        )
        CaptureCenter.shared.attach(
            model, transfers: transfers, isCameraTaken: { WebcamCenter.shared.holdsNodeAwake },
            openScreen: { [router] in
                guard router.isClear || router.sheet == .capture else { return false }
                router.sheet = .capture
                return true
            },
            announce: { [weak self] request, isNew in self?.announce(request, isNew: isNew) }
        )
        WebcamCenter.shared.attach(
            model, ask: { [weak self] in self?.asked(.webcamRequest, "webcam:\($0.pc)", by: $0.pc, page: .webcam($0.pc), opens: .webcam($0.pc)) },
            askIsOver: { [weak self] in self?.questionIsOver("webcam:\($0)") }, workEnded: { lifecycle.workEnded() }
        )
        SoundCenter.shared.attach(
            model, ask: { [weak self] in self?.asked(.micRequest, "mic:\($0)", by: $0, page: .sound($0), opens: .sound($0)) },
            askIsOver: { [weak self] in self?.questionIsOver("mic:\($0)") },
            stopped: { [model] pc, why in
                guard UIApplication.shared.applicationState != .active else { return }
                model.notifier.post(id: "mic:off", title: Self.name(of: pc, in: model), body: why, opens: .sound(pc))
            },
            workEnded: { lifecycle.workEnded() }
        )
        let keys = ShareKeyKeeper(defaults: model.defaults, core: .init(
            takes: { [model] pc in try await model.attempt { try $0.takesShareKey(id: pc) } },
            set: { [model] pc, half in try await model.attempt { try await $0.setShareKey(id: pc, publicHalf: half) } },
            addresses: { [model] pc in (try? await model.attempt { try $0.shareAddresses(id: pc) }) ?? [] },
            makeSecret: { ShareKey.generate().secret() },
            publicHalf: { try ShareKey.fromSecret(secret: $0).publicHalf() }
        ))
        keys.changed = { [weak self] in self?.writeSnapshot() }
        model.shareKeys = keys
        PCActionRunner(model: model).activate()
        PCActionDesk.ended = { WidgetCenter.shared.reloadAllTimelines() }
        attachDoorbell()
        model.access.changed = { [weak self] in self?.accessChanged() }
        lifecycle.onAwake = { [weak self] node in self?.awake(node) }
        lifecycle.onVisit = { [weak self] begins in
            if begins { self?.discovery?.start() } else { self?.discovery?.stop() }
        }
        lifecycle.onAsleep = { [weak self] in
            // While the PCs are still there: from now on the widgets count from this moment.
            self?.writeSnapshot(anyway: true)
            self?.tasks.fallAsleep()
            self?.discovery?.stop()
            self?.announcer.announce(nil)
            self?.folderWatch.stop()
        }
        model.unlockDesk.keyGone = { [weak self] pcName, loss in
            let text = switch loss {
            case .changed:
                String(localized: "unlock.key_changed", defaultValue: "Face ID or Touch ID changed. Turn on Unlock again on \(pcName).")
            case .missing:
                String(localized: "unlock.key_missing", defaultValue: "This iPhone can't unlock \(pcName) any more. Turn on Unlock again there.")
            }
            self?.model.lastError = Problem(text)
        }
        model.unlockDesk.notify = { [weak self] question in
            self?.model.notifier.post(
                id: "unlock:\(question.pc)",
                title: question.pcName,
                body: String(localized: "unlock.notification", defaultValue: "Open NectarLink to unlock \(question.pcName)."),
                opens: .home
            )
        }
        model.notifier.opened = { [weak self] target in self?.open(target) }

        // Through the main queue and not a task each: these must stay in order.
        discovery = Discovery { [weak self] event in
            DispatchQueue.main.async { self?.found(event) }
        }
        networkWatch = NetworkWatch { [weak self] networks in
            DispatchQueue.main.async { self?.moved(to: networks) }
        }
        let photos = photos, start = Date.now
        Task.detached(priority: .background) { photos.clearExports(before: start) }
        UIDevice.current.isBatteryMonitoringEnabled = true
        let center = NotificationCenter.default
        for name in [UIDevice.batteryLevelDidChangeNotification, UIDevice.batteryStateDidChangeNotification, .NSProcessInfoPowerStateDidChange] {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.reportBattery() }
            })
        }
        observers.append(center.addObserver(forName: .CNContactStoreDidChange, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.changed(.contacts) }
        })
        observers.append(center.addObserver(
            forName: UIApplication.protectedDataDidBecomeAvailableNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.lifecycle.unlocked()
                self?.doorbell.activate()
                // What was shared can't be read while the iPhone is locked.
                Task { await TransferCenter.shared.takeOutbox() }
            }
        })
    }

    /// The doorbell reaches into the rest of the app only here.
    private func attachDoorbell() {
        let model = model, lifecycle = lifecycle
        // What comes in a visit is shown the usual way, which looks at this first.
        Task { await model.notifier.refresh() }
        doorbell.surroundings = .init(
            askForKey: { pc in try await model.attempt { try await $0.doorbellSetup(id: pc) } },
            end: { pc in _ = try? await model.attempt { try await $0.endDoorbell(id: pc) } },
            visit: { try await lifecycle.visit($0) },
            notify: { id, name, text in
                Task {
                    // Not looked at yet in an app that Bluetooth started.
                    await model.notifier.refresh()
                    model.notifier.post(id: id, title: name, body: text, opens: .home)
                }
            },
            isOnScreen: { UIApplication.shared.applicationState == .active }
        )
    }

    /// The scene came or went.
    func scene(isActive: Bool, isBackground: Bool) {
        guard !isPreview else { return }
        if isBackground {
            planBackup()
            WebcamCenter.shared.left()
            lifecycle.disappeared()
            return
        }
        WebcamCenter.shared.cameBack()
        lifecycle.appeared()
        guard isActive else { return }
        doorbell.appeared()
        wasActive = true
        Task {
            // Changed in Settings meanwhile, perhaps.
            await model.notifier.refresh()
            model.access.refresh()
            noteFacts()
        }
        // "Local Network" may have been turned on: only looking again tells.
        if networkRefused, model.node != nil { discovery?.start() }
    }

    // MARK: Photo backup

    /// Asks iOS for time while the iPhone charges, if a PC backs up its photos.
    private func planBackup() {
        let backup = model.backup
        let isWanted = backup.runsWhileCharging && backup.isUsed && model.access.isShared(.photos)
        BackupTask.plan(after: isWanted ? backup.restAfter : nil)
    }

    /// iOS gave the app time while the iPhone charges.
    func backUp(_ task: BGProcessingTask) {
        let backup = model.backup
        guard !isPreview, backup.runsWhileCharging, model.access.isShared(.photos) else {
            task.setTaskCompleted(success: true)
            return
        }
        // iOS says nowhere on which thread it calls this.
        task.expirationHandler = { @Sendable in Task { @MainActor in backup.stop() } }
        Task {
            let isThrough = await backup.backUpWhileCharging()
            planBackup()
            task.setTaskCompleted(success: isThrough)
        }
    }

    /// A link opened the app.
    func opened(_ url: URL) {
        if let link = AppLink(url) {
            show(link)
            return
        }
        guard let link = PairingLink(url.absoluteString) else { return }
        let atStart = !wasActive || launched.duration(to: .now) < .seconds(2)
        guard LinkInbox(defaults: model.defaults).take(link, atStart: atStart) else {
            Self.log.notice("an old pairing link came again: left alone")
            return
        }
        guard router.sheet != .pairFromLink(link) else { return }
        router.sheet = .pairFromLink(link)
    }

    /// A widget was tapped.
    private func show(_ link: AppLink) {
        switch link {
        case .deck(let pc):
            guard model.pc(pc) != nil else { return router.jump(to: .home) }
            router.jump(to: .home, .deck(pc))
        case .pc(let pc):
            model.select(pc)
            router.jump(to: .home)
        case .pair:
            if model.pcs.isEmpty, model.welcomeSeen, router.sheet == nil { router.sheet = .pair }
        }
    }

    private func open(_ target: Notifier.Target) {
        switch target {
        case .link(let url):
            model.arrivals.items.filter { $0.kind == .link(url) }.forEach { model.arrivals.dismiss($0.id) }
            UIApplication.shared.open(url)
        case .chat(let pc): router.jump(to: .home, .chat(pc))
        case .webcam(let pc): router.jump(to: .home, .webcam(pc))
        case .sound(let pc): router.jump(to: .home, .sound(pc))
        case .received: router.jump(to: .home, .received)
        case .capture:
            guard case .asked = CaptureCenter.shared.phase else { return router.jump(to: .home) }
            router.sheet = .capture
            CaptureCenter.shared.open()
        case .home: router.jump(to: .home)
        }
    }

    /// A PC asked for a photo while something else was open here, or the app wasn't on screen.
    private func announce(_ request: CaptureRequest, isNew: Bool) {
        let id = "capture:\(request.pc)"
        guard isNew else {
            model.arrivals.dismiss(id)
            model.notifier.withdraw(id: id)
            return
        }
        let arrival = Arrival(id: id, pc: request.pc, pcName: Self.name(of: request.pc, in: model), kind: .capture(request))
        model.arrivals.add(arrival)
        Self.notify(model.notifier, arrival, opens: .capture)
    }

    /// A PC asks for the camera or the microphone: the page with the question opens, unless that
    /// would close something here.
    private func asked(_ kind: Arrival.Kind, _ id: String, by pc: String, page: Router.Destination, opens target: Notifier.Target) {
        if UIApplication.shared.applicationState == .active, router.isClear {
            if router.path.last != page { router.open(page) }
            return
        }
        let arrival = Arrival(id: id, pc: pc, pcName: Self.name(of: pc, in: model), kind: kind)
        model.arrivals.add(arrival)
        Self.notify(model.notifier, arrival, opens: target)
    }

    private func questionIsOver(_ id: String) {
        model.arrivals.dismiss(id)
        model.notifier.withdraw(id: id)
    }

    private func awake(_ node: NectarlinkNode) {
        discovery?.start()
        announce()
        let local = networks.local
        Task.detached { node.setLocalNetwork(available: local) }
        reportBattery()
        writeSnapshot()
        TransferCenter.shared.nodeStarted()
        folderWatch.start(node)
    }

    /// Asks the core what to show of this iPhone on the network now. There's something only
    /// while the pairing screen lets PCs in.
    private func announce() {
        guard let node = model.node else { return }
        let announcer = announcer
        // In line with the other calls about Bonjour, so an old answer never comes last.
        sightings.async { announcer.announce(node.bonjourAnnouncement()) }
    }

    private func note(_ event: Event) {
        pairing.note(event)
        model.backup.note(event)
        switch event {
        case .lanAnnouncementChanged: announce()
        case .doorbellEnded(let pc): doorbell.ended(pc)
        case .transfer(let transfer): TransferCenter.shared.apply(transfer)
        case .queueChanged, .queueDroppedOnUnpair: TransferCenter.shared.queueChanged()
        case .diagLogAsked(let pc):
            let arrival = Arrival(id: "log:\(pc)", pc: pc, pcName: Self.name(of: pc, in: model), kind: .logRequest)
            model.arrivals.add(arrival)
            Self.notify(model.notifier, arrival, opens: .home)
        case .storageRequested(let pc):
            let arrival = Arrival(id: "folders:\(pc)", pc: pc, pcName: Self.name(of: pc, in: model), kind: .foldersRequest)
            model.arrivals.add(arrival)
            Self.notify(model.notifier, arrival, opens: .home)
        case .permissionAsked(let pc, let what):
            guard let thing = PCAccess.Thing.allCases.first(where: { what == "permission:\($0.rawValue)" }),
                  !model.access.isShared(thing) else { return }
            let arrival = Arrival(
                id: "access:\(thing.rawValue):\(pc)", pc: pc, pcName: Self.name(of: pc, in: model), kind: .accessRequest(thing)
            )
            model.arrivals.add(arrival)
            Self.notify(model.notifier, arrival, opens: .home)
        case .linkChanged(let pc, let link):
            if case .online = link {
                tasks.connected(pc)
                TransferCenter.shared.connected(pc)
                model.shareKeys?.connected(pc)
            } else {
                tasks.disconnected(pc)
            }
        case .capabilities(let pc, _):
            // Updated, perhaps, and takes the share sheet's key now, or no more.
            if model.pc(pc)?.isConnected == true { model.shareKeys?.connected(pc) }
        case .deviceRemoved(let pc):
            doorbell.ended(pc)
            tasks.forget(pc)
            model.shareKeys?.unpaired(pc)
        case .chatReceived(let pc, let id, let text):
            // Also with the app woken by its doorbell, or open somewhere else in it.
            guard !(UIApplication.shared.applicationState == .active && router.shows(.chat(pc))) else { return }
            model.notifier.post(id: Notifier.chatPrefix + id, title: Self.name(of: pc, in: model), body: text, opens: .chat(pc))
        case .chatChanged(let pc, let id, let text):
            let note = Notifier.chatPrefix + id
            guard let text else { return model.notifier.withdraw(id: note) }
            model.notifier.change(id: note, title: Self.name(of: pc, in: model), body: text, opens: .chat(pc))
        case .otherPhoneInUse(let pc, let isCamera):
            if isCamera {
                Task { await WebcamCenter.shared.otherPhoneIsOn(pc) }
            } else {
                SoundCenter.shared.mic.otherPhoneIsOn(pc)
            }
        default: break
        }
    }

    // MARK: Photos and contacts for PCs

    /// Turned on or off here, or allowed or not in Settings: the PCs hear what there is now.
    private func accessChanged() {
        if model.access.isShared(.photos) {
            if photoChanges == nil {
                photosSeen = .now
                photoChanges = PhotoChanges { [weak self] in Task { @MainActor in self?.changed(.photos) } }
            }
        } else {
            photoChanges = nil
        }
        book.forget()
        guard let node = model.node else { return }
        nonisolated(unsafe) let defaults = model.defaults
        // The core sends nothing when the list is the one it had.
        Task.detached { await node.updatePower(power: .notApplicable, capabilities: Self.capabilities(defaults)) }
    }

    /// Changes come in bursts: one message to the PCs a moment after the last.
    private func changed(_ thing: PCAccess.Thing) {
        if thing == .contacts { book.forget() }
        catchUp[thing]?.cancel()
        catchUp[thing] = Task {
            guard (try? await Task.sleep(for: .seconds(1))) != nil, model.access.isShared(thing), let node = model.node else { return }
            switch thing {
            case .contacts: await node.contactsChanged()
            case .photos:
                await node.photosChanged()
                await offerNewPhotos(node)
            }
        }
    }

    /// A PC that's connected offers a photo that was just taken right away.
    private func offerNewPhotos(_ node: NectarlinkNode) async {
        guard model.pcs.contains(where: \.isConnected) else { return }
        let photos = photos, since = photosSeen
        photosSeen = .now
        await Task.detached {
            for photo in photos.new(since: since, limit: 3) { try? await node.photoTaken(photo: photo) }
        }.value
    }

    // MARK: Network

    private func moved(to new: NetworkWatch.Networks) {
        guard new != networks else { return }
        networks = new
        showNetwork()
        guard let node = model.node else { return }
        Task.detached {
            node.setLocalNetwork(available: new.local)
            await node.networkChanged()
        }
        discovery?.start()
    }

    private func found(_ event: Discovery.Event) {
        switch event {
        case .seen(let pc):
            model.setNearby(model.nearbyIDs.union([Discovery.deviceID(pc.id)]))
            guard let node = model.node else { return }
            sightings.async { node.lanPeerSeen(id: pc.id, addresses: pc.addresses, port: pc.port, name: pc.name) }
        case .lost(let id):
            model.setNearby(model.nearbyIDs.subtracting([Discovery.deviceID(id)]))
            guard let node = model.node else { return }
            sightings.async { node.lanPeerLost(id: id) }
        case .access(true):
            refusalCheck?.cancel()
            networkRefused = false
            showNetwork()
        case .access(false):
            // Also what Bonjour says while iOS still asks the user. Its question covers the
            // app, which isn't active then: only a no that lasts on screen is one.
            refusalCheck?.cancel()
            refusalCheck = Task {
                guard (try? await Task.sleep(for: .seconds(1))) != nil else { return }
                while UIApplication.shared.applicationState != .active {
                    guard (try? await Task.sleep(for: .milliseconds(500))) != nil else { return }
                }
                networkRefused = true
                showNetwork()
            }
        }
    }

    private func showNetwork() {
        model.localNetwork = networks.local ? (networkRefused ? .refused : .ok) : .noWifi
        noteFacts()
    }

    // MARK: Told to others

    private func reportBattery() {
        guard let node = model.node else { return }
        let device = UIDevice.current
        guard device.batteryLevel >= 0 else { return }
        let battery = Battery(
            level: UInt8((device.batteryLevel * 100).rounded()),
            charging: device.batteryState == .charging || device.batteryState == .full,
            plugged: nil,
            saver: ProcessInfo.processInfo.isLowPowerModeEnabled
        )
        Task.detached { await node.updateBattery(battery: battery) }
    }

    private func writeSnapshot(anyway: Bool = false) {
        let snapshot = Snapshot(
            pcs: model.pcs.map { pc in
                var known = Snapshot.PC(pc)
                known.addresses = model.shareKeys?.ready[pc.id]
                return known
            },
            selected: model.pc?.id,
            connectedOnce: model.defaults.bool(forKey: NodeLifecycle.connectedOnceKey) || model.pcs.contains(where: \.isConnected)
        )
        Task { await snapshots.write(snapshot, anyway: anyway) }
    }

    private func noteFacts() {
        let localNetwork = model.localNetwork, notifications = model.notifier.permission
        let refresh = UIApplication.shared.backgroundRefreshStatus == .available
        notes.value.withLock {
            $0.localNetwork = localNetwork
            $0.notifications = notifications
            $0.backgroundRefresh = refresh
        }
    }
}
