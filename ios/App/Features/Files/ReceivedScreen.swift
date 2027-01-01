// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkCore
import NectarlinkDesign
import QuickLook
import SwiftUI

/// Files and photos that came from a PC: open, share, save to Photos, delete. What's still
/// coming is on top.
struct ReceivedScreen: View {
    @Environment(AppModel.self) private var model
    @State private var store: ReceivedStore
    @State private var center: TransferCenter
    @State private var search = ""
    @State private var editing: EditMode = .inactive
    @State private var chosen: Set<String> = []
    @State private var preview: URL?
    @State private var sharing: ShareItems?
    @State private var deleting: [ReceivedItem] = []
    @State private var message: NLMessage?
    @State private var photosRefused = false
    @Environment(\.openURL) private var openURL

    init(center: TransferCenter = .shared) {
        _center = State(initialValue: center)
        _store = State(initialValue: center.received)
    }

    private var incoming: [Transfer] {
        model.transfers.filter { $0.direction == .incoming && !$0.isOver }
    }

    /// What didn't get here, with why: a full iPhone, mostly.
    private var failed: [Transfer] {
        model.transfers.filter { transfer in
            if case .failed(let reason) = transfer.status { transfer.direction == .incoming && reason != "interrupted" } else { false }
        }
    }

    private var shown: [ReceivedItem] {
        let items = store.items ?? []
        return search.isEmpty ? items : items.filter { $0.name.localizedStandardContains(search) }
    }

    var body: some View {
        content
            .nlTitle(String(localized: "received.title", defaultValue: "Received"))
            .toolbar { toolbar }
            .environment(\.editMode, $editing)
            .task { await store.follow() }
            .quickLookPreview($preview, in: shown.filter { !$0.isFolder }.map(\.url))
            .sheet(item: $sharing) { ShareSheet(items: $0.urls) }
            .nlConfirm(
                deleteTitle, message: String(localized: "received.delete_message", defaultValue: "This deletes it from your iPhone. Your PC keeps its own copy."),
                button: String(localized: "received.delete", defaultValue: "Delete"), isPresented: isDeleting
            ) { delete() }
            .alert(
                String(localized: "received.photos_refused", defaultValue: "NectarLink may not add to Photos."), isPresented: $photosRefused
            ) {
                Button(String(localized: "received.open_settings", defaultValue: "Open Settings")) {
                    if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                }
                Button(String(localized: "received.not_now", defaultValue: "Not now"), role: .cancel) {}
            }
            .nlToast($message)
            .onChange(of: store.opened, initial: true) { _, url in
                guard let url else { return }
                store.opened = nil
                preview = url
            }
            .onChange(of: store.shared, initial: true) { _, urls in
                guard !urls.isEmpty else { return }
                store.shared = []
                sharing = ShareItems(urls: urls)
            }
    }

