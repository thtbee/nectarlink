// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import NectarlinkDesign
import SwiftUI
import UIKit

/// This iPhone as a PC's webcam: what the camera sees, start and stop, and how it looks.
struct WebcamScreen: View {
    let pcID: String

    @State private var center: WebcamCenter
    @State private var isResting = false
    @State private var touched = Date.now
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.openURL) private var openURL

    /// Untouched for so long, the screen goes dark.
    static var restsAfter: Double {
        #if DEBUG
        if WebcamPreview.requested() == .rest { return 3 }
        #endif
        return Stays.seconds(30)
    }

    static var title: String { String(localized: "webcam.title", defaultValue: "Webcam") }

    init(pcID: String, center: WebcamCenter = .shared) {
        self.pcID = pcID
        _center = State(initialValue: center)
    }

    private var name: String { name(of: pcID) }
    private func name(of pc: String) -> String { model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }
    private var isOn: Bool { center.pc == pcID }

    var body: some View {
        NLScreen(Self.title) {
            question
            if height == .compact {
                // How most people hold it for this: the picture on one side, the rest beside it. The button
                // comes first there: under the picture the tab bar covers a part of it.
                HStack(alignment: .top, spacing: NLSpace.md) {
                    picture
                    VStack(alignment: .leading, spacing: NLSpace.md) {
                        if !isAsked { button }
                        beside
                    }
                }
            } else {
                picture
                state
                if !isAsked { button }
                hint
                WebcamControls(center: center, isOn: isOn)
            }
        }
        .turnsWithPhone()
        .simultaneousGesture(TapGesture().onEnded { touched = .now })
        .onChange(of: center.zoom) { touched = .now }
        .onChange(of: center.phase) { touched = .now }
        .task(id: Rest(isLive: isLive, isResting: isResting, touched: touched)) { await rest() }
        .fullScreenCover(isPresented: $isResting) {
            WebcamRest(name: name, isLive: isLive) { isResting = false }
        }
        .onChange(of: isOn) { if !isOn { isResting = false } }
    }

    private var picture: some View {
        WebcamPicture(center: center, isOn: isOn, isHidden: isResting || scenePhase == .background, status: status)
    }

    private var hint: some View {
        NLText(
            String(localized: "webcam.keep_open", defaultValue: "Keep NectarLink open. The screen dims by itself, and iOS turns the camera off when you leave the app or lock your iPhone."), .callout
        )
        .accessibilityIdentifier("webcam.keep_open")
    }

    @ViewBuilder private var beside: some View {
        state
        WebcamControls(center: center, isOn: isOn)
        hint
    }

    private struct Rest: Hashable {
        var isLive: Bool
        var isResting: Bool
        var touched: Date
    }

    private var isLive: Bool { isOn && center.phase == .live(pc: pcID) }

    /// Never under VoiceOver: a dark screen has nothing to read.
    private func rest() async {
        guard isLive, !isResting, !voiceOver else { return }
        guard (try? await Task.sleep(for: .seconds(Self.restsAfter))) != nil else { return }
        isResting = true
    }

    // MARK: What a PC asks

    private var isAsked: Bool {
        if case .asked(let request) = center.phase { request.pc == pcID } else { false }
    }

    @ViewBuilder private var question: some View {
        if isAsked {
            NLCard(.hero) {
                NLText(String(localized: "webcam.asked", defaultValue: "\(name) wants to use your camera"), .headline)
                    .accessibilityIdentifier("webcam.asked")
                NLText(String(localized: "webcam.asked_what", defaultValue: "Apps on the PC then see what your camera sees, until you stop."), .callout)
                NLWrap(.fills) {
                    startButton
                    NLButton(String(localized: "action.not_now", defaultValue: "Not now"), kind: .secondary, fills: true) { Task { await center.stop() } }
                        .accessibilityIdentifier("webcam.no")
                }
            }
        }
    }

    // MARK: Start, stop, and what's going on

    private var startButton: some View {
        NLButton(String(localized: "webcam.start", defaultValue: "Start webcam"), icon: .webcam, fills: true) { Task { await center.start(on: pcID) } }
            .disabled(model.pc(pcID)?.isConnected != true || (center.pc != nil && !isOn))
            .accessibilityIdentifier("webcam.start")
    }

    @ViewBuilder private var button: some View {
        if isOn {
            NLButton(String(localized: "webcam.stop", defaultValue: "Stop webcam"), kind: .danger, fills: true) { Task { await center.stop() } }
                .accessibilityIdentifier("webcam.stop")
        } else {
            startButton
        }
    }

    private var status: String {
        switch center.phase {
        case .live where isOn: String(localized: "webcam.live", defaultValue: "Live on \(name)")
        case .starting where isOn: String(localized: "webcam.starting", defaultValue: "Starting…")
        case .paused(_, let why) where isOn: Self.words(for: why)
        default: String(localized: "webcam.off", defaultValue: "The camera is off")
        }
    }

    static func words(for why: WebcamNews.Pause) -> String {
        switch why {
        case .taken: String(localized: "webcam.taken", defaultValue: "Another app is using the camera.")
        case .tooWarm: String(localized: "webcam.too_warm", defaultValue: "Your iPhone is too warm. The camera comes back when it's cooler.")
        case .away, .other: String(localized: "webcam.paused", defaultValue: "The camera is paused.")
        }
    }

    @ViewBuilder private var state: some View {
        if let pc = model.pc(pcID), !pc.isConnected { PCOfflineNotice(pc: pc) }
        if case .ended(let pc, let why) = center.phase, pc == pcID {
            if center.isRefused {
                NLNotice(
                    why, kind: .error, button: String(localized: "action.open_settings", defaultValue: "Open Settings")
                ) { if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) } }
                    .accessibilityIdentifier("webcam.ended")
            } else {
                NLNotice(why, kind: .error).accessibilityIdentifier("webcam.ended")
            }
        }
        if let other = center.pc, other != pcID {
            NLNotice(
                String(localized: "webcam.elsewhere", defaultValue: "\(name(of: other)) has the camera now."),
                button: String(localized: "webcam.stop", defaultValue: "Stop webcam")
            ) { Task { await center.stop() } }
                .accessibilityIdentifier("webcam.elsewhere")
        }
        if isOn, center.heat > .cool {
            NLNotice(String(localized: "webcam.warm", defaultValue: "Your iPhone is getting warm, so the picture is simpler for a while."), kind: .warning)
                .accessibilityIdentifier("webcam.warm")
        }
    }
}

