// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// One line of what an agent asks for: a label over its value, in full.
Column {
    id: line
    property string label: ""
    property string value: ""

    spacing: 2
    visible: value !== ""

    Txt {
        text: line.label
        role: "label"
        muted: true
        textFormat: Text.PlainText
    }
    Txt {
        width: parent.width
        text: line.value
        // Whole words where they fit, so names and Persian text read as they should.
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
}
