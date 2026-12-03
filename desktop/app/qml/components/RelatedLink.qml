// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A quiet line in Settings for a setting that lives in another section
// ("Clipboard history is in Storage and privacy"), with that section as
// a link (#293).
Flow {
    id: link
    property string text
    property string linkText
    signal activated()

    width: parent ? parent.width : 0
    spacing: 2

    Txt {
        // Wraps in a narrow window instead of running past the edge.
        width: Math.min(implicitWidth, link.width)
        height: Math.max(implicitHeight, linkButton.height)
        wrapMode: Text.WordWrap
        verticalAlignment: Text.AlignVCenter
        role: "bodySmall"
        muted: true
        text: link.text
    }
    Button {
        id: linkButton
        variant: "text"
        size: "sm"
        text: link.linkText
        Accessible.name: link.text + " " + link.linkText
        onClicked: link.activated()
    }
}
