// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation
import os

/// A PC asks for a photo or a scan (docs/protocol/v0.md §12).
struct CaptureRequest: Hashable, Sendable {
    var pc: String
    /// The PC's name for it. The picture goes back with it.
    var id: String
    var isScan: Bool
}

/// What was taken, ready to go.
struct CapturedPicture: Equatable, Sendable {
    /// The most a PC takes in one picture (docs/protocol/v0.md §12.2).
    static let maxBytes = 32 * 1024 * 1024

    var name: String
    var data: Data
    var width: Int
    var height: Int
    /// All pages of a scan that has more than one: a PC takes one picture, so they follow as a file.
    var pages: Pages?

    struct Pages: Equatable, Sendable {
        var document: URL
        var name: String
        var count: Int
    }
}

/// Photos and scans a PC asked for: one at a time, from the question to the picture's arrival.
/// Nothing leaves the iPhone before the user took it and said so in Apple's camera.
@MainActor
@Observable
final class CaptureCenter {
    static let shared: CaptureCenter = {
        #if DEBUG
        if let made = CapturePreview.center() { return made }
        #endif
        return CaptureCenter()
    }()

    enum Phase: Equatable, Sendable {
        case idle
        /// A PC asked. The user hasn't opened the camera yet.
        case asked(CaptureRequest)
        case camera(CaptureRequest)
        /// NectarLink may not use the camera.
        case refused(CaptureRequest)
        case sending(CaptureRequest)
        /// The PC has it. `pages` when a scan's pages follow as a file.
        case sent(CaptureRequest, pages: Int?)
        /// The PC didn't get it. The picture is still here.
        case failed(CaptureRequest, String)
    }

    enum Camera: Sendable { case allowed, undecided, refused, missing }

    private(set) var phase: Phase = .idle

    /// How long a question waits for the user. The PC's own user has given up by then.
    static let patience = Duration.seconds(120)

