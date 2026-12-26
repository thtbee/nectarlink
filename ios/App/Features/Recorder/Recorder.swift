// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation
import os

/// Records a voice note and sends it to a PC (docs/protocol/recorder.md). It goes on with the
/// app closed and the iPhone locked. Without the PC the recording waits here.
@MainActor
@Observable
final class Recorder {
    enum Phase: Equatable, Sendable {
        case idle
        case starting
        case recording
        case paused
        /// A call has the microphone, or another app took it.
        case interrupted
        /// The file is being made.
        case saving
    }

    private(set) var phase: Phase = .idle
    private(set) var pc: String?
    private(set) var markers: [Recording.Marker] = []
    /// Why the last one ended by itself, or never began.
    private(set) var problem: String?
    /// The user said no to the microphone, now or once: only Settings can change it.
    private(set) var isRefused = false

    var isOn: Bool { phase != .idle }
    var holdsNodeAwake: Bool { isOn }
    var seconds: Double { source.seconds }
    var level: Double { phase == .recording ? source.level : 0 }

    static let mostMarkers = 256
    static let longestLabel = 80

    let store: RecordingStore
    @ObservationIgnored private let source: any RecorderSource
    @ObservationIgnored private let access: @MainActor () async -> Bool
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored private var name: String?
    @ObservationIgnored private var began = Date.now
    /// Handed to the core just now, so a connection that comes back doesn't send it again.
    @ObservationIgnored private var going: Set<UUID> = []
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    init(source: any RecorderSource, store: RecordingStore, access: @escaping @MainActor () async -> Bool = MicCenter.askForMicrophone) {
        self.source = source
        self.store = store
        self.access = access
    }

    func attach(_ model: AppModel, workEnded: @escaping @MainActor () -> Void) {
        self.model = model
        self.workEnded = workEnded
        model.observe { [weak self] in self?.note($0) }
    }

    // MARK: Recording

    func start(for pc: String) async {
        guard phase == .idle else { return }
        phase = .starting
        problem = nil
        isRefused = false
        markers = []
        self.pc = pc
        guard await access() else {
            isRefused = true
            return end(String(localized: "recorder.no_access", defaultValue: "Allow the microphone to record."))
        }
        await store.open()
        do {
            began = .now
            let (name, part) = try store.begin(at: began, for: pc)
            self.name = name
            try source.start(to: part) { [weak self] in self?.heard($0) }
            phase = .recording
        } catch {
            Self.log.error("no recording: \((error as NSError).code, privacy: .public)")
            if let name { store.discard(name) }
            end(String(localized: "recorder.no_microphone", defaultValue: "The microphone isn't available. Another app may be using it."))
        }
    }

    func pause() {
        guard phase == .recording else { return }
        source.pause()
        phase = .paused
    }

    /// After a pause, or a call.
    func goOn() {
        guard phase == .paused || phase == .interrupted, source.goOn() else { return }
        phase = .recording
    }

    func mark(_ label: String = "") {
        guard [.recording, .paused, .interrupted].contains(phase), markers.count < Self.mostMarkers, let name else { return }
        let clean = String(label.trimmingCharacters(in: .whitespacesAndNewlines).filter { !$0.isNewline }.prefix(Self.longestLabel))
        markers.append(.init(atMs: UInt64(max(0, source.seconds) * 1000), label: clean.isEmpty ? nil : clean))
        // On disk at once: iOS may end the app any time.
        store.note(name, pc: pc, markers: markers)
    }

    /// Ends it, makes the file and sends it.
    func stop() async {
        guard [.recording, .paused, .interrupted].contains(phase), let name else { return }
        phase = .saving
        source.stop()
        do {
            let recording = try await store.finish(name, at: began)
            let pc = pc
            end(nil)
            if let pc { await send(recording.id, to: pc) }
        } catch RecordingStore.Failure.noSound {
            end(nil)
        } catch {
            Self.log.error("a recording couldn't be finished: \((error as NSError).code, privacy: .public)")
            end(String(localized: "recorder.not_saved", defaultValue: "The recording couldn't be finished. Make some room on this iPhone: NectarLink tries again the next time it starts."))
        }
    }

    private func heard(_ news: SoundNews) {
        switch news {
        case .interrupted: if phase == .recording { phase = .interrupted }
        case .over(goesOn: true), .reset: if phase == .interrupted || (news == .reset && phase == .recording) { phase = source.goOn() ? .recording : .interrupted }
        case .over, .unplugged: break
        }
    }

    private func end(_ why: String?) {
        problem = why
        name = nil
        markers = []
        phase = .idle
        workEnded()
    }

    // MARK: On its way

    func send(_ id: UUID, to pc: String) async {
        guard let model, let recording = store.items?.first(where: { $0.id == id }), going.insert(id).inserted else { return }
        defer { going.remove(id) }
        let isThere = model.pc(pc)?.isConnected == true
        store.update(id) {
            $0.pc = pc
            $0.transfer = nil
            $0.delivery = isThere ? .sending : .waiting
        }
        let file = FileToSend.uri(name: recording.file, uri: RecordingFiles.address(recording.file), folder: nil)
        let markers = recording.markers.map { RecordingMarker(atMs: $0.atMs, label: $0.label) }
        do {
            let transfer = try await model.attempt { try await $0.sendRecording(id: pc, file: file, markers: markers) }
            store.update(id) { $0.transfer = transfer }
            // It may have moved on before its number was known.
            if let now = model.transfers.first(where: { $0.id == transfer }) { follow(now) }
        } catch NectarlinkError.Offline {
            store.update(id) { $0.delivery = .waiting }
        } catch is AppModel.NotRunning {
            store.update(id) { $0.delivery = .waiting }
        } catch {
            store.update(id) { $0.delivery = if case NectarlinkError.Denied = error { .denied } else { .failed } }
            model.report(error, pc: pc)
        }
    }

    private func note(_ event: Event) {
        switch event {
        case .transfer(let transfer): follow(transfer)
        case .linkChanged(let pc, .online): Task { await sendWaiting(to: pc) }
        default: break
        }
    }

    private func follow(_ transfer: Transfer) {
        guard let recording = store.items?.first(where: { $0.transfer == transfer.id }) else { return }
        let delivery: Recording.Delivery = switch transfer.status {
        case .done: .sent
        case .failed(reason: "denied"): .denied
        case .failed: .failed
        case .cancelled: .no
        case .waiting, .requested, .paused: .waiting
        case .running: .sending
        }
        store.update(recording.id) { $0.delivery = delivery }
    }

    /// The PC is back: what the core didn't take while it was away goes now.
    func sendWaiting(to pc: String) async {
        await store.open()
        let queue = (try? await model?.attempt { try $0.sendQueue(peerId: pc) }) ?? []
        let known = Set(queue.map(\.id)).union(model?.transfers.filter { !$0.isOver }.map(\.id) ?? [])
        for recording in store.items ?? [] where recording.pc == pc && [.waiting, .sending].contains(recording.delivery) {
            if let transfer = recording.transfer, known.contains(transfer) { continue }
            await send(recording.id, to: pc)
        }
    }
}
