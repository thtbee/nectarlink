// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Writes a test video the way an iPhone does, with Apple's own writer: a QuickTime file
// with a turn, its sound as AAC and, after it, as spatial audio, and a track of metadata.
// The pictures are taken over as they are.
//
//   swift iphone.swift hlg-hevc.mp4 iphone-hlg.mov

import AVFoundation

func stop(_ why: String) -> Never {
    print(why)
    exit(1)
}

/// A quiet tone of a second, `channels` at once.
func tone(_ layout: AVAudioChannelLayout) -> [CMSampleBuffer] {
    let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, interleaved: true, channelLayout: layout)
    let channels = Int(format.channelCount)
    return stride(from: 0, to: 48_000, by: 4_800).map { start in
        guard let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 4_800), let data = pcm.floatChannelData?[0] else { stop("no buffer") }
        pcm.frameLength = 4_800
        for frame in 0..<4_800 {
            let value = Float(sin(2 * .pi * 440 * Double(start + frame) / 48_000) * 0.2)
            for channel in 0..<channels { data[frame * channels + channel] = value }
        }
        var timing = CMSampleTimingInfo(
            duration: CMTime(value: 1, timescale: 48_000), presentationTimeStamp: CMTime(value: CMTimeValue(start), timescale: 48_000), decodeTimeStamp: .invalid
        )
        var sample: CMSampleBuffer?
        CMSampleBufferCreate(
            allocator: nil, dataBuffer: nil, dataReady: false, makeDataReadyCallback: nil, refcon: nil, formatDescription: format.formatDescription,
            sampleCount: 4_800, sampleTimingEntryCount: 1, sampleTimingArray: &timing, sampleSizeEntryCount: 0, sampleSizeArray: nil, sampleBufferOut: &sample
        )
        guard let sample, CMSampleBufferSetDataBufferFromAudioBufferList(
            sample, blockBufferAllocator: nil, blockBufferMemoryAllocator: nil, flags: 0, bufferList: pcm.audioBufferList
        ) == noErr else { stop("no sound") }
        return sample
    }
}

guard CommandLine.arguments.count == 3 else { stop("swift iphone.swift FROM TO") }
let from = AVURLAsset(url: URL(filePath: CommandLine.arguments[1])), to = URL(filePath: CommandLine.arguments[2])
try? FileManager.default.removeItem(at: to)

guard let video = try await from.loadTracks(withMediaType: .video).first else { stop("no video") }
let videoFormat = try await video.load(.formatDescriptions).first
let reader = try AVAssetReader(asset: from)
let pictures = AVAssetReaderTrackOutput(track: video, outputSettings: nil)
reader.add(pictures)
reader.startReading()

let writer = try AVAssetWriter(outputURL: to, fileType: .mov)
writer.metadata = [(AVMetadataIdentifier.quickTimeMetadataMake, "Apple"), (.quickTimeMetadataSoftware, "27.2")].map { identifier, value in
    let item = AVMutableMetadataItem()
    item.identifier = identifier
    item.value = value as NSString
    item.dataType = kCMMetadataBaseDataType_UTF8 as String
    return item
}

let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: videoFormat)
// Held upright.
videoInput.transform = CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: 180, ty: 0)
videoInput.mediaTimeScale = 600

let stereo = AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_Stereo)!
let soundInput = AVAssetWriterInput(mediaType: .audio, outputSettings: [
    AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 2, AVEncoderBitRateKey: 64_000,
])

let ambisonic = AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_HOA_ACN_SN3D | 4)!
let spatialInput = AVAssetWriterInput(mediaType: .audio, outputSettings: [
    AVFormatIDKey: kAudioFormatAPAC, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 4,
    AVChannelLayoutKey: Data(bytes: ambisonic.layout, count: MemoryLayout<AudioChannelLayout>.size), AVEncoderBitRateKey: 192_000,
    AVEncoderContentSourceKey: AVAudioContentSource.appleAV_Spatial_Offline.rawValue,
])

let specification = [
    kCMMetadataFormatDescriptionMetadataSpecificationKey_Identifier: "mdta/com.apple.quicktime.video-orientation",
    kCMMetadataFormatDescriptionMetadataSpecificationKey_DataType: kCMMetadataBaseDataType_SInt16,
] as CFDictionary
var metadataFormat: CMFormatDescription?
CMMetadataFormatDescriptionCreateWithMetadataSpecifications(
    allocator: nil, metadataType: kCMMetadataFormatType_Boxed, metadataSpecifications: [specification] as CFArray, formatDescriptionOut: &metadataFormat
)
let metadataInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: metadataFormat)
let metadata = AVAssetWriterInputMetadataAdaptor(assetWriterInput: metadataInput)
let orientation = AVMutableMetadataItem()
orientation.identifier = AVMetadataIdentifier("mdta/com.apple.quicktime.video-orientation")
orientation.dataType = kCMMetadataBaseDataType_SInt16 as String
orientation.value = NSNumber(value: Int16(6))
let group = AVTimedMetadataGroup(items: [orientation], timeRange: CMTimeRange(start: .zero, duration: CMTime(value: 1, timescale: 1)))

guard writer.canAdd(videoInput), writer.canAdd(soundInput), writer.canAdd(metadataInput) else { stop("the writer doesn't take it") }
writer.add(videoInput)
writer.add(soundInput)
let hasSpatial = CommandLine.arguments[2].contains("plain") == false && writer.canAdd(spatialInput)
print("spatial audio:", hasSpatial)
if hasSpatial {
    writer.add(spatialInput)
    let either = AVAssetWriterInputGroup(inputs: [soundInput, spatialInput], defaultInput: soundInput)
    if writer.canAdd(either) { writer.add(either) }
}
writer.add(metadataInput)
guard writer.startWriting() else { stop("can't start: \(String(describing: writer.error))") }
writer.startSession(atSourceTime: .zero)

var waiting: [(input: AVAssetWriterInput, next: () -> Bool)] = []
waiting.append((videoInput, { pictures.copyNextSampleBuffer().map { videoInput.append($0) } ?? false }))
for (input, layout) in [(soundInput, stereo)] + (hasSpatial ? [(spatialInput, ambisonic)] : []) {
    var left = tone(layout)[...]
    waiting.append((input, { left.popFirst().map { input.append($0) } ?? false }))
}
var said = false
waiting.append((metadataInput, {
    defer { said = true }
    return !said && metadata.append(group)
}))
while !waiting.isEmpty {
    guard writer.status == .writing else { stop("it stopped: \(String(describing: writer.error))") }
    waiting.removeAll { input, next in
        guard input.isReadyForMoreMediaData else { return false }
        if next() { return false }
        input.markAsFinished()
        return true
    }
    usleep(1_000)
}
writer.endSession(atSourceTime: CMTime(value: 1, timescale: 1))
await writer.finishWriting()
guard writer.status == .completed else { stop("not written: \(String(describing: writer.error))") }

for track in try await AVURLAsset(url: to).load(.tracks) {
    let kinds = try await track.load(.formatDescriptions).map { CMFormatDescriptionGetMediaSubType($0) }
    let letters = kinds.map { kind in String(decoding: [24, 16, 8, 0].map { UInt8(truncatingIfNeeded: kind >> $0) }, as: UTF8.self) }
    print(track.trackID, track.mediaType.rawValue, letters, try await track.load(.isEnabled), try await track.load(.preferredTransform))
}
