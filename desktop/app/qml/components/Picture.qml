// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window

// What's in it, drawn as one picture while `on`: turn that on in the frame
// before it moves, and off once it's still. Text sits on whole pixels and
// would tick on its way, letter by letter; the picture is taken once and then
// only moved. It's lined up with the screen's pixels, so with a `background`
// it's the same to the pixel as what it's a picture of, with the text in both
// settings and at any scale. Without one, sharp text that's on nothing solid
// loses its colored edges for as long as it moves.
//
// Move, scale and fade the Picture itself. Off, it costs nothing.
Item {
    id: picture
    property bool on: false
    // Behind what's in it, where that is one solid color.
    property color background: "transparent"
    default property alias content: inner.data

    readonly property real _dpr: Screen.devicePixelRatio
    // How far its corner is from a whole pixel, where it rests.
    readonly property point _off: {
        if (!on || !parent)
            return Qt.point(0, 0)
        const at = parent.mapToItem(null, x, y)
        return Qt.point(at.x - Math.floor(at.x * _dpr + 0.001) / _dpr, at.y - Math.floor(at.y * _dpr + 0.001) / _dpr)
    }
    // What it's drawn from, and the item what's in it stands in.
    readonly property alias sheet: sheet
    readonly property alias place: inner

    Item {
        id: sheet
        x: -picture._off.x
        y: -picture._off.y
        width: picture.on ? Math.ceil((picture.width + picture._off.x) * picture._dpr - 0.001) / picture._dpr : picture.width
        height: picture.on ? Math.ceil((picture.height + picture._off.y) * picture._dpr - 0.001) / picture._dpr : picture.height
        layer.enabled: picture.on
        layer.smooth: true
        layer.textureSize: Qt.size(Math.round(width * picture._dpr), Math.round(height * picture._dpr))

        Rectangle {
            anchors.fill: parent
            visible: picture.on && color.a === 1
            color: picture.background
        }
        Item {
            id: inner
            x: picture._off.x
            y: picture._off.y
            width: picture.width
            height: picture.height
        }
    }
}
