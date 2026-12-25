// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// One line under the pairing code: an icon, what it's about, and its buttons
// at the end of the row. Where the words need more room than that leaves, the
// buttons go under them.
Rectangle {
    id: notice
    property string iconPath
    property string text
    // The icon in the theme's color, and the words like a title.
    property bool emphasized: false
    property bool strong: false
    default property alias actions: buttons.data

    readonly property real pad: 12
    readonly property real wordsAt: pad + badge.width + 12
    readonly property real beside: width - wordsAt - pad - (buttons.width > 0 ? buttons.width + 12 : 0)
    // Beside its buttons it has to stay at two lines, in words that aren't cut.
    readonly property bool stacked: buttons.width > 0
        && (beside < 120 || measure.implicitWidth > beside * 1.8 || longest.implicitWidth > beside)

    implicitHeight: pad * 2 + (stacked ? Math.max(badge.height, words.height) + 10 + buttons.height
                                       : Math.max(badge.height, words.height, buttons.height))
    height: implicitHeight
    radius: Theme.radiusMd
    color: Theme.tileColor
    border.width: Theme.graphite ? 1 : 0
    border.color: Theme.outlineVariant
    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    // How long it is in one line, and its longest word.
    Txt { id: measure; visible: false; role: words.role; textFormat: Text.PlainText; text: notice.text }
    Txt {
        id: longest
        visible: false
        role: words.role
        textFormat: Text.PlainText
        text: notice.text.split(/\s+/).reduce((a, b) => b.length > a.length ? b : a, "")
    }

    Avatar {
        id: badge
        anchors.left: parent.left; anchors.leftMargin: notice.pad
        y: notice.stacked ? notice.pad + (Math.max(height, words.height) - height) / 2 : (notice.height - height) / 2
        width: 32; height: 32
        iconPath: notice.iconPath
        emphasized: notice.emphasized
    }
    Txt {
        id: words
        objectName: "noticeWords"
        anchors.left: parent.left; anchors.leftMargin: notice.wordsAt
        y: badge.y + (badge.height - height) / 2
        width: notice.stacked ? notice.width - notice.wordsAt - notice.pad : notice.beside
        role: notice.strong ? "title" : "bodySmall"
        wrapMode: Text.Wrap
        maximumLineCount: 5
        elide: Text.ElideRight
        textFormat: Text.PlainText
        text: notice.text
        Accessible.ignored: true
    }
    Row {
        id: buttons
        anchors.right: parent.right; anchors.rightMargin: notice.pad
        y: notice.stacked ? notice.height - height - notice.pad : (notice.height - height) / 2
        spacing: 6
    }
}
