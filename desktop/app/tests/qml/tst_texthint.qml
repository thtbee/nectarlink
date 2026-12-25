// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The grey hint in a text field (#857): hidden as soon as there is text,
// including text an input method is still composing. A test can't start an
// IME composition, so `composing` stands in for a field with preedit text.
TestCase {
    name: "TextHint"

    TextInput { id: line }
    TextEdit { id: area }
    QtObject {
        id: composing
        property string text: ""
        property string preeditText: "weixin"
    }
    QtObject {
        id: hint
        property bool shown: Theme.hintShown(composing)
    }

    function init() {
        line.text = ""
        area.text = ""
        composing.text = ""
        composing.preeditText = "weixin"
    }

    function test_an_empty_field_shows_it() {
        verify(Theme.hintShown(line))
        verify(Theme.hintShown(area))
        compare(line.preeditText, "")
    }

    function test_typed_text_hides_it() {
        line.text = "wx"
        verify(!Theme.hintShown(line))
        area.text = "微信"
        verify(!Theme.hintShown(area))
    }

    function test_composing_text_hides_it() {
        verify(!Theme.hintShown(composing))
        verify(!hint.shown)
    }

    function test_it_comes_back_when_the_composition_is_dropped() {
        composing.preeditText = ""
        verify(hint.shown)
    }

    function test_the_committed_text_keeps_it_hidden() {
        composing.preeditText = ""
        composing.text = "微信"
        verify(!hint.shown)
    }

    function test_no_field_shows_nothing() {
        verify(!Theme.hintShown(null))
        verify(!Theme.hintShown(undefined))
    }
}
