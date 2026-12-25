// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import QuickLook
import QuickLookThumbnailing
import SwiftUI
import UIKit

/// The chat with one PC: notes typed on either side, with the links and files sent between the
/// two among them. Oldest at the top.
struct ChatScreen: View {
    let pcID: String

    init(pcID: String) { self.pcID = pcID }

    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme
    @State private var items: [ChatItem] = []
    @State private var hasMore = false
    @State private var isLoaded = false
    @State private var limit = Self.step
    @State private var draft = ChatDraft()
    @State private var isSending = false
    @State private var isTooOld = false
    @State private var isAtEnd = true
    @State private var hasNewBelow = false
    @State private var position = ScrollPosition(edge: .bottom)
    @State private var deleting: ChatItem?
    @State private var asksClear = false
    @State private var preview: URL?
    @FocusState private var isWriting: Bool
    @Environment(\.dynamicTypeSize) private var typeSize

    private static let step = 100
    private let outbox = ChatOutbox.shared

    private struct ReadKey: Hashable {
        var revision: Int
        var limit: Int
    }

    var body: some View {
        let pc = model.pc(pcID)
        let name = pc?.name ?? ""
        notes(pc)
            .safeAreaInset(edge: .bottom, spacing: 0) { if let pc { composer(pc) } }
            .nlPage()
            .nlTitle(String(localized: "chat.title", defaultValue: "Chat"))
            .toolbar {
                if items.contains(where: { $0.noteID != nil }) {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Button(String(localized: "chat.clear", defaultValue: "Clear chat"), systemImage: NLIcon.delete.systemName, role: .destructive) { asksClear = true }
                        } label: {
                            Label(String(localized: "history.more", defaultValue: "More"), systemImage: NLIcon.more.systemName)
                        }
                    }
                }
            }
            .task(id: ReadKey(revision: model.timelineRevision &+ model.chatRevision, limit: limit)) { await read() }
            .onAppear { outbox.attach(model) }
            .quickLookPreview($preview)
            .nlConfirm(
                String(localized: "chat.delete_ask", defaultValue: "Delete this note?"),
                message: pc?.isConnected == true
                    ? String(localized: "chat.delete_both", defaultValue: "It's deleted on \(name) too.")
                    : String(localized: "chat.delete_here", defaultValue: "\(name) is offline, so it stays there."),
                button: HistoryActions.delete,
                isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })
            ) { if let deleting { delete(deleting) } }
            .nlConfirm(
                String(localized: "chat.clear_ask", defaultValue: "Clear this chat?"),
                message: String(localized: "chat.clear_why", defaultValue: "The notes are deleted on this iPhone. Your PC keeps its own, and files stay."),
                button: String(localized: "history.clear", defaultValue: "Clear"),
                isPresented: $asksClear
            ) { clear() }
    }

    // MARK: The notes

    @ViewBuilder
    private func notes(_ pc: PC?) -> some View {
        let waiting = outbox.waiting(for: pcID)
        if isLoaded, items.isEmpty, waiting.isEmpty {
            ScrollView {
                NLEmpty(String(localized: "chat.empty", defaultValue: "Notes to yourself, on both screens."), icon: .chat)
                    .accessibilityIdentifier("chat.empty")
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.interactively)
        } else {
            ScrollView {
                LazyVStack(spacing: NLSpace.xs) {
                    if hasMore {
                        NLButton(String(localized: "chat.earlier", defaultValue: "Earlier notes"), kind: .plain, size: .compact) { limit += Self.step }
                    }
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                        if ChatItem.startsDay(items, index) { day(item.timestamp) }
                        Bubble(item: item, pcName: pc?.name ?? "", preview: $preview)
                            .contextMenu { menu(item, pc) }
                            .accessibilityIdentifier("chat.\(item.id)")
                    }
                    ForEach(waiting) { note in
                        WaitingBubble(note: note, pcName: pc?.name ?? "")
                            .contextMenu {
                                Button(HistoryActions.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { outbox.remove(note.id) }
                            }
                    }
                }
                .padding(.horizontal, NLSpace.page)
                .padding(.vertical, NLSpace.sm)
            }
            .defaultScrollAnchor(.bottom)
            .scrollPosition($position)
            .scrollDismissesKeyboard(.interactively)
            .onScrollGeometryChange(for: Bool.self) { space in
                space.contentOffset.y + space.containerSize.height >= space.contentSize.height + space.contentInsets.bottom - 80
            } action: { _, atEnd in
                isAtEnd = atEnd
                if atEnd { hasNewBelow = false }
            }
            .overlay(alignment: .bottom) {
                if hasNewBelow {
                    NLButton(String(localized: "chat.new_below", defaultValue: "New notes"), icon: .arrowDown, size: .compact) { scrollToEnd() }
                        .padding(.bottom, NLSpace.xs)
                        .transition(.opacity)
                }
            }
            .nlAnimation(.fade, value: hasNewBelow)
        }
    }

    private func day(_ timestamp: Int64) -> some View {
        NLText(HistoryText.day(timestamp), .label)
            .foregroundStyle(theme.colors.textSecondary)
            .padding(.top, NLSpace.sm)
            .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder
    private func menu(_ item: ChatItem, _ pc: PC?) -> some View {
        switch item.content {
        case let .note(noteID, text):
            Button(HistoryActions.copy, systemImage: NLIcon.copy.systemName) { UIPasteboard.general.string = text }
            if !item.incoming, pc?.isConnected == true {
                Button(String(localized: "chat.edit", defaultValue: "Edit"), systemImage: NLIcon.edit.systemName) {
                    draft = ChatDraft(text: text, editing: noteID)
                    isWriting = true
                }
            }
            Button(HistoryActions.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { deleting = item }
        case let .link(url):
            Button(HistoryActions.copy, systemImage: NLIcon.copy.systemName) { UIPasteboard.general.url = url }
            ShareLink(item: url)
            removeButton(item)
        case let .file(_, target, _, _):
            if let file = HistoryFiles.url(target) { ShareLink(item: file) }
            removeButton(item)
        }
    }

    private func removeButton(_ item: ChatItem) -> some View {
        Button(String(localized: "chat.remove", defaultValue: "Remove from chat"), systemImage: NLIcon.remove.systemName, role: .destructive) {
            let entry = item.entryID
            Task { await model.perform { _ = try $0.deleteTimelineEntry(id: entry) } }
        }
    }

    // MARK: Writing

    private func composer(_ pc: PC) -> some View {
        // A PC whose app is too old says so in what it offers, or by turning a note down.
        let isTooOld = isTooOld || (pc.isConnected && !pc.offers("chat.messages"))
        return VStack(alignment: .leading, spacing: NLSpace.xs) {
            if isTooOld {
                line(String(localized: "chat.too_old", defaultValue: "Update NectarLink on \(pc.name) to send notes."))
            } else if !pc.isConnected {
                line(String(localized: "chat.offline", defaultValue: "Sends when \(pc.name) is back."))
                    .accessibilityIdentifier("chat.offline")
            }
            if draft.editing != nil {
                HStack {
                    line(String(localized: "chat.editing", defaultValue: "Changing a note"))
                    Spacer()
                    NLButton(String(localized: "chat.cancel_edit", defaultValue: "Cancel"), kind: .plain, size: .compact) { draft = ChatDraft() }
                }
            }
            if draft.charactersOver > 0 {
                NLErrorLine(String(localized: "chat.too_long", defaultValue: "Too long by \(draft.charactersOver) characters."))
            }
            HStack(alignment: .bottom, spacing: NLSpace.xs) {
                ChatAttachMenu(pc: pc).disabled(draft.editing != nil)
                field(pc)
                NLIconButton(
                    draft.editing == nil ? .send : .check,
                    label: draft.editing == nil
                        ? String(localized: "chat.send", defaultValue: "Send")
                        : String(localized: "chat.save", defaultValue: "Save"),
                    kind: .primary, isLoading: isSending
                ) { send(pc) }
                .disabled(!draft.canSend || isTooOld)
                .accessibilityIdentifier("chat.send")
            }
        }
        .padding(.horizontal, NLSpace.page)
        .padding(.vertical, NLSpace.xs)
        .background(theme.colors.page)
        .overlay(alignment: .top) { NLDivider() }
    }

    private func line(_ text: String) -> some View {
        NLText(text, .footnote).foregroundStyle(theme.colors.textSecondary)
    }

    private func field(_ pc: PC) -> some View {
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        let prompt = String(localized: "chat.prompt", defaultValue: "Note to \(pc.name)")
        // A prompt never wraps. At the largest sizes the PC's name would be cut, and it's in the title.
        let shownPrompt = typeSize.isAccessibilitySize ? String(localized: "chat.prompt_short", defaultValue: "Note") : prompt
        return TextField(text: $draft.text, prompt: Text(verbatim: shownPrompt).foregroundStyle(theme.colors.textSecondary), axis: .vertical) {
            Text(verbatim: prompt)
        }
        .lineLimit(1...6)
        .focused($isWriting)
        .foregroundStyle(theme.colors.text)
        .padding(.horizontal, NLSpace.sm)
        .padding(.vertical, NLSpace.xs + 2)
        .frame(minHeight: NLSpace.target)
        .background { shape.fill(theme.colors.card) }
        .overlay { shape.strokeBorder(isWriting ? theme.colors.primary : theme.colors.line, lineWidth: isWriting ? 2 : 1).allowsHitTesting(false) }
        .accessibilityIdentifier("chat.field")
    }

    // MARK: What it does

    private func scrollToEnd() {
        hasNewBelow = false
        withAnimation { position.scrollTo(edge: .bottom) }
    }

    private func send(_ pc: PC) {
        let text = draft.note
        guard draft.canSend, !isSending else { return }
        let id = pc.id
        if !pc.isConnected, draft.editing == nil {
            outbox.add(text, for: id)
            draft.arrived(text)
            scrollToEnd()
            return
        }
        isSending = true
        let editing = draft.editing
        Task {
            defer { isSending = false }
            do {
                try await model.attempt { node in
                    if let editing {
                        try await node.editChat(id: id, noteId: editing, text: text)
                    } else {
                        _ = try await node.sendChat(id: id, text: text)
                    }
                }
                draft.arrived(text)
            } catch NectarlinkError.Offline where editing == nil {
                // It went away just now: the note waits like any other.
                outbox.add(text, for: id)
                draft.arrived(text)
            } catch NectarlinkError.Unsupported {
                isTooOld = true
            } catch {
                model.report(error, pc: id)
            }
        }
    }

    private func delete(_ item: ChatItem) {
        guard let noteID = item.noteID else { return }
        if draft.editing == noteID { draft = ChatDraft() }
        let id = pcID
        Task {
            do {
                try await model.attempt { try await $0.deleteChat(id: id, noteId: noteID) }
            } catch NectarlinkError.NotFound {
                // Already gone: the next read shows that.
            } catch {
                model.report(error, pc: id)
            }
            await read()
        }
    }

    private func clear() {
        let id = pcID
        if draft.editing != nil { draft = ChatDraft() }
        Task {
            await model.perform(pc: id) { try $0.clearChatNotes(deviceId: id) }
            await read()
        }
    }

    private func read() async {
        let (id, limit) = (pcID, limit)
        let read = try? await model.attempt { node in
            try ChatItem.newest(ChatItem.kinds.map { try Self.newest(node, $0, pc: id, limit: limit) }, limit: limit)
        }
        guard let read, !Task.isCancelled else { return }
        let before = items.last
        let new = ChatItem.list(read.entries, pc: id)
        let arrival = isLoaded ? ChatArrival(before: before, newest: new.last, items: new, atEnd: isAtEnd) : .stay
        items = new
        hasMore = read.more
        isLoaded = true
        draft.keepUp(with: new)
        switch arrival {
        case .follow: scrollToEnd()
        case .tell: hasNewBelow = true
        case .stay: break
        }
        if let last = new.last, arrival != .stay, last.incoming, case let .note(_, text) = last.content {
            AccessibilityNotification.Announcement(text).post()
        }
    }

    /// One kind's newest `limit` entries with this PC. The core gives at most 250 at once.
    nonisolated private static func newest(_ node: NectarlinkNode, _ kind: TimelineKind, pc: String, limit: Int) throws -> (entries: [TimelineEntry], more: Bool) {
        var entries: [TimelineEntry] = []
        var more = true
        while more, entries.count < limit {
            let page = try node.timelinePage(
                kind: kind, deviceId: pc, search: nil, offset: UInt32(entries.count), limit: UInt32(min(250, limit - entries.count))
            )
            entries += page.items
            more = page.hasMore && !page.items.isEmpty
        }
        return (entries, more)
    }
}

/// Photos or files to this PC, through the send sheets.
private struct ChatAttachMenu: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router

    var body: some View {
        Menu {
            Button(String(localized: "chat.attach_photos", defaultValue: "Photos and videos"), systemImage: NLIcon.photos.systemName) { attach(.sendPhotos) }
            Button(String(localized: "chat.attach_files", defaultValue: "Files"), systemImage: NLIcon.files.systemName) { attach(.sendFiles) }
        } label: {
            NLIconView(.add).frame(width: NLSpace.target, height: NLSpace.target).contentShape(.rect)
        }
        .accessibilityLabel(String(localized: "chat.attach", defaultValue: "Attach"))
        .accessibilityIdentifier("chat.attach")
    }

    private func attach(_ sheet: Router.Sheet) {
        // The sheets send to the PC in use.
        model.select(pc.id)
        router.sheet = sheet
    }
}