    @ObservationIgnored private let camera: @MainActor () -> Camera
    @ObservationIgnored private let isOnScreen: @MainActor () -> Bool
    @ObservationIgnored private let patience: Duration
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var transfers: TransferCenter?
    /// Shows the camera's page. False when something else is open that this would close.
    @ObservationIgnored private var openScreen: @MainActor () -> Bool = { false }
    /// Something else here uses the camera: it's a PC's webcam now.
    @ObservationIgnored private var isCameraTaken: @MainActor () -> Bool = { false }
    /// Says that a PC asked (true), or that it's over (false).
    @ObservationIgnored private var announce: @MainActor (CaptureRequest, Bool) -> Void = { _, _ in }
    @ObservationIgnored private var expiry: Task<Void, Never>?
    @ObservationIgnored private var picture: CapturedPicture?
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "capture")

    init(
        camera: @escaping @MainActor () -> Camera = { CaptureCamera.now },
        isOnScreen: @escaping @MainActor () -> Bool = { CaptureCamera.isAppOnScreen }, patience: Duration = CaptureCenter.patience
    ) {
        self.camera = camera
        self.isOnScreen = isOnScreen
        self.patience = patience
    }

    func attach(
        _ model: AppModel, transfers: TransferCenter, isCameraTaken: @escaping @MainActor () -> Bool = { false }, openScreen: @escaping @MainActor () -> Bool,
        announce: @escaping @MainActor (CaptureRequest, Bool) -> Void
    ) {
        self.model = model
        self.transfers = transfers
        self.isCameraTaken = isCameraTaken
        self.openScreen = openScreen
        self.announce = announce
    }

    // MARK: From the PC (called by the platform)

    func asked(_ request: CaptureRequest) {
        switch phase {
        case .idle, .sent: break
        case .asked(let now), .refused(let now):
            // The same PC asked anew: its last question counts. Another one has to wait.
            guard now.pc == request.pc else { return tell(request, "busy") }
            if now != request { announce(now, false) }
        case .camera(let now), .sending(let now), .failed(let now, _):
            if now != request { tell(request, "busy") }
            return
        }
        guard camera() != .missing else { return tell(request, "permission_denied") }
        // iOS gives the camera to one at a time, and a call isn't cut off for a photo.
        guard !isCameraTaken() else { return tell(request, "busy") }
        drop()
        phase = .asked(request)
        expiry = Task { [weak self, patience] in
            guard (try? await Task.sleep(for: patience)) != nil else { return }
            self?.expired(request)
        }
        // Its user is waiting at the PC, usually with this iPhone in the other hand.
        if isOnScreen(), openScreen() {
            open()
        } else {
            announce(request, true)
        }
    }

    /// The PC doesn't want it any more.
    func cancelled(by pc: String, id: String) {
        switch phase {
        case .asked(let now) where Self.isMeant(now, pc, id), .refused(let now) where Self.isMeant(now, pc, id): over()
        case .camera(let now) where Self.isMeant(now, pc, id):
            over()
            model?.lastError = Problem(String(localized: "capture.not_needed", defaultValue: "\(name(of: pc)) doesn't need the picture any more."))
        default: break
        }
    }

    private static func isMeant(_ request: CaptureRequest, _ pc: String, _ id: String) -> Bool {
        request.pc == pc && (id.isEmpty || request.id == id)
    }

    // MARK: From the user

    /// Opens the camera for what was asked.
    func open() {
        guard case .asked(let request) = phase else { return }
        expiry?.cancel()
        announce(request, false)
        if camera() == .refused {
            phase = .refused(request)
            // Nobody at the PC should wait for a visit to Settings.
            tell(request, "permission_denied")
        } else {
            phase = .camera(request)
        }
    }

    /// Asked for the camera just now, and the user said no.
    func cameraRefused() {
        guard case .camera(let request) = phase else { return }
        phase = .refused(request)
        tell(request, "permission_denied")
    }

    /// Not now, or the page was closed.
    func decline() {
        switch phase {
        case .asked(let request), .camera(let request), .failed(let request, _): tell(request, "cancelled")
        case .idle, .refused, .sent: break
        case .sending: return
        }
        over()
    }

    /// Taken, and the user wants it sent.
    func take(_ picture: CapturedPicture) async {
        guard case .camera(let request) = phase else { return Self.delete(picture.pages) }
        self.picture = picture
        await send(request)
    }

    func tryAgain() async {
        guard case .failed(let request, _) = phase else { return }
        await send(request)
    }

    /// Sends it as any file, which waits for the PC if it has to.
    func sendAsFile() {
        guard case .failed(let request, _) = phase, let picture, let transfers else { return }
        do {
            let file: (url: URL, name: String)
            if let pages = picture.pages {
                file = (pages.document, pages.name)
            } else {
                let url = FileManager.default.temporaryDirectory.appending(path: "capture-\(UUID().uuidString).jpg")
                try picture.data.write(to: url)
                file = (url, picture.name)
            }
            transfers.send(own: [file], to: request.pc)
        } catch {
            phase = .failed(request, String(localized: "transfer.failed_full_here", defaultValue: "Not enough space on this iPhone."))
            return
        }
        tell(request, "cancelled")
        self.picture = nil
        over()
    }

    // MARK: Inside

    private func send(_ request: CaptureRequest) async {
        guard let picture else { return }
        phase = .sending(request)
        // It may be sent with the app left right after the tap.
        transfers?.hold()
        defer { transfers?.release() }
        do {
            guard let model else { throw AppModel.NotRunning(status: .idle) }
            try await model.attempt { node in
                try await node.sendCameraCaptureResult(
                    pcId: request.pc, requestId: request.id, mode: request.isScan ? "scan" : "photo", fileName: picture.name, mime: "image/jpeg",
                    width: UInt32(clamping: picture.width), height: UInt32(clamping: picture.height), data: picture.data
                )
            }
            if let pages = picture.pages { transfers?.send(own: [(pages.document, pages.name)], to: request.pc) }
            self.picture = nil
            phase = .sent(request, pages: picture.pages?.count)
        } catch {
            Self.log.notice("a picture didn't get to the PC: \(String(describing: type(of: error)), privacy: .public)")
            phase = .failed(request, model?.message(for: error, pc: request.pc) ?? "")
        }
    }

    private func expired(_ request: CaptureRequest) {
        guard phase == .asked(request) else { return }
        tell(request, "cancelled")
        over()
    }

    /// Tells the PC that nothing comes, and why: "busy", "permission_denied" or "cancelled".
    private func tell(_ request: CaptureRequest, _ reason: String) {
        guard let model else { return }
        // The PC may be gone, and then it knows already.
        Task { try? await model.attempt { try await $0.cancelCameraCapture(peerId: request.pc, requestId: request.id, reason: reason) } }
    }

    private func over() {
        if case .asked(let request) = phase { announce(request, false) }
        drop()
        phase = .idle
    }

    /// Forgets what an earlier one left.
    private func drop() {
        expiry?.cancel()
        expiry = nil
        Self.delete(picture?.pages)
        picture = nil
    }

    private static func delete(_ pages: CapturedPicture.Pages?) {
        if let pages { try? FileManager.default.removeItem(at: pages.document) }
    }

    /// How much is on its way.
    var bytes: Int64 { Int64(picture?.data.count ?? 0) }

    func name(of pc: String) -> String {
        model?.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
    }
}
