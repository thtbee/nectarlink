// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A settings-style row: optional icon, title and description, and a
// trailing control placed in `trailing`.
Item {
    id: row
    // A StrokeIcons path or an Icons glyph (SettingsIcon).
    property string iconPath
    // A solid icon (a brand mark) instead of a stroke one.
    property bool iconFilled: false
    // Settings › Appearance's lighter, larger set: a 24 px glyph in a 24 px
    // slot and a 16 px gap, wght 300 at opsz 24 (tokens.json icons.light).
    property bool lightIcon: false
    // The icon's slot and the gap after it, and for a glyph its weight and
    // optical size (0: the ramp rule).
    property real iconSize: lightIcon ? Theme.iconLg : 20
    property real iconGap: lightIcon ? 16 : 14
    property real iconWeight: lightIcon ? Theme.iconLightWeight : Theme.iconWeight
    property real iconOpticalSize: lightIcon ? Theme.iconLightOpticalSize : 0
    // A row that goes with the one above it: no icon of its own, its text in
    // line with that row's.
    property bool subRow: false
    readonly property real textIndent: icon.visible || subRow ? iconSize + iconGap : 0
    property string title
    property string description
    // Why the row can't be used yet (#293), in the warning color under the
    // description; or, with reasonMuted, a quiet note (a limit, or a pair
    // the row can't work on).
    property string reason
    property bool reasonMuted: false
    // What would lift it, as a button under the description in place of the
    // reason ("Allow Camera on Pixel 9"); `actionName` is its object name.
    property string action
    property string actionName
    signal actionClicked()
    // Title and description at 0.62 while the row is blocked: still legible.
    property bool dimmed: false
    property bool stackBelow: false
    // A key from new_settings.rs: a "New" pill by the title while it's unseen (#656).
    property string newKey
    readonly property bool isNew: newKey.length > 0 && Preferences.newSettings.indexOf("\"" + newKey + "\"") >= 0
    default property alias trailing: trailingSlot.data

    // Under the texts once it takes more than half of the row and leaves them too little: a
    // title alone needs its own width, a description a few words a line. Graphite's wide
    // capitals would otherwise move a control down that has room beside its title.
    readonly property bool stackTrailing: stackBelow || (row.width > 0
        && trailingSlot.childrenRect.width > row.width * 0.52
        && row.width - textIndent - 16 - trailingSlot.childrenRect.width < textRoom)
    readonly property real textRoom: Math.max(titleText.implicitWidth + (newPill.visible ? newPill.width + 8 : 0),
        description.length > 0 || reason.length > 0 ? Theme.textPx(200) : 0)
    /** How wide the trailing control can be: under the title when stacked, beside it otherwise. */
    readonly property real trailingRoom: stackTrailing ? Math.max(0, texts.width) : width * 0.52
    // The room under the title, stacked or not: a trailing Segmented with no
    // maxWidth wraps to it rather than run off the row. It doesn't follow the
    // stacking, so the two can't keep turning each other over.
    readonly property real fullRoom: Math.max(0, width - textIndent)

    function fitTrailing() {
        const kids = trailingSlot.children
        for (let i = 0; i < kids.length; i++) {
            if (kids[i].fitWidth !== undefined)
                kids[i].fitWidth = Qt.binding(() => row.fullRoom)
        }
    }

    implicitHeight: stackTrailing
        ? texts.implicitHeight + trailingSlot.childrenRect.height + 34
        : Math.max(56, texts.implicitHeight + 20, trailingSlot.childrenRect.height + 16)

    SettingsIcon {
        id: icon
        visible: row.iconPath.length > 0
        anchors.left: parent.left
        anchors.verticalCenter: row.stackTrailing ? texts.verticalCenter : parent.verticalCenter
        width: row.iconSize
        height: row.iconSize
        source: row.iconPath
        filled: row.iconFilled
        weight: row.iconWeight
        opticalSize: row.iconOpticalSize
        color: Theme.surfaceContentVariant
    }
    Column {
        id: texts
        objectName: "rowTexts"
        anchors.left: parent.left
        anchors.leftMargin: row.textIndent
        anchors.right: row.stackTrailing ? parent.right : trailingSlot.left
        anchors.rightMargin: row.stackTrailing ? 0 : 16
        y: row.stackTrailing ? 12 : Math.round((row.height - height) / 2)
        spacing: 2
        Item {
            width: parent.width
            height: titleText.height
            Txt {
                id: titleText
                anchors.left: parent.left
                width: Math.max(0, Math.min(implicitWidth, parent.width - (newPill.visible ? newPill.width + 8 : 0)))
                text: row.title
                opacity: row.dimmed ? 0.62 : 1
                role: "title"
                size: 14
                wrapMode: Text.WordWrap
                elide: Text.ElideNone
            }
            NewPill {
                id: newPill
                visible: row.isNew
                anchors.left: titleText.right
                anchors.leftMargin: 8
                y: Math.max(0, Math.round((titleText.font.pixelSize * 1.3 - height) / 2))
            }
        }
        Txt {
            visible: row.description.length > 0
            width: parent.width
            text: row.description
            opacity: row.dimmed ? 0.62 : 1
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
        }
        Txt {
            visible: row.reason.length > 0 && row.action.length === 0
            width: parent.width
            text: row.reason
            role: "bodySmall"
            color: row.reasonMuted ? Theme.surfaceContentVariant : Theme.warning
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
        }
        // Made only for the few rows that have one.
        Loader {
            active: row.action.length > 0
            visible: active
            width: parent.width
            sourceComponent: Item {
                implicitHeight: actionButton.height
                Button {
                    id: actionButton
                    objectName: row.actionName
                    // Its words in line with the description's.
                    x: LayoutMirroring.enabled ? parent.width - width + padding / 2 : -padding / 2
                    width: Math.min(implicitWidth, parent.width + padding / 2)
                    variant: "text"
                    size: "sm"
                    text: row.action
                    Accessible.description: row.reason
                    onClicked: row.actionClicked()
                }
            }
        }
    }
    Item {
        id: trailingSlot
        objectName: "rowTrailing"
        // Placed by x, not by swapping anchors: a left anchor that a binding
        // turned off could stay on, so a row that stopped stacking stretched
        // across and its control sat over the title.
        // Mirrored in a right-to-left language: the control on the left, or
        // under the title's right edge when stacked.
        readonly property bool rtl: LayoutMirroring.enabled
        x: row.stackTrailing ? (rtl ? texts.x + texts.width - width : texts.x) : (rtl ? 0 : row.width - width)
        y: row.stackTrailing ? (texts.y + texts.implicitHeight + 10) : Math.round((row.height - height) / 2)
        width: childrenRect.width
        height: childrenRect.height
        onChildrenChanged: row.fitTrailing()
    }
}
