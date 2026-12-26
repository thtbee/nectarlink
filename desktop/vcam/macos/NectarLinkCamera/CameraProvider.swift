// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//
// CameraProvider.swift — CoreMediaIO Camera Extension (`CMIOExtensionProviderSource`)
// exposing "NectarLink Webcam" to macOS video apps (Zoom, Teams, Meet, FaceTime, Photo Booth).

import Accelerate
import CoreMedia
import CoreMediaIO
import CoreVideo
import Foundation
import os

private let log = Logger(subsystem: "app.nectarlink.desktop.camera-extension", category: "vcam")

private let kDeviceUUID = UUID(uuidString: "8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A40")!
private let kStreamUUID = UUID(uuidString: "8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A41")!
private let kSinkStreamUUID = UUID(uuidString: "8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A42")!

/// Sizes of the frames NectarLink pushes into the sink stream: 1920x1080 for a
/// landscape picture, 1080x1920 for a portrait one. Keep in step with
/// `kSinkLongEdge` / `kSinkShortEdge` in `desktop/app/cpp/mac_vcam.mm`.
private let kSinkLongEdge: Int32 = 1920
private let kSinkShortEdge: Int32 = 1080

/// Landscape sizes of the camera stream, then the same sizes as portrait. A
/// portrait picture gets a portrait format, so it fills the frame instead of
/// sitting between bars in a landscape one.
private let kLandscapeSizes: [(Int32, Int32)] = [(1280, 720), (1920, 1080), (3840, 2160)]

/// The newest frame the app pushed into the sink stream. The system extension
/// runs as `_cmiodalassistants`, so it can't read a file the user's app writes:
/// the app sends frames through CoreMediaIO instead.
final class LatestFrame {
    private let lock = NSLock()
    private var buffer: CVImageBuffer?
    /// Uptime, not wall-clock time: a clock step must not freeze the last frame
    /// or bring the idle slate early.
    private var receivedAt: TimeInterval?

    func store(_ image: CVImageBuffer) {
        lock.lock()
        buffer = image
        receivedAt = ProcessInfo.processInfo.systemUptime
        lock.unlock()
    }

    func clear() {
        lock.lock()
        buffer = nil
        receivedAt = nil
        lock.unlock()
    }

    /// The newest frame, unless it arrived longer than `maxAge` seconds ago.
    func current(maxAge: TimeInterval) -> CVImageBuffer? {
        lock.lock()
        defer { lock.unlock() }
        guard let buffer, let receivedAt, ProcessInfo.processInfo.systemUptime - receivedAt <= maxAge else {
            return nil
        }
        return buffer
    }
}

/// Whether `image` is a 32BGRA frame the camera can copy from. Any local app may
/// write to the sink, so a frame is checked before it's read.
private func isUsableFrame(_ image: CVImageBuffer) -> Bool {
    let width = CVPixelBufferGetWidth(image)
    let height = CVPixelBufferGetHeight(image)
    return CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA
        && width > 0 && height > 0
        && CVPixelBufferGetBytesPerRow(image) >= width * 4
}

/// The stream NectarLink's app writes to: it consumes the sample buffers the app
/// enqueues and hands the newest to the camera stream.
final class NectarLinkSinkSource: NSObject, CMIOExtensionStreamSource {
    private(set) var stream: CMIOExtensionStream!
    private let streamFormats: [CMIOExtensionStreamFormat]
    private let frames: LatestFrame
    private let lock = NSLock()
    private var client: CMIOExtensionClient?
    // All of these are read and written from more than one queue: keep them under `lock`.
    private var consuming = false
    /// Changes at each start and stop, so a retry left over from an earlier
    /// start can't run a second consume loop.
    private var generation = 0
    private var received = 0
    private var loggedError = false
    private let queue = DispatchQueue(label: "com.nectarlink.desktop.camera-extension.sink", qos: .userInteractive)

    init(localizedName: String, streamID: UUID, frames: LatestFrame) {
        self.frames = frames
        let frameDuration = CMTime(value: 1, timescale: 30)
        self.streamFormats = [(kSinkLongEdge, kSinkShortEdge), (kSinkShortEdge, kSinkLongEdge)].compactMap { w, h in
            var desc: CMFormatDescription?
            CMVideoFormatDescriptionCreate(
                allocator: kCFAllocatorDefault,
                codecType: kCVPixelFormatType_32BGRA,
                width: w,
                height: h,
                extensions: nil,
                formatDescriptionOut: &desc
            )
            return desc.map {
                CMIOExtensionStreamFormat(
                    formatDescription: $0,
                    maxFrameDuration: frameDuration,
                    minFrameDuration: frameDuration,
                    validFrameDurations: nil
                )
            }
        }
        super.init()
        self.stream = CMIOExtensionStream(
            localizedName: localizedName,
            streamID: streamID,
            direction: .sink,
            clockType: .hostTime,
            source: self
        )
    }

