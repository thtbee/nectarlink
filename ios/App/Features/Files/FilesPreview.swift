// SPDX-License-Identifier: GPL-3.0-or-later
#if DEBUG
import Foundation
import NectarlinkCore
import NectarlinkShared
import SwiftUI
import UIKit

/// Made-up states of the file screens, for previews and UI tests. They're asked for with
/// `-nl-files <state>`, next to `-nl-ui-test connected`. The app you install has none of it.
@MainActor
enum FilesPreview {
    enum State: String, CaseIterable {
        case received
        case receivedEmpty = "received-empty"
        case receiving
        case gathering = "send-gathering"
        case sending = "send-running"
        case sendingPaused = "send-paused"
        case sendWaiting = "send-waiting"
        case sent = "send-done"
        case sendFailed = "send-failed"
        case sendWhich = "send-which"
        case scanReview = "scan-review"
        case scan
        /// Received files, one of them large, and a paired PC the share sheet can read.
        case shareFrom = "share-from"
        /// Takes what the share sheet left, and shows how it's sent.
        case outbox
    }

    nonisolated static func requested(in arguments: [String] = ProcessInfo.processInfo.arguments) -> State? {
        guard let flag = arguments.firstIndex(of: "-nl-files"), arguments.indices.contains(flag + 1) else { return nil }
        return State(rawValue: arguments[flag + 1])
    }

    private static let folder = URL.temporaryDirectory.appending(path: "files-preview", directoryHint: .isDirectory)

    /// iOS always says yes here.
    private final class GrantedRun: ContinuedRun {
        func start(title: String, subtitle: String, ended: @escaping @MainActor (ContinuedRunEnd) -> Void) -> Bool { true }
        func show(title: String, subtitle: String, completed: Int64, of total: Int64) {}
        func finish(success: Bool) {}
    }

    /// The transfer centre of a preview, with folders of its own. None in the real app.
    static func center() -> TransferCenter? {
        guard requested() != nil else { return nil }
        try? FileManager.default.removeItem(at: folder)
        return TransferCenter(
            sources: OutgoingSources(root: folder.appending(path: "Outgoing")),
            outbox: requested() == .outbox ? AppGroup.container.map(Outbox.init(group:)) : nil,
            received: ReceivedStore(root: folder.appending(path: "Received"), notes: folder.appending(path: "received.json")),
            defaults: UserDefaults(suiteName: "app.nectarlink.files-preview") ?? .standard,
            makeRun: { GrantedRun() }, notify: { _, _ in }
        )
    }

    static func prepare(_ model: AppModel, _ router: Router) {
        guard let state = requested(), let pc = model.pc else { return }
        let center = TransferCenter.shared
        switch state {
        case .received:
            fill(center.received)
            router.homePath = [.received]
        case .receivedEmpty:
            router.homePath = [.received]
        case .receiving:
            fill(center.received)
            let transfer = PreviewModel.transfer("big", .incoming, ["Holiday.mov"], total: 2_400_000_000, done: 900_000_000, .running)
            model.apply([.transfer(transfer: transfer)])
            center.apply(transfer)
            router.homePath = [.received]
        case .shareFrom:
            fill(center.received)
            let large = folder.appending(path: "Received/Holiday.mov")
            FileManager.default.createFile(atPath: large.path, contents: nil)
            try? FileHandle(forWritingTo: large).truncate(atOffset: 600_000_000)
            if let place = AppGroup.snapshot {
                let known = Snapshot.PC(id: pc.id, name: pc.name, os: pc.os, link: .connected)
                try? Snapshot(writtenMs: 0, connectedOnce: true, selected: pc.id, pcs: [known]).write(to: place)
            }
            router.homePath = [.received]
        case .outbox:
            model.preview(Sender(model), pcs: [pc])
            router.sheet = .sendFiles
            center.nodeStarted()
            report()
        case .sendWhich:
            center.preview(SendJob(pc: pc.id, picked: 1), undecided: OutgoingSources.Batch(id: UUID(), pc: "gone", created: .now))
            router.sheet = .sendWaiting
        case .scan, .scanReview:
            router.sheet = .scan
        case .gathering, .sending, .sendingPaused, .sendWaiting, .sent, .sendFailed:
            router.sheet = .sendFiles
        }
    }

    /// A core that has sent everything as soon as it's asked to.
    private final class Sender: NectarlinkNode, @unchecked Sendable {
        private weak var model: AppModel?

        convenience init(_ model: AppModel) {
            self.init(noHandle: .init())
            self.model = model
        }

