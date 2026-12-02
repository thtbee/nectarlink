// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The Home device preview fits within a fixed slot so wider screens never
// push or overlap the adjacent device details (#917).
Item {
    id: root
    width: 220
    height: 180

    function findByObjectName(parent, name) {
        if (!parent)
            return null
        if (parent.objectName === name)
            return parent
        const kids = parent.children || []
        for (let i = 0; i < kids.length; i++) {
            const found = findByObjectName(kids[i], name)
            if (found)
                return found
        }
        return null
    }

    Item {
        id: row
        width: root.width
        height: 156

        DevicePreview {
            id: preview
            anchors.verticalCenter: parent.verticalCenter
            width: 96
            height: 156
            kind: "phone"
            deviceId: "dev-1"
            online: true
            battery: 82
            charging: true
            statusPillText: "~15 min to full"
            cellBars: 3
            cellType: "5G"
            wifiBars: 3
        }

        Column {
            id: identityCol
            anchors.left: preview.right
            anchors.leftMargin: 14
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4

            Txt {
                width: parent.width
                role: "displaySmall"
                text: "Galaxy Fold"
                elide: Text.ElideRight
            }
            Txt {
                width: parent.width
                role: "body"
                text: "Android 15"
            }
        }
    }

    TestCase {
        name: "DevicePreview"
        when: windowShown

        function init() {
            preview.kind = "phone"
            preview.screenData = null
            preview.battery = 82
            preview.charging = true
            preview.statusPillText = "~15 min to full"
            waitForRendering(preview)
        }

        function test_details_stay_put_across_device_aspects_data() {
            return [
                { tag: "tall_phone", kind: "phone", aspect: 0.43, expectBatteryVisible: true },
                { tag: "normal_phone", kind: "phone", aspect: 0.47, expectBatteryVisible: true },
                { tag: "portrait_tablet", kind: "tablet", aspect: 0.70, expectBatteryVisible: true },
                { tag: "unfolded_foldable", kind: "phone", aspect: 0.92, expectBatteryVisible: true },
                { tag: "landscape_tablet", kind: "tablet", aspect: 1.60, expectBatteryVisible: true },
                { tag: "extreme_wide", kind: "tablet", aspect: 2.50, expectBatteryVisible: false },
            ]
        }

        function test_details_stay_put_across_device_aspects(data) {
            preview.kind = data.kind
            preview.screenData = { aspect: data.aspect }
            waitForRendering(preview)

            // Outer slot and adjacent details column never move or shrink.
            compare(preview.width, 96)
            compare(preview.height, 156)
            compare(identityCol.x, 110)
            compare(identityCol.width, 110)

            const art = root.findByObjectName(preview, "phoneArt")
            verify(art !== null)
            verify(art.width > 0 && art.width <= preview.width, "inner preview fits slot width")
            verify(art.height > 0 && art.height <= preview.height, "inner preview fits slot height")
            compare(Math.round(art.x + art.width / 2), Math.round(preview.width / 2))
            compare(Math.round(art.y + art.height / 2), Math.round(preview.height / 2))
            verify(Math.abs(art.width / art.height - data.aspect) <= 0.04, "aspect ratio is preserved")

            const batteryWidget = root.findByObjectName(preview, "inPhoneBatteryWidget")
            verify(batteryWidget !== null)
            compare(batteryWidget.visible, data.expectBatteryVisible)
            if (batteryWidget.visible) {
                verify(batteryWidget.y >= 0 && batteryWidget.y + batteryWidget.height <= art.height,
                    "battery ring stays inside phone frame")
            }
        }
    }
}
