// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Fixed horizontal bar of device-selection pills shown at the top of device
// pages when more than one device is paired (#913), scrolling horizontally if
// many devices are paired.
Item {
    id: bar
    objectName: "devicePillBar"
    property int current: 0
    property bool showAllOption: false
    property string allLabel: qsTr("All phones")
    property bool allSelected: false
    property string selectedDeviceId: ""
    signal picked(int index, string deviceId)
    signal allClicked()

    visible: DeviceList.count > 1
    implicitHeight: visible ? 44 : 0

    Flickable {
        id: pillScroll
        anchors.fill: parent
        anchors.leftMargin: Theme.contentPadding
        anchors.rightMargin: Theme.contentPadding
        anchors.bottomMargin: 1
        contentWidth: pillRow.implicitWidth
        contentHeight: height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        flickableDirection: Flickable.HorizontalFlick
        interactive: contentWidth > width

        Row {
            id: pillRow
            height: pillScroll.height
            spacing: 8

            Chip {
                objectName: "deviceBarAllChip"
                anchors.verticalCenter: parent.verticalCenter
                visible: bar.showAllOption
                interactive: true
                text: bar.allLabel
                selected: bar.allSelected
                onClicked: bar.allClicked()
            }

            Repeater {
                model: DeviceList.count > 1 ? DeviceList : null
                delegate: Chip {
                    required property int index
                    required property string deviceId
                    required property string name
                    required property string kind
                    objectName: "deviceBarChip_" + index
                    anchors.verticalCenter: parent.verticalCenter
                    interactive: true
                    text: name
                    iconPath: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                    selected: bar.showAllOption
                        ? (!bar.allSelected && deviceId === bar.selectedDeviceId)
                        : index === bar.current
                    onClicked: bar.picked(index, deviceId)
                }
            }
        }
    }

    Divider {
        anchors.bottom: parent.bottom
        width: parent.width
        opacity: 0.6
    }
}
