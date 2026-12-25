// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        // At least as wide as the bar, so the chips can start at its right
        // end in a right-to-left language, and are scrolled there (#1251).
        contentWidth: Math.max(width, pillRow.implicitWidth)
        contentHeight: height
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        flickableDirection: Flickable.HorizontalFlick
        interactive: contentWidth > width
        readonly property bool rtl: LayoutMirroring.enabled
        function startAtEnd() {
            if (rtl)
                contentX = Math.max(0, contentWidth - width)
        }
        onContentWidthChanged: startAtEnd()
        onWidthChanged: startAtEnd()
        onRtlChanged: contentX = rtl ? Math.max(0, contentWidth - width) : 0

        Row {
            id: pillRow
            anchors.left: parent.left
            height: pillScroll.height
            spacing: 8

            Chip {
                objectName: "deviceBarAllChip"
                anchors.verticalCenter: parent.verticalCenter
                visible: bar.showAllOption
                interactive: true
                text: bar.allLabel
                raised: true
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
                    raised: true
                    verbatim: true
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
