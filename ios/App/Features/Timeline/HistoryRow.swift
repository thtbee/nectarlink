// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// One line of the clipboard history or the Timeline: what it is, where it came from, and its
/// picture when it has one.
struct HistoryRow: View {
    let icon: NLIcon
    let title: String
    let meta: String
    var titleLines = 3
    /// The clip whose picture to show.
    var pictureID: String?
    var isPinned = false

    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var iconWidth: CGFloat = 28

    var body: some View {
        let ink = theme.ink(surface)
        HStack(alignment: .top, spacing: NLSpace.sm) {
            // One width, so the titles under each other line up, here and under `NLRow`s.
            if !typeSize.isAccessibilitySize {
                NLIconView(icon).frame(width: min(iconWidth, 56)).foregroundStyle(ink.secondary).padding(.top, 1)
            }
            VStack(alignment: .leading, spacing: NLSpace.xxs) {
                NLText(title, .body, isName: true).lineLimit(titleLines)
                if let pictureID { ClipPicture(id: pictureID) }
                NLText(meta, .footnote, isName: true).foregroundStyle(ink.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if isPinned {
                NLIconView(.pin, .small)
                    .foregroundStyle(ink.accent)
                    .accessibilityHidden(false)
                    .accessibilityLabel(String(localized: "clipboard.pinned", defaultValue: "Pinned"))
            }
        }
        .contentShape(.rect)
    }
}

/// A clip's picture, read when it shows. The core keeps it encrypted, so nothing here writes it anywhere.
private struct ClipPicture: View {
    let id: String

    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme
    @State private var picture: UIImage?

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture)
                    .resizable()
                    .scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: min(theme.shape.tile, 12), style: .continuous))
            } else {
                Color.clear.frame(width: 80)
            }
        }
        .frame(maxHeight: 120)
        .accessibilityHidden(true)
        .task(id: id) {
            let id = id
            let data = try? await model.attempt { $0.clipboardHistoryImage(id: id) }
            guard let data else { return }
            let small = await Task.detached { UIImage(data: data)?.preparingThumbnail(of: fitting(data)) }.value
            if !Task.isCancelled { picture = small }
        }
    }
}

/// The size to draw a picture at for a row, keeping its shape.
private func fitting(_ data: Data) -> CGSize {
    guard let size = UIImage(data: data)?.size, size.height > 0 else { return CGSize(width: 1, height: 1) }
    let scale = min(1, 360 / size.height, 900 / size.width)
    return CGSize(width: max(1, size.width * scale), height: max(1, size.height * scale))
}
