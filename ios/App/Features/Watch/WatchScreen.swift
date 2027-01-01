// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AVKit
import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// Whether a PC's video goes on in a small window over other apps: the connection stays up for it.
@MainActor
enum WatchWindow {
    static var isOpen = false
}

/// Play on phone, over the whole screen.
struct WatchScreen: View {
    let offer: WatchOffer
    /// The file can't be played here, so the PC streams it instead.
    @State private var isStreamed = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Group {
            if offer.playsHere, !isStreamed {
                WatchFile(offer: offer, close: { dismiss() }) { isStreamed = true }
            } else {
                WatchStream(offer: offer) { dismiss() }
            }
        }
        .background { Color.black.ignoresSafeArea() }
        .environment(\.colorScheme, .dark)
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .turnsWithPhone()
        .keepsScreenOn(true)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("watch")
    }
}

// MARK: - A file

/// The PC's video file in Apple's own player, from where the PC had got to.
private struct WatchFile: View {
    let offer: WatchOffer
    let close: () -> Void
    let stream: () -> Void

    @Environment(AppModel.self) private var model
    @State private var player: AVPlayer?
    @State private var loader: PCFileLoader?

    var body: some View {
        ZStack(alignment: .topLeading) {
            if let player { FilePlayer(player: player, title: offer.shownTitle, close: close).ignoresSafeArea() } else { Color.black }
        }
        .task { await play() }
        .onDisappear {
            player?.pause()
            loader?.close()
            WatchWindow.isOpen = false
        }
    }

    private func play() async {
        guard player == nil, let file = offer.file, let node = model.node else { return }
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        let loader = PCFileLoader(file, node: node, pc: offer.pc)
        let asset = loader.asset()
        self.loader = loader
        guard (try? await asset.load(.isPlayable)) == true else {
            loader.close()
            if !Task.isCancelled { stream() }
            return
        }
        let item = AVPlayerItem(asset: asset)
        let title = AVMutableMetadataItem()
        title.identifier = .commonIdentifierTitle
        title.value = offer.shownTitle as NSString
        item.externalMetadata = [title]
        let player = AVPlayer(playerItem: item)
        if file.positionMs > 0 {
            await player.seek(to: CMTime(value: CMTimeValue(file.positionMs), timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero)
        }
        self.player = player
        player.play()
        // The iPhone took over: the PC's player stops.
        let (pc, id) = (offer.pc, offer.player)
        await model.perform(pc: pc) { try await $0.mediaCommand(id: pc, player: id, action: .pause, position: nil) }
    }
}

private struct FilePlayer: UIViewControllerRepresentable {
    let player: AVPlayer
    let title: String
    let close: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(close: close) }

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let view = AVPlayerViewController()
        view.player = player
        view.allowsPictureInPicturePlayback = true
        view.canStartPictureInPictureAutomaticallyFromInline = true
        view.delegate = context.coordinator
        let done = UIButton(configuration: .glass(), primaryAction: UIAction(image: UIImage(systemName: "xmark")) { _ in close() })
        done.accessibilityLabel = String(localized: "gamepad.close", defaultValue: "Close")
        done.accessibilityIdentifier = "watch.close"
        done.translatesAutoresizingMaskIntoConstraints = false
        if let over = view.contentOverlayView {
            over.addSubview(done)
            NSLayoutConstraint.activate([
                done.topAnchor.constraint(equalTo: over.safeAreaLayoutGuide.topAnchor, constant: 8),
                done.leadingAnchor.constraint(equalTo: over.safeAreaLayoutGuide.leadingAnchor, constant: 16),
                done.widthAnchor.constraint(equalToConstant: 44), done.heightAnchor.constraint(equalToConstant: 44),
            ])
        }
        return view
    }

    func updateUIViewController(_ view: AVPlayerViewController, context: Context) {}

    @MainActor
    final class Coordinator: NSObject, @preconcurrency AVPlayerViewControllerDelegate {
        let close: () -> Void
        init(close: @escaping () -> Void) { self.close = close }

        func playerViewControllerDidStartPictureInPicture(_ controller: AVPlayerViewController) { WatchWindow.isOpen = true }
        func playerViewControllerDidStopPictureInPicture(_ controller: AVPlayerViewController) { WatchWindow.isOpen = false }
        func playerViewControllerShouldAutomaticallyDismissAtPictureInPictureStart(_ controller: AVPlayerViewController) -> Bool { false }
    }
}

// MARK: - A stream

/// The PC's player streamed, picture and sound. Nothing is pressed on the PC but its play button.
private struct WatchStream: View {
    let offer: WatchOffer
    let close: () -> Void

    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @State private var screen: PcScreenModel?
    @State private var sound = PCSound()
    @State private var window = StreamWindow()
    @State private var showsControls = true
    @State private var touched = Date.now
    /// When the PC last said where its player is.
    @State private var saidAt = Date.now

    private struct RunKey: Hashable {
        var isConnected: Bool
        var isWanted: Bool
        var core: ObjectIdentifier?
    }

