// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import NectarlinkDesign
import PDFKit
import SwiftUI
import VisionKit

/// Paper to the PC: Apple's document camera, then a look at the pages, a name, the PC, and
/// it goes as one PDF.
struct ScanSheet: View {
    private enum Step: Equatable {
        case checking
        case camera
        case refused
        /// Not on this device: the simulator, or an iPad without the camera for it.
        case unsupported
        case writing
        case review(URL)
        case failed
        case sending
    }

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var scenePhase
    @State private var step: Step = .checking
    @State private var name = ""
    @State private var pc: String?
    @State private var job: SendJob?
    @State private var center = TransferCenter.shared

    /// A PDF that's scanned already, for previews and tests.
    var scanned: URL?

    private static var title: String { String(localized: "scan.title", defaultValue: "Scan") }

    var body: some View {
        Group {
            switch step {
            case .checking, .writing:
                NLSheet(Self.title) { NLSpinner().frame(maxWidth: .infinity, minHeight: 160) }
            case .camera:
                DocumentCamera { result in finished(result) }.ignoresSafeArea()
            case .refused:
                NLSheet(Self.title) {
                    NLEmpty(String(localized: "scan.refused", defaultValue: "Allow the camera to scan."), icon: .scan) {
                        NLButton(String(localized: "received.open_settings", defaultValue: "Open Settings")) {
                            if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                        }
                    }
                }
            case .unsupported:
                NLSheet(Self.title) {
                    NLEmpty(String(localized: "scan.unsupported", defaultValue: "This device can't scan."), icon: .scan)
                }
            case .failed:
                NLSheet(Self.title) {
                    NLEmpty(
                        String(localized: "scan.failed", defaultValue: "The scan couldn't be saved."),
                        message: String(localized: "scan.failed_hint", defaultValue: "Your iPhone may be full."), icon: .scan
                    ) {
                        NLButton(String(localized: "scan.again", defaultValue: "Scan again")) { step = .camera }
                    }
                }
            case .review(let url):
                review(url)
            case .sending:
                if let job { SendProgress(title: Self.title, job: job, center: center) }
            }
        }
        .interactiveDismissDisabled(isKeeping)
        .task { await start() }
        .onChange(of: scenePhase) { _, phase in
            // Back from Settings with the camera allowed.
            if phase == .active, step == .refused { Task { await start() } }
        }
    }

    /// A scan that isn't sent yet shouldn't go with one careless swipe.
    private var isKeeping: Bool {
        switch step {
        case .review, .writing, .camera: true
        default: false
        }
    }

    private func start() async {
        name = ScanDocument.name()
        #if DEBUG
        let scanned = scanned ?? FilesPreview.scan()
        #endif
        if let scanned {
            step = .review(scanned)
            return
        }
        guard VNDocumentCameraViewController.isSupported else {
            step = .unsupported
            return
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: step = .camera
        case .notDetermined: step = await AVCaptureDevice.requestAccess(for: .video) ? .camera : .refused
        default: step = .refused
        }
    }

    private func finished(_ result: DocumentCamera.Result) {
        switch result {
        case .cancelled: dismiss()
        case .failed: step = .failed
        case .scan(let pages):
            guard pages.count > 0 else { return dismiss() }
            step = .writing
            let title = name
            Task {
                do {
                    step = .review(try await pages.write(title: title))
                } catch {
                    step = .failed
                }
            }
        }
    }

