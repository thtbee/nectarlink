// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A phone app's icon: the list's, the sharper one over it once it's here, and
// the app's initial while neither shows. The sharper one is asked for on
// creation and again when a pooled delegate is reused for another app.
Item {
    id: root
    // File URLs; "" where there's none.
    property string base: ""
    property string sharp: ""
    property string name: ""
    property string device: ""
    property string appKey: ""
    property int sourcePixels: 96
    readonly property string wanted: device.length > 0 && appKey.length > 0 ? device + " " + appKey : ""

    function need() {
        if (wanted.length > 0)
            Mirror.needAppIcon(device, appKey)
    }
    onWantedChanged: need()
    Component.onCompleted: need()

    Image {
        id: low
        objectName: "baseIcon"
        anchors.fill: parent
        source: root.base
        sourceSize: Qt.size(root.sourcePixels, root.sourcePixels)
        asynchronous: true
        smooth: true
        mipmap: true
        visible: status === Image.Ready && high.status !== Image.Ready
    }
    Image {
        id: high
        objectName: "sharpIcon"
        anchors.fill: parent
        source: root.sharp
        sourceSize: Qt.size(root.sourcePixels, root.sourcePixels)
        asynchronous: true
        smooth: true
        mipmap: true
        visible: status === Image.Ready
    }
    Avatar {
        objectName: "iconInitial"
        anchors.fill: parent
        visible: low.status !== Image.Ready && high.status !== Image.Ready
        name: root.name
    }
}
