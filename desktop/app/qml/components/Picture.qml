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
//
// It stays lined up when it's off: the two offsets cancel out, so nothing is
// drawn elsewhere for it. Taking them back moved everything in it six times
// over in the one frame that also draws it live, and each time Qt tells every
// item, hidden ones too: 4 ms for Settings.
Item {
    id: picture
    property bool on: false
    // Behind what's in it, where that is one solid color.
    property color background: "transparent"
    default property alias content: inner.data

    readonly property real _dpr: Screen.devicePixelRatio
    // How far its corner is from a whole pixel, where it rests.
    property point _off: Qt.point(0, 0)
    Binding on _off {
        when: picture.on && picture.parent !== null
        value: {
            const at = picture.parent ? picture.parent.mapToItem(null, picture.x, picture.y) : Qt.point(0, 0)
            return Qt.point(at.x - Math.floor(at.x * picture._dpr + 0.001) / picture._dpr,
                            at.y - Math.floor(at.y * picture._dpr + 0.001) / picture._dpr)
        }
        restoreMode: Binding.RestoreNone
    }
    // What it's drawn from, and the item what's in it stands in.
    readonly property alias sheet: sheet
    readonly property alias place: inner

    Item {
        id: sheet
        x: -picture._off.x
        y: -picture._off.y
        width: Math.ceil((picture.width + picture._off.x) * picture._dpr - 0.001) / picture._dpr
        height: Math.ceil((picture.height + picture._off.y) * picture._dpr - 0.001) / picture._dpr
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
