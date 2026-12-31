// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// A PC that asked for a picture.
private final class AskingNode: NectarlinkNode, @unchecked Sendable {
    struct Result: Equatable, Sendable {
        var request: String
        var mode: String
        var name: String
        var bytes: Int
    }

    let results = Mutex<[Result]>([])
    let answers = Mutex<[String]>([])
    let files = Mutex<[String]>([])
    let refusal = Mutex<NectarlinkError?>(nil)

    convenience init() { self.init(noHandle: .init()) }

    override func sendCameraCaptureResult(
        pcId: String, requestId: String, mode: String, fileName: String, mime: String, width: UInt32, height: UInt32, data: Data
    ) async throws {
        if let error = refusal.withLock({ $0 }) { throw error }
        results.withLock { $0.append(Result(request: requestId, mode: mode, name: fileName, bytes: data.count)) }
    }

    override func cancelCameraCapture(peerId: String, requestId: String, reason: String?) async throws {
        answers.withLock { $0.append("\(requestId) \(reason ?? "")") }
    }

    override func sendFiles(id: String, files: [FileToSend]) async throws -> String {
        self.files.withLock { $0 += files.map { if case .uri(let name, _, _) = $0 { name } else { "a path!" } } }
        return UUID().uuidString
    }
}

@MainActor
@Suite("Capture")
struct CaptureCenterTests {
    @MainActor final class World {
        var camera: CaptureCenter.Camera = .allowed
        var isOnScreen = true
        /// Something else is open that the camera's page would close.
        var isBusy = false
        var isWebcam = false
        var opened = 0
        var announced: [String] = []
    }

    private let node = AskingNode()
    private let model = makeModel()
    private let world = World()
    private let center: CaptureCenter
    private let folder: URL

    init() throws {
        let world = world
        folder = try temporaryFolder()
        model.preview(node, pcs: [PC(id: "pc", name: "Studio PC", connection: .connected(.init())), PC(id: "other", name: "Laptop")])
        center = CaptureCenter(camera: { world.camera }, isOnScreen: { world.isOnScreen }, patience: .milliseconds(200))
        let transfers = TransferCenter(
            sources: OutgoingSources(root: folder.appending(path: "Outgoing")), outbox: nil,
            received: ReceivedStore(root: folder.appending(path: "Received"), notes: folder.appending(path: "received.json")),
            defaults: UserDefaults(suiteName: "test-\(UUID().uuidString)") ?? .standard, makeRun: { FakeRun() }, isOnScreen: { true }, notify: { _, _ in }
        )
        transfers.attach(model, router: Router()) {}
        center.attach(model, transfers: transfers, isCameraTaken: { world.isWebcam }, openScreen: {
            guard !world.isBusy else { return false }
            world.opened += 1
            return true
        }, announce: { request, isNew in world.announced.append("\(isNew ? "+" : "-")\(request.id)") })
    }

    private func request(_ id: String = "1", pc: String = "pc", scan: Bool = false) -> CaptureRequest { CaptureRequest(pc: pc, id: id, isScan: scan) }

    private func picture(_ bytes: Int = 5) -> CapturedPicture {
        CapturedPicture(name: "Photo.jpg", data: Data(count: bytes), width: 4, height: 3)
    }

    private func pages() throws -> CapturedPicture.Pages {
        let document = folder.appending(path: "\(UUID().uuidString).pdf")
        try Data("pages".utf8).write(to: document)
        return .init(document: document, name: "Scan.pdf", count: 3)
    }

