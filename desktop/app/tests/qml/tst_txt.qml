// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Text in Chinese, Japanese or Korean has no tracking (#857), and follows a
// language switch without a restart.
TestCase {
    name: "Txt"

    Txt { id: heading; role: "headline"; text: "Heading" }
    Txt { id: body; role: "body"; text: "Body" }

    function cleanup() {
        Preferences.uiLanguage = "en"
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

    function test_a_live_switch_back_brings_the_tracking_back() {
        Preferences.uiLanguage = "zh_CN"
        compare(heading.font.letterSpacing, 0)
        Preferences.uiLanguage = "en"
        verify(heading.font.letterSpacing < 0)
    }
}
