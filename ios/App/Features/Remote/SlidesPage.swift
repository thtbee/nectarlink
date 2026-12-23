// SPDX-License-Identifier: GPL-3.0-or-later

import NectarlinkDesign
import SwiftUI

struct SlidesPage: View {
    let pc: PC
    let session: RemoteSession?
    @Binding var timer: SlideTimer

    @Environment(\.nlTheme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    @State private var laser = LaserPointer()
    @State private var turned = 0

    var body: some View {
        VStack(spacing: NLSpace.sm) {
            big(String(localized: "remote.next_slide", defaultValue: "Next slide"), .next, kind: .primary, height: 104)
            big(String(localized: "remote.previous_slide", defaultValue: "Back"), .previous, kind: .secondary, height: 64)
            show
            laserPad
            timerRow
        }
        .environment(\.nlSurface, .page)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .sensoryFeedback(.impact(weight: .medium), trigger: turned)
        .keepsScreenOn(session != nil)
        .onDisappear { laser.lift() }
        .onChange(of: session == nil) { _, isGone in if isGone { laser.lift() } }
    }

    /// Large enough to hit without looking.
    private func big(_ title: String, _ command: SlideCommand, kind: NLButtonKind, height: CGFloat) -> some View {
        Button {
            turned += 1
            session?.send(.slide(command))
        } label: {
            NLText(title, .title)
                .frame(maxWidth: .infinity, minHeight: height - 2 * NLSpace.sm)
        }
        .buttonStyle(NLButtonStyle(kind, fills: true))
        .accessibilityIdentifier("remote.slide.\(command.rawValue)")
    }

    private var show: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: NLSpace.xs) { showButtons }
            VStack(spacing: NLSpace.xs) { showButtons }
        }
    }

    @ViewBuilder private var showButtons: some View {
        small(String(localized: "remote.start_show", defaultValue: "Start")) {
            session?.send(.slide(.start))
            timer.start(at: .now)
        }
        small(String(localized: "remote.end_show", defaultValue: "End")) {
            session?.send(.slide(.stop))
            timer.pause(at: .now)
        }
        small(String(localized: "remote.black_screen", defaultValue: "Black screen")) { session?.send(.slide(.black)) }
    }

    private func small(_ title: String, action: @escaping () -> Void) -> some View {
        NLButton(title, kind: .outline, size: .compact, fills: true, action: action)
    }

    private var laserPad: some View {
        let ink = theme.ink(.card)
        let shape = RoundedRectangle(cornerRadius: theme.shape.card, style: .continuous)
        return ZStack {
            if isEnabled { shape.fill(laser.isOn ? theme.colors.tile : theme.colors.card) }
            GeometryReader { space in
                if laser.isOn {
                    Circle().fill(theme.colors.primary)
                        .frame(width: 16, height: 16)
                        .background { Circle().fill(theme.colors.primary.opacity(0.28)).frame(width: 52, height: 52) }
                        .position(x: laser.aim.x * space.size.width, y: laser.aim.y * space.size.height)
                }
            }
            VStack(spacing: NLSpace.xxs) {
                NLIconView(.laser, .large)
                NLText(
                    laser.isOn
                        ? String(localized: "remote.laser_on", defaultValue: "Tilt your iPhone, or drag")
                        : String(localized: "remote.laser", defaultValue: "Hold for the laser pointer"),
                    .callout
                )
                .multilineTextAlignment(.center)
            }
            .foregroundStyle(isEnabled ? ink.secondary : ink.line)
            .padding(NLSpace.md)
            LaserSurface(
                press: { x, y in laser.press(x: x, y: y) { session?.send($0) } },
                drag: { laser.drag(x: $0, y: $1) },
                lift: { laser.lift() }
            )
            shape.strokeBorder(laser.isOn ? theme.colors.primary : ink.line, lineWidth: laser.isOn ? 2 : 1)
                .allowsHitTesting(false)
        }
        .clipShape(shape)
        .frame(maxHeight: .infinity)
        .frame(minHeight: 96)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(String(localized: "remote.laser_name", defaultValue: "Laser pointer"))
        .accessibilityAddTraits(laser.isOn ? [.isButton, .isSelected] : .isButton)
        // Holding isn't possible with VoiceOver: a double tap turns it on, and off again.
        .accessibilityAction {
            if laser.isOn { laser.lift() } else { laser.press(x: 0.5, y: 0.5) { session?.send($0) } }
        }
        .accessibilityIdentifier("remote.laser")
    }

    private var timerRow: some View {
        HStack(spacing: NLSpace.sm) {
            NLIconView(.timer).foregroundStyle(theme.colors.textSecondary)
            TimelineView(.periodic(from: timer.startedAt ?? .now, by: 1)) { context in
                NLText(SlideTimer.text(timer.elapsed(at: context.date)), .title)
                    .monospacedDigit()
                    .foregroundStyle(theme.colors.text)
                    .contentTransition(.identity)
            }
            .accessibilityLabel(String(localized: "remote.timer", defaultValue: "Time so far"))
            Spacer(minLength: 0)
            if timer.isUsed, !timer.isRunning {
                NLIconButton(.retry, label: String(localized: "remote.timer_reset", defaultValue: "Start over at zero")) { timer.reset() }
            }
            if timer.isRunning {
                NLIconButton(.pause, label: String(localized: "remote.timer_pause", defaultValue: "Pause the timer"), kind: .secondary) { timer.pause(at: .now) }
            } else {
                NLIconButton(.play, label: String(localized: "remote.timer_start", defaultValue: "Start the timer"), kind: .secondary) { timer.start(at: .now) }
            }
        }
        .frame(minHeight: NLSpace.target)
    }
}
