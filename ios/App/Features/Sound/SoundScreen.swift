// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI
import UIKit

/// Sound between this iPhone and a PC, in both directions: the PC's comes out here, and the
/// PC hears the microphone.
struct SoundScreen: View {
    let pcID: String
    @State private var center: SoundCenter
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router

    static var title: String { String(localized: "sound.title", defaultValue: "Sound") }

    init(pcID: String, center: SoundCenter = .shared) {
        self.pcID = pcID
        _center = State(initialValue: center)
    }

    var body: some View {
        NLScreen(Self.title) {
            if let pc = model.pc(pcID) {
                question(pc)
                if !pc.isConnected { PCOfflineNotice(pc: pc) }
                if pc.offers("pc.audio") { SpeakerCard(pc: pc, speaker: center.speaker) }
                if pc.offers("mic.listen"), center.mic.phase != .asked(pc: pcID) { MicCard(pc: pc, mic: center.mic) }
                if pc.offers("recorder") {
                    NLSection {
                        NLRow(RecorderScreen.title, subtitle: String(localized: "recorder.what", defaultValue: "Record a voice note for this PC"), icon: .recording, accessory: .forward) {
                            router.open(.recorder(pcID))
                        }
                        .accessibilityIdentifier("sound.recorder")
                    }
                }
                NLText(String(localized: "sound.background", defaultValue: "It goes on when you leave NectarLink or lock your iPhone, until you or the PC stop it. A long call can end it."), .callout)
            }
        }
    }

    @ViewBuilder private func question(_ pc: PC) -> some View {
        if center.mic.phase == .asked(pc: pcID) {
            NLCard(.hero) {
                NLText(String(localized: "mic.asked", defaultValue: "\(pc.name) wants to use your microphone"), .headline).accessibilityIdentifier("mic.asked")
                NLText(String(localized: "mic.asked_what", defaultValue: "It hears everything around your iPhone, until you or the PC stop it."), .callout)
                NLWrap(.fills) {
                    NLButton(String(localized: "mic.start", defaultValue: "Turn on"), icon: .mic, fills: true) { Task { await center.mic.start(on: pcID) } }
                        .disabled(!pc.isConnected)
                        .accessibilityIdentifier("mic.yes")
                    NLButton(String(localized: "action.not_now", defaultValue: "Not now"), kind: .secondary, fills: true) { Task { await center.mic.stop() } }
                        .accessibilityIdentifier("mic.no")
                }
            }
        }
    }
}

private struct SpeakerCard: View {
    let pc: PC
    let speaker: PCSpeaker
    @Environment(AppModel.self) private var model

    private var isOn: Bool { speaker.pc == pc.id }