/// What the camera sees, or why there's nothing to see.
private struct WebcamPicture: View {
    let center: WebcamCenter
    let isOn: Bool
    let isHidden: Bool
    let status: String

    @Environment(\.nlTheme) private var theme

    private var shows: Bool { isOn && !isHidden && center.session != nil }

    var body: some View {
        ZStack {
            Color.black
            if shows, let session = center.session {
                CameraPreview(session: session, side: center.ability?.choice.side)
                    .accessibilityElement()
                    .accessibilityLabel(String(localized: "webcam.picture", defaultValue: "What the webcam sees"))
            } else {
                NLIcon.webcam.image.font(.system(size: 44)).foregroundStyle(.white.opacity(0.55)).accessibilityHidden(true)
            }
        }
        .aspectRatio(16 / 9, contentMode: .fit)
        .overlay(alignment: .bottomLeading) { badge }
        .clipShape(RoundedRectangle(cornerRadius: theme.shape.card, style: .continuous))
        // On its side the picture and the button under it still fit.
        .frame(maxWidth: 560)
        .frame(maxWidth: .infinity)
    }

    private var badge: some View {
        VStack(alignment: .leading, spacing: 0) {
            NLText(status, .callout)
            // Only while it does: paused, nothing is sent.
            if isOn, case .live = center.phase, let sent = center.ability?.choice {
                NLText(String(localized: "webcam.sent", defaultValue: "\(WebcamControls.name(sent.size)), \(sent.fps) pictures a second"), .caption)
            }
        }
        .foregroundStyle(.white)
        .padding(.horizontal, NLSpace.sm)
        .padding(.vertical, NLSpace.xs)
        .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .padding(NLSpace.sm)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("webcam.status")
    }
}

