// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkCore
import NectarlinkDesign
import NectarlinkShared
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Sends files and folders picked in Apple's file browser. With one PC they go as soon as
/// they're picked; with several, the PC is asked for first.
struct SendFilesSheet: View {
    @State private var urls: [URL] = []
    @State private var isPicking = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        SendFlow(
            title: String(localized: "send.files_title", defaultValue: "Send files"), count: urls.count, problem: problem
        ) { center, pc in
            center.send(files: urls, to: pc)
        }
        .onAppear {
            #if DEBUG
            if FilesPreview.requested() != nil { return }
            #endif
            if urls.isEmpty { isPicking = true }
        }
        .fileImporter(isPresented: $isPicking, allowedContentTypes: [.item, .folder], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let picked) where !picked.isEmpty: urls = picked
            case .success: dismiss()
            case .failure: problem = String(localized: "send.nothing", defaultValue: "Those files can't be opened.")
            }
        } onCancellation: {
            dismiss()
        }
    }
}

/// Sends photos and videos picked in Apple's photo picker, which needs no permission.
struct SendPhotosSheet: View {
    @State private var providers: [NSItemProvider] = []
    @AppStorage(FilesSettings.liveVideosKey) private var liveVideos = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        if providers.isEmpty {
            PhotoPicker { picked in
                if picked.isEmpty { dismiss() } else { providers = picked }
            }
            .ignoresSafeArea()
        } else {
            SendFlow(title: String(localized: "send.photos_title", defaultValue: "Send photos"), count: providers.count) { center, pc in
                center.send(photos: providers, liveVideos: liveVideos, to: pc)
            }
        }
    }
}

/// What came from the share sheet for a PC that isn't paired any more, or for none.
struct SendWaitingSheet: View {
    @State private var center = TransferCenter.shared
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        PickPC(
            title: String(localized: "send.which_pc", defaultValue: "Send to which PC?"),
            detail: String(localized: "send.waiting_shared", defaultValue: "Something you shared is still waiting to be sent."),
            onClose: {
                center.discardUndecided()
                dismiss()
            }
        ) { pc in
            Task { await center.decide(pc) }
            dismiss()
        }
    }
}

/// The PC, when there are several, and then the progress until the PC has everything.
struct SendFlow: View {
    let title: String
    /// How many things were picked. Nothing yet while the picker is open.
    let count: Int
    var problem: String?
    let send: @MainActor (TransferCenter, String) -> SendJob

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var center = TransferCenter.shared
    @State private var job: SendJob?

