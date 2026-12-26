// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// A line to type in, with its name over it and what's wrong under it. Search fields are Apple's
/// (`searchable`).
public struct NLField: View {
    private let title: String
    private let prompt: String
    private let error: String?
    private let lines: ClosedRange<Int>
    @Binding private var text: String
    @FocusState private var focused: Bool
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.isEnabled) private var isEnabled

    public init(
        _ title: String, text: Binding<String>, prompt: String = "", lines: ClosedRange<Int> = 1...1,
        error: String? = nil
    ) {
        self.title = title
        _text = text
        self.prompt = prompt
        self.lines = lines
        self.error = error
    }

    public var body: some View {
        let ink = theme.ink(surface)
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        VStack(alignment: .leading, spacing: 6) {
            NLText(title, .label).foregroundStyle(ink.secondary)
                .padding(.horizontal, theme.labelInset(on: surface))
                .accessibilityHidden(true)
            TextField(text: $text, prompt: Text(verbatim: prompt).foregroundStyle(ink.secondary), axis: lines.upperBound > 1 ? .vertical : .horizontal) {
                Text(verbatim: title)
            }
            .lineLimit(lines)
            .focused($focused)
            .foregroundStyle(ink.text)
            .padding(.horizontal, NLSpace.md - 2)
            .padding(.vertical, NLSpace.sm)
            .frame(minHeight: NLSpace.target + 4)
            .background { if isEnabled { shape.fill(surface == .page ? theme.colors.card : ink.tile) } }
            .overlay {
                shape.strokeBorder(
                    error != nil ? ink.danger : focused ? ink.accent : ink.line,
                    lineWidth: error != nil || focused ? 2 : 1
                )
            }
            .opacity(isEnabled ? 1 : theme.unavailable)
            .contentShape(shape)
            .onTapGesture { focused = true }
            if let error { NLErrorLine(error) }
        }
        .nlAnimation(.fade, value: focused)
        .nlAnimation(.fade, value: error)
    }
}