    private func wait(_ what: Comment, _ done: () -> Bool) async throws {
        // Long: a simulator that just started can take seconds for a file.
        let end = ContinuousClock.now + .seconds(20)
        while ContinuousClock.now < end {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(done(), what)
    }

    @Test func theCameraOpensAtOnceAndThePictureGoesBackWithItsRequest() async throws {
        center.asked(request())
        #expect(center.phase == .camera(request()) && world.opened == 1)
        await center.take(picture())
        #expect(center.phase == .sent(request(), pages: nil))
        #expect(node.results.withLock { $0 } == [.init(request: "1", mode: "photo", name: "Photo.jpg", bytes: 5)])
        // It was answered: closing the page says nothing more.
        center.decline()
        #expect(center.phase == .idle)
        try await Task.sleep(for: .milliseconds(50))
        #expect(node.answers.withLock { $0.isEmpty })
    }

    @Test func aScanOfSeveralPagesIsAPictureAndAFile() async throws {
        center.asked(request(scan: true))
        var scan = picture()
        scan.pages = try pages()
        await center.take(scan)
        #expect(center.phase == .sent(request(scan: true), pages: 3))
        #expect(node.results.withLock { $0.first?.mode } == "scan")
        try await wait("all pages follow") { node.files.withLock { $0 } == ["Scan.pdf"] }
    }

    @Test func whatIsOpenIsntClosedAndTheNoticeOpensTheCamera() {
        world.isBusy = true
        center.asked(request())
        #expect(center.phase == .asked(request()) && world.announced == ["+1"])
        center.open()
        #expect(center.phase == .camera(request()) && world.announced == ["+1", "-1"])
    }

    @Test func offScreenItWaitsButNotForever() async throws {
        world.isOnScreen = false
        center.asked(request())
        #expect(world.opened == 0 && world.announced == ["+1"])
        try await wait("it's over") { center.phase == .idle }
        #expect(world.announced == ["+1", "-1"])
        try await wait("the PC knows") { node.answers.withLock { $0 } == ["1 cancelled"] }
    }

    @Test func anotherPCHearsThatItsBusyAndTheSameOneReplacesItsQuestion() async throws {
        world.isBusy = true
        center.asked(request("1"))
        center.asked(request("2", pc: "other"))
        #expect(center.phase == .asked(request("1")))
        center.asked(request("3"))
        #expect(center.phase == .asked(request("3")) && world.announced == ["+1", "-1", "+3"])
        center.open()
        center.asked(request("4"))
        #expect(center.phase == .camera(request("3")))
        try await wait("both know") { node.answers.withLock { Set($0) } == ["2 busy", "4 busy"] }
    }

    @Test func aWebcamIsntCutOffForAPhoto() async throws {
        world.isWebcam = true
        center.asked(request())
        #expect(center.phase == .idle && world.opened == 0)
        try await wait("the PC knows") { node.answers.withLock { $0 } == ["1 busy"] }
    }

    @Test func withoutTheCameraThePCHearsWhy() async throws {
        world.camera = .refused
        center.asked(request())
        #expect(center.phase == .refused(request()))
        try await wait("the PC knows") { node.answers.withLock { $0 } == ["1 permission_denied"] }
        center.decline()
        #expect(center.phase == .idle)

        world.camera = .undecided
        center.asked(request("2"))
        center.cameraRefused()
        #expect(center.phase == .refused(request("2")))

        world.camera = .missing
        center.decline()
        center.asked(request("3"))
        #expect(center.phase == .idle)
        try await wait("and once more each") { node.answers.withLock { Set($0) } == ["1 permission_denied", "2 permission_denied", "3 permission_denied"] }
    }

    @Test func thePCCanTakeItBack() {
        center.asked(request())
        center.cancelled(by: "other", id: "1")
        center.cancelled(by: "pc", id: "9")
        #expect(center.phase == .camera(request()))
        center.cancelled(by: "pc", id: "1")
        #expect(center.phase == .idle)
        #expect(model.lastError?.text.contains("Studio PC") == true)
    }

    @Test func aPictureThatDidntArriveIsntLost() async throws {
        node.refusal.withLock { $0 = .Offline }
        center.asked(request())
        await center.take(picture())
        guard case .failed(let failed, let why) = center.phase else {
            Issue.record("it should have failed: \(center.phase)")
            return
        }
        #expect(failed == request() && !why.isEmpty)
        // A second question doesn't throw the picture away.
        center.asked(request("2"))
        #expect(center.phase == .failed(request(), why))
        node.refusal.withLock { $0 = nil }
        await center.tryAgain()
        #expect(center.phase == .sent(request(), pages: nil))
    }

    @Test func orItGoesAsAFile() async throws {
        node.refusal.withLock { $0 = .Offline }
        center.asked(request(scan: true))
        var scan = picture()
        let all = try pages()
        scan.pages = all
        await center.take(scan)
        center.sendAsFile()
        #expect(center.phase == .idle)
        // Every page, not only the first.
        try await wait("it's sent") { node.files.withLock { $0 } == ["Scan.pdf"] }
        #expect(!FileManager.default.fileExists(atPath: all.document.path))
    }

    @Test func aPictureNobodyWantsLeavesNothing() async throws {
        node.refusal.withLock { $0 = .Offline }
        center.asked(request(scan: true))
        var scan = picture()
        let all = try pages()
        scan.pages = all
        await center.take(scan)
        center.decline()
        #expect(center.phase == .idle && !FileManager.default.fileExists(atPath: all.document.path))
    }
}
