// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// What's inside a sheet: Apple's bar with a title and Close, the content, and the buttons that
/// stay at the bottom. The sheet itself is Apple's, glass and all; the cards on it are opaque.
///
///     .sheet(isPresented: $sending) {
///         NLSheet("Send") { … } actions: { NLButton("Send", fills: true) { … } }
///     }
public struct NLSheet<Content: View, Actions: View>: View {
    public enum Height: Sendable {
        /// As tall as its content, up to the whole screen.
        case fitted
        /// Half the screen, and the whole when pulled up.
        case half
        case full
    }

    private let title: String
    private let height: Height
    private let onClose: (() -> Void)?
    private let content: Content
    private let actions: Actions
    @State private var contentHeight: CGFloat = 0
    @State private var actionsHeight: CGFloat = 0
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nlTheme) private var theme

    /// - Parameter onClose: Instead of only closing, when closing means something.
    public init(
        _ title: String, height: Height = .fitted, onClose: (() -> Void)? = nil,
        @ViewBuilder content: () -> Content, @ViewBuilder actions: () -> Actions
    ) {
        self.title = title
        self.height = height
        self.onClose = onClose
        self.content = content()
        self.actions = actions()
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: NLSpace.md) { content }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, NLSpace.page)
                    .padding(.top, NLSpace.xs)
                    .padding(.bottom, NLSpace.md)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { contentHeight = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            // On a page of our own color the edges are ours too (`nlTopEdge`).
            .nlTopEdge(fillsScreen)
            .scrollEdgeEffectHidden(fillsScreen, for: .bottom)
            .environment(\.nlSurface, .page)
            // Apple's bar at the bottom: what scrolls under the buttons fades out.
            .safeAreaBar(edge: .bottom, spacing: 0) {
                VStack(spacing: NLSpace.xs) { actions }
                    .frame(maxWidth: .infinity)
                    .padding(.horizontal, NLSpace.page)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { actionsHeight = $0 }
                    .background {
                        if fillsScreen, actionsHeight > 0 {
                            theme.colors.page.padding(.top, -NLSpace.xs).ignoresSafeArea(edges: .bottom)
                        }
                    }
            }
            .nlTitle(title)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(role: .close) {
                        if let onClose { onClose() } else { dismiss() }
                    }
                    .accessibilityLabel(NLWords.close)
                }
            }
            .background { if fillsScreen { theme.colors.page.ignoresSafeArea() } }
        }
        .foregroundStyle(theme.colors.text)
        .presentationDetents(detents)
        .presentationDragIndicator(height == .half ? .visible : .hidden)
    }

    /// The bar over the content, and room under the buttons.
    private static var chrome: CGFloat { 76 }

    /// A sheet over the whole screen is a page and has a page's color. One that fits its content
    /// becomes that when the content or the text is large.
    private var fillsScreen: Bool {
        switch height {
        case .fitted: typeSize.isAccessibilitySize || contentHeight + actionsHeight > 580
        case .half: false
        case .full: true
        }
    }

    private var detents: Set<PresentationDetent> {
        switch height {
        case .fitted where fillsScreen: [.large]
        case .fitted: contentHeight > 0 ? [.height(contentHeight + actionsHeight + Self.chrome)] : [.medium]
        case .half: [.medium, .large]
        case .full: [.large]
        }
    }
}

extension NLSheet where Actions == EmptyView {
    public init(
        _ title: String, height: Height = .fitted, onClose: (() -> Void)? = nil, @ViewBuilder content: () -> Content
    ) {
        self.init(title, height: height, onClose: onClose, content: content) { EmptyView() }
    }
}

extension View {
    /// Apple's question before something that matters: its button, red when it can't be undone,
    /// and Cancel.
    public func nlConfirm(
        _ title: String, message: String? = nil, button: String, isDanger: Bool = true, isPresented: Binding<Bool>,
        action: @escaping () -> Void
    ) -> some View {
        alert(Text(verbatim: title), isPresented: isPresented) {
            Button(button, role: isDanger ? .destructive : nil, action: action)
            Button(NLWords.cancel, role: .cancel) {}
        } message: {
            if let message { Text(verbatim: message) }
        }
    }
}