/// Which camera, how sharp, the light and the zoom.
private struct WebcamControls: View {
    let center: WebcamCenter
    let isOn: Bool

    static func name(_ size: WebcamChoice.Size) -> String { size == .p2160 ? "4K" : "\(size.rawValue)p" }

    var body: some View {
        group(String(localized: "webcam.camera", defaultValue: "Camera")) {
            Picker(String(localized: "webcam.camera", defaultValue: "Camera"), selection: Binding(get: { center.choice.side }, set: { center.turn(to: $0) })) {
                Text(String(localized: "webcam.back", defaultValue: "Back")).tag(WebcamChoice.Side.back)
                Text(String(localized: "webcam.front", defaultValue: "Front")).tag(WebcamChoice.Side.front)
            }
            .disabled(isOn && center.ability?.canTurn == false)
            .accessibilityIdentifier("webcam.side")
        }
        group(String(localized: "webcam.resolution", defaultValue: "Resolution")) {
            Picker(String(localized: "webcam.resolution", defaultValue: "Resolution"), selection: Binding(get: { shownSize }, set: { center.resize(to: $0) })) {
                ForEach(sizes, id: \.self) { Text(verbatim: Self.name($0)).tag($0) }
            }
            .accessibilityIdentifier("webcam.size")
        }
        if isOn, let ability = center.ability, ability.hasTorch || ability.zoom.canZoom {
            NLSection {
                if ability.hasTorch {
                    NLToggleRow(
                        String(localized: "webcam.torch", defaultValue: "Flashlight"), icon: .flashlight, isOn: Binding(get: { center.torchIsOn }, set: { center.torch($0) })
                    )
                    .accessibilityIdentifier("webcam.torch")
                }
                if ability.zoom.canZoom {
                    NLSliderRow(
                        String(localized: "webcam.zoom", defaultValue: "Zoom"), icon: .zoomIn,
                        value: Binding(get: { Self.position(center.zoom, ability.zoom) }, set: { center.zoom(to: Self.zoom($0, ability.zoom)) }),
                        format: { Self.words(Self.zoom($0, ability.zoom)) }
                    )
                    .accessibilityIdentifier("webcam.zoom")
                    NLWrap {
                        ForEach(ability.zoom.steps, id: \.self) { step in
                            NLButton(Self.words(step), kind: abs(center.zoom - step) < 0.08 ? .primary : .secondary, size: .compact) { center.zoom(to: step) }
                                .accessibilityAddTraits(abs(center.zoom - step) < 0.08 ? .isSelected : [])
                        }
                    }
                    .padding(.horizontal, NLSpace.md)
                    .padding(.bottom, NLSpace.sm)
                }
            }
        }
    }

    /// 4K only once it's known that this camera can. What was chosen stays chosen.
    private var sizes: [WebcamChoice.Size] {
        let most = isOn ? center.ability?.largest ?? .p2160 : .p2160
        return WebcamChoice.Size.allCases.filter { $0 <= most }
    }

    private var shownSize: WebcamChoice.Size { min(center.choice.size, sizes.last ?? .p720) }

    /// Each step of the slider makes it as much larger as the one before.
    static func position(_ zoom: Double, _ range: WebcamZoom) -> Double {
        guard range.canZoom, range.least > 0 else { return 0 }
        return log(range.within(zoom) / range.least) / log(range.most / range.least)
    }

    static func zoom(_ position: Double, _ range: WebcamZoom) -> Double {
        guard range.canZoom, range.least > 0 else { return range.least }
        return range.least * pow(range.most / range.least, min(max(position, 0), 1))
    }

    static func words(_ zoom: Double) -> String { zoom.formatted(.number.precision(.fractionLength(0...1))) + "×" }

