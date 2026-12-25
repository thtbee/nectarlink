// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// The digits two people compare, in two groups: side by side, and at the accessibility text
/// sizes one above the other, so the digits stay the largest thing there. Always left to right;
/// VoiceOver reads them one by one.
public struct NLCodeDigits: View {
    private let code: String
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.dynamicTypeSize) private var typeSize

    public init(_ code: String) {
        self.code = code
    }

    public var body: some View {
        let digits = Array(code)
        let half = (digits.count + 1) / 2
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(spacing: NLSpace.xs)) : AnyLayout(HStackLayout(spacing: 6 + NLSpace.sm))
        layout {
            group(digits.prefix(half))
            group(digits.dropFirst(half))
        }
        .environment(\.layoutDirection, .leftToRight)
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: code).speechSpellsOutCharacters())
    }

    private func group(_ digits: ArraySlice<Character>) -> some View {
        HStack(spacing: 6) {
            ForEach(digits.indices, id: \.self) { box(digits[$0]) }
        }
    }

    private func box(_ digit: Character) -> some View {
        let ink = theme.ink(surface)
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        return Text(verbatim: String(digit))
            .font(
                theme.isGraphite && Face.monoBold.covers(code)
                    ? .custom(Face.monoBold.rawValue, size: 32, relativeTo: .largeTitle)
                    : .system(.largeTitle, design: .rounded, weight: .bold)
            )
            .monospacedDigit()
            .lineLimit(1)
            .minimumScaleFactor(0.5)
            .foregroundStyle(ink.onTile)
            .frame(maxWidth: typeSize.isAccessibilitySize ? 96 : 52, minHeight: 60)
            .background(surface == .page ? theme.colors.card : ink.tile, in: shape)
            .overlay { shape.strokeBorder(theme.isGraphite || theme.moreContrast ? ink.outline : .clear, lineWidth: 1) }
    }
}

/// The corners around what the camera should look at.
public struct NLScanFrame: View {
    @Environment(\.nlTheme) private var theme

    public init() {}

    public var body: some View {
        Corners(radius: theme.isGraphite ? 0 : 24, length: 34)
            .stroke(.white, style: StrokeStyle(lineWidth: theme.isGraphite ? 2 : 4, lineCap: theme.isGraphite ? .square : .round))
            .padding(4)
            .aspectRatio(1, contentMode: .fit)
            .accessibilityHidden(true)
    }

    private struct Corners: Shape {
        let radius: CGFloat
        let length: CGFloat

        func path(in rect: CGRect) -> Path {
            var path = Path()
            for turn in 0..<4 {
                var corner = Path()
                corner.move(to: CGPoint(x: rect.minX, y: rect.minY + length))
                corner.addLine(to: CGPoint(x: rect.minX, y: rect.minY + radius))
                corner.addArc(
                    tangent1End: CGPoint(x: rect.minX, y: rect.minY), tangent2End: CGPoint(x: rect.minX + radius, y: rect.minY),
                    radius: radius
                )
                corner.addLine(to: CGPoint(x: rect.minX + length, y: rect.minY))
                let around = CGAffineTransform(translationX: rect.midX, y: rect.midY)
                    .rotated(by: .pi / 2 * CGFloat(turn))
                    .translatedBy(x: -rect.midX, y: -rect.midY)
                path.addPath(corner, transform: around)
            }
            return path
        }
    }
}

/// The NectarLink mark: two loops, the phone and the PC, around a drop of nectar. Honey on any
/// theme. The same drawing as `assets/brand/icon-mono.svg`.
public struct NLMark: View {
    private let size: CGFloat
    @Environment(\.nlTheme) private var theme

    public init(size: CGFloat = 48) {
        self.size = size
    }

    public var body: some View {
        let ink = theme.isGraphite ? theme.colors.text : RGB(theme.isDark ? Tokens.markDark : Tokens.markLight).color
        Canvas { context, canvas in
            context.scaleBy(x: canvas.width / 100, y: canvas.height / 100)
            context.translateBy(x: 50, y: 50)
            context.rotate(by: .degrees(-25))
            context.translateBy(x: -50, y: -50)
            var phone = Path()
            phone.move(to: CGPoint(x: 41.5, y: 42.5))
            phone.addCurve(to: CGPoint(x: 13.5, y: 50), control1: CGPoint(x: 26, y: 24), control2: CGPoint(x: 13.5, y: 31))
            phone.addCurve(to: CGPoint(x: 41.5, y: 57.5), control1: CGPoint(x: 13.5, y: 69), control2: CGPoint(x: 26, y: 76))
            var pc = Path()
            pc.move(to: CGPoint(x: 58.5, y: 42.5))
            pc.addCurve(to: CGPoint(x: 86.5, y: 50), control1: CGPoint(x: 74, y: 24), control2: CGPoint(x: 86.5, y: 31))
            pc.addCurve(to: CGPoint(x: 58.5, y: 57.5), control1: CGPoint(x: 86.5, y: 69), control2: CGPoint(x: 74, y: 76))
            let stroke = StrokeStyle(lineWidth: 11.4, lineCap: .round)
            context.stroke(phone, with: .color(ink), style: stroke)
            context.stroke(pc, with: .color(ink), style: stroke)
            context.fill(Path(ellipseIn: CGRect(x: 41.2, y: 41.2, width: 17.6, height: 17.6)), with: .color(ink))
        }
        .frame(width: size, height: size)
        // The phone's loop stays on the left in every language: it's a logo, not a direction.
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityHidden(true)
    }
}
