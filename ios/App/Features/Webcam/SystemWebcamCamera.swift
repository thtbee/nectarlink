// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation
import os

/// This iPhone's cameras. Setting them up blocks, so all of it is on a queue of its own.
nonisolated final class SystemWebcamCamera: NSObject, @unchecked Sendable {
    enum Failure: Error { case noCamera, refused }

    private let capture = AVCaptureSession()
    private let queue = DispatchQueue(label: "app.nectarlink.webcam.camera", qos: .userInitiated)
    private static let log = Logger(subsystem: "app.nectarlink", category: "webcam")

    // Only on `queue`.
    private var output: AVCaptureVideoDataOutput?
    private var input: AVCaptureDeviceInput?
    private var ability = WebcamAbility(choice: WebcamChoice())
    private var level: AVCaptureDevice.RotationCoordinator?
    private var watches: [NSKeyValueObservation] = []
    private var observers: [any NSObjectProtocol] = []
    private var told: (@Sendable (WebcamNews) -> Void)?
    private var isWanted = false
    /// iOS begins anew with each format, so it's set again after one.
    private var wantedZoom = 1.0

    // Only on the pipeline's queue.
    private var pipeline: WebcamPipeline?

    var session: AVCaptureSession? { capture }

    func start(_ choice: WebcamChoice, into pipeline: WebcamPipeline, told: @escaping @MainActor (WebcamNews) -> Void) async throws -> WebcamAbility {
        let tell: @Sendable (WebcamNews) -> Void = { news in Task { @MainActor in told(news) } }
        return try await onQueue { [self] in
            self.told = tell
            pipeline.queue.sync { self.pipeline = pipeline }
            do {
                let ability = try setUp(choice, pipeline)
                isWanted = true
                watchSession()
                capture.startRunning()
                return ability
            } catch {
                close()
                throw error
            }
        }
    }

    func change(_ choice: WebcamChoice) async throws -> WebcamAbility {
        try await onQueue { [self] in
            guard isWanted, let output else { throw Failure.noCamera }
            capture.beginConfiguration()
            defer { capture.commitConfiguration() }
            return try take(choice, output)
        }
    }

    func zoom(to zoom: Double) {
        queue.async { [self] in
            wantedZoom = zoom
            setZoom()
        }
    }

    func torch(_ on: Bool) {
        queue.async { [self] in
            guard let device = input?.device, device.hasTorch, (try? device.lockForConfiguration()) != nil else { return }
            if !on {
                device.torchMode = .off
            } else if device.isTorchAvailable, device.isTorchModeSupported(.on) {
                device.torchMode = .on
            }
            device.unlockForConfiguration()
        }
    }

    func stop() async {
        await withCheckedContinuation { done in
            queue.async { [self] in
                close()
                done.resume()
            }
        }
    }

    // MARK: On `queue`

    private func onQueue<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { done in
            queue.async { done.resume(with: Result(catching: work)) }
        }
    }

    private func close() {
        isWanted = false
        told = nil
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
        observers = []
        forgetDevice()
        if capture.isRunning { capture.stopRunning() }
        capture.beginConfiguration()
        for input in capture.inputs { capture.removeInput(input) }
        for output in capture.outputs { capture.removeOutput(output) }
        capture.commitConfiguration()
        input = nil
        output = nil
    }

    private func setZoom() {
        guard let device = input?.device, (try? device.lockForConfiguration()) != nil else { return }
        device.videoZoomFactor = min(
            max(ability.zoom.factor(for: wantedZoom), device.minAvailableVideoZoomFactor), device.maxAvailableVideoZoomFactor
        )
        device.unlockForConfiguration()
    }

    private func forgetDevice() {
        watches.forEach { $0.invalidate() }
        watches = []
        level = nil
    }

    private func setUp(_ choice: WebcamChoice, _ pipeline: WebcamPipeline) throws -> WebcamAbility {
        capture.beginConfiguration()
        defer { capture.commitConfiguration() }
        // The colours every PC expects. Wider ones would come out pale there.
        capture.automaticallyConfiguresCaptureDeviceForWideColor = false
        // Split View on an iPad: the camera may go on there.
        if capture.isMultitaskingCameraAccessSupported { capture.isMultitaskingCameraAccessEnabled = true }
        let output = AVCaptureVideoDataOutput()
        output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
        // One that comes late is worth less than the next.
        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: pipeline.queue)
        guard capture.canAddOutput(output) else { throw Failure.refused }
        capture.addOutput(output)
        self.output = output
        return try take(choice, output)
    }

    /// Changes to what was chosen, or as near as this iPhone gets.
    private func take(_ choice: WebcamChoice, _ output: AVCaptureVideoDataOutput) throws -> WebcamAbility {
        let old = input
        let device: AVCaptureDevice
        if let old, old.device.position == Self.position(choice.side) {
            device = old.device
        } else {
            // An iPhone whose back camera was turned off by its owner's rules may still have the other.
            guard let found = Self.device(choice.side) ?? Self.device(choice.side == .front ? .back : .front) else { throw Failure.noCamera }
            let new = try AVCaptureDeviceInput(device: found)
            if let old { capture.removeInput(old) }
            guard capture.canAddInput(new) else {
                if let old, capture.canAddInput(old) { capture.addInput(old) }
                throw Failure.refused
            }
            capture.addInput(new)
            input = new
            device = found
        }

        let formats = device.formats.enumerated().map { Self.format($0.offset, $0.element) }
        var given = choice
        given.side = device.position == .front ? .front : .back
        let largest = WebcamFormat.largest(of: formats)
        given.size = min(choice.size, largest)
        guard let best = WebcamFormat.best(for: given, from: formats) else { throw Failure.refused }
        given.fps = min(choice.fps, max(1, Int(best.mostFPS)))
        try use(device.formats[best.index], fps: given.fps, on: device)

        let isNew = old?.device != device
        let zoom = WebcamZoom(
            least: device.minAvailableVideoZoomFactor, most: device.maxAvailableVideoZoomFactor, multiplier: device.displayVideoZoomFactorMultiplier
        )
        ability = WebcamAbility(
            choice: given, largest: largest, zoom: zoom, hasTorch: device.hasTorch, canTurn: Self.device(given.side == .front ? .back : .front) != nil
        )
        if let connection = output.connection(with: .video) {
            // What others see is never mirrored; only one's own preview is.
            connection.automaticallyAdjustsVideoMirroring = false
            if connection.isVideoMirroringSupported { connection.isVideoMirrored = false }
        }
        // The main camera, although the picture of the widest one is where iOS begins.
        if isNew { wantedZoom = 1 }
        setZoom()
        if isNew { watch(device) }
        return ability
    }

    private func use(_ format: AVCaptureDevice.Format, fps: Int, on device: AVCaptureDevice) throws {
        try device.lockForConfiguration()
        defer { device.unlockForConfiguration() }
        if device.activeFormat != format { device.activeFormat = format }
        if format.supportedColorSpaces.contains(.sRGB) { device.activeColorSpace = .sRGB }
        // iOS ends the app over a rate the format doesn't have, so it's taken from the format.
        if let range = format.videoSupportedFrameRateRanges.first(where: { $0.maxFrameRate + 0.01 >= Double(fps) && $0.minFrameRate <= Double(fps) }) {
            device.activeVideoMinFrameDuration = Double(fps) >= range.maxFrameRate ? range.minFrameDuration : CMTime(value: 1, timescale: Int32(fps))
            // In the dark it may take longer for each picture, down to half as many.
            let slow = max(Double(fps) / 2, range.minFrameRate)
            device.activeVideoMaxFrameDuration = slow <= range.minFrameRate ? range.maxFrameDuration : CMTime(value: 2, timescale: Int32(fps))
        }
        if device.isFocusModeSupported(.continuousAutoFocus) { device.focusMode = .continuousAutoFocus }
        if device.isExposureModeSupported(.continuousAutoExposure) { device.exposureMode = .continuousAutoExposure }
    }

    private func watch(_ device: AVCaptureDevice) {
        forgetDevice()
        // Which way is up, also while the iPhone's screen is locked upright.
        let level = AVCaptureDevice.RotationCoordinator(device: device, previewLayer: nil)
        self.level = level
        let tell = told
        watches = [
            level.observe(\.videoRotationAngleForHorizonLevelCapture, options: [.initial, .new]) { [weak self] level, _ in
                let angle = level.videoRotationAngleForHorizonLevelCapture
                guard let self else { return }
                queue.async {
                    guard let connection = self.output?.connection(with: .video), connection.isVideoRotationAngleSupported(angle) else { return }
                    connection.videoRotationAngle = angle
                }
            },
            device.observe(\.isTorchActive, options: [.initial, .new]) { device, _ in tell?(.torch(device.isTorchActive)) },
            device.observe(\.systemPressureState, options: [.initial, .new]) { device, _ in
                tell?(.heat(Self.heat(device.systemPressureState.level)))
            },
        ]
    }

    private func watchSession() {
        let center = NotificationCenter.default
        let tell = told
        observers = [
            center.addObserver(forName: AVCaptureSession.wasInterruptedNotification, object: capture, queue: nil) { note in
                let reason = (note.userInfo?[AVCaptureSessionInterruptionReasonKey] as? Int).flatMap(AVCaptureSession.InterruptionReason.init(rawValue:))
                tell?(.paused(Self.pause(reason)))
            },
            center.addObserver(forName: AVCaptureSession.interruptionEndedNotification, object: capture, queue: nil) { _ in tell?(.resumed) },
            center.addObserver(forName: AVCaptureSession.runtimeErrorNotification, object: capture, queue: nil) { [weak self] note in
                let error = note.userInfo?[AVCaptureSessionErrorKey] as? AVError
                Self.log.error("the camera stopped: \(error?.errorCode ?? 0, privacy: .public)")
                let isReset = error?.code == .mediaServicesWereReset
                guard let self else { return }
                queue.async {
                    guard self.isWanted else { return }
                    // iOS started its camera service anew: so does this.
                    if isReset { self.capture.startRunning() } else { tell?(.failed) }
                }
            },
        ]
    }

    static func pause(_ reason: AVCaptureSession.InterruptionReason?) -> WebcamNews.Pause {
        switch reason {
        case .videoDeviceInUseByAnotherClient, .videoDeviceNotAvailableWithMultipleForegroundApps: .taken
        case .videoDeviceNotAvailableDueToSystemPressure: .tooWarm
        case .videoDeviceNotAvailableInBackground: .away
        default: .other
        }
    }

    static func heat(_ level: AVCaptureDevice.SystemPressureState.Level) -> WebcamHeat {
        switch level {
        case .serious: .warm
        case .critical, .shutdown: .hot
        default: .cool
        }
    }

    private static func position(_ side: WebcamChoice.Side) -> AVCaptureDevice.Position { side == .front ? .front : .back }

    private static func device(_ side: WebcamChoice.Side) -> AVCaptureDevice? {
        // The cameras behind each other as one, so zooming goes from lens to lens.
        let kinds: [AVCaptureDevice.DeviceType] = side == .front
            ? [.builtInWideAngleCamera, .builtInTrueDepthCamera, .builtInUltraWideCamera]
            : [.builtInTripleCamera, .builtInDualWideCamera, .builtInDualCamera, .builtInWideAngleCamera]
        let position = position(side)
        return kinds.lazy.compactMap { AVCaptureDevice.default($0, for: .video, position: position) }.first
    }

    private static func format(_ index: Int, _ format: AVCaptureDevice.Format) -> WebcamFormat {
        let size = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
        return WebcamFormat(
            index: index, width: Int(size.width), height: Int(size.height),
            mostFPS: format.videoSupportedFrameRateRanges.map(\.maxFrameRate).max() ?? 0,
            isPlain: CMFormatDescriptionGetMediaSubType(format.formatDescription) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
            isBinned: format.isVideoBinned
        )
    }
}

extension SystemWebcamCamera: WebcamCamera {}

extension SystemWebcamCamera: AVCaptureVideoDataOutputSampleBufferDelegate {
    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard let picture = CMSampleBufferGetImageBuffer(sample) else { return }
        pipeline?.show(picture, at: CMSampleBufferGetPresentationTimeStamp(sample))
    }
}