    var formats: [CMIOExtensionStreamFormat] {
        streamFormats
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        [
            .streamActiveFormatIndex,
            .streamSinkBufferQueueSize,
            .streamSinkBuffersRequiredForStartup,
            .streamSinkBufferUnderrunCount,
            .streamSinkEndOfData,
        ]
    }

    func streamProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionStreamProperties {
        let props = CMIOExtensionStreamProperties(dictionary: [:])
        if properties.contains(.streamActiveFormatIndex) {
            props.activeFormatIndex = 0
        }
        if properties.contains(.streamSinkBufferQueueSize) {
            props.sinkBufferQueueSize = 3
        }
        if properties.contains(.streamSinkBuffersRequiredForStartup) {
            props.sinkBuffersRequiredForStartup = 1
        }
        if properties.contains(.streamSinkBufferUnderrunCount) {
            props.sinkBufferUnderrunCount = 0
        }
        if properties.contains(.streamSinkEndOfData) {
            props.sinkEndOfData = 0
        }
        return props
    }

    func setStreamProperties(_ streamProperties: CMIOExtensionStreamProperties) throws {}

    func authorizedToStartStream(for client: CMIOExtensionClient) -> Bool {
        lock.lock()
        self.client = client
        lock.unlock()
        log.notice("sink: client authorized")
        return true
    }

    func startStream() throws {
        lock.lock()
        let client = self.client
        let alreadyConsuming = consuming
        let start = client != nil && !alreadyConsuming
        if start {
            consuming = true
            generation += 1
            received = 0
            loggedError = false
        }
        let current = generation
        lock.unlock()
        log.notice("sink: startStream client=\(client != nil, privacy: .public) alreadyConsuming=\(alreadyConsuming, privacy: .public)")
        guard start, let client else { return }
        consume(from: client, generation: current)
    }

    func stopStream() throws {
        lock.lock()
        consuming = false
        generation += 1
        let total = received
        lock.unlock()
        frames.clear()
        log.notice("sink: stopStream after \(total, privacy: .public) frames")
    }

    private func isCurrent(_ generation: Int) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return consuming && self.generation == generation
    }

    /// Counts a frame; returns its number, and whether a first error should be logged.
    private func countFrame() -> Int {
        lock.lock()
        defer { lock.unlock() }
        received += 1
        return received
    }

    private func shouldLogError() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if loggedError { return false }
        loggedError = true
        return true
    }

    private func consume(from client: CMIOExtensionClient, generation: Int) {
        guard isCurrent(generation) else { return }
        stream.consumeSampleBuffer(from: client) { [weak self] sampleBuffer, _, _, _, error in
            guard let self, self.isCurrent(generation) else { return }
            if let sampleBuffer, let image = CMSampleBufferGetImageBuffer(sampleBuffer) {
                if isUsableFrame(image) {
                    self.frames.store(image)
                    let received = self.countFrame()
                    if received == 1 || received % 300 == 0 {
                        log.notice("sink: frame \(received, privacy: .public) \(CVPixelBufferGetWidth(image), privacy: .public)x\(CVPixelBufferGetHeight(image), privacy: .public)")
                    }
                }
                self.consume(from: client, generation: generation)
            } else {
                if let error, self.shouldLogError() {
                    log.error("sink: consume failed: \(String(describing: error), privacy: .public)")
                }
                // Nothing queued yet; don't spin while the app catches up.
                self.queue.asyncAfter(deadline: .now() + .milliseconds(10)) { [weak self] in
                    self?.consume(from: client, generation: generation)
                }
            }
        }
    }
}

final class NectarLinkStreamSource: NSObject, CMIOExtensionStreamSource {
    private(set) var stream: CMIOExtensionStream!
    private let device: CMIOExtensionDevice
    private let streamFormats: [CMIOExtensionStreamFormat]
    // Read from the camera's queue and from the system's property calls: under `stateLock`.
    private let stateLock = NSLock()
    private var activeFormatIndex = 0
    private var streamingClients = Set<CMIOExtensionClient>()
    private var timer: DispatchSourceTimer?
    private let queue = DispatchQueue(label: "com.nectarlink.desktop.camera-extension.stream", qos: .userInteractive)
    private let frames: LatestFrame
    /// A frame older than this is the phone gone quiet: show the idle slate again.
    private static let staleAfter: TimeInterval = 1.0
    private var pixelBufferPool: CVPixelBufferPool?
    private var poolWidth = 0
    private var poolHeight = 0

