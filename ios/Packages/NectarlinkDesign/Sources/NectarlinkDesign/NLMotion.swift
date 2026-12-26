// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// The app's motion: springs move things, so a movement can be caught halfway, and durations are
/// only for fades. With Reduce Motion on, everything here is a short fade.
///
///     withAnimation(NLMotion.standard.animation(reduced: reduceMotion)) { … }
///     .nlAnimation(.standard, value: items)
public enum NLMotion: Sendable {
    /// Pages and panels.
    case gentle
    /// Cards, and anything that opens in place.
    case standard
    /// Presses, chips and switches.
    case snappy
    /// Something that only appears or changes color.
    case fade

    public func animation(reduced: Bool) -> Animation {
        if reduced { return .easeInOut(duration: Tokens.fadeFast) }
        return switch self {
        case .gentle: Self.spring(Tokens.springGentle)
        case .standard: Self.spring(Tokens.springStandard)
        case .snappy: Self.spring(Tokens.springSnappy)
        case .fade: .easeInOut(duration: Tokens.fadeNormal)
        }
    }

    private static func spring(_ values: SpringValues) -> Animation {
        .interpolatingSpring(stiffness: values.stiffness, damping: values.damping)
    }
}

extension View {
    /// `animation(_:value:)` with the app's motion, calm when Reduce Motion is on.
    public func nlAnimation(_ motion: NLMotion, value: some Equatable) -> some View {
        modifier(MotionModifier(motion: motion, value: value))
    }
}

private struct MotionModifier<Value: Equatable>: ViewModifier {
    let motion: NLMotion
    let value: Value
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content.animation(motion.animation(reduced: reduceMotion), value: value)
    }
}

extension AnyTransition {
    /// Something that opens in place: it fades and settles, or only fades with Reduce Motion on.
    @MainActor public static func nlAppear(reduced: Bool) -> AnyTransition {
        reduced ? .opacity : .opacity.combined(with: .scale(scale: 0.96))
    }
}
