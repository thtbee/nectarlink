// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Observation
import SwiftUI
import UIKit

/// Whether the camera can be used, asked only when it's needed.
@MainActor
@Observable
final class CameraAccess {
    enum State: Equatable, Sendable { case undecided, allowed, refused, missing }

    private(set) var state: State

    init() {
        state = Self.current
    }

    func ask() async {
        if Self.current == .undecided { _ = await AVCaptureDevice.requestAccess(for: .video) }
        state = Self.current
    }

    /// It may have been changed in Settings.
    func refresh() {
        state = Self.current
    }

    private static var current: State {
        guard AVCaptureDevice.default(for: .video) != nil else {
            // The simulator, or an iPhone whose camera was turned off by its owner's rules.
            return .missing
        }
        return switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .notDetermined: .undecided
        case .authorized: .allowed
        default: .refused
        }
    }
}

/// The camera's picture, calling `found` with the text of each QR code it sees.
struct QRScanner: UIViewRepresentable {
    /// Off while something else is on screen: the camera rests too.
    let isRunning: Bool
    let found: @MainActor (String) -> Void

    func makeCoordinator() -> QRCamera {
        QRCamera()
    }

    func makeUIView(context: Context) -> PreviewView {
        let view = PreviewView()
        view.backgroundColor = .black
        view.preview.session = context.coordinator.session
        view.preview.videoGravity = .resizeAspectFill
        view.isAccessibilityElement = true
        view.accessibilityLabel = String(localized: "pair.camera", defaultValue: "Camera, looking for a code")
        return view
    }

    func updateUIView(_ view: PreviewView, context: Context) {
        context.coordinator.found = found
        context.coordinator.run(isRunning)
    }

    static func dismantleUIView(_ view: PreviewView, coordinator: QRCamera) {
        coordinator.run(false)
    }

    final class PreviewView: UIView {
        override static var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

        var preview: AVCaptureVideoPreviewLayer {
            guard let layer = layer as? AVCaptureVideoPreviewLayer else { preconditionFailure("layerClass says what this is") }
            return layer
        }
    }
}

/// The camera behind `QRScanner`. Starting and stopping it blocks, so that's on a queue of
/// its own; what it finds comes on the main one.
final class QRCamera: NSObject, @unchecked Sendable {
    let session = AVCaptureSession()
    @MainActor var found: (@MainActor (String) -> Void)?

    private let queue = DispatchQueue(label: "app.nectarlink.camera")
    /// Only on `queue`.
    private var isSetUp = false

    func run(_ on: Bool) {
        queue.async { [self] in
            guard on != session.isRunning else { return }
            if on {
                if !isSetUp { isSetUp = setUp() }
                if isSetUp { session.startRunning() }
            } else {
                session.stopRunning()
            }
        }
    }

    private func setUp() -> Bool {
        guard let camera = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: camera) else { return false }
        session.beginConfiguration()
        defer { session.commitConfiguration() }
        let output = AVCaptureMetadataOutput()
        guard session.canAddInput(input), session.canAddOutput(output) else { return false }
        session.addInput(input)
        session.addOutput(output)
        guard output.availableMetadataObjectTypes.contains(.qr) else { return false }
        output.metadataObjectTypes = [.qr]
        output.setMetadataObjectsDelegate(self, queue: .main)
        return true
    }
}

extension QRCamera: AVCaptureMetadataOutputObjectsDelegate {
    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
        let codes = objects.compactMap { ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }
        guard let code = codes.first else { return }
        MainActor.assumeIsolated { found?(code) }
    }
}
