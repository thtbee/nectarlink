// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings' language list: found by typing, picked with a click or Enter.
Item {
    id: root
    width: 800
    height: 700

    LanguageSheet {
        id: sheet
        languages: [
            { code: "", name: "System" }, { code: "en", name: "English" }, { code: "de", name: "Deutsch" },
            { code: "ar", name: "العربية" }, { code: "ja", name: "日本語" }
        ]
    }

    TestCase {
        name: "LanguageSheet"
        when: windowShown

        function init() {
            Preferences.language = "de"
            sheet.show()
            tryCompare(sheet, "shown", sheet.languages)
        }
        function cleanup() {
            sheet.close()
            tryCompare(sheet, "visible", false)
            Preferences.language = ""
        }

        function test_opens_on_the_language_in_use() {
            const list = findChild(sheet, "languageList")
            compare(list.currentIndex, 2)
            verify(findChild(sheet, "languageSearch").activeFocus)
            compare(list.itemAtIndex(0).height, 44)
        }

        function test_typing_finds_one_and_enter_picks_it() {
            findChild(sheet, "languageSearch").text = "engl"
            compare(sheet.shown.length, 1)
            keyClick(Qt.Key_Return)
            compare(Preferences.language, "en")
            verify(!sheet.opened)
        }

        function test_its_code_finds_a_language_named_in_another_script() {
            findChild(sheet, "languageSearch").text = "ja"
            compare(sheet.shown.map(l => l.code), ["ja"])
            findChild(sheet, "languageSearch").text = "zz"
            compare(sheet.shown.length, 0)
        }
    }
}
