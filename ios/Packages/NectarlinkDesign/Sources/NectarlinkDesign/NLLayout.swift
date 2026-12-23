// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI

/// Distances, on the design's 4 point grid.
public enum NLSpace {
    public static let xxs: CGFloat = 4
    public static let xs: CGFloat = 8
    public static let sm: CGFloat = 12
    public static let md: CGFloat = 16
    public static let lg: CGFloat = 24
    public static let xl: CGFloat = 32
    /// Left and right of a page.
    public static let page: CGFloat = Tokens.screenPadding
    /// Between tiles.
    public static let gutter: CGFloat = Tokens.gutter
    /// The smallest target a finger hits.
    public static let target: CGFloat = 44
    /// The widest a page's content gets.
    static let pageWidth: CGFloat = 720
}

/// A page: the look's page color, a scroll view, and its cards one under the other. The bars
/// around it are Apple's own.
///
///     NLScreen(String(localized: "home.title", defaultValue: "Home")) { … }
public struct NLScreen<Content: View>: View {
    private let title: String
    private let large: Bool
    private let content: Content

    /// - Parameter large: A tab's first page has a large title. A page opened from it doesn't.
    public init(_ title: String, large: Bool = false, @ViewBuilder content: () -> Content) {
        self.title = title
        self.large = large
        self.content = content()
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: NLSpace.md) { content }
                .frame(maxWidth: NLSpace.pageWidth, alignment: .leading)
                .frame(maxWidth: .infinity)
                .padding(.horizontal, NLSpace.page)
                .padding(.top, NLSpace.xs)
                .padding(.bottom, NLSpace.lg)
        }
        .scrollBounceBehavior(.basedOnSize)
        .nlPage()
        .nlTitle(title, large: large)
    }
}

extension View {
    /// The look's page color behind a screen that isn't an `NLScreen`.
    public func nlPage() -> some View {
        modifier(PageModifier())
    }

    /// The title in Apple's bar, in Graphite's serif where that has its letters.
    public func nlTitle(_ title: String, large: Bool = false) -> some View {
        modifier(TitleModifier(title: title, large: large))
    }

    /// A `List` in the look: the page's color behind it. Its rows take `nlListRow()`.
    public func nlList() -> some View {
        scrollContentBackground(.hidden).nlPage()
    }

    /// A row of a `List` in the look: the card's color and hairline.
    public func nlListRow() -> some View {
        modifier(ListRowModifier())
    }
}

private struct PageModifier: ViewModifier {
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        content
            .environment(\.nlSurface, .page)
            .background { theme.colors.page.ignoresSafeArea() }
    }
}

private struct TitleModifier: ViewModifier {
    let title: String
    let large: Bool
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        let titled = content
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(large ? .large : .inline)
        if theme.isGraphite, Face.serif.covers(title) {
            titled.toolbar {
                ToolbarItem(placement: .title) {
                    NLText(title, .title)
                        .foregroundStyle(theme.colors.text)
                        .lineLimit(1)
                        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
                        .accessibilityAddTraits(.isHeader)
                }
                if large {
                    ToolbarItem(placement: .largeTitle) {
                        NLText(title, .display)
                            .foregroundStyle(theme.colors.text)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityAddTraits(.isHeader)
                    }
                }
            }
        } else {
            titled
        }
    }
}

private struct ListRowModifier: ViewModifier {
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        content
            .environment(\.nlSurface, .card)
            .listRowBackground(theme.colors.card)
            .listRowSeparatorTint(theme.colors.line)
    }
}
