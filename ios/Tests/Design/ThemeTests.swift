// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI
import Testing
import UIKit

@testable import NectarlinkDesign

/// Every theme there is.
private let themes: [NLTheme] = [false, true].flatMap { dark in
    [false, true].flatMap { moreContrast in
        NLSeed.allCases.map { NLTheme(dark: dark, seed: $0, moreContrast: moreContrast) }
            + [NLTheme(look: .graphite, dark: dark, moreContrast: moreContrast)]
    }
}

@Suite struct ThemeTests {
    /// WCAG AA for words on what they stand on, in every theme.
    @Test(arguments: themes) func wordsCanBeRead(theme: NLTheme) {
        let roles = theme.roles
        for (surface, ink) in [("page", roles.page), ("card", roles.card), ("hero", roles.hero)] {
            let words = [
                ("text", ink.text, ink.background), ("secondary", ink.secondary, ink.background),
                ("accent", ink.accent, ink.background), ("danger", ink.danger, ink.background),
                ("warning", ink.warning, ink.background), ("on a tile", ink.onTile, ink.tile),
            ]
            for (name, text, background) in words {
                let ratio = text.contrast(with: background)
                #expect(ratio >= 4.5, "\(theme.look) \(theme.seed) dark \(theme.isDark): \(name) on \(surface) is \(ratio)")
            }
        }
        #expect(roles.onPrimary.contrast(with: roles.primary) >= 4.5)
        #expect(roles.onDanger.contrast(with: roles.danger) >= 4.5)
        #expect(RGB(0xFFFFFF).contrast(with: roles.paste) >= 4.5)
        #expect(roles.paste.contrast(with: roles.card.background) >= 1.5)
        // The dot, a filled bar and a chosen edge aren't words: 3 to 1.
        #expect(roles.primary.contrast(with: roles.hero.background) >= 3)
        #expect(roles.primary.contrast(with: roles.page.background) >= 3)
    }

    @Test func increaseContrastMakesWordsAndLinesStronger() {
        for look in NLLook.allCases {
            for dark in [false, true] {
                let usual = NLTheme(look: look, dark: dark).roles.card
                let more = NLTheme(look: look, dark: dark, moreContrast: true).roles.card
                #expect(more.secondary.contrast(with: more.background) > usual.secondary.contrast(with: usual.background))
                #expect(more.line.contrast(with: more.background) > usual.line.contrast(with: usual.background))
                #expect(more.line.contrast(with: more.background) >= 3)
            }
        }
    }

    /// Connected and done are the theme's own color.
    @Test func bloomsCardsStandOutFromThePage() {
        for seed in NLSeed.allCases {
            for dark in [false, true] {
                let roles = NLTheme(dark: dark, seed: seed).roles
                #expect(roles.page.background != roles.card.background)
                #expect(roles.card.background != roles.card.tile)
                #expect(roles.cardBorder == nil)
            }
        }
        #expect(NLTheme(look: .graphite).roles.cardBorder != nil)
    }

    @Test func blending() {
        #expect(RGB(0x000000).blended(with: RGB(0xFFFFFF), 0.5) == RGB(0x808080))
        #expect(RGB(0x123456).blended(with: RGB(0xFFFFFF), 0) == RGB(0x123456))
        #expect(RGB(0x123456).blended(with: RGB(0xABCDEF), 1) == RGB(0xABCDEF))
        #expect(abs(RGB(0x000000).contrast(with: RGB(0xFFFFFF)) - 21) < 0.01)
    }

    @Test func anAppearanceSurvivesBeingKept() throws {
        let chosen = NLAppearance(look: .graphite, mode: .dark, seed: .ocean)
        #expect(try JSONDecoder().decode(NLAppearance.self, from: JSONEncoder().encode(chosen)) == chosen)
    }
}

@Suite struct TypeTests {
    @Test func theBundledFacesAreThere() {
        for face in Face.allCases { #expect(face.covers("Studio PC 482 913"), "\(face.rawValue)") }
    }

    /// Titles in a script the serif lacks are set in San Francisco, whole.
    @Test func facesAreAllOrNothing() {
        #expect(Face.serif.covers("Zażółć gęślą jaźń"))
        #expect(!Face.serif.covers("Главная"))
        #expect(!Face.serif.covers("Studio 主页"))
        #expect(!Face.mono.covers("الرئيسية"))
        // Marks for the direction of the text aren't letters.
        #expect(Face.serif.covers("\u{200F}Studio PC"))
    }

    @Test(arguments: ["الرئيسية", "کامپیوترهای شما", "设置", "ホーム", "\u{200F}Studio PC وصل"])
    func joinedAndWideLettersKeepTheirSpacing(title: String) {
        for look in NLLook.allCases {
            #expect(Typesetting(.title, title, look: look).tracking == 0)
            #expect(Typesetting(.display, title, look: look).tracking == 0)
        }
        #expect(Typesetting(.title, "Home", look: .bloom).tracking < 0)
    }

    @Test func capitalsAreForShortLabels() {
        #expect(Typesetting(.label, "Now playing", look: .graphite).capitals)
        #expect(!Typesetting(.label, "Now playing", look: .bloom).capitals)
        #expect(Typesetting(.label, "What this PC may use", look: .graphite).capitals)
        #expect(!Typesetting(.label, "A label that goes on and on like a sentence", look: .graphite).capitals)
        #expect(!Typesetting(.label, "Bee's PC", look: .graphite, isName: true).capitals)
        #expect(!Typesetting(.label, "Сейчас играет", look: .graphite).capitals)
        #expect(!Typesetting(.headline, "Send", look: .graphite).capitals)
    }
}

@Suite struct IconTests {
    @Test(arguments: NLIcon.allCases) func theSymbolExists(icon: NLIcon) {
        #expect(UIImage(systemName: icon.systemName) != nil, "\(icon.systemName)")
    }
}
