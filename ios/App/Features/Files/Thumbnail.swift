// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import QuickLookThumbnailing
import SwiftUI

/// A small picture of a file, made by iOS, or an icon for what it is.
struct Thumbnail: View {
    let item: ReceivedItem
    @State private var picture: UIImage?
    @Environment(\.displayScale) private var scale
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    private static let side: CGFloat = 44

    var body: some View {
        ZStack {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFill()
            } else {
                theme.ink(surface).tile
                NLIconView(icon).foregroundStyle(theme.ink(surface).onTile)
            }
        }
        .frame(width: Self.side, height: Self.side)
        .clipShape(.rect(cornerRadius: 8, style: .continuous))
        // A white page on a light card would be no picture at all.
        .overlay { RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(theme.ink(surface).line, lineWidth: 1) }
        .accessibilityHidden(true)
        .task(id: item) { await load() }
    }

    private var icon: NLIcon {
        guard !item.isFolder else { return .folder }
        guard let type = item.type else { return .file }
        if type.conforms(to: .movie) { return .video }
        if type.conforms(to: .image) { return .photo }
        if type.conforms(to: .audio) { return .music }
        if type.conforms(to: .text) { return .text }
        return .file
    }

    private func load() async {
        guard !item.isFolder else { return }
        let request = QLThumbnailGenerator.Request(
            fileAt: item.url, size: CGSize(width: Self.side, height: Self.side), scale: scale, representationTypes: .thumbnail
        )
        picture = try? await QLThumbnailGenerator.shared.generateBestRepresentation(for: request).uiImage
    }
}