    init(localizedName: String, streamID: UUID, device: CMIOExtensionDevice, frames: LatestFrame) {
        self.device = device
        self.frames = frames
        let resolutions = kLandscapeSizes + kLandscapeSizes.map { ($0.1, $0.0) }
        var formats: [CMIOExtensionStreamFormat] = []
        for (w, h) in resolutions {
            var desc: CMFormatDescription?
            let status = CMVideoFormatDescriptionCreate(
                allocator: kCFAllocatorDefault,
                codecType: kCVPixelFormatType_32BGRA,
                width: w,
                height: h,
                extensions: nil,
                formatDescriptionOut: &desc
            )
            if status == noErr, let desc {
                let frameDuration = CMTime(value: 1, timescale: 30)
                formats.append(
                    CMIOExtensionStreamFormat(
                        formatDescription: desc,
                        maxFrameDuration: frameDuration,
                        minFrameDuration: frameDuration,
                        validFrameDurations: nil
                    )
                )
            }
        }
        self.streamFormats = formats
        super.init()
        self.stream = CMIOExtensionStream(
            localizedName: localizedName,
            streamID: streamID,
            direction: .source,
            clockType: .hostTime,
            source: self
        )
    }

    var formats: [CMIOExtensionStreamFormat] {
        streamFormats
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        [.streamActiveFormatIndex, .streamFrameDuration]
    }

    func streamProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionStreamProperties {
        let props = CMIOExtensionStreamProperties(dictionary: [:])
        if properties.contains(.streamActiveFormatIndex) {
            props.activeFormatIndex = currentFormatIndex
        }
        if properties.contains(.streamFrameDuration) {
            props.frameDuration = CMTime(value: 1, timescale: 30)
        }
        return props
    }

    func setStreamProperties(_ streamProperties: CMIOExtensionStreamProperties) throws {
        if let idx = streamProperties.activeFormatIndex, idx >= 0, idx < streamFormats.count {
            stateLock.lock()
            activeFormatIndex = idx
            stateLock.unlock()
        }
    }

    private var currentFormatIndex: Int {
        stateLock.lock()
        defer { stateLock.unlock() }
        return activeFormatIndex
    }

    func authorizedToStartStream(for client: CMIOExtensionClient) -> Bool {
        true
    }

    func startStream() throws {
        queue.async { [weak self] in
            self?.startTimerIfNeeded()
        }
    }

    func stopStream() throws {
        queue.async { [weak self] in
            self?.stopTimer()
        }
    }