        override func peerOffers(id: String, capability: String) throws -> Bool { true }
        override func sendQueue(peerId: String?) throws -> [FfiQueueItem] { [] }
        override func sendFilesFromApp(id: String, files: [FileToSend]) async throws -> String {
            let names = files.map { if case .uri(let name, _, _) = $0 { name } else { "?" } }
            await MainActor.run { [model] in
                let sent = PreviewModel.transfer("shared", .outgoing, names, total: 600_000_000, done: 600_000_000, .done(saved: []))
                model?.apply([.transfer(transfer: sent)])
            }
            return "shared"
        }
    }

    /// Copies how much memory the share sheet used to where a UI test asks for it.
    private static func report() {
        let arguments = ProcessInfo.processInfo.arguments
        guard let flag = arguments.firstIndex(of: "-nl-files-report"), arguments.indices.contains(flag + 1),
              let memory = AppGroup.container?.appending(path: ShareNotice.memoryFile) else { return }
        try? FileManager.default.copyItem(at: memory, to: URL(filePath: arguments[flag + 1]))
        try? FileManager.default.removeItem(at: memory)
    }

    /// What the send sheet shows instead of Apple's picker.
    static func job(_ model: AppModel) -> SendJob? {
        guard let state = requested(), let pc = model.pc else { return nil }
        if state == .outbox { return TransferCenter.shared.jobs.first }
        let sizes: [Int64] = [600_000_000, 200_000_000, 100_000_000, 1_500_000_000]
        let job = SendJob(pc: pc.id, picked: sizes.count)
        var batch = OutgoingSources.Batch(id: job.id, pc: pc.id, created: .now)
        batch.items = sizes.enumerated().map { .init(name: "\($0.offset).mov", folder: nil, size: $0.element, place: .own("items/\($0.offset)")) }
        job.batch = batch
        let status: TransferStatus
        switch state {
        case .gathering:
            job.phase = .gathering(done: 2, fraction: 0.5)
            return job
        case .sending, .sendingPaused: status = .running
        case .sendWaiting: status = .waiting
        case .sent: status = .done(saved: [])
        case .sendFailed: status = .failed(reason: "noSpace")
        default: return nil
        }
        let id = "preview-send"
        let transfer = PreviewModel.transfer(
            id, .outgoing, batch.items.map(\.name), total: 2_400_000_000, done: status == .waiting ? 0 : 900_000_000, status
        )
        job.phase = .handedOver(id)
        model.apply([.transfer(transfer: transfer)])
        let center = TransferCenter.shared
        center.apply(transfer)
        if state == .sending { center.keepGoing(id) }
        center.preview(job, paused: state == .sendingPaused ? id : nil)
        return job
    }

    /// Three pages with some lines on them, as a scan would be.
    static func scan() -> URL? {
        guard requested() == .scanReview else { return nil }
        let url = URL.temporaryDirectory.appending(path: "preview-scan.pdf")
        try? ScanDocument.write(count: 3, to: url, title: "Scan") { page($0) }
        return url
    }

    static func page(_ number: Int) -> CGImage? {
        let size = CGSize(width: 1240, height: 1754)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(origin: .zero, size: size))
            ("Page \(number + 1)" as NSString).draw(at: CGPoint(x: 120, y: 120), withAttributes: [.font: UIFont.boldSystemFont(ofSize: 80), .foregroundColor: UIColor.black])
            UIColor.lightGray.setFill()
            for line in 0..<20 { context.fill(CGRect(x: 120, y: 320 + line * 60, width: line % 4 == 3 ? 600 : 1000, height: 14)) }
        }.cgImage
    }

    private static func fill(_ store: ReceivedStore) {
        let root = folder.appending(path: "Received")
        try? FileManager.default.createDirectory(at: root.appending(path: "Trip"), withIntermediateDirectories: true)
        try? page(0).flatMap { UIImage(cgImage: $0).pngData() }?.write(to: root.appending(path: "Screenshot.png"))
        try? Data("Milk\nBread\n".utf8).write(to: root.appending(path: "Shopping list.txt"))
        try? Data("x".utf8).write(to: root.appending(path: "Trip/a.txt"))
        try? ScanDocument.write(count: 1, to: root.appending(path: "A rather long name for an invoice, March 2026.pdf"), title: "") { page($0) }
        let one = PreviewModel.transfer("1", .incoming, ["Screenshot.png"], total: 1, done: 1, .done(saved: []))
        store.arrived(["Screenshot.png", "Trip"], from: one, pc: "Studio PC")
    }
}
#endif
