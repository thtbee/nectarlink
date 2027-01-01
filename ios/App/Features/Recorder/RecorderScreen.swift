// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI
import UIKit

/// Records voice notes for a PC, and keeps them on this iPhone.
struct RecorderScreen: View {
    let pcID: String
    @State private var recorder: Recorder
    @State private var player = RecordingPlayer()
    @State private var label = ""
    @State private var deleted: Recording?
    @State private var message: NLMessage?
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize

    static var title: String { String(localized: "recorder.title", defaultValue: "Recorder") }

    init(pcID: String, recorder: Recorder = SoundCenter.shared.recorder) {
        self.pcID = pcID
        _recorder = State(initialValue: recorder)
    }

    private func name(_ pc: String?) -> String { pc.flatMap { model.pc($0)?.name } ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }

    var body: some View {
        List {
            // Over the list and not a row of it: a row cuts its corners round, and Graphite's edge with them.
            Section {} header: { card.textCase(nil).listRowInsets(EdgeInsets()) }
                .listSectionSpacing(NLSpace.md)
            if recorder.isOn, !recorder.markers.isEmpty { Section { markers(recorder.markers) } header: { header(Self.markersTitle) } }
            if let items = recorder.store.items {
                if items.isEmpty, recorder.isOn {
                    // The first one is being made.
                } else if items.isEmpty {
                    NLEmpty(
                        String(localized: "recorder.empty", defaultValue: "No recordings yet"),
                        message: String(localized: "recorder.empty_why", defaultValue: "What you record stays on this iPhone and goes to the PC by itself."), icon: .recording
                    )
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .accessibilityIdentifier("recorder.empty")
                } else {
                    Section { ForEach(items) { row($0) } } header: { header(String(localized: "recorder.list", defaultValue: "Recordings")) }
                }
            }
        }
        .nlList()
        // As far under the bar as the first card of every other page.
        .contentMargins(.top, NLSpace.xs, for: .scrollContent)
        .nlTitle(Self.title)
        .nlToast($message)
        .safeAreaInset(edge: .bottom) { undo }
        .task { await recorder.store.open() }
        .task(id: deleted) {
            guard let deleted, (try? await Task.sleep(for: .seconds(Stays.seconds(6)))) != nil else { return }
            recorder.store.purge(deleted)
            self.deleted = nil
        }
        .onDisappear {
            player.stop()
            if let deleted { recorder.store.purge(deleted) }
        }
        .sensoryFeedback(.impact, trigger: recorder.phase)
    }

    private static var markersTitle: String { String(localized: "recorder.markers", defaultValue: "Markers") }

    private func header(_ title: String) -> some View { NLSectionTitle(title).listRowInsets(.horizontal, 0) }

    // MARK: Recording

    private var card: some View {
        NLCard(.hero) {
            VStack(spacing: NLSpace.sm) {
                NLText(status, .callout).multilineTextAlignment(.center).accessibilityIdentifier("recorder.status")
                TimelineView(.periodic(from: .now, by: 0.25)) { _ in
                    Text(verbatim: Self.time(recorder.isOn ? recorder.seconds : 0))
                        .font(.system(size: 52, weight: .medium, design: .rounded).monospacedDigit())
                        .minimumScaleFactor(0.5)
                        .lineLimit(1)
                }
                .accessibilityIdentifier("recorder.time")
                SoundMeter { recorder.level }.frame(maxWidth: 320)
                buttons
                if [.recording, .paused, .interrupted].contains(recorder.phase) { marking }
            }
            .frame(maxWidth: .infinity)
            if let problem = recorder.problem {
                NLErrorLine(problem).accessibilityIdentifier("recorder.problem")
                if recorder.isRefused {
                    NLButton(String(localized: "action.open_settings", defaultValue: "Open Settings"), kind: .secondary) {
                        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                    }
                }
            }
        }
    }

    private var status: String {
        switch recorder.phase {
        case .idle:
            model.pc(pcID)?.isConnected == true
                ? String(localized: "recorder.ready", defaultValue: "Goes to \(name(pcID)) when you stop.")
                : String(localized: "recorder.ready_offline", defaultValue: "Stays on this iPhone until \(name(pcID)) connects.")
        case .starting: String(localized: "webcam.starting", defaultValue: "Starting…")
        case .recording: String(localized: "recorder.for", defaultValue: "Recording for \(name(recorder.pc))")
        case .paused: String(localized: "recorder.paused", defaultValue: "Paused")
        case .interrupted: String(localized: "sound.interrupted", defaultValue: "A call or another app has the microphone.")
        case .saving: String(localized: "recorder.saving", defaultValue: "Saving…")
        }
    }

    @ViewBuilder private var buttons: some View {
        switch recorder.phase {
        case .idle, .starting:
            NLButton(String(localized: "recorder.start", defaultValue: "Start recording"), icon: .mic, isLoading: recorder.phase == .starting, fills: true) {
                player.stop()
                Task { await recorder.start(for: pcID) }
            }
            .accessibilityIdentifier("recorder.start")
        case .recording, .paused, .interrupted, .saving:
            NLWrap(.fills) {
                if recorder.phase == .recording {
                    NLButton(String(localized: "playing.pause", defaultValue: "Pause"), icon: .pause, kind: .secondary, fills: true) { recorder.pause() }
                        .accessibilityIdentifier("recorder.pause")
                } else {
                    NLButton(String(localized: "recorder.go_on", defaultValue: "Go on"), icon: .play, kind: .secondary, fills: true) { recorder.goOn() }
                        .disabled(recorder.phase == .saving)
                        .accessibilityIdentifier("recorder.go_on")
                }
                NLButton(String(localized: "mirror.stop", defaultValue: "Stop"), kind: .danger, isLoading: recorder.phase == .saving, fills: true) { Task { await recorder.stop() } }
                    .accessibilityIdentifier("recorder.stop")
            }
        }
    }

