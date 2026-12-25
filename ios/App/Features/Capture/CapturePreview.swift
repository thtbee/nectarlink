// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import NectarlinkDesign
import SwiftUI
import UIKit

/// A PC that asks for a photo or a scan, for UI tests: `-nl-capture <photo|scan|refused|failed>`
/// next to `-nl-ui-test connected`. A made-up picture stands in for the camera, which the
/// simulator doesn't have. The app you install has none of it.
@MainActor
enum CapturePreview {
    nonisolated static var state: String? { ScreenStates.value(after: "-nl-capture") }
    nonisolated static var isActive: Bool { state != nil }

    static func center() -> CaptureCenter? {
        guard let state else { return nil }
        return CaptureCenter(camera: { state == "refused" ? .refused : .allowed }, isOnScreen: { true })
    }

    static func prepare(_ model: AppModel, _ router: Router) {
        guard let state, let pc = model.pc, let node = model.node as? PreviewNode else { return }
        if state == "failed" { node.screens.withLock { $0.errors["capture"] = .Offline } }
        let center = CaptureCenter.shared
        center.attach(model, transfers: .shared, openScreen: {
            router.sheet = .capture
            return true
        }, announce: { _, _ in })
        center.asked(CaptureRequest(pc: pc.id, id: "1", isScan: state == "scan"))
    }

    /// Stands in for Apple's camera.
    struct Camera: View {
        let center: CaptureCenter

        var body: some View {
            VStack(spacing: NLSpace.lg) {
                Image(uiImage: Self.picture).resizable().scaledToFit()
                NLButton("Use Photo") {
                    Task {
                        guard var picture = await PictureMaker.photo(Self.picture, name: "Photo") else { return }
                        if CapturePreview.state == "scan" {
                            let url = URL.temporaryDirectory.appending(path: "capture-preview.pdf")
                            try? ScanDocument.write(count: 3, to: url, title: "Scan") { FilesPreview.page($0) }
                            picture.pages = .init(document: url, name: "Scan.pdf", count: 3)
                        }
                        await center.take(picture)
                    }
                }
                .accessibilityIdentifier("capture.use")
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.black)
        }

        private static let picture = UIGraphicsImageRenderer(size: CGSize(width: 400, height: 300)).image { context in
            UIColor.systemTeal.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 400, height: 300))
            UIColor.systemYellow.setFill()
            context.cgContext.fillEllipse(in: CGRect(x: 280, y: 30, width: 70, height: 70))
        }
    }
}
#endif
