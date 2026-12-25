// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// Text in Chinese, Japanese, Korean or Arabic has no tracking (#857), and follows a
// language switch without a restart. Text size, the font and how text is
// drawn follow Settings live (#733, #785), except in windows of a fixed size.
TestCase {
    name: "Txt"

    Txt { id: heading; role: "headline"; text: "Heading" }
    Txt { id: body; role: "body"; text: "Body" }
    Txt { id: sized; role: "body"; size: 20; text: "Sized" }
    Txt { id: label; role: "label"; text: "Label" }
    Txt { id: caption; role: "caption"; text: "Later" }
    Txt { id: code; role: "code"; text: "123456" }

    // The app's own Figtree, so the test never depends on what fonts this
    // machine has (the offscreen platform may list none).
    FontLoader { id: figtree; source: Qt.resolvedUrl("../../../../assets/fonts/Figtree.ttf") }

    // Like the Island: a fixed size, and its own way of drawing text.
    Window {
        id: fixedWindow
        readonly property bool fixedText: true
        property int textRenderType: Text.CurveRendering
        Txt { id: fixedBody; role: "body"; text: "Fixed" }
    }

    // A window that says nothing about text: it follows Settings.
    Window {
        id: plainWindow
        Txt { id: plainBody; role: "body"; text: "Plain" }
    }

    // Like MainWindow while a Fluent/Glass DWM backdrop is active: switches to
    // greyscale QtRendering while the backdrop is visible and follows Settings
    // again when the backdrop is off.
    Window {
        id: backdropWindow
        property bool micaVisible: false
        readonly property int textRenderType: micaVisible && (Theme.fluent || Theme.glass)
            ? Text.QtRendering : Theme.textRenderType
        Txt { id: backdropBody; role: "caption"; text: "Xiaomi 15" }
    }

    function cleanup() {
        Preferences.uiLanguage = "en"
        Preferences.theme = "bloom"
        Preferences.textSize = 100
        Preferences.fontFamily = ""
        Preferences.textRendering = "auto"
        Preferences.defaultNativeText = false
    }

    function test_headings_are_tracked_tight_in_latin_languages() {
        for (const language of ["en", "de", "pt_BR"]) {
            Preferences.uiLanguage = language
            verify(!Theme.cjk, language)
            verify(heading.font.letterSpacing < 0, language)
        }
    }

    function test_chinese_japanese_and_korean_have_no_tracking() {
        for (const language of ["zh_CN", "zh_TW", "ja", "ko"]) {
            Preferences.uiLanguage = language
            verify(Theme.cjk, language)
            compare(heading.font.letterSpacing, 0, language)
            compare(body.font.letterSpacing, 0, language)
        }
    }

    function test_arabic_and_persian_have_no_tracking() {
        for (const language of ["ar", "fa"]) {
            Preferences.uiLanguage = language
            verify(Theme.arabic, language)
            verify(!Theme.cjk, language)
            compare(heading.font.letterSpacing, 0, language)
            compare(body.font.letterSpacing, 0, language)
            compare(label.font.letterSpacing, 0, language)
        }
        Preferences.uiLanguage = "en"
        verify(!Theme.arabic)
        verify(heading.font.letterSpacing < 0)
    }

    function test_a_live_switch_back_brings_the_tracking_back() {
        Preferences.uiLanguage = "zh_CN"
        compare(heading.font.letterSpacing, 0)
        Preferences.uiLanguage = "en"
        verify(heading.font.letterSpacing < 0)
    }

    function test_default_text_size_draws_the_design_size() {
        compare(body.font.pixelSize, 14)
        compare(body.lineHeight, 21)
        compare(sized.font.pixelSize, 20)
        compare(Theme.textPx(14), 14)
    }

    function test_text_size_scales_text_and_its_line_height() {
        Preferences.textSize = 125
        compare(body.font.pixelSize, 18, "14 at 125% is 17.5, drawn at 18")
        compare(body.lineHeight, 27)
        compare(sized.font.pixelSize, 25, "a size set on the item scales too")
        compare(Theme.textPx(14), 18, "text outside Txt")
        Preferences.textSize = 112
        compare(body.font.pixelSize, 16)
        const before = heading.font.letterSpacing
        Preferences.textSize = 125
        verify(heading.font.letterSpacing < before, "tracking grows with the size")
    }

    function test_a_window_of_a_fixed_size_keeps_its_text_size() {
        Preferences.textSize = 125
        compare(fixedBody.font.pixelSize, 14)
        compare(fixedBody.lineHeight, 21)
        compare(plainBody.font.pixelSize, 18, "a window without fixedText follows")
    }

    function test_the_theme_font_until_another_is_picked() {
        compare(body.font.family, "Figtree")
        compare(heading.font.family, "Figtree")
        verify(!Theme.fontPicked)
    }

    function test_system_font_is_used_everywhere_but_codes() {
        Preferences.fontFamily = "system"
        verify(Theme.systemFont.length > 0)
        verify(Theme.fontPicked)
        compare(body.font.family, Theme.systemFont)
        compare(heading.font.family, Theme.systemFont)
        compare(code.font.family, "Space Mono", "codes keep the mono")
    }

    function test_a_font_that_isnt_installed_falls_back_to_the_theme() {
        Preferences.fontFamily = "No Such Font 7f3a"
        verify(!Theme.fontPicked)
        compare(body.font.family, "Figtree")
    }

    function test_an_installed_font_is_used() {
        tryCompare(figtree, "status", FontLoader.Ready)
        const family = figtree.name
        verify(Qt.fontFamilies().indexOf(family) >= 0)
        Preferences.theme = "graphite"
        Preferences.fontFamily = family
        compare(Theme.pickedFont, family)
        compare(heading.font.family, family)
        compare(label.font.family, family)
    }

    function test_graphite_keeps_its_fonts_only_with_the_theme_font() {
        Preferences.theme = "graphite"
        compare(heading.font.family, "Instrument Serif")
        compare(label.font.family, "Space Mono")
        compare(code.font.family, "Space Mono")
        Preferences.fontFamily = "system"
        compare(heading.font.family, Theme.systemFont, "headings follow a picked font")
        compare(label.font.family, Theme.systemFont, "labels follow a picked font")
        compare(code.font.family, "Space Mono", "codes keep the mono")
        compare(label.font.capitalization, Font.AllUppercase, "labels keep Graphite's capitals")
    }

    // Capitals are for a section's name, a button or a chip of up to three
    // words. Sentences, captions and people's names stay as they're written.
    function test_graphite_capitals_are_for_short_labels_only() {
        Preferences.theme = "graphite"
        compare(label.font.capitalization, Font.AllUppercase)
        compare(label.font.pixelSize, 11)
        for (const words of ["Phone controls", " Two  words ", "Open features guide"]) {
            label.text = words
            verify(label.overline, words)
        }
        for (const words of ["Take photo with phone", "Mute, speaker and keypad need Elevated"]) {
            label.text = words
            compare(label.font.capitalization, Font.MixedCase, words)
            compare(label.font.family, Theme.fontUi, words)
            compare(label.font.pixelSize, 12, words)
        }
        label.text = "Sam Rivera"
        label.verbatim = true
        compare(label.font.capitalization, Font.MixedCase, "a name keeps its case")
        compare(caption.font.capitalization, Font.MixedCase)
        compare(caption.font.family, Theme.fontUi)
        label.verbatim = false
        Preferences.theme = "bloom"
        label.text = "Label"
        verify(!label.overline)
    }

    // Space Mono has no letters for these languages.
    function test_graphite_labels_use_the_ui_font_where_mono_has_no_letters() {
        Preferences.theme = "graphite"
        for (const language of ["ar", "fa", "ja", "zh_CN"]) {
            Preferences.uiLanguage = language
            compare(label.font.family, Theme.fontUi, language)
            compare(label.font.pixelSize, 12, language)
        }
    }

    // A name in Latin letters stays at the reading edge of an Arabic window.
    function test_text_follows_the_windows_direction_not_its_own() {
        body.width = 200
        body.LayoutMirroring.enabled = true
        compare(body.effectiveHorizontalAlignment, Text.AlignRight)
        body.LayoutMirroring.enabled = false
        compare(body.effectiveHorizontalAlignment, Text.AlignLeft)
        body.width = undefined
    }

    function test_the_weight_axis_is_set_only_on_the_themes_variable_fonts() {
        verify(Theme.variableFont("Figtree"))
        verify(Theme.variableFont("Segoe UI Variable Text"))
        verify(Theme.variableFont("Segoe UI Variable Display"))
        verify(!Theme.variableFont("Segoe UI"))
        verify(!Theme.variableFont("Microsoft YaHei UI"))
        compare(body.font.variableAxes["wght"], body.weight, "Figtree at its exact weight")
        compare(Object.keys(Theme.fontAxes("Segoe UI", 400)).length, 0)
        compare(Object.keys(Theme.fieldAxes).length, 0, "fields keep the theme's font as it is")
    }

    // A variable font with a slant axis, like Google Sans Flex, could come
    // out in a slanted instance and put the whole app in italics (#733).
    function test_a_picked_font_is_drawn_upright() {
        tryCompare(figtree, "status", FontLoader.Ready)
        Preferences.fontFamily = figtree.name
        verify(Theme.fontPicked)
        for (const text of [body, heading, label]) {
            verify(!text.font.italic, text.text)
            compare(text.font.variableAxes["ital"], 0, text.text)
            compare(text.font.variableAxes["slnt"], 0, text.text)
            compare(text.font.variableAxes["wght"], text.weight, text.text)
        }
        compare(Object.keys(code.font.variableAxes).length, 0, "codes keep the mono as it is")
        compare(Theme.fieldAxes["ital"], 0)
        compare(Theme.fieldAxes["slnt"], 0)
        compare(Theme.fieldAxes["wght"], 400)
    }

    function test_text_drawing_follows_the_setting() {
        const mac = Qt.platform.os === "osx"
        Preferences.textRendering = "sharp"
        compare(body.renderType, mac ? Text.QtRendering : Text.NativeRendering)
        Preferences.textRendering = "smooth"
        compare(body.renderType, Text.QtRendering)
        Preferences.textRendering = "auto"
        Preferences.defaultNativeText = false
        compare(body.renderType, Text.QtRendering)
        Preferences.defaultNativeText = true
        compare(body.renderType, mac ? Text.QtRendering : Text.NativeRendering,
                "Automatic is what the app decided for its language")
        compare(plainBody.renderType, body.renderType)
    }

    function test_a_window_can_draw_its_text_its_own_way() {
        Preferences.textRendering = "sharp"
        compare(fixedBody.renderType, Text.CurveRendering)
    }

    function test_translucent_fluent_and_glass_backdrops_use_qt_rendering() {
        const mac = Qt.platform.os === "osx"
        Preferences.theme = "fluent"
        Preferences.textRendering = "auto"
        Preferences.defaultNativeText = true
        backdropWindow.micaVisible = false
        compare(backdropBody.renderType, mac ? Text.QtRendering : Text.NativeRendering,
                "opaque Fluent (Backdrop Off) keeps native text")
        backdropWindow.micaVisible = true
        compare(backdropBody.renderType, Text.QtRendering,
                "Fluent with Mica/Mica Alt/Acrylic avoids ClearType on translucent pixels")
        Preferences.textRendering = "sharp"
        compare(backdropBody.renderType, Text.QtRendering,
                "even Sharp avoids ClearType colour fringes over Fluent's backdrop")
        Preferences.theme = "glass"
        compare(backdropBody.renderType, Text.QtRendering,
                "Glass over Acrylic avoids ClearType colour fringes")
        Preferences.theme = "bloom"
        compare(backdropBody.renderType, mac ? Text.QtRendering : Text.NativeRendering,
                "Bloom keeps its own text rendering choice")
        backdropWindow.micaVisible = false
    }
}
