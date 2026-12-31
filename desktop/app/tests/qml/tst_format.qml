// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How days, sizes, keys, links and the length of a text are written.
TestCase {
    name: "Format"

    // The languages the app comes in: a day of this year has no year in it,
    // nor the word the language joins it with.
    function test_days_without_their_year_data() {
        return [
            { tag: "en_US", day: "Tuesday, March 3" },
            { tag: "de_DE", day: "Dienstag, 3. März" },
            { tag: "es_ES", day: "martes, 3 de marzo" },
            { tag: "fr_FR", day: "mardi 3 mars" },
            { tag: "pl_PL", day: "wtorek, 3 marca" },
            { tag: "pt_BR", day: "terça-feira, 3 de março" },
            { tag: "ru_RU", day: "вторник, 3 марта" },
            { tag: "uk_UA", day: "вівторок, 3 березня" },
            { tag: "tr_TR" }, { tag: "ar_EG" }, { tag: "fa_IR" }, { tag: "ja_JP" }, { tag: "ko_KR" }, { tag: "zh_CN" }, { tag: "zh_TW" }
        ]
    }
    function test_days_without_their_year(data) {
        const locale = Qt.locale(data.tag)
        const pattern = Format.withoutYear(locale.dateFormat(Locale.LongFormat))
        verify(pattern.indexOf("y") < 0, pattern)
        verify(!/^[\s,'\u5e74\ub144]|[\s,]$|'\u0433'|'\u0440'|'de'$/.test(pattern), "nothing left of the year: " + pattern)
        verify(/d/.test(pattern) && /M/.test(pattern), pattern)
        if (data.day !== undefined)
            compare(new Date(2026, 2, 3).toLocaleDateString(locale, pattern), data.day)
    }

    function test_names_are_set_apart_only_from_right_to_left() {
        const language = Preferences.uiLanguage
        compare(Format.name("BEE-PC"), "BEE-PC")
        for (const rtl of ["ar", "fa"]) {
            Preferences.uiLanguage = rtl
            compare(Format.name("BEE-PC (2)"), "\u2068BEE-PC (2)\u2069")
            compare(Format.name(""), "")
        }
        Preferences.uiLanguage = language
    }

    function test_numbers_by_themselves_are_in_persians_digits_only_in_persian() {
        const language = Preferences.uiLanguage
        compare(Format.digits(1250), "1250")
        Preferences.uiLanguage = "ar"
        compare(Format.digits("64"), "64")
        Preferences.uiLanguage = "fa"
        compare(Format.digits(0), "۰")
        compare(Format.digits("64"), "۶۴")
        Preferences.uiLanguage = language
        compare(Format.digits("64"), "64")
    }

    function test_a_clock_in_the_languages_digits() {
        const language = Preferences.uiLanguage
        compare(Format.clock(-3), "0:00")
        compare(Format.clock(65.9), "1:05")
        compare(Format.clock(3725), "1:02:05")
        Preferences.uiLanguage = "fa"
        compare(Format.clock(3725), "۱:۰۲:۰۵")
        Preferences.uiLanguage = language
    }

    function test_the_day_of_something_recent() {
        const now = new Date()
        const at = (days, hour) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - days, hour).getTime()
        compare(Format.day(at(0, 0)), "Today")
        compare(Format.day(at(1, 23)), "Yesterday")
        verify(Format.day(at(2, 12)) !== "Yesterday")
        compare(Format.day(0), "")
        compare(Format.shortTime(at(1, 0)), "Yesterday")
        compare(Format.shortTime(at(3, 9)), new Date(at(3, 9)).toLocaleDateString(Qt.locale(), "ddd"))
        const longAgo = new Date(2020, 0, 5).getTime()
        verify(Format.day(longAgo).indexOf("2020") >= 0)
    }

    function test_days_are_counted_by_the_calendar() {
        compare(Format.daysAgo(new Date(2026, 2, 28, 23, 59), new Date(2026, 2, 29, 0, 1)), 1)
        // The clocks change in between, in most of Europe.
        compare(Format.daysAgo(new Date(2026, 2, 28), new Date(2026, 2, 30)), 2)
        compare(Format.daysAgo(new Date(2026, 9, 24), new Date(2026, 9, 26)), 2)
    }

    function test_sizes() {
        compare(Format.bytes(0), "0 B")
        compare(Format.bytes(820), "820 B")
        compare(Format.bytes(2048), "2 KB")
        compare(Format.bytes(1.5 * 1024 * 1024), Qt.locale().toString(1.5, "f", 1) + " MB")
        compare(Format.bytes(100 * 1024 * 1024), "100 MB")
        compare(Format.bytes(3 * 1024 * 1024 * 1024), Qt.locale().toString(3, "f", 1) + " GB")
    }

    function test_mac_keys() {
        compare(Format.macKeys("Ctrl+K"), "⌘K")
        compare(Format.macKeys("Ctrl+Shift+Z"), "⇧⌘Z")
        compare(Format.macKeys("Alt+Up"), "⌥Up")
        compare(Format.macKeys("Ctrl+Alt+Win+B"), "⌃⌥⌘B")
        compare(Format.macKeys(""), "")
        // And read again, as pasted from one box to another.
        compare(Format.parseKeys("⌥⇧⌘B").text, "Ctrl+Alt+Shift+B")
        compare(Format.parseKeys("⌘B").typing, true)
    }

    function test_mac_keys_in_a_translated_text() {
        compare(Format.withMacKeys("Undo (Ctrl+Z)"), "Undo (⌘Z)")
        compare(Format.withMacKeys("Drücke Strg+K oder Strg+Umschalt+Z"), "Drücke ⌘K oder ⇧⌘Z")
        compare(Format.withMacKeys("Mayús+Intro o Ctrl+Intro"), "⇧Intro o ⌘Intro")
        compare(Format.withMacKeys("Maj+Entrée ou Ctrl+Entrée"), "⇧Entrée ou ⌘Entrée")
    }

    function test_links_data() {
        const a = (url) => "<a href=\"" + url + "\">" + url + "</a>"
        return [
            { tag: "none", text: "no link", html: "no link" },
            { tag: "full stop", text: "see https://example.com/a?b=1.", html: "see " + a("https://example.com/a?b=1") + "." },
            { tag: "and", text: "https://e.com/?a=1&b=2", html: a("https://e.com/?a=1&amp;b=2") },
            { tag: "brackets", text: "(http://x.y/z)", html: "(" + a("http://x.y/z") + ")" },
            { tag: "two", text: "http://a.b, http://c.d!", html: a("http://a.b") + ", " + a("http://c.d") + "!" },
            { tag: "dots inside", text: "http://a..b", html: a("http://a..b") },
            { tag: "nothing after it", text: "https://", html: "https://" },
            { tag: "quote ends it", text: "https://a\"x", html: a("https://a") + "&quot;x" }
        ]
    }
    function test_shortcuts_in_a_text() {
        compare(Format.withMacKeys("Undo (Ctrl+Z)"), "Undo (\u2318Z)")
        compare(Format.withMacKeys("Redo (Ctrl+Shift+Z)"), "Redo (\u21e7\u2318Z)")
        compare(Format.withMacKeys("Select (or Ctrl+click)"), "Select (or \u2318click)")
        compare(Format.withMacKeys("Nothing + here"), "Nothing + here")
    }

    function test_links(data) {
        compare(Format.linkified(data.text), data.html)
    }

    // It took the square of the length once: seconds for a text like this.
    function test_a_long_run_of_dots_is_quick() {
        const text = "http://a" + ".".repeat(20000) + "x"
        const start = Date.now()
        Format.linkified(text)
        verify(Date.now() - start < 250, "took " + (Date.now() - start) + " ms")
    }

    function test_how_many_texts_data() {
        return [
            { tag: "160", text: "a".repeat(160), count: 1 },
            { tag: "161", text: "a".repeat(161), count: 2 },
            // A backtick isn't in the SMS alphabet: 70 a text.
            { tag: "backtick", text: "a".repeat(100) + "`", count: 2 },
            // The euro and brackets take two places.
            { tag: "euro", text: "a".repeat(155) + "€€€€€", count: 2 },
            { tag: "inverted", text: "¡" + "a".repeat(100), count: 1 },
            { tag: "emoji", text: "😀".repeat(35), count: 1 },
            { tag: "emoji 36", text: "😀".repeat(36), count: 2 }
        ]
    }
    function test_how_many_texts(data) {
        compare(Format.smsCount(data.text), data.count)
    }
}
