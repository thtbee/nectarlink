// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A content surface: filled in Bloom, honey-edged in Hive, frosted optical glass in Glass,
// hairline-bordered in Graphite. When what's in it gets taller or shorter, its
// lower edge moves there; `Glides` in the column it's in moves the ones below
// along with it.
Item {
    id: cardRoot
    property int padding: 16
    // Sits straight on another card: no fill, border or glass rim of its own,
    // so it takes that card's surface in every theme (#1172).
    property bool bare: false
    property alias color: surface.color
    property alias radius: surface.radius
    property alias border: surface.border
    // Off: as tall as what's in it at once (one that changes all the time).
    property alias grows: edge.moves
    default property alias content: inner.data

    implicitHeight: inner.childrenRect.height + padding * 2

    onHeightChanged: edge.follow()
    onVisibleChanged: edge.shown()
    HeightEdge {
        id: edge
        item: cardRoot
    }
    Rectangle {
        id: surface
        objectName: "cardSurface"
        width: parent.width
        height: edge.value
        radius: Theme.radiusLg
        color: cardRoot.bare ? "transparent" : Theme.cardColor
        // Glass draws its own lit rim (GlassRim) instead of a flat hairline.
        border.width: !cardRoot.bare && (Theme.graphite || Theme.hive || Theme.fluent || Theme.ambientBlurActive || Theme.amoled) && !Theme.glass ? 1 : 0
        border.color: Theme.cardBorder
        Behavior on color { ColorAnimation { duration: Theme.fadeNormal } }

        GlassRim {
            objectName: "cardGlassRim"
            radius: surface.radius
            visible: !cardRoot.bare && Theme.glass && width > 0 && height > 0
        }
    }

    Item {
        z: 1
        width: parent.width
        height: edge.value
        clip: edge.running
        Item {
            id: inner
            x: cardRoot.padding
            y: cardRoot.padding
            width: cardRoot.width - cardRoot.padding * 2
            height: cardRoot.height - cardRoot.padding * 2
        }
    }
}
