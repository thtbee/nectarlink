// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
///     NLScreen(title) { NLCard { … } }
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

/// Things side by side while each fits on one line, else one under the other: buttons, chips, a
/// state and a battery. Longer languages and the largest text sizes need it.
///
///     NLWrap(.fills) {
///         NLButton("Send files", kind: .secondary, fills: true) { … }
///         NLButton("Send photos", kind: .secondary, fills: true) { … }
///     }
public struct NLWrap<Content: View>: View {
    public enum Arrangement: Sendable {
        /// As wide as they are, from the start.
        case natural
        /// They share the whole width.
        case fills
        /// The last one stands at the end.
        case spread
    }

    private let arrangement: Arrangement
    private let spacing: CGFloat
    private let content: Content

    public init(_ arrangement: Arrangement = .natural, spacing: CGFloat = NLSpace.xs, @ViewBuilder content: () -> Content) {
        self.arrangement = arrangement
        self.spacing = spacing
        self.content = content()
    }

    public var body: some View {
        WrapLayout(arrangement: arrangement, spacing: spacing) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private struct WrapLayout: Layout {
        let arrangement: Arrangement
        let spacing: CGFloat

        /// The width of each when they stand side by side, or nil when they don't fit.
        private func widths(_ subviews: Subviews, in width: CGFloat?) -> [CGFloat]? {
            let wanted = subviews.map { $0.sizeThatFits(.unspecified).width }
            guard let width, width.isFinite else { return wanted }
            let room = width - spacing * CGFloat(max(subviews.count - 1, 0))
            let spare = room - wanted.reduce(0, +)
            guard spare >= 0 else { return nil }
            guard arrangement == .fills, !wanted.isEmpty else { return wanted }
            let equal = room / CGFloat(wanted.count)
            return wanted.allSatisfy { $0 <= equal }
                ? wanted.map { _ in equal } : wanted.map { $0 + spare / CGFloat(wanted.count) }
        }

        func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
            if let widths = widths(subviews, in: proposal.width) {
                let heights = zip(subviews, widths).map { $0.sizeThatFits(ProposedViewSize(width: $1, height: nil)).height }
                let natural = widths.reduce(0, +) + spacing * CGFloat(max(widths.count - 1, 0))
                return CGSize(width: arrangement == .natural ? natural : proposal.width ?? natural, height: heights.max() ?? 0)
            }
            let sizes = subviews.map { $0.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil)) }
            return CGSize(
                width: arrangement == .fills ? proposal.width ?? 0 : sizes.map(\.width).max() ?? 0,
                height: sizes.map(\.height).reduce(0, +) + spacing * CGFloat(max(sizes.count - 1, 0))
            )
        }

        func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
            if let widths = widths(subviews, in: bounds.width) {
                var x = bounds.minX
                for (index, subview) in subviews.enumerated() {
                    if arrangement == .spread, index > 0, index == subviews.count - 1 { x = bounds.maxX - widths[index] }
                    subview.place(
                        at: CGPoint(x: x, y: bounds.midY), anchor: .leading,
                        proposal: ProposedViewSize(width: widths[index], height: nil)
                    )
                    x += widths[index] + spacing
                }
            } else {
                var y = bounds.minY
                for subview in subviews {
                    let size = ProposedViewSize(width: bounds.width, height: nil)
                    subview.place(at: CGPoint(x: bounds.minX, y: y), proposal: size)
                    y += subview.sizeThatFits(size).height + spacing
                }
            }
        }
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
            .nlTopEdge()
            .background { theme.colors.page.ignoresSafeArea() }
    }
}

extension View {
    /// What scrolls up goes under the page's own color. Apple's edge effect brightens a light page,
    /// so its bar stood there as a paler strip.
    func nlTopEdge(_ isOurs: Bool = true) -> some View {
        scrollEdgeEffectHidden(isOurs, for: .top)
            .overlay { if isOurs { TopEdge() } }
    }
}

private struct TopEdge: View {
    @Environment(\.nlTheme) private var theme

    var body: some View {
        GeometryReader { proxy in
            // The fade ends where the page begins: a list's first card starts right there, and lower
            // down it would lose its top edge.
            VStack(spacing: 0) {
                theme.colors.page.frame(height: max(0, proxy.safeAreaInsets.top - NLSpace.xs))
                LinearGradient(colors: [theme.colors.page, theme.colors.page.opacity(0)], startPoint: .top, endPoint: .bottom)
                    .frame(height: NLSpace.xs)
            }
            // Up under the bars, whose height is the inset.
            .offset(y: -proxy.safeAreaInsets.top)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

private struct TitleModifier: ViewModifier {
    let title: String
    let large: Bool
    @State private var isScrolled = false
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        let titled = content.navigationTitle(title)
        if theme.isGraphite, Face.serif.covers(title) {
            titled
            .toolbarTitleDisplayMode(.inline)
            .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y + $0.contentInsets.top > NLSpace.sm } action: {
                isScrolled = $1
            }
            // Apple's large titles take only Apple's font in the bar's own row, so this one is ours:
            // large at the start of the row, and small in its middle once the page has scrolled.
            .toolbar {
                if large && !isScrolled {
                    ToolbarItem(placement: .topBarLeading) { inBar(.display).fixedSize() }
                        .sharedBackgroundVisibility(.hidden)
                }
                ToolbarItem(placement: .title) {
                    if large && !isScrolled {
                        // Without a view here Apple's title comes back.
                        Color.clear.frame(width: 1, height: 1).accessibilityHidden(true)
                    } else {
                        inBar(.title)
                    }
                }
            }
        } else {
            // In the bar's own row, so no empty strip stands above it.
            titled.toolbarTitleDisplayMode(large ? .inlineLarge : .inline)
        }
    }

    private func inBar(_ style: NLTextStyle) -> some View {
        NLText(title, style)
            .foregroundStyle(theme.colors.text)
            .lineLimit(1)
            .dynamicTypeSize(...DynamicTypeSize.xxLarge)
            .accessibilityAddTraits(.isHeader)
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
