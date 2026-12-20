// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Contact suggestions under the Messages "To" row, while a name or number is typed.
Rectangle {
    id: contactSuggestions
    required property Item page
    required property Item chatHeader

    z: 2
    anchors.top: chatHeader.bottom
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.leftMargin: 24
    anchors.rightMargin: 24
    anchors.topMargin: 6
    visible: page.composing && page.recipientMatches.length > 0
    height: suggestionColumn.height + 12
    radius: Theme.radiusLg
    color: Theme.surfaceContainerHigh
    border.width: 1
    border.color: Theme.outlineVariant

    Column {
        id: suggestionColumn
        y: 6
        width: parent.width
        Repeater {
            model: page.recipientMatches
            delegate: Item {
                id: srow
                required property var modelData
                width: suggestionColumn.width
                height: 52
                activeFocusOnTab: true
                Accessible.role: Accessible.ListItem
                Accessible.name: modelData.name + ", " + modelData.number
                Accessible.onPressAction: choose()
                function choose() {
                    page.addRecipient(modelData.number, modelData.name)
                    chatHeader.toField.text = ""
                    chatHeader.toField.forceActiveFocus()
                }
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        srow.choose()
                        event.accepted = true
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 6
                    anchors.rightMargin: 6
                    radius: Theme.radiusMd
                    color: sHover.hovered
                        ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.08)
                        : "transparent"
                    border.width: Theme.focusVisible(srow) ? 2 : 0
                    border.color: Theme.primary
                }
                Item {
                    id: sFace
                    anchors.left: parent.left
                    anchors.leftMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    width: 34; height: 34
                    RoundedImage {
                        anchors.fill: parent
                        radius: width / 2
                        visible: srow.modelData.photo.length > 0 && status === Image.Ready
                        source: srow.modelData.photo
                        sourceSize: Qt.size(68, 68)
                        fillMode: Image.PreserveAspectCrop
                    }
                    Avatar {
                        anchors.fill: parent
                        visible: srow.modelData.photo.length === 0
                        name: srow.modelData.name
                        hue: page.hueOf(srow.modelData.name)
                    }
                }
                Column {
                    anchors.left: sFace.right
                    anchors.leftMargin: 12
                    anchors.right: parent.right
                    anchors.rightMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    Txt {
                        width: parent.width
                        text: srow.modelData.name
                        role: "body"
                        weight: 500
                        elide: Text.ElideRight
                    }
                    Txt {
                        width: parent.width
                        text: srow.modelData.label.length > 0
                            ? srow.modelData.label + " · " + srow.modelData.number
                            : srow.modelData.number
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideRight
                    }
                }
                HoverHandler { id: sHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: srow.choose() }
            }
        }
    }
}