    private var marking: some View {
        HStack(alignment: .bottom, spacing: NLSpace.xs) {
            NLField(String(localized: "recorder.marker_hint", defaultValue: "Marker (words are optional)"), text: $label)
                .submitLabel(.done)
                .onSubmit(mark)
                .accessibilityIdentifier("recorder.label")
            NLIconButton(.add, label: String(localized: "recorder.add_marker", defaultValue: "Add marker"), kind: .secondary, action: mark)
                .accessibilityIdentifier("recorder.mark")
        }
    }

    private func mark() {
        recorder.mark(label)
        label = ""
    }

    private func markers(_ markers: [Recording.Marker]) -> some View {
        ForEach(Array(markers.enumerated()), id: \.offset) { number, marker in
            HStack(spacing: NLSpace.sm) {
                NLText(Self.time(Double(marker.atMs) / 1000), .callout).monospacedDigit()
                NLText(marker.label ?? String(localized: "recorder.marker", defaultValue: "Marker \(number + 1)"), .callout, isName: marker.label != nil)
            }
            .nlListRow()
            .accessibilityElement(children: .combine)
        }
    }

    // MARK: The list

    private func row(_ item: Recording) -> some View {
        let isPlaying = player.playing == item.id
        // The largest text has the whole width for its words, under the button.
        let isLarge = typeSize.isAccessibilitySize
        return (isLarge ? AnyLayout(VStackLayout(alignment: .leading, spacing: NLSpace.xs)) : AnyLayout(HStackLayout(spacing: NLSpace.sm))) {
            NLIconButton(
                isPlaying ? .pause : .play,
                label: isPlaying ? String(localized: "playing.pause", defaultValue: "Pause") : String(localized: "playing.play", defaultValue: "Play"), kind: .secondary
            ) { play(item) }
                // One sound at a time: this one would be in the recording.
                .disabled(recorder.isOn)
                .accessibilityIdentifier("recorder.play")
            VStack(alignment: .leading, spacing: 2) {
                NLText(item.created.formatted(date: .abbreviated, time: .shortened), .body)
                NLText(about(item), .footnote).foregroundStyle(theme.colors.textSecondary)
                if item.delivery != .no {
                    NLText(words(item), .footnote).foregroundStyle([.failed, .denied].contains(item.delivery) ? theme.ink(.card).danger : theme.colors.textSecondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            Menu { actions(item) } label: { NLIconView(.more).frame(width: NLSpace.target, height: NLSpace.target).contentShape(.rect) }
                .accessibilityLabel(String(localized: "history.more", defaultValue: "More"))
                .accessibilityIdentifier("recorder.more")
        }
        .nlListRow()
        .contextMenu { actions(item) }
        .swipeActions(edge: .trailing) { Button(Self.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { delete(item) } }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("recorder.item")
    }

    private static var delete: String { String(localized: "history.delete", defaultValue: "Delete") }

    @ViewBuilder private func actions(_ item: Recording) -> some View {
        Button(
            item.delivery == .sent
                ? String(localized: "recorder.send_again", defaultValue: "Send again to \(name(pcID))")
                : String(localized: "history.send_to", defaultValue: "Send to \(name(pcID))"),
            systemImage: NLIcon.send.systemName
        ) { Task { await recorder.send(item.id, to: pcID) } }
        ShareLink(item: recorder.store.url(item)) { Label { Text(String(localized: "action.share", defaultValue: "Share")) } icon: { NLIcon.share.image } }
        Button(Self.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { delete(item) }
    }

    private func about(_ item: Recording) -> String {
        var parts = [Self.time(item.seconds), item.bytes.formatted(.byteCount(style: .file))]
        if !item.markers.isEmpty { parts.append(String(localized: "recorder.marker_count", defaultValue: "\(item.markers.count) markers")) }
        return parts.joined(separator: " · ")
    }

    private func words(_ item: Recording) -> String {
        let pc = name(item.pc)
        return switch item.delivery {
        case .no: ""
        case .waiting: String(localized: "chat.waiting", defaultValue: "Waiting for \(pc)")
        case .sending: String(localized: "recorder.sending", defaultValue: "Sending to \(pc)")
        case .sent: String(localized: "recorder.sent", defaultValue: "On \(pc)")
        case .denied: String(localized: "recorder.denied", defaultValue: "Recordings are off for this iPhone on \(pc).")
        case .failed: String(localized: "recorder.failed", defaultValue: "It didn't get to \(pc).")
        }
    }

    private func play(_ item: Recording) {
        if !player.toggle(item, at: recorder.store.url(item)) {
            message = NLMessage(String(localized: "recorder.cant_play", defaultValue: "This recording can't be played."), isError: true)
        }
    }

    private func delete(_ item: Recording) {
        if player.playing == item.id { player.stop() }
        if let deleted { recorder.store.purge(deleted) }
        deleted = recorder.store.delete(item.id)
    }

    @ViewBuilder private var undo: some View {
        if let deleted {
            NLNotice(String(localized: "recorder.deleted", defaultValue: "Recording deleted"), button: String(localized: "remote.key.undo", defaultValue: "Undo")) {
                recorder.store.restore(deleted)
                self.deleted = nil
            }
            .padding(NLSpace.page)
            // The list ends above it, instead of going on behind.
            .frame(maxWidth: .infinity)
            .background(theme.colors.page)
            .accessibilityIdentifier("recorder.undo")
        }
    }

    static func time(_ seconds: Double) -> String {
        Duration.seconds(max(0, seconds.rounded(.down))).formatted(.time(pattern: seconds >= 3600 ? .hourMinuteSecond : .minuteSecond))
    }
}
