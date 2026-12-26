// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import NectarlinkDesign
import SwiftUI
import UIKit
import VisionKit

@MainActor
enum CaptureCamera {
    static var now: CaptureCenter.Camera {
        #if DEBUG
        if CapturePreview.isActive { return .allowed }
        #endif
        guard hasCamera else { return .missing }
        return switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: .allowed
        case .notDetermined: .undecided
        default: .refused
        }
    }

    static var isAppOnScreen: Bool { UIApplication.shared.applicationState == .active }

    /// Not in the simulator.
    nonisolated static let hasCamera = AVCaptureDevice.default(for: .video) != nil
}

/// The photo or scan a PC asked for: Apple's camera, then the way to the PC.
struct CaptureSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var center: CaptureCenter
    /// The user answered iOS's question about the camera.
    @State private var mayUse = CaptureCamera.now == .allowed

    init(center: CaptureCenter = .shared) {
        _center = State(initialValue: center)
    }

    var body: some View {
        Group {
            switch center.phase {
            case .idle: Color.clear
            case .asked(let request): asked(request)
            case .camera(let request): camera(request)
            case .refused(let request): refused(request)
            case .sending(let request):
                NLSheet(title(request)) {
                    NLProgressRow(sending(request), detail: TransferWords.bytes(center.bytes), icon: request.isScan ? .scan : .photo, value: nil)
                }
            case .sent(let request, let pages): sent(request, pages)
            case .failed(let request, let why): failed(request, why)
            }
        }
        .interactiveDismissDisabled(isBusy)
        .onChange(of: center.phase) { _, phase in
            if phase == .idle { dismiss() }
        }
        .onDisappear { center.decline() }
    }

    /// The camera, and a picture that isn't there yet, shouldn't go with one careless swipe.
    private var isBusy: Bool {
        switch center.phase {
        case .camera, .sending, .failed: true
        case .idle, .asked, .refused, .sent: false
        }
    }

    private func title(_ request: CaptureRequest) -> String {
        request.isScan
            ? String(localized: "capture.scan_for", defaultValue: "Scan for \(center.name(of: request.pc))")
            : String(localized: "capture.photo_for", defaultValue: "Photo for \(center.name(of: request.pc))")
    }

    private func sending(_ request: CaptureRequest) -> String {
        TransferWords.heading(incoming: false, pc: center.name(of: request.pc))
    }

    /// Opened from a notification while another page was in the way.
    private func asked(_ request: CaptureRequest) -> some View {
        NLSheet(title(request), onClose: center.decline) {
            NLText(CaptureWords.question(request, pc: center.name(of: request.pc)), .body)
        } actions: {
            NLButton(CaptureWords.open, icon: request.isScan ? .scan : .photo, fills: true) { center.open() }
                .accessibilityIdentifier("capture.open")
        }
    }

    @ViewBuilder private func camera(_ request: CaptureRequest) -> some View {
        if !mayUse {
            Color.black.ignoresSafeArea().task {
                if await AVCaptureDevice.requestAccess(for: .video) { mayUse = true } else { center.cameraRefused() }
            }
        } else if request.isScan, VNDocumentCameraViewController.isSupported {
            DocumentCamera { result in finished(result) }.ignoresSafeArea()
        } else {
            #if DEBUG
            if CapturePreview.isActive {
                CapturePreview.Camera(center: center)
            } else {
                PhotoCamera { taken($0) }.ignoresSafeArea()
            }
            #else
            PhotoCamera { taken($0) }.ignoresSafeArea()
            #endif
        }
    }

    private func refused(_ request: CaptureRequest) -> some View {
        NLSheet(title(request), onClose: center.decline) {
            NLEmpty(String(localized: "capture.refused", defaultValue: "NectarLink may not use the camera."), icon: request.isScan ? .scan : .photo) {
                NLButton(String(localized: "received.open_settings", defaultValue: "Open Settings")) {
                    if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                }
            }
        }
        .accessibilityIdentifier("capture.refused")
    }

    private func sent(_ request: CaptureRequest, _ pages: Int?) -> some View {
        NLSheet(title(request), onClose: center.decline) {
            NLNotice(
                pages.map {
                    String(localized: "capture.sent_pages", defaultValue: "\(center.name(of: request.pc)) has the first page. All \($0) pages follow as a PDF.", comment: "2 or more pages")
                } ?? String(localized: "capture.sent", defaultValue: "\(center.name(of: request.pc)) has it."),
                kind: .done
            )
            .accessibilityIdentifier("capture.sent")
        } actions: {
            NLButton(String(localized: "action.done", defaultValue: "Done"), fills: true) { center.decline() }
        }
        .task {
            // Long enough to be read, and nobody has to tap.
            guard (try? await Task.sleep(for: .seconds(pages == nil ? 2 : 5))) != nil else { return }
            center.decline()
        }
    }

    private func failed(_ request: CaptureRequest, _ why: String) -> some View {
        NLSheet(title(request), onClose: center.decline) {
            NLNotice(String(localized: "capture.failed", defaultValue: "\(center.name(of: request.pc)) didn't get the picture."), kind: .error)
                .accessibilityIdentifier("capture.failed")
            NLText(why, .callout)
        } actions: {
            NLButton(String(localized: "pc.try_again", defaultValue: "Try again"), icon: .retry, fills: true) { Task { await center.tryAgain() } }
            NLButton(String(localized: "capture.as_file", defaultValue: "Send it as a file"), icon: .send, kind: .secondary, fills: true) { center.sendAsFile() }
                .accessibilityIdentifier("capture.as_file")
        }
    }

    private func taken(_ image: UIImage?) {
        guard let image else { return center.decline() }
        Task {
            let name = CaptureWords.photoName()
            guard let picture = await PictureMaker.photo(image, name: name) else { return center.decline() }
            await center.take(picture)
        }
    }

    private func finished(_ result: DocumentCamera.Result) {
        guard case .scan(let pages) = result, pages.count > 0 else { return center.decline() }
        Task {
            guard let picture = await PictureMaker.scan(pages, name: ScanDocument.name()) else { return center.decline() }
            await center.take(picture)
        }
    }
}

