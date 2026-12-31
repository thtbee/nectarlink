// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// A whole picture fitted to its space, as with PreserveAspectFit. It's sized by
// hand: with that fill mode Qt reads a picture so it covers sourceSize, a small
// one blown up and a long one far too big. This one is read to fit in readSize.
Item {
    id: root
    property alias source: picture.source
    readonly property alias status: picture.status
    property alias readSize: picture.sourceSize
    readonly property alias implicitImageWidth: picture.implicitWidth
    readonly property alias implicitImageHeight: picture.implicitHeight
    readonly property real fit: picture.implicitWidth > 0 && picture.implicitHeight > 0
        ? Math.min(width / picture.implicitWidth, height / picture.implicitHeight) : 0

    Image {
        id: picture
        anchors.centerIn: parent
        width: implicitWidth * root.fit
        height: implicitHeight * root.fit
        autoTransform: true
        asynchronous: true
        smooth: true
        mipmap: true
    }
}
