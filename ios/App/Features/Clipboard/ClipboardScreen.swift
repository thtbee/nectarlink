// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import Photos
import SwiftUI

/// What was copied on the devices, pinned first, then newest first.
struct ClipboardScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme
    @State private var clips: [ClipboardHistoryEntry]?
    @State private var isOff = false
    @State private var search = ""
    @State private var revealed: Set<String> = []
    @State private var asksClear = false
    @State private var message: NLMessage?

    var body: some View {
        List {
            // In a section of its own: a card with all its corners, whatever comes after it.
            if let pc = model.pc { Section { PasteCard(pc: pc) { message = NLMessage($0) }.listRowInsets(EdgeInsets()).nlListRow() }.listSectionSpacing(NLSpace.md) }
            if isOff {
                empty(String(localized: "clipboard.off", defaultValue: "Clipboard history is off.")) {
                    NLButton(String(localized: "clipboard.turn_on", defaultValue: "Turn on")) { turnOn() }
                        .accessibilityIdentifier("clipboard.turn_on")
                }
            } else {
                if let clips {
                    let shown = ClipSearch.matching(clips, search)
                    if shown.isEmpty {
                        if clips.isEmpty {
                            empty(String(localized: "clipboard.empty", defaultValue: "Copied text from your PC shows here.")) {}
                        } else {
                            empty(String(localized: "history.no_match", defaultValue: "Nothing matches “\(search)”.")) {}
                        }
                    } else {
                        Section {
                            ForEach(shown, id: \.id) { clip in row(clip) }
                        } footer: {
                            NLText(String(localized: "clipboard.kept", defaultValue: "Your last 50 clips and any you pin, kept encrypted on this iPhone."), .footnote)
                                .foregroundStyle(theme.colors.textSecondary)
                        }
                    }
                }
            }
        }
        .nlList()
        // Clear of the bar, which blurs what's right under it.
        .contentMargins(.top, NLSpace.md, for: .scrollContent)
        .nlTitle(String(localized: "clipboard.title", defaultValue: "Clipboard history"))
        // There from the start: coming in late, it would push the page under the bar.
        .searches($search, if: clips?.isEmpty != true && !isOff)
        .toolbar {
            if clips?.isEmpty == false {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button(String(localized: "clipboard.clear", defaultValue: "Clear history"), systemImage: NLIcon.delete.systemName, role: .destructive) { asksClear = true }
                    } label: {
                        Label(String(localized: "history.more", defaultValue: "More"), systemImage: NLIcon.more.systemName)
                    }
                }
            }
        }
        .nlConfirm(
            String(localized: "clipboard.clear_ask", defaultValue: "Clear the clipboard history?"),
            message: String(localized: "clipboard.clear_why", defaultValue: "Pinned clips go too. What's on your PC stays there."),
            button: String(localized: "history.clear", defaultValue: "Clear"),
            isPresented: $asksClear
        ) { run { try $0.clearClipboardHistory() } }
        .nlToast($message)
        .task(id: model.clipboardRevision) { await read() }
    }

    private func empty(_ text: String, @ViewBuilder actions: () -> some View) -> some View {
        NLEmpty(text, icon: .clipboard, actions: actions)
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
    }

    private func row(_ clip: ClipboardHistoryEntry) -> some View {
        let isPicture = clip.kind == .image
        let isSecret = !isPicture && SecretText.looksSecret(clip.text)
        let isConcealed = isSecret && !revealed.contains(clip.id)
        let meta = [HistoryText.direction(incoming: clip.incoming, device: clip.deviceName), HistoryText.when(clip.timestamp)]
            + (isConcealed ? [HistoryText.hiddenHint] : [])
        return Button {
            if isConcealed { revealed.insert(clip.id) } else { copy(clip) }
        } label: {
            HistoryRow(
                icon: isPicture ? .photo : .text,
                title: isConcealed ? HistoryText.hidden : isPicture ? HistoryText.picture : clip.text,
                meta: meta.joined(separator: " · "), titleLines: 4,
                pictureID: isPicture ? clip.id : nil, isPinned: clip.pinned
            )
        }
        .buttonStyle(.plain)
        .accessibilityHint(isConcealed ? HistoryActions.show : HistoryActions.copy)
        .accessibilityIdentifier("clip.\(clip.id)")
        .nlListRow()
        .contextMenu { menu(clip, isPicture: isPicture, isSecret: isSecret, isConcealed: isConcealed) }
        .swipeActions(edge: .trailing) {
            Button(HistoryActions.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { delete(clip) }
        }
        .swipeActions(edge: .leading) {
            Button(clip.pinned ? HistoryActions.unpin : HistoryActions.pin, systemImage: (clip.pinned ? NLIcon.unpin : .pin).systemName) { pin(clip) }
        }
    }

    @ViewBuilder
    private func menu(_ clip: ClipboardHistoryEntry, isPicture: Bool, isSecret: Bool, isConcealed: Bool) -> some View {
        Button(HistoryActions.copy, systemImage: NLIcon.copy.systemName) { copy(clip) }
        if isSecret {
            Button(isConcealed ? HistoryActions.show : HistoryActions.hide, systemImage: (isConcealed ? NLIcon.reveal : .conceal).systemName) {
                if isConcealed { revealed.insert(clip.id) } else { revealed.remove(clip.id) }
            }
        }
        ForEach(model.pcs) { pc in
            Button(String(localized: "history.send_to", defaultValue: "Send to \(pc.name)"), systemImage: NLIcon.send.systemName) { send(clip, to: pc) }
        }
        if isPicture {
            Button(HistoryActions.savePicture, systemImage: NLIcon.save.systemName) { savePicture(clip) }
        }
        Button(clip.pinned ? HistoryActions.unpin : HistoryActions.pin, systemImage: (clip.pinned ? NLIcon.unpin : .pin).systemName) { pin(clip) }
        Button(HistoryActions.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { delete(clip) }
    }

    // MARK: What the rows do

    private func read() async {
        let found = try? await model.attempt { node in
            (node.clipboardHistoryEnabled(), node.clipboardHistory(query: nil))
        }
        guard let (isOn, entries) = found, !Task.isCancelled else { return }
        isOff = !isOn
        clips = entries
    }

    private func run(_ work: @escaping @Sendable (NectarlinkNode) throws -> Void) {
        Task {
            await model.perform { try work($0) }
            await read()
        }
    }

    private func turnOn() { run { try $0.setClipboardHistoryEnabled(enabled: true) } }

    private func copy(_ clip: ClipboardHistoryEntry) {
        let id = clip.id
        Task {
            if await model.perform({ try $0.copyClipboardHistory(id: id) }) != nil {
                message = NLMessage(HistoryActions.copied)
            }
        }
    }

    private func pin(_ clip: ClipboardHistoryEntry) {
        let (id, on) = (clip.id, !clip.pinned)
        run { _ = $0.pinClipboardHistory(id: id, pinned: on) }
    }

    private func delete(_ clip: ClipboardHistoryEntry) {
        let id = clip.id
        clips?.removeAll { $0.id == id }
        run { _ = $0.deleteClipboardHistory(id: id) }
    }

    private func send(_ clip: ClipboardHistoryEntry, to pc: PC) {
        let (id, device) = (clip.id, pc.id)
        Task {
            if await model.perform(pc: device, { try await $0.resendClipboardHistory(clipId: id, deviceId: device) }) != nil {
                message = NLMessage(HistoryActions.sent(to: pc))
            }
        }
    }

    private func savePicture(_ clip: ClipboardHistoryEntry) {
        let id = clip.id
        Task { message = await HistoryActions.savePicture(id, model) }
    }
}

/// The words and work the two history pages share.
@MainActor
enum HistoryActions {
    static var copy: String { String(localized: "history.copy", defaultValue: "Copy") }
    static var copied: String { String(localized: "history.copied", defaultValue: "Copied") }
    static var show: String { String(localized: "history.show", defaultValue: "Show") }
    static var hide: String { String(localized: "history.hide", defaultValue: "Hide") }
    static var pin: String { String(localized: "history.pin", defaultValue: "Pin") }
    static var unpin: String { String(localized: "history.unpin", defaultValue: "Unpin") }
    static var delete: String { String(localized: "history.delete", defaultValue: "Delete") }
    static var savePicture: String { String(localized: "history.save_picture", defaultValue: "Save to Photos") }

    static func sent(to pc: PC) -> String {
        pc.isConnected
            ? String(localized: "clip.sent", defaultValue: "Sent to \(pc.name).")
            : String(localized: "clip.waits", defaultValue: "It goes when \(pc.name) is back.")
    }

    /// Saves a clip's picture in Photos. iOS asks for permission to add, and only that, the first time.
    static func savePicture(_ id: String, _ model: AppModel) async -> NLMessage {
        guard let data = try? await model.attempt({ $0.clipboardHistoryImage(id: id) }) else {
            return NLMessage(String(localized: "history.picture_gone", defaultValue: "That picture isn't kept any more."), isError: true)
        }
        do {
            try await PHPhotoLibrary.shared().performChanges { @Sendable in
                PHAssetCreationRequest.forAsset().addResource(with: .photo, data: data, options: nil)
            }
            return NLMessage(String(localized: "history.saved", defaultValue: "Saved to Photos"))
        } catch {
            let isRefused = PHPhotoLibrary.authorizationStatus(for: .addOnly) == .denied
            return NLMessage(
                isRefused
                    ? String(localized: "history.photos_refused", defaultValue: "Allow NectarLink to add photos in iPhone Settings.")
                    : String(localized: "history.save_failed", defaultValue: "The picture couldn't be saved."),
                isError: true
            )
        }
    }
}

/// "Send clipboard" with Apple's paste button: iOS asks nothing, and nothing is read before the tap.
struct PasteCard: View {
    let pc: PC
    let say: (String) -> Void

    @Environment(AppModel.self) private var model
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var isSending = false

    var body: some View {
        // At the largest text sizes the button goes under the words.
        let arrangement = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: NLSpace.sm)) : AnyLayout(HStackLayout(spacing: NLSpace.sm))
        arrangement {
            VStack(alignment: .leading, spacing: 2) {
                NLText(String(localized: "home.send_clipboard", defaultValue: "Send clipboard"), .headline)
                NLText(String(localized: "home.send_clipboard_to", defaultValue: "To \(pc.name)"), .footnote, isName: true)
                    .opacity(0.8)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if isSending { NLSpinner() }
            PasteButton(supportedContentTypes: ClipPayload.types) { providers in
                isSending = true
                Task {
                    if let text = await model.sendClip(providers, to: pc) { say(text) }
                    isSending = false
                }
            }
            .nlPasteButton()
            .disabled(isSending)
            .accessibilityIdentifier("home.paste")
        }
        .padding(NLSpace.md)
    }
}