/// Makes the one picture a PC takes from what Apple's cameras hand over, off the main thread.
enum PictureMaker {
    static func photo(_ image: UIImage, name: String) async -> CapturedPicture? {
        await Task.detached(priority: .userInitiated) { () -> CapturedPicture? in
            guard let (data, size) = jpeg(image) else { return nil }
            return CapturedPicture(name: "\(name).jpg", data: data, width: size.width, height: size.height)
        }.value
    }

    static func scan(_ pages: ScannedPages, name: String) async -> CapturedPicture? {
        let count = pages.count
        guard let first = await Task.detached(priority: .userInitiated, operation: { jpeg(pages.page(0)) }).value else { return nil }
        var picture = CapturedPicture(name: "\(name).jpg", data: first.data, width: first.size.width, height: first.size.height)
        if count > 1 {
            guard let document = try? await pages.write(title: name) else { return nil }
            picture.pages = .init(document: document, name: "\(name).pdf", count: count)
        }
        return picture
    }

    /// Upright, and small enough for the PC: worse first, then smaller.
    static func jpeg(_ image: UIImage, limit: Int = CapturedPicture.maxBytes) -> (data: Data, size: (width: Int, height: Int))? {
        guard image.size.width > 0, image.size.height > 0 else { return nil }
        for (scale, quality) in [(1.0, 0.9), (1.0, 0.7), (0.7, 0.7), (0.5, 0.6), (0.25, 0.6)] {
            let pixels = CGSize(width: (image.size.width * image.scale * scale).rounded(), height: (image.size.height * image.scale * scale).rounded())
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            format.opaque = true
            let upright = UIGraphicsImageRenderer(size: pixels, format: format).image { _ in image.draw(in: CGRect(origin: .zero, size: pixels)) }
            if let data = upright.jpegData(compressionQuality: quality), data.count <= limit {
                return (data, (Int(pixels.width), Int(pixels.height)))
            }
        }
        return nil
    }
}

enum CaptureWords {
    static var open: String { String(localized: "capture.open", defaultValue: "Open camera") }

    static func question(_ request: CaptureRequest, pc: String) -> String {
        request.isScan
            ? String(localized: "capture.scan_asked", defaultValue: "\(pc) would like a scan from this iPhone.")
            : String(localized: "capture.photo_asked", defaultValue: "\(pc) would like a photo from this iPhone.")
    }

    /// `Photo 2026-12-24 01.15`, like a scan's name.
    static func photoName(at date: Date = .now, in zone: TimeZone = .current) -> String {
        let time = ScanDocument.time(at: date, in: zone)
        return String(localized: "capture.photo_name", defaultValue: "Photo \(time)", comment: "The name of a new photo: Photo 2026-12-24 01.15")
    }
}

/// Apple's camera for one photo. It shows the photo and asks "Use Photo" itself.
private struct PhotoCamera: UIViewControllerRepresentable {
    let taken: (UIImage?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(taken: taken) }

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {}

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        private let taken: (UIImage?) -> Void

        init(taken: @escaping (UIImage?) -> Void) {
            self.taken = taken
        }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            taken(info[.originalImage] as? UIImage)
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            taken(nil)
        }
    }
}