    var body: some View {
        Group {
            if let job {
                SendProgress(title: title, job: job, center: center)
            } else if model.pcs.isEmpty {
                NLSheet(title) {
                    NLEmpty(String(localized: "send.no_pc", defaultValue: "Pair your PC to start."), icon: .pair)
                }
            } else if let problem {
                NLSheet(title) { NLNotice(problem, kind: .error) }
            } else if count > 0, model.pcs.count > 1 {
                PickPC(title: title, detail: String(localized: "send.picked", defaultValue: "\(count) items", comment: "How many files or photos were picked, 1 or more")) {
                    job = send(center, $0)
                }
            } else {
                // The picker is on top of this, or just closing.
                NLSheet(title) { NLSpinner().frame(maxWidth: .infinity, minHeight: 120) }
            }
        }
        .onChange(of: count, initial: true) { start() }
        #if DEBUG
        .task {
            // The one from the share sheet comes a moment later.
            for _ in 0..<50 where job == nil && FilesPreview.requested() != nil {
                job = FilesPreview.job(model)
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
        #endif
    }

    private func start() {
        guard job == nil, count > 0, model.pcs.count == 1, let pc = model.pcs.first else { return }
        job = send(center, pc.id)
    }
}

/// Asks for a PC. The one in use is chosen already.
struct PickPC: View {
    let title: String
    let detail: String
    var onClose: (() -> Void)?
    let picked: (String) -> Void
    @Environment(AppModel.self) private var model
    @State private var choice: String?

    var body: some View {
        NLSheet(title, onClose: onClose) {
            NLText(detail, .body)
            NLSection {
                ForEach(model.pcs) { pc in
                    NLRow(
                        pc.name, subtitle: pc.isConnected ? nil : String(localized: "send.when_back", defaultValue: "Sends when it's back"),
                        icon: pc.kind == .laptop ? .laptop : .pc, accessory: .selected(pc.id == selected)
                    ) { choice = pc.id }
                }
            }
        } actions: {
            NLButton(String(localized: "send.send", defaultValue: "Send"), icon: .send, fills: true) {
                if let selected { picked(selected) }
            }
            .disabled(selected == nil)
            .accessibilityIdentifier("send.confirm")
        }
    }

    private var selected: String? { choice ?? model.pc?.id }
}

/// How a send is doing, in words and with what can be done about it.
struct SendProgress: View {
    let title: String
    let job: SendJob
    let center: TransferCenter
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let view = SendView(job: job, transfer: transfer, pc: model.pc(job.pc), center: center)
        NLSheet(title) {
            NLCard(padding: 0) {
                NLProgressRow(view.heading, detail: view.detail, icon: view.isDone ? .check : .send, value: view.fraction, state: view.state)
            }
            .accessibilityIdentifier("send.progress")
            if let note = view.note { NLNotice(note) }
            if job.skipped > 0 {
                NLNotice(
                    String(localized: "send.skipped", defaultValue: "\(job.skipped) files couldn't be opened and stay here.", comment: "1 or more"),
                    kind: .warning
                )
            }
            if let transfer, center.paused.contains(transfer.id), center.canKeepGoing(transfer) {
                KeepGoing(transfer: transfer, center: center)
            }
        } actions: {
            if view.isDone || view.state == .failed {
                if view.canRetry, let transfer {
                    NLButton(String(localized: "send.again", defaultValue: "Try again"), icon: .retry, fills: true) { retry(transfer.id) }
                }
                NLButton(
                    view.isDone ? String(localized: "send.done", defaultValue: "Done") : String(localized: "common.close", defaultValue: "Close"),
                    kind: view.canRetry ? .plain : .primary, fills: true
                ) {
                    if job.isOver { center.dismiss(job) }
                    dismiss()
                }
                .accessibilityIdentifier("send.done")
            } else {
                NLButton(String(localized: "send.cancel", defaultValue: "Cancel"), kind: .secondary, fills: true) { center.cancel(job) }
                    .accessibilityIdentifier("send.cancel")
            }
        }
        .onChange(of: job.phase) { _, phase in
            if phase == .cancelled { dismiss() }
        }
        .onChange(of: transfer?.status) { _, status in
            if status == .cancelled { dismiss() }
        }
    }

    private var transfer: Transfer? {
        guard let id = job.transfer else { return nil }
        return model.transfers.first { $0.id == id }
    }

    private func retry(_ id: String) {
        Task { await model.perform(pc: job.pc) { _ = try $0.retryQueueItem(id: id) } }
    }
}

/// The words for a send in each state, apart from the view so they can be tested.
@MainActor
struct SendView {
    var heading = ""
    var detail = ""
    var note: String?
    var fraction: Double?
    var state: NLProgressState = .running
    var isDone = false
    var canRetry = false

    init(job: SendJob, transfer: Transfer?, pc: PC?, center: TransferCenter) {
        self.init(
            job: job, transfer: transfer, pcName: pc?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC"),
            isReachable: pc?.isConnected == true, goesOn: center.isContinuing && transfer.map { center.wantedIDs.contains($0.id) } == true
        )
    }

    /// `goesOn`: iOS lets it go on after the user left.
    init(job: SendJob, transfer: Transfer?, pcName pc: String, isReachable: Bool, goesOn: Bool) {
        heading = TransferWords.heading(incoming: false, pc: pc)
        switch job.phase {
        case .gathering(let done, let fraction):
            heading = String(localized: "send.preparing", defaultValue: "Getting ready")
            detail = String(localized: "send.preparing_of", defaultValue: "\(min(done + 1, job.picked)) of \(job.picked)", comment: "The third of twelve: 3 of 12")
            self.fraction = job.picked > 0 ? (Double(done) + fraction) / Double(job.picked) : nil
        case .waiting:
            detail = String(localized: "send.waiting_app", defaultValue: "Sends as soon as NectarLink is ready.")
        case .failed(let why):
            heading = String(localized: "send.failed", defaultValue: "Not sent")
            detail = why
            state = .failed
        case .cancelled:
            heading = String(localized: "transfer.cancelled", defaultValue: "Cancelled")
            state = .failed
        case .handedOver:
            show(transfer, job: job, pc: pc, isReachable: isReachable, goesOn: goesOn)
        }
    }

