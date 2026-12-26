// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import WidgetKit

/// Tiles of the Deck on the Home Screen, one on the Lock Screen. They look the same whatever
/// they're for: whether something is on isn't known here.
struct DeckWidgetView: View {
    let entry: DeckEntry
    let family: WidgetFamily
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        Group {
            if family == .accessoryCircular { circular } else { board }
        }
        .widgetTextSize()
    }

    /// The wide widget has room for two rows with names, and for the line above them only at the
    /// usual text sizes. Larger ones do without that line, or without the names while it says
    /// why a tap didn't work.
    private var isTight: Bool { family == .systemMedium && typeSize > .large }
    private var showsHeader: Bool { !isTight || entry.note != nil }
    private var showsLabels: Bool { family != .systemSmall && !(isTight && entry.note != nil) }

    private var columns: Int { family == .systemSmall ? 2 : 4 }

    @ViewBuilder private var board: some View {
        if entry.tiles.isEmpty {
            if entry.pc == nil {
                WidgetNothing().frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            } else {
                VStack(alignment: .leading, spacing: NLSpace.xs) {
                    header
                    Spacer(minLength: 0)
                    NLText(String(localized: "widget.no_tiles", defaultValue: "Open NectarLink near your PC to load its Deck."), .callout)
                        .foregroundStyle(theme.colors.text)
                        .minimumScaleFactor(0.8)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            }
        } else {
            VStack(alignment: .leading, spacing: NLSpace.xs) {
                if showsHeader { header }
                VStack(spacing: NLSpace.xs) {
                    ForEach(rows, id: \.first?.id) { row in
                        HStack(spacing: NLSpace.xs) {
                            ForEach(row) { DeckWidgetTile(tile: $0, showsLabel: showsLabels) }
                            // A last row that isn't full keeps its tiles as wide as the others.
                            ForEach(row.count..<columns, id: \.self) { _ in Color.clear.accessibilityHidden(true) }
                        }
                    }
                }
            }
        }
    }

    private var rows: [[DeckEntry.Tile]] {
        stride(from: 0, to: entry.tiles.count, by: columns).map { Array(entry.tiles[$0..<min($0 + columns, entry.tiles.count)]) }
    }

    /// Whose tiles they are and when that PC was there last, or why the last tap didn't work.
    @ViewBuilder private var header: some View {
        if let note = entry.note {
            NLText(note, .caption)
                .foregroundStyle(theme.colors.text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
        } else if let pc = entry.pc {
            HStack(spacing: NLSpace.xs) {
                NLText(pc.name, .caption)
                    .foregroundStyle(theme.colors.text)
                    .layoutPriority(1)
                Spacer(minLength: 0)
                if family != .systemSmall, let seen = pc.seen {
                    SeenText(seen: seen)
                        .font(.caption)
                        .foregroundStyle(theme.colors.textSecondary)
                        .multilineTextAlignment(.trailing)
                }
            }
            .lineLimit(1)
            .accessibilityElement(children: .combine)
        }
    }

    @ViewBuilder private var circular: some View {
        if let tile = entry.tiles.first {
            Button(intent: PressDeckTile(tile: DeckTileEntity(tile))) {
                ZStack {
                    AccessoryWidgetBackground()
                    Image(systemName: tile.symbol).font(.title3).widgetAccentable()
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(verbatim: tile.label))
        } else {
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "square.grid.2x2").font(.title3)
            }
            .accessibilityLabel(Text(LocalizedStringResource("intent.tile", defaultValue: "Deck tile")))
        }
    }
}

private struct DeckWidgetTile: View {
    let tile: DeckEntry.Tile
    let showsLabel: Bool
    @Environment(\.nlTheme) private var theme

    var body: some View {
        Button(intent: PressDeckTile(tile: DeckTileEntity(tile))) {
            VStack(spacing: 2) {
                Image(systemName: tile.symbol)
                    .font(.body.weight(.medium))
                    .widgetAccentable()
                if showsLabel {
                    Text(verbatim: tile.label)
                        .font(.caption2)
                        .lineLimit(1)
                        .minimumScaleFactor(0.65)
                }
            }
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .foregroundStyle(theme.colors.onTile)
            .background(theme.colors.tile, in: .rect(cornerRadius: min(theme.shape.tile, 16), style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: tile.label))
    }
}
