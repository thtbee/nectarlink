// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The 6-digit pairing code, one digit per tile, as both screens show it.
Row {
    id: digits
    property string code
    spacing: 8
    // A number reads from the left in Arabic too, and has to match the phone's.
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true

    Accessible.role: Accessible.StaticText
    Accessible.name: code.split("").join(" ")

    Repeater {
        model: digits.code.split("")
        delegate: Rectangle {
            required property string modelData
            width: 44; height: 56
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Txt {
                anchors.centerIn: parent
                objectName: "codeDigit"
                // Never in a language's own digits: the other screen may be in another language.
                text: parent.modelData
                role: "code"
                size: 26
                font.letterSpacing: 0
            }
        }
    }
}
