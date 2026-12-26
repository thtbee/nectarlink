// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// Everything there is to choose under Appearance: the look, light or dark, and Bloom's color.
public struct NLAppearancePicker: View {
    @Binding private var appearance: NLAppearance
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize

    public init(_ appearance: Binding<NLAppearance>) {
        _appearance = appearance
    }

    public var body: some View {
        NLCard {
            VStack(alignment: .leading, spacing: NLSpace.md) {
                NLSectionTitle(String(localized: "appearance.look", defaultValue: "Theme"))
                let layout = typeSize.isAccessibilitySize
                    ? AnyLayout(VStackLayout(spacing: NLSpace.sm)) : AnyLayout(HStackLayout(spacing: NLSpace.sm))
                layout {
                    ForEach(NLLook.allCases) { look in
                        LookChoice(look: look, seed: appearance.seed, isChosen: appearance.look == look) {
                            appearance.look = look
                        }
                    }
                }
                ModeChoice(mode: $appearance.mode)
                if appearance.look == .bloom {
                    NLSectionTitle(String(localized: "appearance.color", defaultValue: "Color"))
                    SeedChoice(seed: $appearance.seed)
                }
            }
            .nlAnimation(.standard, value: appearance.look)
        }
    }
}

private struct LookChoice: View {
    let look: NLLook
    let seed: NLSeed
    let isChosen: Bool
    let choose: () -> Void
    @Environment(\.nlTheme) private var theme

    var body: some View {
        let ink = theme.ink(.card)
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        Button(action: choose) {
            VStack(spacing: NLSpace.xs) {
                Preview(theme: NLTheme(look: look, dark: theme.isDark, seed: seed))
                    .clipShape(shape)
                    .overlay { shape.strokeBorder(isChosen ? theme.colors.primary : ink.line, lineWidth: isChosen ? 2.5 : 1) }
                NLText(look.name, .callout)
                    .fontWeight(isChosen ? .semibold : .regular)
                    .foregroundStyle(isChosen ? ink.text : ink.secondary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(QuietPressStyle())
        .accessibilityLabel(look.name)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    /// The look in small: its page, the PC's card and two tiles.
    private struct Preview: View {
        let theme: NLTheme

        var body: some View {
            let ink = theme.ink(.hero)
            let card = RoundedRectangle(cornerRadius: theme.shape.tile * 0.6, style: .continuous)
            VStack(spacing: 6) {
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 4) {
                        Circle().fill(theme.colors.primary).frame(width: 5, height: 5)
                        Capsule().fill(ink.secondary).frame(width: 26, height: 3)
                    }
                    RoundedRectangle(cornerRadius: min(theme.shape.button, 7), style: .continuous).fill(theme.colors.primary).frame(height: 14)
                }
                .padding(8)
                .background(theme.colors.hero, in: card)
                .overlay { card.strokeBorder(theme.colors.heroBorder ?? .clear, lineWidth: 1) }
                HStack(spacing: 6) {
                    ForEach(0..<2, id: \.self) { _ in
                        card.fill(theme.colors.card)
                            .overlay { card.strokeBorder(theme.colors.cardBorder ?? .clear, lineWidth: 1) }
                            .frame(height: 24)
                    }
                }
            }
            .padding(10)
            .frame(maxWidth: .infinity)
            .background(theme.colors.page)
        }
    }
}

private struct ModeChoice: View {
    @Binding var mode: NLMode

    var body: some View {
        Picker(selection: $mode) {
            ForEach(NLMode.allCases) { mode in
                Text(verbatim: name(mode)).tag(mode)
            }
        } label: {
            Text(verbatim: String(localized: "appearance.mode", defaultValue: "Light or dark"))
        }
        .pickerStyle(.segmented)
        .controlSize(.large)
    }

    private func name(_ mode: NLMode) -> String {
        switch mode {
        case .system: String(localized: "appearance.mode.system", defaultValue: "System")
        case .light: String(localized: "appearance.mode.light", defaultValue: "Light")
        case .dark: String(localized: "appearance.mode.dark", defaultValue: "Dark")
        }
    }
}

private struct SeedChoice: View {
    @Binding var seed: NLSeed
    @Environment(\.nlTheme) private var theme

    /// Honey first: it's the one the app comes with. Black last: it's the one without a color.
    private static let order: [NLSeed] = [.honey, .sage, .lavender, .ocean, .black]

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 56), spacing: NLSpace.xs)], spacing: NLSpace.xs) {
            ForEach(Self.order) { option in
                let chosen = seed == option
                Button { seed = option } label: {
                    Circle()
                        .fill(RGB(Tokens.seedColor(option)).color)
                        .overlay { Circle().strokeBorder(theme.ink(.card).outline.opacity(0.5), lineWidth: 1) }
                        .overlay {
                            if chosen {
                                NLIcon.check.image.font(.system(size: 15, weight: .bold))
                                    .foregroundStyle(Self.mark(on: option))
                            }
                        }
                        .padding(4)
                        .overlay { Circle().strokeBorder(theme.colors.primary, lineWidth: chosen ? 2.5 : 0) }
                        .frame(width: NLSpace.target, height: NLSpace.target)
                        .frame(maxWidth: .infinity)
                        .contentShape(.rect)
                }
                .buttonStyle(QuietPressStyle())
                .accessibilityLabel(Self.name(option))
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
    }

    private static func mark(on seed: NLSeed) -> Color {
        let fill = RGB(Tokens.seedColor(seed))
        let white = RGB(0xFFFFFF), black = RGB(0x000000)
        return (fill.contrast(with: white) >= 3 ? white : black).color
    }

    private static func name(_ seed: NLSeed) -> String {
        switch seed {
        case .honey: String(localized: "appearance.color.honey", defaultValue: "Honey")
        case .sage: String(localized: "appearance.color.sage", defaultValue: "Sage")
        case .lavender: String(localized: "appearance.color.lavender", defaultValue: "Lavender")
        case .ocean: String(localized: "appearance.color.ocean", defaultValue: "Ocean")
        case .black: String(localized: "appearance.color.black", defaultValue: "Black")
        }
    }
}

private struct QuietPressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.modifier(PressEffect(pressed: configuration.isPressed))
    }
}
