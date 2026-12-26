// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AVFoundation
import Foundation
import NectarlinkCore
import Synchronization
import UniformTypeIdentifiers

/// Gives Apple's player a file that lies on a PC.
final class PCFileLoader: NSObject, AVAssetResourceLoaderDelegate, Sendable {
    private let reader: PieceReader
    private let type: String?
    private let running = Mutex<[ObjectIdentifier: Task<Void, Never>]>([:])
    private let queue = DispatchQueue(label: "app.nectarlink.watch")

    /// Apple's request, which is made for being answered from any thread.
    private struct Request: @unchecked Sendable {
        let value: AVAssetResourceLoadingRequest
    }

    init(_ file: WatchFileOffer, node: NectarlinkNode, pc: String) {
        type = UTType(filenameExtension: (file.name as NSString).pathExtension)?.identifier
        reader = PieceReader(size: file.size) { offset, length in
            // The core's call waits for the PC: on a thread that may.
            try await withCheckedThrowingContinuation { done in
                DispatchQueue.global(qos: .userInitiated).async {
                    done.resume(with: Result { try node.watchFileRead(peer: pc, offset: offset, length: length).data })
                }
            }
        }
    }

    /// What to hand to `AVPlayer`. Keep the loader as long as it plays: the asset doesn't.
    func asset() -> AVURLAsset {
        let asset = AVURLAsset(url: URL(string: "nectarlink-file://video")!)
        asset.resourceLoader.setDelegate(self, queue: queue)
        return asset
    }

    func close() {
        let tasks = running.withLock { running in
            defer { running = [:] }
            return Array(running.values)
        }
        for task in tasks { task.cancel() }
        let reader = reader
        Task { await reader.close() }
    }

    func resourceLoader(_ loader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource loading: AVAssetResourceLoadingRequest) -> Bool {
        if let about = loading.contentInformationRequest {
            about.contentType = type
            about.contentLength = Int64(clamping: reader.size)
            about.isByteRangeAccessSupported = true
        }
        guard loading.dataRequest != nil else {
            loading.finishLoading()
            return true
        }
        let (request, reader, id) = (Request(value: loading), reader, ObjectIdentifier(loading))
        let task = Task { [weak self] in
            await Self.fill(request, from: reader)
            _ = self?.running.withLock { $0.removeValue(forKey: id) }
        }
        running.withLock { $0[id] = task }
        return true
    }

    func resourceLoader(_ loader: AVAssetResourceLoader, didCancel loading: AVAssetResourceLoadingRequest) {
        running.withLock { $0.removeValue(forKey: ObjectIdentifier(loading)) }?.cancel()
    }

    private static func fill(_ request: Request, from reader: PieceReader) async {
        guard let data = request.value.dataRequest else { return }
        var offset = UInt64(max(data.currentOffset, 0))
        let end = data.requestsAllDataToEndOfResource ? reader.size : min(UInt64(max(data.requestedOffset, 0)) + UInt64(max(data.requestedLength, 0)), reader.size)
        do {
            while offset < end {
                try Task.checkCancellation()
                let part = try await reader.data(at: offset, length: Int(min(end - offset, PieceReader.piece)))
                guard !part.isEmpty else { break }
                guard !request.value.isCancelled else { return }
                data.respond(with: part)
                offset += UInt64(part.count)
            }
            request.value.finishLoading()
        } catch {
            if !request.value.isCancelled { request.value.finishLoading(with: error) }
        }
    }
}
