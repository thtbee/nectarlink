// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AVFoundation
import SwiftUI
import UIKit

/// The PC's picture and the fingers on it. It moves and zooms the picture itself, so nothing in
/// SwiftUI is worked out again while a finger moves or a picture comes.
struct PictureGlass: UIViewRepresentable {
    let video: ScreenVideo
    var aspect: Double
    var mode: ScreenTracker.Mode
    var speed: Double
    /// The PC takes input now.
    var isLive: Bool
    var isShowing: Bool
    /// Another source was picked: the old picture isn't it.
    var isAnother: Bool
    /// The PC's screens, and the one shown, for three fingers sideways.
    var screens: (count: Int, index: Int)
    var pointerColor: Color
    var send: @MainActor ([RemoteInput]) -> Void
    var goTo: @MainActor (Int) -> Void
    var link: Link

    /// The buttons' way in: a click where the pointer is.
    @MainActor
    final class Link {
        fileprivate weak var view: PictureView?

        func click(_ button: MouseButton) { view?.click(button) }
    }

    func makeUIView(context: Context) -> PictureView {
        let view = PictureView()
        video.show(on: ScreenVideo.Screen(renderer: view.picture.sampleBufferRenderer))
        return view
    }

    func updateUIView(_ view: PictureView, context: Context) {
        view.send = send
        view.goTo = goTo
        view.pointerColor = UIColor(pointerColor)
        view.screens = screens
        view.set(aspect: aspect, mode: mode, speed: speed, isLive: isLive)
        view.show(isShowing ? 1 : isAnother ? 0 : 0.35)
        link.view = view
    }

    static func dismantleUIView(_ view: PictureView, coordinator: ()) { view.letGo() }
}

final class PictureView: UIView {
    let picture = AVSampleBufferDisplayLayer()
    var send: @MainActor ([RemoteInput]) -> Void = { _ in }
    var goTo: @MainActor (Int) -> Void = { _ in }
    var screens = (count: 0, index: 0) {
        didSet { tracker.canSwipe = screens.count > 1 }
    }
    var pointerColor: UIColor = .tintColor {
        didSet { ring.strokeColor = pointerColor.cgColor }
    }

    private var tracker = ScreenTracker()
    private var aspect = 16.0 / 9
    private var wait: Task<Void, Never>?
    /// How far three fingers have pulled the picture.
    private var pull = 0.0
    private let ring = CAShapeLayer()
    private let hold = UIImpactFeedbackGenerator(style: .medium)
    private let cross = UISelectionFeedbackGenerator()

    init() {
        super.init(frame: .zero)
        isMultipleTouchEnabled = true
        clipsToBounds = true
        backgroundColor = .black
        // Its frame has the picture's own shape already.
        picture.videoGravity = .resize
        layer.addSublayer(picture)
        ring.path = UIBezierPath(ovalIn: CGRect(x: -11, y: -11, width: 22, height: 22)).cgPath
        ring.fillColor = UIColor.black.withAlphaComponent(0.25).cgColor
        ring.lineWidth = 3
        ring.isHidden = true
        layer.addSublayer(ring)
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    /// Three fingers here are for the PC, not for the iPhone's undo and paste.
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    func set(aspect: Double, mode: ScreenTracker.Mode, speed: Double, isLive: Bool) {
        tracker.speed = speed
        if aspect != self.aspect {
            self.aspect = aspect
            tracker.setPicture(PictureMath(view: bounds.size, aspect: aspect))
        }
        handle(tracker.setLive(isLive) + tracker.setMode(mode))
    }

    func show(_ strength: Float) {
        guard picture.opacity != strength else { return }
        // Another source starts whole.
        if strength == 0 { handle(tracker.startOver()) }
        picture.opacity = strength
    }

    func click(_ button: MouseButton) { handle(tracker.click(button)) }

    func letGo() { handle(tracker.cancelled()) }

    override func layoutSubviews() {
        super.layoutSubviews()
        tracker.setPicture(PictureMath(view: bounds.size, aspect: aspect))
        draw()
    }

    override func willMove(toWindow window: UIWindow?) {
        super.willMove(toWindow: window)
        if window == nil { letGo() }
    }

    // MARK: Fingers

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) { handle(tracker.began(samples(touches))) }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) { handle(tracker.moved(samples(touches))) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        handle(tracker.ended(touches.map(id), at: touches.map(\.timestamp).max() ?? 0))
    }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { letGo() }

    private func id(_ touch: UITouch) -> Int { ObjectIdentifier(touch).hashValue }

    private func samples(_ touches: Set<UITouch>) -> [TouchSample] {
        touches.map { TouchSample(id: id($0), position: $0.location(in: self), time: $0.timestamp) }
    }

    private func handle(_ outputs: [ScreenTracker.Output]) {
        var inputs: [RemoteInput] = []
        for output in outputs {
            switch output {
            case let .input(input): inputs.append(input)
            case .held: hold.impactOccurred()
            case let .swipe(swipe): swiped(swipe)
            }
        }
        if !inputs.isEmpty { send(inputs) }
        waitForTime()
        draw()
    }

    /// A press or a hold that comes by waiting, not by moving.
    private func waitForTime() {
        wait?.cancel()
        wait = nil
        guard let deadline = tracker.deadline else { return }
        wait = Task { [weak self] in
            let left = deadline - ProcessInfo.processInfo.systemUptime
            if left > 0 { try? await Task.sleep(for: .seconds(left)) }
            guard !Task.isCancelled, let self else { return }
            self.handle(self.tracker.passed(max(ProcessInfo.processInfo.systemUptime, deadline)))
        }
    }

    // MARK: The next screen

    private func swiped(_ swipe: ScreenTracker.Swipe) {
        let width = tracker.picture.frame.width
        switch swipe {
        case let .moved(way):
            let was = ScreenSwipe.decided(pull, velocity: 0, width: width, from: screens.index, of: screens.count) != nil
            pull = ScreenSwipe.offset(way, width: width, from: screens.index, of: screens.count)
            let crosses = ScreenSwipe.decided(pull, velocity: 0, width: width, from: screens.index, of: screens.count) != nil
            if was != crosses { cross.selectionChanged() }
        case .cancelled: settle(at: 0)
        case let .ended(way, velocity):
            guard let next = ScreenSwipe.decided(way, velocity: velocity, width: width, from: screens.index, of: screens.count) else {
                return settle(at: 0)
            }
            settle(at: way < 0 ? -bounds.width : bounds.width) { [weak self] in
                self?.goTo(next)
                self?.pull = 0
                self?.draw()
            }
        }
    }

    private func settle(at end: Double, then done: @escaping @MainActor () -> Void = {}) {
        let start = picture.position
        pull = end
        draw()
        guard !UIAccessibility.isReduceMotionEnabled else { return done() }
        let move = CASpringAnimation(keyPath: "position")
        move.fromValue = NSValue(cgPoint: start)
        move.damping = 30
        move.stiffness = 320
        move.duration = 0.28
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated(done) }
        picture.add(move, forKey: "settle")
        CATransaction.commit()
    }

    private func draw() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.frame = tracker.picture.rect(tracker.zoom).offsetBy(dx: pull, dy: 0)
        ring.isHidden = tracker.mode != .pointer || !tracker.isLive || pull != 0
        ring.position = tracker.picture.place(of: tracker.pointer, tracker.zoom)
        ring.transform = tracker.isHolding ? CATransform3DMakeScale(0.75, 0.75, 1) : CATransform3DIdentity
        CATransaction.commit()
    }
}