    private func review(_ url: URL) -> some View {
        NLSheet(Self.title, height: .full, onClose: {
            try? FileManager.default.removeItem(at: url)
            dismiss()
        }) {
            PDFPages(url: url)
                .frame(height: 380)
                .clipShape(.rect(cornerRadius: 16, style: .continuous))
                .accessibilityIdentifier("scan.pages")
            NLField(String(localized: "scan.name_label", defaultValue: "Name"), text: $name, lines: 1...3)
                .padding(.bottom, NLSpace.sm)
            if model.pcs.count > 1 {
                NLSection(String(localized: "scan.to", defaultValue: "To")) {
                    ForEach(model.pcs) { pc in
                        NLRow(pc.name, icon: pc.kind == .laptop ? .laptop : .pc, accessory: .selected(pc.id == chosen)) { self.pc = pc.id }
                    }
                }
            }
            if let to = model.pcs.first(where: { $0.id == chosen }), !to.isConnected {
                NLNotice(String(localized: "send.goes_later", defaultValue: "It's sent when \(to.name) is back and NectarLink is open here."))
            }
        } actions: {
            NLButton(sendLabel, icon: .send, fills: true) {
                guard let chosen else { return }
                job = center.send(own: [(url, ScanDocument.fileName(name, otherwise: ScanDocument.name()))], to: chosen)
                step = .sending
            }
            .disabled(chosen == nil)
            .accessibilityIdentifier("scan.send")
            if chosen == nil {
                NLText(String(localized: "send.no_pc", defaultValue: "Pair your PC to start."), .footnote)
            }
        }
    }

    private var chosen: String? { pc ?? model.pc?.id }

    private var sendLabel: String {
        guard let name = model.pcs.first(where: { $0.id == chosen })?.name else {
            return String(localized: "send.send", defaultValue: "Send")
        }
        return String(localized: "scan.send_to", defaultValue: "Send to \(name)")
    }
}

/// Apple's document camera.
struct DocumentCamera: UIViewControllerRepresentable {
    enum Result {
        case scan(ScannedPages)
        case cancelled
        case failed
    }

    let finished: (Result) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(finished: finished) }

    func makeUIViewController(context: Context) -> VNDocumentCameraViewController {
        let camera = VNDocumentCameraViewController()
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: VNDocumentCameraViewController, context: Context) {}

    final class Coordinator: NSObject, VNDocumentCameraViewControllerDelegate {
        private let finished: (Result) -> Void

        init(finished: @escaping (Result) -> Void) {
            self.finished = finished
        }

        func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFinishWith scan: VNDocumentCameraScan) {
            finished(.scan(ScannedPages(scan)))
        }

        func documentCameraViewControllerDidCancel(_ controller: VNDocumentCameraViewController) {
            finished(.cancelled)
        }

        func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFailWithError error: any Error) {
            finished(.failed)
        }
    }
}

/// The camera's pages. They're read one at a time by one task, off the main thread, after
/// the camera is done with them.
final class ScannedPages: @unchecked Sendable {
    private let scan: VNDocumentCameraScan
    let count: Int

    init(_ scan: VNDocumentCameraScan) {
        self.scan = scan
        count = scan.pageCount
    }

    func page(_ number: Int) -> UIImage { scan.imageOfPage(at: number) }

    func write(title: String) async throws -> URL {
        try await Task.detached(priority: .userInitiated) { [self] in
            let url = FileManager.default.temporaryDirectory.appending(path: "scan-\(UUID().uuidString).pdf")
            try ScanDocument.write(count: count, to: url, title: title) { upright(scan.imageOfPage(at: $0)) }
            return url
        }.value
    }

    /// The pixels as they're meant to be seen: a `CGImage` doesn't know that it's turned.
    private func upright(_ image: UIImage) -> CGImage? {
        guard image.imageOrientation != .up else { return image.cgImage }
        let format = UIGraphicsImageRendererFormat()
        format.scale = image.scale
        format.opaque = true
        return UIGraphicsImageRenderer(size: image.size, format: format).image { _ in image.draw(at: .zero) }.cgImage
    }
}

private struct PDFPages: UIViewRepresentable {
    let url: URL

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.displayMode = .singlePageContinuous
        view.backgroundColor = .clear
        view.document = PDFDocument(url: url)
        return view
    }

    func updateUIView(_ view: PDFView, context: Context) {}
}
