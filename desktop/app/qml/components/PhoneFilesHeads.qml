// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Files column heads: a click sorts by that column, again turns it round.
Item {
    id: heads
    required property Item pane

    width: parent.width
    height: visible ? 30 : 0
    visible: pane.ready && pane.rows.length > 0
    readonly property bool wide: width >= 520

    Head {
        anchors.left: parent.left
        anchors.leftMargin: 56
        width: parent.width - 56 - (heads.wide ? 260 : 100)
        key: "name"
        label: qsTranslate("PhoneFilesPane", "Name")
    }
    Head {
        // The columns mirror in a right-to-left language.
        x: LayoutMirroring.enabled ? 260 - width : parent.width - 260
        width: 150
        visible: heads.wide
        key: "date"
        label: qsTranslate("PhoneFilesPane", "Modified")
    }
    Head {
        x: LayoutMirroring.enabled ? 100 - width : parent.width - 100
        width: 80
        key: "size"
        label: qsTranslate("PhoneFilesPane", "Size")
        align: Text.AlignRight
    }

    // A column head: a click sorts by it, again turns the order round.
    component Head: Item {
        id: head
        property string key
        property string label
        property int align: Text.AlignLeft
        readonly property bool sorted: PhoneFiles.sort === key
        height: parent.height
        activeFocusOnTab: true
        Accessible.role: Accessible.ColumnHeader
        Accessible.name: sorted
            ? (PhoneFiles.descending ? qsTranslate("PhoneFilesPane", "%1, sorted down").arg(label) : qsTranslate("PhoneFilesPane", "%1, sorted up").arg(label))
            : label
        Accessible.onPressAction: PhoneFiles.sortBy(key)
        Keys.onReturnPressed: PhoneFiles.sortBy(key)
        Keys.onSpacePressed: PhoneFiles.sortBy(key)
        Row {
            anchors.verticalCenter: parent.verticalCenter
            anchors.left: head.align === Text.AlignLeft ? parent.left : undefined
            anchors.right: head.align === Text.AlignRight ? parent.right : undefined
            spacing: 4
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "caption"
                muted: !head.sorted
                text: head.label
            }
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: head.sorted
                size: 12
                name: PhoneFiles.descending ? Icons.chevronDown : Icons.chevronUp
                color: Theme.surfaceContentVariant
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -2
            radius: Theme.radiusXs
            color: "transparent"
            border.width: Theme.focusVisible(head) ? 2 : 0
            border.color: Theme.primary
        }
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: PhoneFiles.sortBy(head.key) }
    }
}