    var body: some View {
        let pc = model.pc(offer.pc)
        let player = pc?.players.first { $0.id == offer.player }
        GeometryReader { space in
            ZStack {
                if let screen {
                    let frame = PictureMath(view: space.size, aspect: screen.aspect).frame
                    StreamPicture(video: screen.video, window: window)
                        .frame(width: frame.width, height: frame.height)
                        .opacity(screen.isShowing ? 1 : 0.3)
                    if let pc { state(pc, screen) }
                }
                if showsControls { controls(player).transition(.opacity) }
            }
            .frame(width: space.size.width, height: space.size.height)
        }
        .contentShape(.rect)
        .onTapGesture {
            showsControls.toggle()
            touched = .now
        }
        .nlAnimation(.fade, value: showsControls)
        .onAppear { open() }
        .onDisappear {
            window.stop()
            model.bridge.setStream(nil)
            sound.stop()
        }
        .onChange(of: [player?.title ?? "", String(player?.position ?? 0), String(player?.playing ?? true)]) { saidAt = .now }
        .onChange(of: player?.playing, initial: true) { _, isPlaying in window.isPlaying = isPlaying ?? true }
        .task(id: RunKey(isConnected: pc?.isConnected == true, isWanted: phase != .background || window.isOpen, core: model.node.map(ObjectIdentifier.init))) { await run() }
        // They stay until there's something to see.
        .task(id: [showsControls && screen?.isShowing == true ? touched : .distantPast]) {
            guard showsControls, screen?.isShowing == true, !voiceOver, (try? await Task.sleep(for: .seconds(Stays.seconds(4)))) != nil else { return }
            showsControls = false
        }
        .accessibilityAction(.escape, close)
    }

    private func open() {
        guard screen == nil else { return }
        let screen = PcScreenModel(pcID: offer.pc, source: .player(offer.player))
        self.screen = screen
        let (video, sound, id) = (screen.video, sound, offer.pc)
        model.bridge.setStream { event in
            if case let .pcAudioFrame(device, sampleRate, channels, pcm) = event {
                if device == id { sound.take(sampleRate: sampleRate, channels: channels, pcm: pcm) }
            } else {
                video.take(event)
            }
        }
        // Headphones pulled out: the PC's player waits, as a player on this iPhone would.
        sound.onUnplugged { if window.isPlaying { press(.pause) } }
        window.press = { press($0 ? .play : .pause) }
        window.restore = { showsControls = true }
    }

    private func run() async {
        guard phase != .background || window.isOpen, let screen, let node = model.node, let pc = model.pc(offer.pc), pc.isConnected else { return }
        await screen.run(node, overInternet: pc.route?.relayed == true)
        sound.stop()
    }

    private func press(_ action: MediaAction) {
        let (pc, player) = (offer.pc, offer.player)
        Task { await model.perform(pc: pc) { try await $0.mediaCommand(id: pc, player: player, action: action, position: nil) } }
    }

    @ViewBuilder
    private func state(_ pc: PC, _ screen: PcScreenModel) -> some View {
        if !pc.isConnected {
            PCOfflineNotice(pc: pc).frame(maxWidth: 380).padding(NLSpace.md)
        } else if let trouble = screen.trouble {
            NLCard {
                NLText(
                    trouble == .notAllowed || trouble == .ended
                        ? String(localized: "watch.over", defaultValue: "\(pc.name) stopped offering this. Send it again from there.")
                        : String(localized: "watch.failed", defaultValue: "This couldn't be played."), .headline
                )
                NLWrap {
                    NLButton(String(localized: "pc.try_again", defaultValue: "Try again"), size: .compact) { screen.tryAgain() }
                    NLButton(String(localized: "gamepad.close", defaultValue: "Close"), kind: .secondary, size: .compact, action: close)
                }
            }
            .frame(maxWidth: 380)
            .padding(NLSpace.md)
            .accessibilityIdentifier("watch.trouble")
        } else if !screen.isShowing {
            NLSpinner().foregroundStyle(.white)
        }
    }

