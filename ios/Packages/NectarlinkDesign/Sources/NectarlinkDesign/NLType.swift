// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreText
import SwiftUI
import UIKit

/// The type scale. Everything grows with the text size chosen in iOS.
public enum NLTextStyle: CaseIterable, Sendable {
    /// A page's own title and the PC's name on Home.
    case display
    /// The title of a card or a sheet.
    case title
    /// A row's or a tile's name.
    case headline
    case body
    /// The line under a row's name.
    case callout
    /// A group's name, a chip. Graphite sets it in mono, a short one in capitals.
    case label
    case footnote
    case caption
    /// Digits and codes someone compares or types.
    case code

    var base: Font.TextStyle {
        switch self {
        case .display: .largeTitle
        case .title: .title2
        case .headline: .headline
        case .body: .body
        case .callout: .subheadline
        case .label, .footnote: .footnote
        case .caption: .caption
        case .code: .title3
        }
    }

    /// The size at the standard text size, in points (Apple's).
    var size: CGFloat {
        switch self {
        case .display: 34
        case .title: 22
        case .headline, .body: 17
        case .callout: 15
        case .label, .footnote: 13
        case .caption: 12
        case .code: 20
        }
    }
}

/// The bundled faces: Graphite's titles and labels. All other text is San Francisco, which has
/// every language's letters.
enum Face: String, CaseIterable {
    case serif = "InstrumentSerif-Regular"
    case mono = "SpaceMono-Regular"
    case monoBold = "SpaceMono-Bold"

    /// The faces iOS took. Registered once, the first time one is asked for.
    private static let available = Set(allCases.filter { face in
        guard let url = Bundle.module.url(forResource: face.rawValue, withExtension: "ttf", subdirectory: "Fonts")
        else { return false }
        // Fails when it's registered already, which is as good.
        CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        return UIFont(name: face.rawValue, size: 17) != nil
    })

    /// Whether the face has every letter of `text`. A title half in one face and half in
    /// another looks broken, so it's all or nothing.
    func covers(_ text: String) -> Bool {
        guard Self.available.contains(self) else { return false }
        let font = CTFontCreateWithName(rawValue as CFString, 17, nil)
        let units = Array(text.utf16.filter { $0 != 0x200E && $0 != 0x200F })
        guard !units.isEmpty else { return true }
        var glyphs = [CGGlyph](repeating: 0, count: units.count)
        return CTFontGetGlyphsForCharacters(font, units, &glyphs, units.count)
    }
}

/// How `text` is set: its font, spacing and whether it's in capitals.
struct Typesetting {
    var font: Font
    var tracking: CGFloat = 0
    var capitals = false

    /// The longest label Graphite sets in capitals: a longer one is a sentence.
    private static let longestInCapitals = 36
    /// Instrument Serif is narrow and small on its body: a title in it takes a fifth more.
    private static let serifScale: CGFloat = 1.2

    init(_ style: NLTextStyle, _ text: String, look: NLLook, bold: Bool = false, isName: Bool = false) {
        let size = style.size
        switch (style, look) {
        case (.display, .graphite), (.title, .graphite):
            if bold {
                // Instrument Serif has one weight. For Bold Text, Apple's serif does it better.
                font = .system(style.base, design: Face.serif.covers(text) ? .serif : .default, weight: .bold)
            } else if Face.serif.covers(text) {
                font = .custom(Face.serif.rawValue, size: size * Self.serifScale, relativeTo: style.base)
            } else {
                font = .system(style.base, weight: .semibold)
            }
        case (.label, .graphite):
            let face = bold ? Face.monoBold : .mono
            guard face.covers(text) else {
                font = .system(style.base, weight: .medium)
                return
            }
            capitals = text.count <= Self.longestInCapitals && !isName
            font = .custom(face.rawValue, size: capitals ? 12 : 13, relativeTo: style.base)
            tracking = capitals ? 12 * Tokens.graphiteLabelTracking : 0
        case (.code, .graphite):
            font = Face.monoBold.covers(text)
                ? .custom(Face.monoBold.rawValue, size: size, relativeTo: style.base)
                : .system(style.base, design: .monospaced, weight: .bold)
            tracking = size * Tokens.codeTracking
        case (.code, .bloom):
            font = .system(style.base, design: .monospaced, weight: .bold)
            tracking = size * Tokens.codeTracking
        case (.display, .bloom):
            font = .system(style.base, weight: .bold)
            tracking = size * Tokens.displayTracking
        case (.title, .bloom):
            font = .system(style.base, weight: .bold)
            tracking = size * Tokens.titleTracking
        case (.headline, _):
            font = .system(style.base, weight: .semibold)
        case (.label, .bloom):
            font = .system(style.base, weight: .semibold)
        case (.body, _), (.callout, _), (.footnote, _):
            font = .system(style.base)
        case (.caption, _):
            font = .system(style.base, weight: .medium)
        }
        if Self.keepsItsOwnSpacing(text) { tracking = 0 }
    }

    /// Arabic and Persian letters join, and any tracking pulls them apart; tight tracking crowds
    /// Chinese, Japanese and Korean.
    private static func keepsItsOwnSpacing(_ text: String) -> Bool {
        text.unicodeScalars.contains {
            switch $0.value {
            case 0x0600...0x08FF, 0xFB50...0xFDFF, 0xFE70...0xFEFC: true
            case 0x1100...0x11FF, 0x2E80...0xD7FF, 0xF900...0xFAFF: true
            default: false
            }
        }
    }
}

/// Text in the look's type. The string decides the face, which is why it isn't a font to put on
/// any `Text`: Graphite's serif only sets titles it has every letter of.
public struct NLText: View {
    private let text: String
    private let style: NLTextStyle
    private let isName: Bool
    @Environment(\.nlTheme) private var theme
    @Environment(\.legibilityWeight) private var legibilityWeight

    /// - Parameter isName: Something with a spelling of its own, such as a PC's or a file's name. It
    ///   never changes case, and no hyphen is put into it.
    public init(_ text: String, _ style: NLTextStyle = .body, isName: Bool = false) {
        self.text = text
        self.style = style
        self.isName = isName
    }

    public var body: some View {
        let set = Typesetting(style, text, look: theme.look, bold: legibilityWeight == .bold, isName: isName)
        Text(verbatim: text)
            .font(set.font)
            .tracking(set.tracking)
            .textCase(set.capitals ? .uppercase : nil)
            // "No words of any language": iOS hyphenates by language.
            .typesettingLanguage(Locale.Language(identifier: "zxx"), isEnabled: isName)
            .accessibilityLabel(text)
    }
}
