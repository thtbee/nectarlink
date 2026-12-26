// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import app.nectarlink

// The main window's Glass backdrop: a blurred colour mesh under a veil, so
// cards and text stay crisp over it.
Item {
    id: artworkAmbient
    required property NativeWindow window

    anchors.fill: parent
    opacity: Theme.ambientBlurActive ? 1.0 : 0.0
    visible: opacity > 0
    Behavior on opacity {
        enabled: !Theme.reduceMotion
        NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
    }

    // Fixed-resolution 256x256 ambient mesh + blur so window resizing never
    // reallocates full-window GPU blur FBOs on every pixel. Loaded only while
    // the ambient backdrop shows and GPU rendering is active.
    // When Windows 11 Desktop Acrylic is active behind the window, keep the
    // mesh subtle so it tints the glass optically without fogging the live blur.
    Loader {
        anchors.fill: parent
        active: artworkAmbient.visible && !Theme.softwareRendering
        opacity: window.micaVisible
            ? (Theme.amoled ? 0.14 : (Theme.dark ? 0.22 : 0.18))
            : (Theme.amoled ? 0.45 : 0.72)
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 360; easing.type: Easing.OutCubic }
        }
        sourceComponent: Component {
            Item {
                anchors.fill: parent

                Item {
                    id: glassColorMesh
                    width: 256
                    height: 256
                    visible: false
                    layer.enabled: glassMeshBlur.visible && window.visible
                        && window.visibility !== Window.Minimized
                        && window.visibility !== Window.Hidden
                    layer.textureSize: Qt.size(256, 256)
                    layer.smooth: true

                    Rectangle {
                        width: 174; height: 174; radius: 87
                        x: -31; y: -42
                        color: Theme.primary
                        opacity: Theme.dark ? 0.56 : 0.44
                        Behavior on color { ColorAnimation { duration: 480 } }
                    }
                    Rectangle {
                        width: 154; height: 154; radius: 77
                        x: 123; y: 56
                        color: Theme.primaryContainer
                        opacity: Theme.dark ? 0.62 : 0.52
                        Behavior on color { ColorAnimation { duration: 480 } }
                    }
                    Rectangle {
                        width: 138; height: 138; radius: 69
                        x: 31; y: 128
                        color: Theme.secondaryContainer
                        opacity: Theme.dark ? 0.54 : 0.46
                        Behavior on color { ColorAnimation { duration: 480 } }
                    }
                    Rectangle {
                        width: 108; height: 108; radius: 54
                        x: 159; y: -15
                        color: Qt.lighter(Theme.primary, 1.35)
                        opacity: Theme.dark ? 0.34 : 0.28
                        Behavior on color { ColorAnimation { duration: 480 } }
                    }
                }

                MultiEffect {
                    id: glassMeshBlur
                    width: 256
                    height: 256
                    source: glassColorMesh
                    visible: Theme.glass
                    autoPaddingEnabled: false
                    blurEnabled: true
                    blurMax: 48
                    blur: 1.0
                    saturation: Theme.dark ? 0.42 : 0.30
                    transform: Scale {
                        xScale: artworkAmbient.width / 256
                        yScale: artworkAmbient.height / 256
                    }
                }
            }
        }
    }

    // Translucent surface veil so UI cards and typography stay crisp over the blurred backdrop.
    Rectangle {
        anchors.fill: parent
        color: Qt.rgba(
            Theme.surface.r,
            Theme.surface.g,
            Theme.surface.b,
            Theme.glass
                ? (window.micaVisible
                    ? (Theme.amoled ? 0.20 : (Theme.dark ? 0.12 : 0.16))
                    : (Theme.amoled ? 0.34 : (Theme.dark ? 0.24 : 0.28)))
                : (Theme.dark ? 0.60 : 0.66)
        )
        Behavior on color {
            enabled: !Theme.reduceMotion
            ColorAnimation { duration: 360; easing.type: Easing.OutCubic }
        }
    }
}