/// Round, with a small corner towards whoever wrote it.
private struct BubbleShape: ViewModifier {
    let isMine: Bool
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        let large = theme.look == .graphite ? 4.0 : 20.0
        let small = theme.look == .graphite ? 4.0 : 6.0
        let shape = UnevenRoundedRectangle(
            topLeadingRadius: large, bottomLeadingRadius: isMine ? large : small,
            bottomTrailingRadius: isMine ? small : large, topTrailingRadius: large, style: .continuous
        )
        content
            .foregroundStyle(isMine ? theme.colors.onTile : theme.colors.text)
            .background(isMine ? theme.colors.tile : theme.colors.card, in: shape)
            .overlay { shape.strokeBorder(theme.colors.line, lineWidth: theme.look == .graphite ? 1 : 0) }
            .contentShape(.contextMenuPreview, shape)
            .contentShape(shape)
            .frame(maxWidth: 480, alignment: isMine ? .trailing : .leading)
            .padding(isMine ? .leading : .trailing, 48)
            .frame(maxWidth: .infinity, alignment: isMine ? .trailing : .leading)
    }
}

private struct Bubble: View {
    let item: ChatItem
    let pcName: String
    @Binding var preview: URL?
    @Environment(\.openURL) private var openURL
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let isMine = !item.incoming
        content
            .modifier(BubbleShape(isMine: isMine))
            .accessibilityElement(children: .combine)
            .accessibilityLabel(spoken)
    }

    private var time: String { HistoryText.time(item.timestamp) }

    private var spoken: String {
        let text = switch item.content {
        case let .note(_, text): text
        case let .link(url): url.absoluteString
        case let .file(name, _, size, _): size > 0 ? "\(name), \(HistoryText.size(size))" : name
        }
        return item.incoming
            ? String(localized: "chat.spoken_theirs", defaultValue: "\(pcName), \(time): \(text)")
            : String(localized: "chat.spoken_mine", defaultValue: "You, \(time): \(text)")
    }

    @ViewBuilder private var content: some View {
        switch item.content {
        case let .note(_, text):
            VStack(alignment: .trailing, spacing: 2) {
                Text(verbatim: text).font(.body).textSelection(.disabled)
                stamp
            }
            .padding(.horizontal, NLSpace.sm + 2)
            .padding(.vertical, NLSpace.xs)
        case let .link(url):
            Button { openURL(url) } label: {
                row(.link, url.host() ?? url.absoluteString, detail: url.absoluteString)
            }
            .buttonStyle(.plain)
        case let .file(name, target, size, _):
            let file = HistoryFiles.url(target)
            Button { if let file { preview = file } } label: {
                VStack(alignment: .leading, spacing: 0) {
                    if let file, [.picture, .video].contains(FileLook(name: name)) { FileThumbnail(url: file) }
                    row(
                        FileLook(name: name).icon, name,
                        detail: file == nil && item.incoming
                            ? String(localized: "chat.file_gone", defaultValue: "Not on this iPhone any more")
                            : size > 0 ? HistoryText.size(size) : nil
                    )
                }
            }
            .buttonStyle(.plain)
            .allowsHitTesting(file != nil)
        }
    }

    private var stamp: some View { NLText(time, .caption).opacity(0.72) }

    private func row(_ icon: NLIcon, _ title: String, detail: String?) -> some View {
        HStack(alignment: .top, spacing: NLSpace.xs) {
            NLIconView(icon)
            VStack(alignment: .leading, spacing: 2) {
                NLText(title, .callout, isName: true).lineLimit(typeSize.isAccessibilitySize ? 6 : 2).truncationMode(.middle)
                // At the largest text sizes the time goes under the rest, so neither is squeezed.
                (typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2)) : AnyLayout(HStackLayout(spacing: NLSpace.xs))) {
                    if let detail { NLText(detail, .caption, isName: true).lineLimit(typeSize.isAccessibilitySize ? 3 : 1).truncationMode(.middle).opacity(0.72) }
                    stamp
                }
            }
        }
        .padding(.horizontal, NLSpace.sm + 2)
        .padding(.vertical, NLSpace.xs + 2)
    }
}

