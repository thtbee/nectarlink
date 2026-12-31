// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

extension View {
    /// A `Toggle` in the look: Apple's own switch in the theme's color. Graphite's and the
    /// black theme's main color in dark is nearly white, on which Apple's white knob can't be
    /// seen, so those get a switch of ours.
    public func nlToggle() -> some View {
        modifier(ToggleLook())
    }
}

private struct ToggleLook: ViewModifier {
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        if theme.isGraphite || theme.roles.primary.luminance > 0.7 {
            content.toggleStyle(InkToggleStyle())
        } else {
            content.toggleStyle(.switch).tint(theme.colors.primary)
        }
    }
}

private struct InkToggleStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Look(configuration: configuration)
    }

    private struct Look: View {
        let configuration: Configuration
        @Environment(\.nlTheme) private var theme
        @Environment(\.nlSurface) private var surface
        @Environment(\.isEnabled) private var isEnabled
        @Environment(\.labelsVisibility) private var labels

        var body: some View {
            HStack {
                if labels != .hidden {
                    configuration.label
                    Spacer(minLength: NLSpace.sm)
                }
                track
            }
            .accessibilityRepresentation {
                Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.switch)
            }
        }

        private var track: some View {
            let ink = theme.ink(surface)
            let on = configuration.isOn
            let outer = theme.isGraphite ? theme.shape.button : 100
            let inner = theme.isGraphite ? theme.shape.button - 1 : 100
            return RoundedRectangle(cornerRadius: outer, style: .continuous)
                .fill(on ? theme.colors.primary : ink.tile)
                .strokeBorder(on ? theme.colors.primary : ink.outline, lineWidth: 1.5)
                .overlay(alignment: on ? .trailing : .leading) {
                    RoundedRectangle(cornerRadius: inner, style: .continuous)
                        .fill(on ? theme.colors.onPrimary : ink.outline)
                        .frame(width: 22, height: 20)
                        .padding(.horizontal, 5)
                }
                .frame(width: 56, height: 30)
                .frame(minHeight: NLSpace.target)
                .contentShape(.rect)
                .opacity(isEnabled ? 1 : theme.unavailable)
                .nlAnimation(.snappy, value: on)
                .onTapGesture { configuration.isOn.toggle() }
                .sensoryFeedback(.selection, trigger: on)
        }
    }
}