    private func startTimerIfNeeded() {
        guard timer == nil else { return }
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now(), repeating: .nanoseconds(33_333_333), leeway: .milliseconds(2))
        t.setEventHandler { [weak self] in
            self?.emitFrame()
        }
        t.resume()
        timer = t
    }

    private func stopTimer() {
        timer?.cancel()
        timer = nil
    }

    private func ensurePool(width: Int, height: Int) -> CVPixelBufferPool? {
        if let pool = pixelBufferPool, poolWidth == width, poolHeight == height {
            return pool
        }
        pixelBufferPool = nil
        poolWidth = width
        poolHeight = height
        let attrs: [CFString: Any] = [
            kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey: width,
            kCVPixelBufferHeightKey: height,
            kCVPixelBufferIOSurfacePropertiesKey: [:],
        ]
        var pool: CVPixelBufferPool?
        CVPixelBufferPoolCreate(kCFAllocatorDefault, nil, attrs as CFDictionary, &pool)
        pixelBufferPool = pool
        return pool
    }

    private func currentDimensions() -> (Int, Int) {
        let format = streamFormats[currentFormatIndex]
        let dims = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
        return (Int(dims.width), Int(dims.height))
    }

    /// Moves to the same-size format of the other orientation when the picture
    /// turned, so apps get a full-frame portrait (or landscape) camera. The
    /// formats are the landscape sizes, then the portrait ones in the same order.
    private func followOrientation(of frame: CVImageBuffer?) {
        guard let frame else { return }
        let count = kLandscapeSizes.count
        let wantsPortrait = CVPixelBufferGetHeight(frame) > CVPixelBufferGetWidth(frame)
        stateLock.lock()
        let isPortrait = activeFormatIndex >= count
        guard wantsPortrait != isPortrait else {
            stateLock.unlock()
            return
        }
        activeFormatIndex = (activeFormatIndex + count) % (2 * count)
        let index = activeFormatIndex
        stateLock.unlock()
        stream.notifyPropertiesChanged([
            .streamActiveFormatIndex: CMIOExtensionPropertyState<AnyObject>(value: index as NSNumber)
        ])
        log.notice("camera: format \(index, privacy: .public) for a \(wantsPortrait ? "portrait" : "landscape", privacy: .public) picture")
    }

    private func emitFrame() {
        let latest = frames.current(maxAge: Self.staleAfter).flatMap { isUsableFrame($0) ? $0 : nil }
        followOrientation(of: latest)
        let (targetW, targetH) = currentDimensions()
        guard let pool = ensurePool(width: targetW, height: targetH) else { return }

        var pixelBuffer: CVPixelBuffer?
        guard CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, pool, &pixelBuffer) == kCVReturnSuccess,
              let pb = pixelBuffer
        else {
            return
        }

        CVPixelBufferLockBaseAddress(pb, [])
        defer { CVPixelBufferUnlockBaseAddress(pb, []) }

        if let baseAddress = CVPixelBufferGetBaseAddress(pb) {
            let dstBytesPerRow = CVPixelBufferGetBytesPerRow(pb)
            if let frame = latest, CVPixelBufferLockBaseAddress(frame, .readOnly) == kCVReturnSuccess {
                defer { CVPixelBufferUnlockBaseAddress(frame, .readOnly) }
                if let srcBase = CVPixelBufferGetBaseAddress(frame) {
                    copyAspectFitBGRX(
                        src: srcBase,
                        srcW: CVPixelBufferGetWidth(frame),
                        srcH: CVPixelBufferGetHeight(frame),
                        srcBytesPerRow: CVPixelBufferGetBytesPerRow(frame),
                        dst: baseAddress,
                        dstW: targetW,
                        dstH: targetH,
                        dstBytesPerRow: dstBytesPerRow
                    )
                } else {
                    fillIdleSlate(dst: baseAddress, width: targetW, height: targetH, bytesPerRow: dstBytesPerRow)
                }
            } else {
                fillIdleSlate(dst: baseAddress, width: targetW, height: targetH, bytesPerRow: dstBytesPerRow)
            }
        }

        var formatDesc: CMVideoFormatDescription?
        guard CMVideoFormatDescriptionCreateForImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pb,
            formatDescriptionOut: &formatDesc
        ) == noErr, let desc = formatDesc else {
            return
        }

        let now = CMClockGetTime(CMClockGetHostTimeClock())
        var timing = CMSampleTimingInfo(
            duration: CMTime(value: 1, timescale: 30),
            presentationTimeStamp: now,
            decodeTimeStamp: .invalid
        )
        var sampleBuffer: CMSampleBuffer?
        guard CMSampleBufferCreateForImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pb,
            dataReady: true,
            makeDataReadyCallback: nil,
            refcon: nil,
            formatDescription: desc,
            sampleTiming: &timing,
            sampleBufferOut: &sampleBuffer
        ) == noErr, let sbuf = sampleBuffer else {
            return
        }

        let hostNs = UInt64(CMTimeGetSeconds(now) * 1_000_000_000.0)
        stream.send(sbuf, discontinuity: [], hostTimeInNanoseconds: hostNs)
    }

    private func fillIdleSlate(dst: UnsafeMutableRawPointer, width: Int, height: Int, bytesPerRow: Int) {
        // Dark slate (#121318) in BGRA
        let slate: [UInt8] = [0x18, 0x13, 0x12, 0xFF]
        var target = vImage_Buffer(
            data: dst,
            height: vImagePixelCount(height),
            width: vImagePixelCount(width),
            rowBytes: bytesPerRow
        )
        vImageBufferFill_ARGB8888(&target, slate, vImage_Flags(kvImageNoFlags))
    }

    private func copyAspectFitBGRX(
        src: UnsafeRawPointer,
        srcW: Int,
        srcH: Int,
        srcBytesPerRow: Int,
        dst: UnsafeMutableRawPointer,
        dstW: Int,
        dstH: Int,
        dstBytesPerRow: Int
    ) {
        if srcW == dstW && srcH == dstH {
            for y in 0..<dstH {
                memcpy(dst.advanced(by: y * dstBytesPerRow), src.advanced(by: y * srcBytesPerRow), dstW * 4)
            }
            return
        }

        fillIdleSlate(dst: dst, width: dstW, height: dstH, bytesPerRow: dstBytesPerRow)
        let scale = min(Double(dstW) / Double(srcW), Double(dstH) / Double(srcH))
        let fitW = max(1, Int(Double(srcW) * scale))
        let fitH = max(1, Int(Double(srcH) * scale))
        let offX = (dstW - fitW) / 2
        let offY = (dstH - fitH) / 2

        var from = vImage_Buffer(
            data: UnsafeMutableRawPointer(mutating: src),
            height: vImagePixelCount(srcH),
            width: vImagePixelCount(srcW),
            rowBytes: srcBytesPerRow
        )
        let corner = dst.advanced(by: offY * dstBytesPerRow + offX * 4)
        var to = vImage_Buffer(
            data: corner,
            height: vImagePixelCount(fitH),
            width: vImagePixelCount(fitW),
            rowBytes: dstBytesPerRow
        )
        // "ARGB" is any four 8-bit channels: here B, G, R, A.
        guard vImageScale_ARGB8888(&from, &to, nil, vImage_Flags(kvImageNoFlags)) == kvImageNoError else {
            fillIdleSlate(dst: dst, width: dstW, height: dstH, bytesPerRow: dstBytesPerRow)
            return
        }
        for y in 0..<fitH {
            let row = corner.advanced(by: y * dstBytesPerRow).assumingMemoryBound(to: UInt32.self)
            for x in 0..<fitW {
                row[x] |= 0xFF00_0000
            }
        }
    }
}