    var body: some View {
        NLCard {
            HStack(alignment: .top, spacing: NLSpace.sm) {
                NLIconView(.volume, .large).frame(minWidth: 32)
                VStack(alignment: .leading, spacing: 2) {
                    NLText(String(localized: "speaker.title", defaultValue: "PC sound"), .headline)
                    NLText(status, .callout).accessibilityIdentifier("speaker.status")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if isOn { SoundMeter { speaker.level } }
            if case .ended(let id, let why) = speaker.phase, id == pc.id { NLErrorLine(why) }
            NLWrap(.fills) {
                if case .quiet = speaker.phase, isOn { aloud } else if case .interrupted = speaker.phase, isOn { aloud }
                if isOn {
                    NLButton(String(localized: "mirror.stop", defaultValue: "Stop"), kind: .danger, fills: true) { Task { await speaker.stop() } }
                        .accessibilityIdentifier("speaker.stop")
                } else {
                    NLButton(String(localized: "speaker.start", defaultValue: "Play here"), icon: .play, fills: true) { Task { await speaker.start(on: pc.id) } }
                        .disabled(!pc.isConnected)
                        .accessibilityIdentifier("speaker.start")
                }
            }
        }
    }

    private func name(_ pc: String) -> String { model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }

    private var aloud: some View {
        NLButton(String(localized: "speaker.aloud", defaultValue: "Play aloud"), kind: .secondary, fills: true) { speaker.quiet(false) }
            .accessibilityIdentifier("speaker.aloud")
    }

    private var status: String {
        guard isOn else {
            if let other = speaker.pc { return String(localized: "speaker.elsewhere", defaultValue: "This iPhone plays the sound of \(name(other)) now.") }
            return String(localized: "speaker.what", defaultValue: "Hear everything \(pc.name) plays on this iPhone or its headphones.")
        }
        return switch speaker.phase {
        case .playing: String(localized: "speaker.playing", defaultValue: "\(pc.name) plays here.")
        case .quiet: String(localized: "speaker.quiet", defaultValue: "It's silent here for now.")
        case .interrupted: String(localized: "speaker.interrupted", defaultValue: "A call or another app has the sound.")
        case .waiting: String(localized: "speaker.waiting", defaultValue: "Waiting for \(pc.name) to connect again.")
        case .starting, .idle, .ended: String(localized: "webcam.starting", defaultValue: "Starting…")
        }
    }
}

private struct MicCard: View {
    let pc: PC
    let mic: MicCenter
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL

    private var isOn: Bool { mic.pc == pc.id }
    private func name(_ pc: String) -> String { model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }

    var body: some View {
        NLCard {
            HStack(alignment: .top, spacing: NLSpace.sm) {
                NLIconView(isOn ? .mic : .micOff, .large).frame(minWidth: 32)
                VStack(alignment: .leading, spacing: 2) {
                    NLText(String(localized: "mic.title", defaultValue: "Microphone"), .headline)
                    NLText(status, .callout).accessibilityIdentifier("mic.status")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if isOn { SoundMeter { mic.level } }
            if case .ended(let id, let why) = mic.phase, id == pc.id {
                NLErrorLine(why)
                if mic.isRefused {
                    NLButton(String(localized: "action.open_settings", defaultValue: "Open Settings"), kind: .secondary) {
                        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                    }
                }
            }
            NLWrap(.fills) {
                if case .interrupted = mic.phase, isOn {
                    NLButton(String(localized: "recorder.go_on", defaultValue: "Go on"), kind: .secondary, fills: true) { mic.goOn() }
                        .accessibilityIdentifier("mic.go_on")
                }
                if isOn {
                    NLButton(String(localized: "mirror.stop", defaultValue: "Stop"), kind: .danger, fills: true) { Task { await mic.stop() } }
                        .accessibilityIdentifier("mic.stop")
                } else {
                    NLButton(String(localized: "mic.start", defaultValue: "Turn on"), icon: .mic, fills: true) { Task { await mic.start(on: pc.id) } }
                        .disabled(!pc.isConnected || mic.pc != nil)
                        .accessibilityIdentifier("mic.start")
                }
            }
        }
    }

    private var status: String {
        guard isOn else {
            if let other = mic.pc { return String(localized: "mic.elsewhere", defaultValue: "\(name(other)) hears it now.") }
            return String(localized: "mic.what", defaultValue: "Use this iPhone as a microphone in the apps on \(pc.name).")
        }
        return switch mic.phase {
        case .live: String(localized: "mic.on", defaultValue: "\(pc.name) hears your microphone")
        case .interrupted: String(localized: "sound.interrupted", defaultValue: "A call or another app has the microphone.")
        case .starting, .idle, .asked, .ended: String(localized: "webcam.starting", defaultValue: "Starting…")
        }
    }
}

/// How loud it is, in a row of bars that fills up.
struct SoundMeter: View {
    let level: () -> Double
    private static let bars = 24
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let ink = theme.ink(surface)
        TimelineView(.animation(minimumInterval: reduceMotion ? 0.5 : 1.0 / 15)) { _ in
            let lit = Int((level() * Double(Self.bars)).rounded())
            HStack(spacing: 3) {
                ForEach(0..<Self.bars, id: \.self) { bar in
                    Capsule().fill(bar < lit ? theme.colors.primary : ink.tile)
                }
            }
        }
        .frame(height: 14)
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityHidden(true)
    }
}

/// For Home and the PC's page: whoever hears or plays something now, and Stop.
struct SoundNotice: View {
    @State private var center = SoundCenter.shared
    @Environment(AppModel.self) private var model

    var body: some View {
        if let pc = center.mic.pc {
            NLNotice(String(localized: "mic.on", defaultValue: "\(name(pc)) hears your microphone"), button: stop) { Task { await center.mic.stop() } }
                .accessibilityIdentifier("mic.notice")
        }
        if let pc = center.speaker.pc {
            NLNotice(String(localized: "speaker.playing", defaultValue: "\(name(pc)) plays here."), button: stop) { Task { await center.speaker.stop() } }
                .accessibilityIdentifier("speaker.notice")
        }
        if center.recorder.isOn, let pc = center.recorder.pc {
            NLNotice(String(localized: "recorder.for", defaultValue: "Recording for \(name(pc))"), button: stop) { Task { await center.recorder.stop() } }
                .accessibilityIdentifier("recorder.notice")
        }
    }

    private var stop: String { String(localized: "mirror.stop", defaultValue: "Stop") }
    private func name(_ pc: String) -> String { model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }
}
