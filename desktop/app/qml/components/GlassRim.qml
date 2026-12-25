// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The optical finish of a Liquid Glass surface: a subtle outer contact keyline
// for separation against light and dark wallpapers, a curved overhead sheen, and
// the directional specular rim + thickness glow from shaders/glassrim.frag.
// Fill its parent; draws only in the Glass theme, with zero extra blur buffers.
// Every button, chip and toggle has one, so in the other themes the loader
// stays empty and builds no shader or rectangles at all. In Glass it builds
// the first time it shows and is kept: a text button, an unselected nav item
// or a section that's out of view builds nothing.
Loader {
    id: rim
    property real radius: Theme.radiusLg
    property real strength: 1.0
    property real sheen: 1.0
    property bool elevated: true
    property bool shownOnce: false

    anchors.fill: parent
    visible: Theme.glass && width > 0 && height > 0
    onVisibleChanged: if (visible) shownOnce = true
    Component.onCompleted: if (visible) shownOnce = true
    active: Theme.glass && shownOnce
    sourceComponent: Item {
        // Outer 1 px contact keyline: separates the bright specular edge from bright
        // backgrounds and lifts the glass pane off the surface behind it.
        Rectangle {
            visible: rim.elevated
            anchors.fill: parent
            anchors.margins: -1
            radius: rim.radius + 1
            color: "transparent"
            border.width: 1
            border.color: Theme.dark ? Qt.rgba(0, 0, 0, 0.34) : Qt.rgba(0, 0, 0, 0.08)
        }

        // Curved overhead glass reflection + faint bottom internal bounce.
        Rectangle {
            visible: rim.sheen > 0
            anchors.fill: parent
            radius: rim.radius
            gradient: Gradient {
                GradientStop { position: 0.0; color: Qt.rgba(1, 1, 1, (Theme.dark ? 0.11 : 0.42) * rim.sheen) }
                GradientStop { position: 0.28; color: Qt.rgba(1, 1, 1, (Theme.dark ? 0.025 : 0.10) * rim.sheen) }
                GradientStop { position: 0.58; color: Qt.rgba(1, 1, 1, 0.0) }
                GradientStop { position: 1.0; color: Qt.rgba(1, 1, 1, (Theme.dark ? 0.035 : 0.14) * rim.sheen) }
            }
        }

        // Directional specular rim and inner thickness refraction glow (textureless SDF).
        ShaderEffect {
            property real radius: rim.radius
            property real strength: rim.strength
            readonly property size itemSize: Qt.size(width, height)
            readonly property color rimColor: Theme.dark ? Qt.rgba(1, 1, 1, 0.58) : Qt.rgba(1, 1, 1, 0.96)

            anchors.fill: parent
            blending: true
            fragmentShader: "qrc:/shaders/glassrim.frag.qsb"
        }
    }
}