private struct WaitingBubble: View {
    let note: ChatOutbox.Note
    let pcName: String

    var body: some View {
        VStack(alignment: .trailing, spacing: 2) {
            Text(verbatim: note.text).font(.body)
            HStack(spacing: NLSpace.xxs) {
                NLIconView(.waiting, .small)
                NLText(String(localized: "chat.waiting", defaultValue: "Waiting for \(pcName)"), .caption)
            }
            .opacity(0.72)
        }
        .padding(.horizontal, NLSpace.sm + 2)
        .padding(.vertical, NLSpace.xs)
        .modifier(BubbleShape(isMine: true))
        .opacity(0.8)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("chat.waiting")
    }
}

/// A picture's or video's look, made by iOS from the file.
private struct FileThumbnail: View {
    let url: URL
    @Environment(\.displayScale) private var scale
    @State private var image: UIImage?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
            } else {
                Color.clear.frame(width: 160, height: 120)
            }
        }
        .frame(maxWidth: 260, maxHeight: 260)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .padding([.horizontal, .top], NLSpace.xxs)
        .accessibilityHidden(true)
        .task(id: url) {
            let request = QLThumbnailGenerator.Request(
                fileAt: url, size: CGSize(width: 260, height: 260), scale: scale, representationTypes: .thumbnail
            )
            let made = try? await QLThumbnailGenerator.shared.generateBestRepresentation(for: request)
            if !Task.isCancelled { image = made?.uiImage }
        }
    }
}
