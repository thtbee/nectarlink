// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A quick action on Home: unavailable, it's dimmed and says what unlocks it.
// It can have a second, smaller action in its corner.
Rectangle {
    id: tile
    property string title
    property string subtitle
    property string iconPath
    property var feature: ({})
    property bool active: false
    property bool accented: false
    property bool deviceOnline: true
    // A second, smaller action in the corner (e.g. "Send a folder").
    property string sideIcon
    property string sideLabel
    property bool sideAlwaysAvailable: false
    property bool playableWhenAddonMissing: false
    property bool queueableWhenOffline: false
    signal clicked
    signal sideClicked
    // The corner button, for a menu under it.
    readonly property Item sideButton: sideBtn

    readonly property bool available: (feature.state === "available"
                                       || feature.state === "partial"
                                       || (playableWhenAddonMissing && feature.state === "locked" && feature.action === "enableAddon")
                                       || (queueableWhenOffline && (!tile.deviceOnline || feature.state === "unknown") && feature.state !== "locked" && feature.state !== "unsupported"))

    // What its words need: the lock chip, or bigger text, makes it taller.
    readonly property real naturalHeight: Math.max(tile.subtitle.length > 0 || !tile.available ? 96 : 82,
                                                   content.implicitHeight + 24)
    height: naturalHeight
    activeFocusOnTab: available
    radius: Theme.radiusLg
    color: tile.active
        ? Theme.primary
        : (tile.accented && !Theme.graphite
            ? Qt.tint(Theme.homeTileColor, Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.14 : 0.10))
            : Theme.homeTileColor)
    border.width: Theme.focusVisible(tile) ? 2 : ((tile.accented || Theme.graphite) && !Theme.glass ? 1 : 0)
    border.color: Theme.focusVisible(tile)
        ? Theme.primary
        : (tile.accented && !Theme.graphite
            ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.36 : 0.30)
            : (Theme.ambientBlurActive ? Theme.cardBorder : Theme.outlineVariant))
    scale: tap.pressed && available ? Theme.pressScale : 1
    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
    Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    GlassRim { radius: tile.radius; visible: Theme.glass && !tile.active && !Theme.focusVisible(tile) }

    Accessible.role: Accessible.Button
    Accessible.name: title
    Accessible.description: available ? subtitle : (lock.visible ? lock.label : qsTranslate("HomePage", "When connected"))
    Accessible.onPressAction: if (tile.available) tile.clicked()
    Keys.onPressed: (event) => {
        if (tile.available && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
            if (!event.isAutoRepeat)
                tile.clicked()
            event.accepted = true
        }
    }

    readonly property color ink: tile.active ? Theme.primaryContent : Theme.surfaceContent
    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        color: tile.ink
        opacity: tap.pressed && tile.available ? 0.08 : 0
    }
    Column {
        id: content
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 12
        spacing: 8
        Rectangle {
            objectName: "actionTileIcon"
            anchors.left: parent.left
            width: 32; height: 32
            radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
            color: tile.active
                ? Qt.rgba(1, 1, 1, 0.18)
                : (Theme.graphite ? "transparent" : (tile.accented ? Theme.primaryContainer : Theme.secondaryContainer))
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            opacity: tile.available ? 1 : 0.55
            Icon {
                anchors.centerIn: parent
                size: Theme.iconMd
                name: tile.iconPath
                // On (mirroring, sharing): the filled glyph.
                filled: tile.active
                color: tile.active
                    ? Theme.primaryContent
                    : (tile.accented && !Theme.graphite ? Theme.primaryContainerContent : Theme.secondaryContainerContent)
            }
        }
        Column {
            width: parent.width
            spacing: 2
            Txt { width: parent.width; text: tile.title; role: "title"; size: 13; wrapMode: Text.Wrap; maximumLineCount: tile.subtitle.length > 0 || lock.visible ? 1 : 2; elide: Text.ElideRight; color: tile.ink; opacity: tile.available ? 1 : 0.6 }
            Txt { width: parent.width; visible: tile.available && tile.subtitle.length > 0; text: tile.subtitle; role: "caption"; elide: Text.ElideRight; color: tile.ink; opacity: tile.active ? 0.82 : 0.78 }
            // Capabilities unknown until the device has connected once.
            Txt {
                width: parent.width
                visible: !tile.available && !lock.visible
                text: qsTranslate("HomePage", "When connected")
                role: "caption"
                muted: true
                // The tile says it.
                Accessible.ignored: true
            }
            LockChip { id: lock; anchors.left: parent.left; visible: !tile.available && label.length > 0 && (tile.deviceOnline || tile.feature.action !== "updateApp"); feature: tile.feature }
        }
    }
    HoverHandler { id: hover; cursorShape: tile.available ? Qt.PointingHandCursor : Qt.ArrowCursor }
    TapHandler { id: tap; enabled: tile.available; onTapped: tile.clicked() }
    // On the tile's padding, level with the icon box, and never larger
    // than the tile's own icon.
    IconButton {
        id: sideBtn
        objectName: "actionTileSide"
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 12
        compact: true
        visible: tile.sideIcon.length > 0 && (tile.available || tile.sideAlwaysAvailable)
        iconPath: tile.sideIcon
        label: tile.sideLabel
        iconColor: tile.ink
        onClicked: tile.sideClicked()
    }
}