    private mutating func show(_ transfer: Transfer?, job: SendJob, pc: String, isReachable: Bool, goesOn: Bool) {
        let waiting = String(localized: "send.waiting_for", defaultValue: "Waiting for \(pc).")
        guard let transfer else {
            // Nothing is being sent yet: what it is, and what it waits for. And nothing moves.
            fraction = 0
            let names = job.batch?.items.map(\.name) ?? []
            heading = TransferWords.title(names: names, files: names.isEmpty ? job.picked : names.count)
            detail = waiting
            return
        }
        let done = Int64(clamping: transfer.done), total = Int64(clamping: transfer.total)
        let files = Int(transfer.files)
        switch transfer.status {
        case .running:
            fraction = total > 0 ? Double(done) / Double(total) : nil
            let sizes = job.batch?.items.map(\.size) ?? []
            let number = min(SendJob.filesDone(sizes, bytes: done) + 1, files)
            detail = files > 1
                ? String(localized: "send.sending_of", defaultValue: "Sending \(number) of \(files)", comment: "The third of twelve files")
                    + " · " + TransferWords.progress(done: done, of: total)
                : TransferWords.progress(done: done, of: total)
            if goesOn { note = String(localized: "send.can_leave", defaultValue: "You can leave the app.") }
        case .waiting where transfer.reading != nil:
            detail = String(localized: "send.checking", defaultValue: "Checking the files")
            fraction = total > 0 ? Double(transfer.reading ?? 0) / Double(total) : nil
            if goesOn { note = String(localized: "send.can_leave", defaultValue: "You can leave the app.") }
        case .waiting, .requested:
            heading = TransferWords.title(names: transfer.names, files: files)
            detail = waiting
            fraction = total > 0 ? Double(done) / Double(total) : 0
            if !isReachable {
                note = String(localized: "send.goes_later", defaultValue: "It's sent when \(pc) is back and NectarLink is open here.")
            }
        case .paused:
            detail = String(localized: "send.paused", defaultValue: "Paused")
            fraction = total > 0 ? Double(done) / Double(total) : nil
            state = .paused
        case .done:
            heading = String(localized: "notice.sent", defaultValue: "Sent to \(pc)")
            detail = TransferWords.title(names: transfer.names, files: files) + " · " + TransferWords.bytes(total)
            fraction = 1
            state = .done
            isDone = true
        case .failed(let reason):
            heading = String(localized: "send.failed", defaultValue: "Not sent")
            detail = TransferWords.failure(reason, incoming: false, pc: pc)
            state = .failed
            canRetry = true
        case .cancelled:
            heading = String(localized: "transfer.cancelled", defaultValue: "Cancelled")
            state = .failed
        }
    }
}

/// Settings about files, for the Files page in Settings.
struct FilesSettings: View {
    static let liveVideosKey = "files.live_videos"
    @AppStorage(liveVideosKey) private var liveVideos = false
    @Environment(AppModel.self) private var model

    var body: some View {
        // Only where a PC can take it: anywhere else it would be a switch that does nothing.
        if let keys = model.shareKeys, keys.isOn || model.pcs.contains(where: { $0.offers(CapabilityID.sendHelper) }) { straight(keys) }
        NLSection(footer: String(localized: "files.where", defaultValue: "What your PC sends is in the Files app too, under On My iPhone, NectarLink, Received.")) {
            NLToggleRow(
                String(localized: "files.live_videos", defaultValue: "Send Live Photos with their video"),
                subtitle: String(localized: "files.live_videos_hint", defaultValue: "Each one arrives as a photo and a short video."),
                icon: .photos, isOn: $liveVideos
            )
        }
    }

    /// Off until the user wants it: a second key on this iPhone is theirs to decide.
    private func straight(_ keys: ShareKeyKeeper) -> some View {
        NLSection(footer: keys.isOn && keys.ready.isEmpty && model.pcs.contains(where: \.isConnected)
            ? String(localized: "files.straight_none", defaultValue: "None of your PCs can take it yet. Update NectarLink there.") : nil) {
            NLToggleRow(
                String(localized: "files.straight", defaultValue: "Send straight from the share sheet"),
                subtitle: String(localized: "files.straight_hint", defaultValue: "Without opening NectarLink, to a PC on the same network."),
                icon: .share, isOn: Binding(get: { keys.isOn }, set: { isOn in
                    keys.turn(on: isOn, connected: model.pcs.filter(\.isConnected).map(\.id), paired: model.pcs.map(\.id))
                })
            )
            .accessibilityIdentifier("files.straight")
        }
    }
}

/// Apple's photo picker, set to hand over originals.
private struct PhotoPicker: UIViewControllerRepresentable {
    let picked: ([NSItemProvider]) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(picked: picked) }

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var configuration = PHPickerConfiguration()
        configuration.selectionLimit = 0
        configuration.selection = .ordered
        // As it is in the library: nothing is converted, so nothing is lost and it's quicker.
        configuration.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: configuration)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ picker: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        private let picked: ([NSItemProvider]) -> Void

        init(picked: @escaping ([NSItemProvider]) -> Void) {
            self.picked = picked
        }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            picked(results.map(\.itemProvider))
        }
    }
}