    private func controls(_ player: MediaPlayer?) -> some View {
        VStack {
            HStack(spacing: NLSpace.sm) {
                round(.close, String(localized: "gamepad.close", defaultValue: "Close"), close).accessibilityIdentifier("watch.close")
                VStack(alignment: .leading, spacing: 2) {
                    NLText(offer.shownTitle, .headline, isName: true).lineLimit(1)
                    NLText(String(localized: "watch.from", defaultValue: "From \(offer.pcName)"), .footnote).opacity(0.8)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if window.isPossible {
                    round(.smallWindow, String(localized: "watch.window", defaultValue: "Small window")) { window.start() }.accessibilityIdentifier("watch.window")
                }
            }
            Spacer()
            let isPlaying = player?.playing ?? true
            HStack(spacing: NLSpace.xl) {
                if canSeek(player) { round(.back10, String(localized: "watch.back", defaultValue: "Back 10 seconds")) { skip(-10, player) } }
                round(
                    isPlaying ? .pause : .play,
                    isPlaying ? String(localized: "playing.pause", defaultValue: "Pause") : String(localized: "playing.play", defaultValue: "Play"), size: 64
                ) { press(isPlaying ? .pause : .play) }
                    .accessibilityIdentifier("watch.play")
                if canSeek(player) { round(.forward10, String(localized: "watch.forward", defaultValue: "Forward 10 seconds")) { skip(10, player) } }
            }
            .environment(\.layoutDirection, .leftToRight)
            Spacer()
        }
        .foregroundStyle(.white)
        .padding(NLSpace.md)
        .background {
            LinearGradient(colors: [.black.opacity(0.7), .black.opacity(0.25), .clear], startPoint: .top, endPoint: .bottom).ignoresSafeArea().allowsHitTesting(false)
        }
    }

    private func canSeek(_ player: MediaPlayer?) -> Bool { player.map { $0.actions.contains(.seek) && $0.position != nil } ?? false }

    private func skip(_ seconds: Int64, _ player: MediaPlayer?) {
        guard let player, let track = TrackPosition(player, saidAt: saidAt) else { return }
        let to = UInt64(min(max(track.at(.now) + Double(seconds), 0), track.duration) * 1000)
        let (pc, id) = (offer.pc, offer.player)
        touched = .now
        Task { await model.perform(pc: pc) { try await $0.mediaCommand(id: pc, player: id, action: .seek, position: to) } }
    }

    private func round(_ icon: NLIcon, _ label: String, size: CGFloat = NLSpace.target, _ action: @escaping () -> Void) -> some View {
        Button {
            touched = .now
            action()
        } label: {
            icon.image.font(.system(size: size * 0.4, weight: .semibold)).frame(width: size, height: size).background(.black.opacity(0.45), in: .circle).contentShape(.circle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// The streamed picture, and the layer Apple's small window takes over.
private struct StreamPicture: UIViewRepresentable {
    let video: ScreenVideo
    let window: StreamWindow

    func makeUIView(context: Context) -> LayerView {
        let view = LayerView()
        video.show(on: ScreenVideo.Screen(renderer: view.picture.sampleBufferRenderer))
        window.attach(view.picture)
        return view
    }

    func updateUIView(_ view: LayerView, context: Context) {}

    final class LayerView: UIView {
        override class var layerClass: AnyClass { AVSampleBufferDisplayLayer.self }
        var picture: AVSampleBufferDisplayLayer { layer as! AVSampleBufferDisplayLayer }
    }
}

/// Apple's small window over other apps, for a stream: it opens by itself when the app is left.
@MainActor
@Observable
final class StreamWindow: NSObject {
    private(set) var isOpen = false
    private(set) var isPossible = false
    var isPlaying = true {
        didSet { if isPlaying != oldValue { controller?.invalidatePlaybackState() } }
    }

    @ObservationIgnored var press: (Bool) -> Void = { _ in }
    @ObservationIgnored var restore: () -> Void = {}
    @ObservationIgnored private var controller: AVPictureInPictureController?

    func attach(_ layer: AVSampleBufferDisplayLayer) {
        guard AVPictureInPictureController.isPictureInPictureSupported() else { return }
        let made = AVPictureInPictureController(contentSource: .init(sampleBufferDisplayLayer: layer, playbackDelegate: self))
        made.delegate = self
        made.canStartPictureInPictureAutomaticallyFromInline = true
        // The PC's player goes on by itself: there's no skipping in the window.
        made.requiresLinearPlayback = true
        controller = made
        isPossible = true
    }

    func start() { controller?.startPictureInPicture() }

    func stop() {
        controller?.stopPictureInPicture()
        controller = nil
        set(false)
    }

    private func set(_ isOpen: Bool) {
        self.isOpen = isOpen
        WatchWindow.isOpen = isOpen
    }
}

extension StreamWindow: @preconcurrency AVPictureInPictureControllerDelegate {
    func pictureInPictureControllerWillStartPictureInPicture(_ controller: AVPictureInPictureController) { set(true) }
    func pictureInPictureControllerDidStopPictureInPicture(_ controller: AVPictureInPictureController) { set(false) }
    func pictureInPictureController(_ controller: AVPictureInPictureController, failedToStartPictureInPictureWithError error: any Error) { set(false) }
    func pictureInPictureController(
        _ controller: AVPictureInPictureController, restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void
    ) {
        restore()
        done(true)
    }
}

extension StreamWindow: @preconcurrency AVPictureInPictureSampleBufferPlaybackDelegate {
    func pictureInPictureController(_ controller: AVPictureInPictureController, setPlaying playing: Bool) { press(playing) }
    func pictureInPictureControllerTimeRangeForPlayback(_ controller: AVPictureInPictureController) -> CMTimeRange {
        CMTimeRange(start: .negativeInfinity, duration: .positiveInfinity)
    }
    func pictureInPictureControllerIsPlaybackPaused(_ controller: AVPictureInPictureController) -> Bool { !isPlaying }
    func pictureInPictureController(_ controller: AVPictureInPictureController, didTransitionToRenderSize size: CMVideoDimensions) {}
    func pictureInPictureController(_ controller: AVPictureInPictureController, skipByInterval interval: CMTime, completion done: @escaping () -> Void) { done() }
}