    @ViewBuilder private var content: some View {
        if store.items?.isEmpty == true, incoming.isEmpty, failed.isEmpty {
            ScrollView {
                NLEmpty(
                    String(localized: "received.empty_title", defaultValue: "Nothing here yet"),
                    message: String(localized: "received.empty", defaultValue: "Files from your PC show here and in the Files app."),
                    icon: .receive
                )
            }
            .nlPage()
            .accessibilityIdentifier("received.empty")
        } else {
            List(selection: $chosen) {
                ForEach(incoming, id: \.id) { transfer in
                    IncomingRow(transfer: transfer, center: center).nlListRow()
                }
                ForEach(failed, id: \.id) { transfer in
                    FailedRow(transfer: transfer).nlListRow()
                }
                ForEach(shown) { item in
                    ReceivedRow(item: item)
                        .contentShape(.rect)
                        .onTapGesture { open(item) }
                        .allowsHitTesting(!editing.isEditing)
                        .contextMenu { menu(for: item) }
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button(role: .destructive) { deleting = [item] } label: { Label(words.delete, systemImage: NLIcon.delete.systemName) }
                            Button { sharing = ShareItems(urls: [item.url]) } label: { Label(words.share, systemImage: NLIcon.share.systemName) }
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction { open(item) }
                        .accessibilityIdentifier("received.item")
                        .nlListRow()
                }
            }
            .nlList()
            .searchable(text: $search)
            .refreshable { await store.reload() }
            .overlay {
                if !search.isEmpty, shown.isEmpty { ContentUnavailableView.search(text: search) }
            }
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if store.items?.isEmpty == false {
            ToolbarItem(placement: .topBarTrailing) { EditButton() }
        }
        if editing.isEditing {
            ToolbarItemGroup(placement: .bottomBar) {
                Button { sharing = ShareItems(urls: picked.map(\.url)) } label: { Label(words.share, systemImage: NLIcon.share.systemName) }
                    .disabled(picked.isEmpty)
                Spacer()
                Button { save(picked) } label: { Label(words.save, systemImage: NLIcon.save.systemName) }
                    .disabled(!picked.contains(where: \.isPhotoOrVideo))
                Spacer()
                Button(role: .destructive) { deleting = picked } label: { Label(words.delete, systemImage: NLIcon.delete.systemName) }
                    .disabled(picked.isEmpty)
            }
        }
    }

    @ViewBuilder private func menu(for item: ReceivedItem) -> some View {
        Button { open(item) } label: { Label(words.open, systemImage: NLIcon.open.systemName) }
        Button { sharing = ShareItems(urls: [item.url]) } label: { Label(words.share, systemImage: NLIcon.share.systemName) }
        if item.isPhotoOrVideo {
            Button { save([item]) } label: { Label(words.save, systemImage: NLIcon.save.systemName) }
        }
        Divider()
        Button(role: .destructive) { deleting = [item] } label: { Label(words.delete, systemImage: NLIcon.delete.systemName) }
    }

    private var picked: [ReceivedItem] {
        shown.filter { chosen.contains($0.id) }
    }

    private var isDeleting: Binding<Bool> {
        Binding { !deleting.isEmpty } set: { if !$0 { deleting = [] } }
    }

    private var deleteTitle: String {
        deleting.count == 1
            ? String(localized: "received.delete_one", defaultValue: "Delete \(deleting.first?.name ?? "")?")
            : String(localized: "received.delete_many", defaultValue: "Delete \(deleting.count) files?", comment: "2 or more")
    }

    private func open(_ item: ReceivedItem) {
        guard FileManager.default.fileExists(atPath: item.url.path) else {
            message = NLMessage(String(localized: "received.gone", defaultValue: "It isn't there any more."), isError: true)
            Task { await store.reload() }
            return
        }
        if item.isFolder {
            // Apple's own app shows folders, and everything that can be done with them.
            if let url = Self.inFiles(item.url) { openURL(url) }
        } else {
            preview = item.url
        }
    }

    /// The Files app opens this address at the folder.
    nonisolated static func inFiles(_ url: URL) -> URL? {
        var parts = URLComponents(url: url, resolvingAgainstBaseURL: false)
        parts?.scheme = "shareddocuments"
        return parts?.url
    }

    private func delete() {
        let gone = deleting
        deleting = []
        Task {
            do {
                try await store.delete(gone)
                chosen.subtract(gone.map(\.id))
                if editing.isEditing, store.items?.isEmpty == true { editing = .inactive }
            } catch {
                message = NLMessage(String(localized: "received.delete_failed", defaultValue: "It couldn't be deleted."), isError: true)
            }
        }
    }

    private func save(_ items: [ReceivedItem]) {
        Task {
            do {
                try await store.saveToPhotos(items)
                message = NLMessage(String(localized: "received.saved", defaultValue: "Saved to Photos."))
            } catch ReceivedStore.PhotosFailure.notAllowed {
                photosRefused = true
            } catch {
                message = NLMessage(String(localized: "received.save_failed", defaultValue: "Photos couldn't take it. It may be a format your iPhone doesn't know."), isError: true)
            }
        }
    }

    private var words: Words { Words() }

    private struct Words {
        let open = String(localized: "received.open", defaultValue: "Open")
        let share = String(localized: "received.share", defaultValue: "Share")
        let save = String(localized: "received.save", defaultValue: "Save to Photos")
        let delete = String(localized: "received.delete", defaultValue: "Delete")
    }
}

/// One received file: a small picture of it, its name, and where and when it came from.
private struct ReceivedRow: View {
    let item: ReceivedItem
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        HStack(spacing: NLSpace.sm) {
            // The largest text needs the whole width, or a name breaks in its ending.
            if !typeSize.isAccessibilitySize { Thumbnail(item: item) }
            VStack(alignment: .leading, spacing: NLSpace.xxs) {
                NLText(item.name, .body, isName: true).lineLimit(typeSize.isAccessibilitySize ? 5 : 2).truncationMode(.middle)
                NLText(detail, .footnote).foregroundStyle(theme.ink(surface).secondary)
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, NLSpace.xxs)
        .frame(minHeight: NLSpace.target)
    }

