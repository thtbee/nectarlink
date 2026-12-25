// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A quiet line in Settings for a setting that lives in another section
// ("Clipboard history is in Storage and privacy"), with that section as
// a link (#293). A second one (`moreText`, `moreLinkText`) goes on the next
// line of the same footer, so a section still ends in one footer (#1182).
Column {
    id: link
    property string text
    property string linkText
    property string moreText
    property string moreLinkText
    signal activated()
    signal moreActivated()

    width: parent ? parent.width : 0

    // The words and the link side by side, centred on each other: the link
    // is a button, taller than a line of text (#1182).
    component Line: Flow {
        id: line
        property alias words: wordsText.text
        property alias linkText: linkButton.text
        signal activated()

        width: parent ? parent.width : 0
        spacing: 2

        Txt {
            id: wordsText
            objectName: "relatedWords"
            // Wraps in a narrow window instead of running past the edge.
            width: Math.min(implicitWidth, line.width)
            height: Math.max(implicitHeight, linkButton.height)
            wrapMode: Text.WordWrap
            verticalAlignment: Text.AlignVCenter
            role: "bodySmall"
            muted: true
        }
        Button {
            id: linkButton
            objectName: "relatedLink"
            variant: "text"
            size: "sm"
            Accessible.name: wordsText.text + " " + linkButton.text
            onClicked: line.activated()
        }
    }

    Line {
        words: link.text
        linkText: link.linkText
        onActivated: link.activated()
    }
    Line {
        objectName: "relatedMore"
        visible: link.moreLinkText.length > 0
        words: link.moreText
        linkText: link.moreLinkText
        onActivated: link.moreActivated()
    }
}
