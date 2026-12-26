// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The transfers, newest first: every one, or the latest `limit` and how many more.
Column {
    required property Item page

    id: rows
    property int limit: -1
    spacing: 4
    Column {
        id: transferList
        width: parent.width
        move: Transition {
            enabled: !Theme.reduceMotion && !page.resizing
            NumberAnimation { properties: "y"; duration: 220; easing.type: Easing.OutCubic }
        }
        add: Transition {
            enabled: !Theme.reduceMotion && !page.resizing
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200 }
        }
        Repeater {
            model: TransferList
            delegate: TransferItem {
                required property int index
                width: transferList.width
                visible: rows.limit < 0 || index < rows.limit
            }
        }
    }
    MoreRows {
        count: rows.limit < 0 ? 0 : TransferList.count - rows.limit
    }

    // Under a list cut short at its size: how many more there are.
    component MoreRows: Txt {
        property int count: 0
        visible: count > 0
        leftPadding: 4
        role: "caption"
        muted: true
        text: qsTranslate("HomePage", "+%n more", "", count)
    }
}
