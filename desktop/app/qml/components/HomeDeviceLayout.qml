// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The phone card at Medium and Large (#476): the phone's picture and details,
// and Now playing. With room, the player sits on the right with a line
// between them, as Home had it before its cards could be arranged; narrower,
// it goes under the details. Both sides start at the card's top, and a
// player shorter than the phone's picture sits level with its middle, so
// neither side leaves a gap above or below the other.
//
// Every width here comes from the card's width, never from what's inside.
Item {
    id: split
    // The details, top to bottom (in a Column).
    default property alias info: infoColumn.data
    // Now playing.
    property alias player: playerSlot.data
    // The part of the details a short player lines up with (the picture).
    property Item lineUpWith: null
    property color lineColor: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.14)
    // Below this width the player goes under the details.
    property real sideBySideFrom: 500
    readonly property bool sideBySide: width >= sideBySideFrom
    // Between each side and the line.
    readonly property real gap: 16
    readonly property real playerWidth: sideBySide
        ? Math.min(480, Math.max(256, Math.round(width * 0.46)))
        : width

    implicitHeight: sideBySide
        ? Math.max(infoColumn.height, playerSlot.y + playerSlot.height)
        : playerSlot.y + playerSlot.height
    height: implicitHeight

    Column {
        id: infoColumn
        objectName: "deviceInfo"
        x: split.sideBySide && LayoutMirroring.enabled ? split.width - width : 0
        width: split.sideBySide ? split.width - split.playerWidth - split.gap * 2 - 1 : split.width
        spacing: 14
        Glides {}
    }

    Rectangle {
        objectName: "deviceDivider"
        x: split.sideBySide ? (LayoutMirroring.enabled ? split.width - infoColumn.width - split.gap - 1 : infoColumn.width + split.gap) : 0
        y: split.sideBySide ? 0 : infoColumn.height + split.gap
        width: split.sideBySide ? 1 : split.width
        height: split.sideBySide ? split.height : 1
        color: split.lineColor
    }

    // It stays level with the picture as either gets taller.
    Glide { item: playerSlot }
    Item {
        id: playerSlot
        objectName: "devicePlayer"
        // Mirrored in a right-to-left language: the info on the right.
        x: split.sideBySide && !LayoutMirroring.enabled ? split.width - split.playerWidth : 0
        y: {
            if (!split.sideBySide)
                return infoColumn.height + split.gap * 2 + 1
            const lead = split.lineUpWith !== null ? split.lineUpWith.height : 0
            return height < lead ? Math.round((lead - height) / 2) : 0
        }
        width: split.playerWidth
        height: childrenRect.height
    }
}