final class NectarLinkDeviceSource: NSObject, CMIOExtensionDeviceSource {
    private(set) var device: CMIOExtensionDevice!
    private var streamSource: NectarLinkStreamSource!
    private var sinkSource: NectarLinkSinkSource!
    private let frames = LatestFrame()

    init(localizedName: String) {
        super.init()
        self.device = CMIOExtensionDevice(
            localizedName: localizedName,
            deviceID: kDeviceUUID,
            legacyDeviceID: nil,
            source: self
        )
        self.streamSource = NectarLinkStreamSource(
            localizedName: "NectarLink Video",
            streamID: kStreamUUID,
            device: self.device,
            frames: frames
        )
        self.sinkSource = NectarLinkSinkSource(
            localizedName: "NectarLink Video In",
            streamID: kSinkStreamUUID,
            frames: frames
        )
        do {
            try self.device.addStream(self.streamSource.stream)
            try self.device.addStream(self.sinkSource.stream)
        } catch {
            NSLog("NectarLinkCamera: failed to add stream: %@", String(describing: error))
        }
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        [.deviceTransportType, .deviceModel]
    }

    func deviceProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionDeviceProperties {
        let props = CMIOExtensionDeviceProperties(dictionary: [:])
        if properties.contains(.deviceTransportType) {
            // kIOAudioDeviceTransportTypeVirtual ('virt')
            props.transportType = 0x7669_7274
        }
        if properties.contains(.deviceModel) {
            props.model = "NectarLink Virtual Camera"
        }
        return props
    }

    func setDeviceProperties(_ deviceProperties: CMIOExtensionDeviceProperties) throws {}
}

final class NectarLinkProviderSource: NSObject, CMIOExtensionProviderSource {
    private(set) var provider: CMIOExtensionProvider!
    private var deviceSource: NectarLinkDeviceSource!

    init(clientQueue: DispatchQueue?) {
        super.init()
        self.provider = CMIOExtensionProvider(source: self, clientQueue: clientQueue)
        self.deviceSource = NectarLinkDeviceSource(localizedName: "NectarLink Webcam")
        do {
            try self.provider.addDevice(self.deviceSource.device)
        } catch {
            NSLog("NectarLinkCamera: failed to add device: %@", String(describing: error))
        }
    }

    func connect(to client: CMIOExtensionClient) throws {}
    func disconnect(from client: CMIOExtensionClient) {}

    var availableProperties: Set<CMIOExtensionProperty> {
        [.providerManufacturer]
    }

    func providerProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionProviderProperties {
        let props = CMIOExtensionProviderProperties(dictionary: [:])
        if properties.contains(.providerManufacturer) {
            props.manufacturer = "NectarLink"
        }
        return props
    }

    func setProviderProperties(_ providerProperties: CMIOExtensionProviderProperties) throws {}
}