    private func group(_ title: String, @ViewBuilder _ picker: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            NLSectionTitle(title)
            picker().pickerStyle(.segmented).accessibilityLabel(title)
        }
    }
}

/// The camera's own layer, level whichever way the iPhone is held.
private struct CameraPreview: UIViewRepresentable {
    let session: AVCaptureSession
    /// Another camera is another way up. Nothing until one runs.
    let side: WebcamChoice.Side?

    func makeUIView(context: Context) -> PreviewView {
        let view = PreviewView()
        view.preview.videoGravity = .resizeAspect
        view.preview.session = session
        return view
    }

    func updateUIView(_ view: PreviewView, context: Context) { view.level() }

    static func dismantleUIView(_ view: PreviewView, coordinator: ()) {
        view.stop()
    }

    final class PreviewView: UIView {
        private var coordinator: AVCaptureDevice.RotationCoordinator?
        private var watch: NSKeyValueObservation?

        override static var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

        var preview: AVCaptureVideoPreviewLayer {
            guard let layer = layer as? AVCaptureVideoPreviewLayer else { preconditionFailure("layerClass says what this is") }
            return layer
        }

        func level() {
            guard let device = preview.session?.inputs.compactMap({ ($0 as? AVCaptureDeviceInput)?.device }).first, coordinator?.device != device else { return }
            let new = AVCaptureDevice.RotationCoordinator(device: device, previewLayer: preview)
            coordinator = new
            watch = new.observe(\.videoRotationAngleForHorizonLevelPreview, options: [.initial, .new]) { [weak self] _, _ in
                Task { @MainActor in self?.turn() }
            }
        }

        private func turn() {
            guard let angle = coordinator?.videoRotationAngleForHorizonLevelPreview, let connection = preview.connection,
                  connection.isVideoRotationAngleSupported(angle) else { return }
            connection.videoRotationAngle = angle
        }

        func stop() {
            watch?.invalidate()
            watch = nil
            coordinator = nil
            preview.session = nil
        }
    }
}

/// The dark screen while the webcam goes on: less heat, less battery, nothing burnt in.
private struct WebcamRest: View {
    let name: String
    let isLive: Bool
    let wake: () -> Void

    @State private var light = DeskLight()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        TimelineView(.everyMinute) { timeline in
            VStack(spacing: NLSpace.xs) {
                NLText(
                    isLive ? String(localized: "webcam.live", defaultValue: "Live on \(name)") : String(localized: "webcam.paused", defaultValue: "The camera is paused."), .headline
                )
                NLText(String(localized: "webcam.wake", defaultValue: "Tap for the controls"), .callout)
            }
            .foregroundStyle(.white.opacity(0.45))
            .multilineTextAlignment(.center)
            .padding(NLSpace.lg)
            .offset(reduceMotion ? .zero : DeskDrift.offset(minute: Int(timeline.date.timeIntervalSince1970 / 60)))
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background { Color.black.ignoresSafeArea() }
        .contentShape(.rect)
        .onTapGesture(perform: wake)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default, wake)
        .accessibilityIdentifier("webcam.rest")
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .onAppear { light.dim(to: DeskNight.brightness) }
        .onDisappear { light.restore() }
        // Another app gets the light the user chose.
        .onChange(of: scenePhase) { scenePhase == .active ? light.dim(to: DeskNight.brightness) : light.restore() }
    }
}

/// For Home and the PC's page while the camera is on: what's going on, and Stop.
struct WebcamNotice: View {
    @State private var center = WebcamCenter.shared
    @Environment(AppModel.self) private var model

    var body: some View {
        if let pc = center.pc {
            let name = model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
            NLNotice(
                String(localized: "webcam.in_use", defaultValue: "Your camera is the webcam of \(name)."),
                button: String(localized: "webcam.stop", defaultValue: "Stop webcam")
            ) { Task { await center.stop() } }
                .accessibilityIdentifier("webcam.notice")
        }
    }
}
