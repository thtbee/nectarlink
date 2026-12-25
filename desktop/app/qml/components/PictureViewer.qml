// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The chat's pictures, one at a time over the whole page (#766): it zooms like
// the Photos viewer, and the arrows (or the buttons) go through the chat's
// other pictures. Copy, Open in app and Save as sit at the top; Esc goes back.
// The page does the asking: it hears which picture by its entry id.
FocusScope {
    id: viewer
    // [{ entryId, title, url, size, timestamp, incoming, canCopy }], oldest first.
    property var pictures: []
    // The picture shown (-1 when it's closed).
    property int index: -1
    // Who sent the received ones, for the line under the name.
    property string deviceName: ""
    signal copyRequested(string entryId)
    signal openRequested(string entryId)
    signal saveAsRequested(string entryId, string url)
    signal closed

    readonly property bool opened: index >= 0 && index < pictures.length
    readonly property var current: opened ? pictures[index] : null
    // What's drawn: the last picture stays while the viewer fades out.
    readonly property var shown: current || last
    property var last: null
    onCurrentChanged: if (current) last = current
    onVisibleChanged: if (!visible) last = null

    function openAt(i) {
        if (i < 0 || i >= pictures.length)
            return
        index = i
        forceActiveFocus()
    }
    function close() {
        if (index < 0)
            return
        index = -1
        closed()
    }
    function step(delta) {
        const next = index + delta
        if (opened && next >= 0 && next < pictures.length)
            index = next
    }
    // A new list (pictures came or went): the same picture stays shown, or it closes.
    function replacePictures(list) {
        const shownId = current ? current.entryId : ""
        pictures = list
        if (shownId.length === 0)
            return
        const at = list.findIndex(p => p.entryId === shownId)
        if (at < 0)
            close()
        else
            index = at
    }

    visible: opacity > 0
    opacity: opened ? 1 : 0
    scale: opened || Theme.reduceMotion ? 1 : 0.96
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    z: 10

    Accessible.role: Accessible.Dialog
    Accessible.name: current ? current.title : ""

    Keys.onPressed: (event) => {
        if (!viewer.opened)
            return
        if (event.key === Qt.Key_Escape) {
            viewer.close()
        } else if (event.key === Qt.Key_Left || event.key === Qt.Key_Right) {
            // The pictures run right to left in a right-to-left language.
            const back = (event.key === Qt.Key_Left) !== LayoutMirroring.enabled
            viewer.step(back ? -1 : 1)
        } else if (event.key === Qt.Key_Plus || event.key === Qt.Key_Equal) {
            stage.zoomBy(1.25)
        } else if (event.key === Qt.Key_Minus) {
            stage.zoomBy(0.8)
        } else if (event.key === Qt.Key_C && (event.modifiers & Qt.ControlModifier) && viewer.current.canCopy) {
            viewer.copyRequested(viewer.current.entryId)
        } else {
            return
        }
        event.accepted = true
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.surface
        // Clicks, hover, and wheel events stay in the viewer.
        MouseArea {
            anchors.fill: parent
            enabled: viewer.opened
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onWheel: (wheel) => wheel.accepted = true
        }
    }

    Item {
        id: bar
        width: parent.width
        height: 60

        IconButton {
            id: backButton
            objectName: "backButton"
            anchors.left: parent.left
            anchors.leftMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.back
            label: qsTr("Back to chat")
            onClicked: viewer.close()
        }

        Column {
            anchors.left: backButton.right
            anchors.leftMargin: 12
            anchors.right: actions.left
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2
            Txt {
                objectName: "title"
                width: parent.width
                role: "title"
                size: 15
                elide: Text.ElideMiddle
                text: viewer.shown ? viewer.shown.title : ""
            }
            Txt {
                objectName: "caption"
                width: parent.width
                role: "caption"
                muted: true
                elide: Text.ElideRight
                text: {
                    const p = viewer.shown
                    if (!p) return ""
                    const parts = []
                    if (viewer.pictures.length > 1)
                        parts.push(qsTr("%1 of %2").arg(viewer.index + 1).arg(viewer.pictures.length))
                    if (p.incoming && viewer.deviceName.length > 0)
                        parts.push(qsTr("From %1").arg(viewer.deviceName))
                    if (p.timestamp > 0) {
                        const d = new Date(p.timestamp * 1000)
                        parts.push(d.toLocaleDateString(Qt.locale(), Locale.ShortFormat) + " "
                                   + d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
                    }
                    if (p.size && p.size.length > 0)
                        parts.push(p.size)
                    return parts.join(" · ")
                }
            }
        }

        Row {
            id: actions
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                objectName: "copyButton"
                anchors.verticalCenter: parent.verticalCenter
                visible: viewer.shown !== null && !!viewer.shown.canCopy
                variant: "tonal"
                size: "sm"
                iconPath: Icons.copy
                text: qsTr("Copy")
                onClicked: if (viewer.current) viewer.copyRequested(viewer.current.entryId)
            }
            Button {
                objectName: "openButton"
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                iconPath: Icons.openExternal
                text: qsTr("Open in app")
                onClicked: if (viewer.current) viewer.openRequested(viewer.current.entryId)
            }
            Button {
                objectName: "saveAsButton"
                anchors.verticalCenter: parent.verticalCenter
                size: "sm"
                iconPath: Icons.download
                text: qsTr("Save as…")
                onClicked: if (viewer.current) viewer.saveAsRequested(viewer.current.entryId, viewer.current.url)
            }
        }

        Divider { anchors.bottom: parent.bottom; width: parent.width }
    }

    Item {
        anchors.top: bar.bottom
        anchors.bottom: parent.bottom
        width: parent.width
        clip: true

        ZoomImage {
            id: stage
            objectName: "stage"
            anchors.fill: parent
            resetKey: viewer.shown ? viewer.shown.entryId : ""
            source: viewer.shown ? viewer.shown.url : ""
        }

        Rectangle {
            anchors.centerIn: parent
            visible: stage.status === Image.Error
            width: Math.min(parent.width - 48, cannotShow.implicitWidth + 28)
            height: cannotShow.implicitHeight + 16
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHigh
            Txt {
                id: cannotShow
                anchors.centerIn: parent
                width: Math.min(implicitWidth, parent.width - 28)
                role: "bodySmall"
                wrapMode: Text.WordWrap
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("This picture can't be shown here. Open in app shows it.")
            }
        }

        IconButton {
            objectName: "previousButton"
            anchors.left: parent.left
            anchors.leftMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            width: 44; height: 44
            tonal: true
            visible: viewer.opened && viewer.index > 0
            iconPath: Icons.back
            label: qsTr("Previous picture")
            onClicked: viewer.step(-1)
        }
        IconButton {
            objectName: "nextButton"
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            width: 44; height: 44
            tonal: true
            visible: viewer.opened && viewer.index < viewer.pictures.length - 1
            iconPath: Icons.chevronRight
            label: qsTr("Next picture")
            onClicked: viewer.step(1)
        }
    }
}
