// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI
import UniformTypeIdentifiers

/// Which folders of this iPhone the PCs may open. Which PC may is a switch on that PC's page.
struct SharedFoldersSection: View {
    let fail: (String) -> Void
    @State private var folders: [SharedFolders.Folder] = []
    @State private var isPicking = false
    private let shared: SharedFolders

    init(shared: SharedFolders = .shared, fail: @escaping (String) -> Void) {
        self.shared = shared
        self.fail = fail
    }

    var body: some View {
        NLSection(
            String(localized: "folders.title", defaultValue: "Folders for your PCs"),
            footer: String(
                localized: "folders.why",
                defaultValue: "A PC you allow can open, change and delete what's in these while NectarLink is open. Allow it on the PC's own page here."
            )
        ) {
            NLRow(SharedFolders.ownName, subtitle: String(localized: "folders.own", defaultValue: "NectarLink's own folder, with what you received"), icon: .folder)
            ForEach(folders) { folder in
                HStack(spacing: 0) {
                    NLRow(folder.name, icon: .folder)
                    NLIconButton(.remove, label: String(localized: "folders.stop", defaultValue: "Stop sharing \(folder.name)")) {
                        do {
                            try shared.remove(folder.id)
                        } catch {
                            fail(String(
                                localized: "folders.stop_failed",
                                defaultValue: "\(folder.name) is closed for your PCs now, but your iPhone couldn't save that. Free up some space, then open this page again."
                            ))
                        }
                        folders = shared.folders
                    }
                    .padding(.trailing, NLSpace.xxs)
                    .accessibilityIdentifier("folders.stop")
                }
            }
            NLRow(String(localized: "folders.add", defaultValue: "Share another folder"), icon: .add) { isPicking = true }
                .accessibilityIdentifier("folders.add")
        }
        .onAppear {
            try? shared.settle()
            folders = shared.folders
        }
        .fileImporter(isPresented: $isPicking, allowedContentTypes: [.folder], allowsMultipleSelection: true) { result in
            guard case .success(let urls) = result else { return }
            for url in urls {
                do {
                    try shared.add(url)
                } catch {
                    fail(Self.words(error, url.lastPathComponent))
                }
            }
            folders = shared.folders
        }
    }

    private static func words(_ error: any Error, _ name: String) -> String {
        switch error {
        case SharedFolders.AddFailure.sharedAlready:
            String(localized: "folders.already", defaultValue: "\(name) is shared already, or part of a folder that is.")
        case SharedFolders.AddFailure.tooMany:
            String(localized: "folders.too_many", defaultValue: "That's as many folders as fit. Stop sharing one first.")
        default:
            String(localized: "folders.cant_open", defaultValue: "\(name) can't be shared.")
        }
    }
}