    private var detail: String {
        let date = item.date.formatted(.relative(presentation: .named))
        let size = item.isFolder
            ? String(localized: "received.folder", defaultValue: "Folder")
            : item.size.map(TransferWords.bytes)
        return [size, item.pc, date].compactMap(\.self).joined(separator: " · ")
    }
}

/// A file that's on its way from a PC.
struct IncomingRow: View {
    let transfer: Transfer
    let center: TransferCenter
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            NLProgressRow(
                TransferWords.title(names: transfer.names, files: Int(transfer.files)), detail: detail, icon: .receive,
                value: transfer.total > 0 ? Double(transfer.done) / Double(transfer.total) : nil,
                state: transfer.status == .paused ? .paused : .running,
                button: (.close, String(localized: "transfer.cancel", defaultValue: "Cancel"))
            ) {
                let id = transfer.id
                Task { await model.perform(pc: transfer.deviceId) { $0.cancelTransfer(transferId: id) } }
            }
            // Not on the whole row: it would replace the button's own.
            .accessibilityIdentifier("received.incoming")
            if center.canKeepGoing(transfer) {
                KeepGoing(transfer: transfer, center: center).padding(.horizontal, NLSpace.md).padding(.bottom, NLSpace.sm)
            }
        }
    }

    private var detail: String {
        if center.paused.contains(transfer.id) {
            return String(localized: "transfer.paused_going_on", defaultValue: "iPhone paused this. It goes on now.")
        }
        return TransferWords.progress(done: Int64(clamping: transfer.done), of: Int64(clamping: transfer.total))
    }
}

/// A file that couldn't be received. The PC keeps it and can send it again.
private struct FailedRow: View {
    let transfer: Transfer
    @Environment(AppModel.self) private var model

    var body: some View {
        let reason = if case .failed(let reason) = transfer.status { reason } else { "other" }
        let pc = model.pc(transfer.deviceId)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
        NLProgressRow(
            TransferWords.title(names: transfer.names, files: Int(transfer.files)),
            detail: TransferWords.failure(reason, incoming: true, pc: pc), icon: .receive, value: nil, state: .failed
        )
        .accessibilityIdentifier("received.failed")
    }
}

/// "Keep receiving": a transfer the user didn't start may only go on in the background
/// after a tap. The same for a send that iOS stopped once.
struct KeepGoing: View {
    let transfer: Transfer
    let center: TransferCenter
    @State private var isAsked = false

    var body: some View {
        let incoming = transfer.direction == .incoming
        let refused = isAsked && center.isRefused
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            NLText(refused ? refusal : hint(incoming), .footnote)
            if !refused {
                NLButton(
                    incoming
                        ? String(localized: "transfer.keep_receiving", defaultValue: "Keep receiving")
                        : String(localized: "transfer.keep_sending", defaultValue: "Keep sending"),
                    kind: .secondary, size: .compact
                ) {
                    isAsked = true
                    center.keepGoing(transfer.id)
                }
                    .accessibilityIdentifier("transfer.keep_going")
            }
        }
    }

    private func hint(_ incoming: Bool) -> String {
        incoming
            ? String(localized: "transfer.keep_receiving_hint", defaultValue: "Keep NectarLink open, or tap Keep receiving.")
            : String(localized: "transfer.keep_sending_hint", defaultValue: "Keep NectarLink open, or tap Keep sending.")
    }

    private var refusal: String {
        String(localized: "transfer.keep_refused", defaultValue: "iPhone won't let it go on in the background now. Keep NectarLink open.")
    }
}

struct ShareItems: Identifiable {
    let id = UUID()
    let urls: [URL]
}

/// Apple's share sheet for several files at once.
struct ShareSheet: UIViewControllerRepresentable {
    let items: [URL]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
