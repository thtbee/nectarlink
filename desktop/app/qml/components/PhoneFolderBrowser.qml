// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Browses the phone's folders to pick one, for the phone side of a synced
// folder (#1358). It lists through the Messages picker's folder listing
// (PhonePicker, in Rust), folders only: a folder opens on a click, and
// "Use this folder" picks the one shown. start() lists the phone's storage,
// stop() lets the listing go.
Item {
    id: browser
    property string deviceId
    // Folders picked already: the button says so instead of picking again.
    property var picked: []
    signal chosen(string path)

    readonly property string status: PhonePicker.filesStatus
    readonly property string current: PhonePicker.folder
    readonly property bool loading: status === "loading"
    readonly property var crumbs: { try { return JSON.parse(PhonePicker.crumbs) } catch (e) { return [] } }
    readonly property var folders: { try { return JSON.parse(PhonePicker.folders) } catch (e) { return [] } }
    // The folder above the one shown ("" at the storage's root).
    readonly property string parentPath: crumbs.length > 1 ? crumbs[crumbs.length - 2].path : ""
    // The storage's root isn't a folder a rule can sync.
    readonly property bool canChoose: status === "ready" && current.length > 0
    readonly property bool currentPicked: picked.indexOf(current) >= 0

    function start() {
        PhonePicker.open(deviceId)
        PhonePicker.openFolder("")
    }
    function stop() { PhonePicker.close() }
    function openFolder(path) {
        if (!loading) PhonePicker.openFolder(path)
    }
    function choose() {
        if (canChoose && !currentPicked) chosen(current)
    }

    implicitHeight: 300

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.outlineVariant
    }

    Row {
        id: crumbBar
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.margins: 6
        height: 34
        spacing: 4
        IconButton {
            objectName: "phoneFolderUp"
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.back
            label: qsTr("Up one folder")
            enabled: browser.crumbs.length > 1 && !browser.loading
            onClicked: browser.openFolder(browser.parentPath)
        }
        Flickable {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - 38
            height: parent.height
            // The deepest folder in sight: at the right end, or the left one
            // in a right-to-left language (#1251).
            contentWidth: Math.max(width, crumbRow.width)
            contentX: LayoutMirroring.enabled ? 0 : Math.max(0, contentWidth - width)
            clip: true
            interactive: contentWidth > width
            boundsBehavior: Flickable.StopAtBounds
            Row {
                id: crumbRow
                anchors.left: parent.left
                height: parent.height
                spacing: 2
                Repeater {
                    model: browser.crumbs
                    delegate: Row {
                        id: crumb
                        required property var modelData
                        required property int index
                        readonly property bool last: index === browser.crumbs.length - 1
                        height: crumbRow.height
                        spacing: 2
                        Icon {
                            visible: crumb.index > 0
                            anchors.verticalCenter: parent.verticalCenter
                            size: 16
                            name: Icons.chevronRight
                            color: Theme.surfaceContentVariant
                        }
                        Chip {
                            anchors.verticalCenter: parent.verticalCenter
                            text: crumb.modelData.name.length > 0 ? crumb.modelData.name : qsTr("Phone")
                            iconPath: crumb.index === 0 ? Icons.phone : ""
                            verbatim: true
                            selected: crumb.last
                            interactive: !crumb.last && !browser.loading
                            onClicked: browser.openFolder(crumb.modelData.path)
                        }
                    }
                }
            }
        }
    }

    Item {
        id: body
        anchors.top: crumbBar.bottom
        anchors.bottom: footer.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.margins: 6

        Spinner {
            anchors.centerIn: parent
            visible: browser.loading
        }

        Column {
            objectName: "phoneFolderNotice"
            anchors.centerIn: parent
            width: Math.min(parent.width - 24, 360)
            spacing: 8
            visible: browser.status === "off" || browser.status === "unsupported"
                || browser.status === "offline" || browser.status === "failed"
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                text: browser.status === "off" ? qsTr("Allow this PC to browse files in the NectarLink app on the phone, then try again.")
                    : browser.status === "unsupported" ? qsTr("Allow access to files in the NectarLink app on the phone, then try again.")
                    : browser.status === "offline" ? qsTr("The phone isn't connected.")
                    : qsTr("Couldn't open this folder.")
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                variant: "text"
                size: "sm"
                text: qsTr("Try again")
                onClicked: PhonePicker.openFolder(browser.current)
            }
        }

        Txt {
            objectName: "phoneFolderEmpty"
            anchors.centerIn: parent
            width: parent.width - 24
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            visible: browser.status === "ready" && browser.folders.length === 0
            role: "body"
            muted: true
            text: browser.current.length > 0 ? qsTr("No folders in here. You can use this one.") : qsTr("No folders on the phone.")
        }

        WheelScroll { flick: folderList }
        Glide { id: turn; item: folderList }
        ListView {
            id: folderList
            objectName: "phoneFolderList"
            anchors.fill: parent
            visible: browser.status === "ready" && browser.folders.length > 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: browser.folders
            // A new folder starts at its top, and comes from ahead; the one
            // it's in from behind.
            property string turnedFrom: ""
            onModelChanged: {
                positionViewAtBeginning()
                if (browser.status !== "ready" || turnedFrom === browser.current)
                    return
                const out = browser.current.length === 0 || turnedFrom.indexOf(browser.current + "/") === 0
                const way = out === (Qt.application.layoutDirection === Qt.RightToLeft) ? 1 : -1
                turnedFrom = browser.current
                turn.come(way * Theme.pageTravel, 0)
            }

            delegate: Item {
                id: row
                required property var modelData
                width: folderList.width
                height: 40
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Open %1").arg(modelData.name)
                Accessible.onPressAction: browser.openFolder(modelData.path)
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        browser.openFolder(row.modelData.path)
                        event.accepted = true
                    }
                }

                Rectangle {
                    anchors.fill: parent
                    anchors.topMargin: 1
                    anchors.bottomMargin: 1
                    radius: Theme.radiusSm
                    color: rowMouse.containsMouse ? Theme.surfaceContainerHighest : "transparent"
                    border.width: Theme.focusVisible(row) ? 2 : 0
                    border.color: Theme.primary
                }
                Row {
                    anchors.left: parent.left
                    anchors.leftMargin: 10
                    anchors.right: chevron.left
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 12
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        size: 22
                        name: Icons.folder
                        color: Theme.primary
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - 34
                        elide: Text.ElideMiddle
                        role: "body"
                        text: row.modelData.name
                    }
                }
                Icon {
                    id: chevron
                    anchors.right: parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: Icons.chevronRight
                    color: Theme.surfaceContentVariant
                }
                MouseArea {
                    id: rowMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    enabled: !browser.loading
                    cursorShape: Theme.controlCursor
                    onClicked: browser.openFolder(row.modelData.path)
                }
            }
        }
    }

    Item {
        id: footer
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.margins: 6
        height: 40
        Txt {
            anchors.left: parent.left
            anchors.leftMargin: 6
            anchors.right: useButton.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            role: "caption"
            muted: true
            elide: Text.ElideMiddle
            text: browser.current.length > 0 ? browser.current : qsTr("Open a folder to use it")
        }
        Button {
            id: useButton
            objectName: "phoneFolderUse"
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            variant: "tonal"
            size: "sm"
            text: browser.currentPicked ? qsTr("Picked") : qsTr("Use this folder")
            enabled: browser.canChoose && !browser.currentPicked
            onClicked: browser.choose()
        }
    }
}
