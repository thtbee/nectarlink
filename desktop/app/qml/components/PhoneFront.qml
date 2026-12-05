// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// Home's picture of the paired phone or tablet: its front as measured on
// the device (screen shape, corners, camera cutout), with a live status bar
// and battery ring on its screen.
//
// It keeps to a fixed slot, `slotHeight` tall and as wide as a portrait
// tablet's picture, so what's beside it starts at the same place for every
// device. A tall screen fills the slot's height, a wide one (an unfolded
// foldable, a landscape tablet) its width, and comes out shorter instead of
// pushing the name aside (#917).
Item {
    id: root

    // The device's screen as it reported it: aspect, corners, cutouts. Null if unknown.
    property var screenData: null
    // "phone" or "tablet": the shape to draw when the screen is unknown.
    property string kind: "phone"
    property real slotHeight: 156
    property bool online: true
    property bool animate: true
    // For the device's own colors.
    property string deviceId: ""
    property string accent: ""
    property int cellBars: -1
    property string cellType: ""
    property int wifiBars: -1
    property int battery: -1
    property bool charging: false
    // The pill under the battery ring (charging time, low battery); empty for none.
    property string statusText: ""

    // A portrait tablet's width to height: the widest the picture gets for its height.
    readonly property real maxAspect: 0.70
    // The drawn device, inside the slot (for tests).
    readonly property alias art: phoneArt
    readonly property alias batteryWidget: inPhoneBatteryWidget
    readonly property alias statusBar: miniStatusBar

    width: Math.round(slotHeight * maxAspect)
    height: slotHeight

    function roundedRectSvg(x, y, w, h, tl, tr, br, bl) {
        if (w <= 0 || h <= 0) return ""
        const maxR = Math.min(w, h) * 0.48
        const rTl = Math.max(0, Math.min(tl, maxR))
        const rTr = Math.max(0, Math.min(tr, maxR))
        const rBr = Math.max(0, Math.min(br, maxR))
        const rBl = Math.max(0, Math.min(bl, maxR))
        const f = (n) => Number(n).toFixed(2)
        return "M " + f(x + rTl) + " " + f(y)
            + " L " + f(x + w - rTr) + " " + f(y)
            + (rTr > 0 ? " A " + f(rTr) + " " + f(rTr) + " 0 0 1 " + f(x + w) + " " + f(y + rTr) : "")
            + " L " + f(x + w) + " " + f(y + h - rBr)
            + (rBr > 0 ? " A " + f(rBr) + " " + f(rBr) + " 0 0 1 " + f(x + w - rBr) + " " + f(y + h) : "")
            + " L " + f(x + rBl) + " " + f(y + h)
            + (rBl > 0 ? " A " + f(rBl) + " " + f(rBl) + " 0 0 1 " + f(x) + " " + f(y + h - rBl) : "")
            + " L " + f(x) + " " + f(y + rTl)
            + (rTl > 0 ? " A " + f(rTl) + " " + f(rTl) + " 0 0 1 " + f(x + rTl) + " " + f(y) : "")
            + " Z"
    }

    function scaleSvgPath(d, w, h, ox, oy) {
        if (!d || d.length === 0 || w <= 0 || h <= 0) return ""
        const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)/g)
        if (!tokens) return ""
        let out = []
        let i = 0
        let cmd = ""
        const fx = (v) => (ox + parseFloat(v) * w).toFixed(2)
        const fy = (v) => (oy + parseFloat(v) * h).toFixed(2)
        const sw = (v) => (parseFloat(v) * w).toFixed(2)
        const sh = (v) => (parseFloat(v) * h).toFixed(2)
        while (i < tokens.length) {
            const t = tokens[i]
            if (/^[a-zA-Z]$/.test(t)) {
                cmd = t.toUpperCase()
                out.push(cmd)
                i++
                if (cmd === "Z") continue
            }
            if (cmd === "M" || cmd === "L" || cmd === "T") {
                if (i + 1 >= tokens.length) break
                out.push(fx(tokens[i]), fy(tokens[i + 1]))
                i += 2
            } else if (cmd === "H") {
                out.push(fx(tokens[i]))
                i += 1
            } else if (cmd === "V") {
                out.push(fy(tokens[i]))
                i += 1
            } else if (cmd === "Q" || cmd === "S") {
                if (i + 3 >= tokens.length) break
                out.push(fx(tokens[i]), fy(tokens[i + 1]), fx(tokens[i + 2]), fy(tokens[i + 3]))
                i += 4
            } else if (cmd === "C") {
                if (i + 5 >= tokens.length) break
                out.push(
                    fx(tokens[i]), fy(tokens[i + 1]),
                    fx(tokens[i + 2]), fy(tokens[i + 3]),
                    fx(tokens[i + 4]), fy(tokens[i + 5])
                )
                i += 6
            } else if (cmd === "A") {
                if (i + 6 >= tokens.length) break
                out.push(
                    sw(tokens[i]), sh(tokens[i + 1]),
                    tokens[i + 2], tokens[i + 3], tokens[i + 4],
                    fx(tokens[i + 5]), fy(tokens[i + 6])
                )
                i += 7
            } else {
                i++
            }
        }
        return out.join(" ")
    }

    function cutoutsToSvgPath(cutouts, w, h, ox, oy) {
        if (!cutouts || !cutouts.length || w <= 0 || h <= 0) return ""
        let parts = []
        for (let i = 0; i < cutouts.length; i++) {
            const c = cutouts[i]
            const rx = ox + c.x * w
            const ry = oy + c.y * h
            const rw = c.w * w
            const rh = c.h * h
            if (rw <= 0.5 || rh <= 0.5) continue
            const topFlush = c.y <= 0.006
            if (topFlush && rw < rh * 1.6) {
                // A camera hole the phone reports as the box from the top edge
                // down (some Honor and Huawei phones): a round camera in its
                // middle, not a square tab hanging from the edge (#618).
                const d = Math.min(rw, rh) * 0.8
                parts.push(roundedRectSvg(rx + (rw - d) / 2, ry + (rh - d) / 2, d, d, d / 2, d / 2, d / 2, d / 2))
                continue
            }
            const r = topFlush ? Math.min(rw * 0.35, rh * 0.55) : Math.min(rw, rh) * 0.5
            parts.push(roundedRectSvg(rx, ry, rw, rh, topFlush ? 0 : r, topFlush ? 0 : r, r, r))
        }
        return parts.join(" ")
    }

    Item {
        id: phoneArt
        anchors.centerIn: parent
        readonly property real aspect: {
            const s = root.screenData
            if (s && s.aspect >= 0.25 && s.aspect <= 2.5)
                return s.aspect
            return root.kind === "tablet" ? root.maxAspect : 0.47
        }
        // The slot's height for a tall screen, its width for a wide one.
        readonly property bool wide: aspect > root.maxAspect
        height: wide ? Math.round(root.width / aspect) : root.height
        width: wide ? root.width : Math.round(root.height * aspect)
        readonly property real bezel: 3.5
        readonly property real innerW: Math.max(10, width - bezel * 2)
        readonly property real innerH: Math.max(20, height - bezel * 2)
        // What the battery ring and its label may fill: the screen less the
        // status bar above and the gesture pill below. A wide screen has little.
        readonly property real centerRoom: innerH - 28
        // Where the camera's middle is, for lining the status icons up
        // with it (#618): the first cutout at the top, else the dot.
        readonly property real cameraCenterY: {
            const s = root.screenData
            const c = s && s.cutouts && s.cutouts.length > 0 ? s.cutouts[0] : null
            if (c && c.y < 0.08 && c.h > 0)
                return bezel + (c.y + c.h / 2) * innerH
            return bezel + 6.5
        }
        readonly property real defaultCorner: width * 0.14
        readonly property real rTl: root.screenData && root.screenData.corners
            ? Math.max(3, root.screenData.corners.tl * width) : defaultCorner
        readonly property real rTr: root.screenData && root.screenData.corners
            ? Math.max(3, root.screenData.corners.tr * width) : defaultCorner
        readonly property real rBr: root.screenData && root.screenData.corners
            ? Math.max(3, root.screenData.corners.br * width) : defaultCorner
        readonly property real rBl: root.screenData && root.screenData.corners
            ? Math.max(3, root.screenData.corners.bl * width) : defaultCorner
        readonly property var phonePalette: Theme.phonePalette(root.deviceId)
        // Hive keeps its own honey here too, whatever the phone's colors.
        readonly property color seedColor: Theme.hive
            ? Theme.primary
            : phonePalette
            ? Qt.color(phonePalette.primary)
            : (root.accent && root.accent.length > 0 ? Qt.color(root.accent) : Theme.primary)
        readonly property color frameFill: Theme.hive
            ? (Theme.dark ? "#0E0E10" : "#2A2420")
            : Theme.graphite
            ? (Theme.dark ? "#1B1D21" : "#282B30")
            : Qt.darker(seedColor, Theme.dark ? 2.8 : 2.3)
        readonly property color frameStroke: Theme.graphite
            ? Theme.outline
            : Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.42)
        readonly property color screenTop: Theme.hive
            ? (Theme.dark ? "#3A2709" : "#FFE2BC")
            : Theme.graphite
            ? (Theme.dark ? "#262930" : "#E4E7EC")
            : (Theme.dark ? Qt.darker(seedColor, 1.85) : Qt.lighter(seedColor, 1.35))
        readonly property color screenBottom: Theme.hive
            ? (Theme.dark ? "#141210" : "#F1C27F")
            : Theme.graphite
            ? (Theme.dark ? "#17191D" : "#CFD4DC")
            : (Theme.dark ? Qt.darker(seedColor, 2.55) : Qt.darker(seedColor, 1.25))
        readonly property color screenInk: Theme.hive
            ? (Theme.dark ? "#FFDDB3" : "#2C1600")
            : (Theme.graphite && !Theme.dark ? "#1E2025" : "#FFFFFF")
        // The theme's own accent for "charging" (no green), light on a dark
        // screen and dark on a light one, as the ink is.
        readonly property color screenAccent: (Theme.hive || Theme.graphite) && !Theme.dark
            ? Theme.primary : Theme.primaryOnDark
        readonly property string cutoutSvg: {
            const s = root.screenData
            if (!s) return ""
            if (s.cutout_path && s.cutout_path.length > 0)
                return root.scaleSvgPath(s.cutout_path, innerW, innerH, bezel, bezel)
            if (s.cutouts && s.cutouts.length > 0)
                return root.cutoutsToSvgPath(s.cutouts, innerW, innerH, bezel, bezel)
            return ""
        }

        opacity: root.online ? 1.0 : 0.56
        Behavior on opacity {
            enabled: root.animate
            NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
        }

        // Soft accent glow behind the phone front while connected.
        Rectangle {
            anchors.centerIn: parent
            width: parent.width + 18
            height: parent.height + 18
            radius: Math.max(phoneArt.rTl, phoneArt.rTr) + 9
            color: Theme.graphite ? Theme.primary : phoneArt.seedColor
            opacity: root.online ? (Theme.dark ? 0.24 : 0.18) : 0.0
            visible: opacity > 0
            Behavior on opacity {
                enabled: root.animate
                NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
            }
        }

        Shape {
            id: phoneShape
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer

            // 1. Outer front chassis outline with measured per-corner radii.
            ShapePath {
                strokeWidth: 1.5
                strokeColor: phoneArt.frameStroke
                fillColor: phoneArt.frameFill
                PathSvg {
                    path: root.roundedRectSvg(
                        0.75, 0.75,
                        phoneArt.width - 1.5, phoneArt.height - 1.5,
                        phoneArt.rTl, phoneArt.rTr, phoneArt.rBr, phoneArt.rBl
                    )
                }
            }

            // 2. Active front display surface.
            ShapePath {
                strokeWidth: -1
                fillGradient: LinearGradient {
                    x1: phoneArt.bezel; y1: phoneArt.bezel
                    x2: phoneArt.width - phoneArt.bezel; y2: phoneArt.height - phoneArt.bezel
                    GradientStop { position: 0.0; color: phoneArt.screenTop }
                    GradientStop { position: 1.0; color: phoneArt.screenBottom }
                }
                PathSvg {
                    path: root.roundedRectSvg(
                        phoneArt.bezel, phoneArt.bezel,
                        phoneArt.innerW, phoneArt.innerH,
                        Math.max(2, phoneArt.rTl - phoneArt.bezel),
                        Math.max(2, phoneArt.rTr - phoneArt.bezel),
                        Math.max(2, phoneArt.rBr - phoneArt.bezel),
                        Math.max(2, phoneArt.rBl - phoneArt.bezel)
                    )
                }
            }

        }

        // Hive: the comb on the phone's screen, in step with the app's.
        HiveBackdrop {
            visible: Theme.hive
            x: phoneArt.bezel
            y: phoneArt.bezel
            width: phoneArt.innerW
            height: phoneArt.innerH
            corner: Math.max(2, Math.min(phoneArt.rTl, phoneArt.rTr) - phoneArt.bezel)
            ownClock: false
            growIn: false
            time: Theme.combTime
            animate: Theme.combMotion
            cell: 7
            strength: root.online ? 1 : 0.6
            frameMs: Theme.comb.frameMs
            breathSeconds: Theme.comb.breathSeconds
            pulseSeconds: Theme.comb.pulseSeconds
            lineColor: Theme.dark ? Qt.rgba(1.0, 0.73, 0.37, 0.26) : Qt.rgba(0.54, 0.32, 0.0, 0.16)
            glowColor: Theme.combGlow
            origin: Qt.point(width / 2, height * 0.42)
        }

        // 3. Measured front camera cutout (SVG path or bounding rects; empty when plain/unknown).
        Shape {
            anchors.fill: parent
            visible: phoneArt.cutoutSvg.length > 0
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: 0.8
                strokeColor: Qt.rgba(1, 1, 1, Theme.dark ? 0.16 : 0.22)
                fillColor: phoneArt.frameFill
                PathSvg { path: phoneArt.cutoutSvg }
            }
        }

        // Fallback punch-hole camera dot when no measured cutout path is reported
        Rectangle {
            visible: phoneArt.cutoutSvg.length === 0
            width: 5
            height: 5
            radius: 2.5
            anchors.horizontalCenter: parent.horizontalCenter
            y: phoneArt.bezel + 4
            color: Qt.rgba(0, 0, 0, 0.72)
            border.width: 0.5
            border.color: Qt.rgba(1, 1, 1, 0.16)
        }

        // ---- Refined miniature status bar inside the phone screen ----
        Item {
            id: miniStatusBar
            x: phoneArt.bezel + 5
            y: Math.max(phoneArt.bezel + 1.5, phoneArt.cameraCenterY - height / 2)
            width: phoneArt.innerW - 10
            height: 9
            visible: root.online

            // Left of punch-hole: 4 crisp cellular signal bars + compact 5G/LTE tag
            Row {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                spacing: 1.5
                visible: root.cellBars >= 0

                Row {
                    height: 6.5
                    spacing: 1.1
                    anchors.verticalCenter: parent.verticalCenter
                    Repeater {
                        model: 4
                        Rectangle {
                            required property int index
                            width: 1.5
                            height: 2.3 + index * 1.4
                            anchors.bottom: parent.bottom
                            radius: 0.75
                            color: index < Math.min(4, Math.max(0, root.cellBars))
                                ? phoneArt.screenInk
                                : Qt.rgba(phoneArt.screenInk.r, phoneArt.screenInk.g, phoneArt.screenInk.b, 0.28)
                        }
                    }
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 6
                    weight: Font.Bold
                    color: phoneArt.screenInk
                    opacity: 0.90
                    text: root.cellType.length > 0 && root.cellType.length <= 3 ? root.cellType : ""
                    visible: text.length > 0
                }
            }

            // Right of punch-hole: crisp Wi-Fi icon
            Icon {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                size: 12
                visible: root.wifiBars >= 0
                name: Icons.wifi
                stroke: 1.45
                color: phoneArt.screenInk
                opacity: 0.92
            }
        }

        // ---- Center of phone screen: Sleek Lockscreen Circular Battery Ring ----
        Column {
            id: inPhoneBatteryWidget
            anchors.centerIn: parent
            anchors.verticalCenterOffset: 2
            spacing: 4
            visible: root.battery >= 0
            // A short screen drops the label, then shrinks the ring to fit,
            // down to half its size; shorter still, it shows the level alone.
            readonly property bool labelFits: phoneArt.centerRoom >= 46 + 4 + 13
            readonly property bool ringFits: phoneArt.centerRoom >= 46 * 0.5
            scale: Math.max(0.5, Math.min(1, phoneArt.centerRoom / height))

            readonly property color ringAccentColor: (root.battery <= 20 && !root.charging)
                ? Theme.error
                : (root.charging ? phoneArt.screenAccent : phoneArt.screenInk)

            Txt {
                visible: !inPhoneBatteryWidget.ringFits
                anchors.horizontalCenter: parent.horizontalCenter
                size: 8
                weight: Font.Bold
                color: inPhoneBatteryWidget.ringAccentColor
                text: root.battery + "%"
            }

            Item {
                visible: inPhoneBatteryWidget.ringFits
                width: 46
                height: 46
                anchors.horizontalCenter: parent.horizontalCenter

                // Frosted circular glass dial well
                Rectangle {
                    anchors.fill: parent
                    anchors.margins: 2
                    radius: width / 2
                    color: Qt.rgba(0, 0, 0, Theme.graphite && !Theme.dark ? 0.10 : 0.28)
                    border.width: 0.75
                    border.color: Qt.rgba(1, 1, 1, 0.16)
                }

                Shape {
                    anchors.fill: parent
                    preferredRendererType: Shape.CurveRenderer

                    // Background circular ring track
                    ShapePath {
                        strokeColor: Qt.rgba(phoneArt.screenInk.r, phoneArt.screenInk.g, phoneArt.screenInk.b, 0.20)
                        fillColor: "transparent"
                        strokeWidth: 3.2
                        capStyle: ShapePath.RoundCap
                        PathAngleArc {
                            centerX: 23; centerY: 23
                            radiusX: 19.5; radiusY: 19.5
                            startAngle: 0
                            sweepAngle: 360
                        }
                    }

                    // Active battery level arc
                    ShapePath {
                        strokeColor: inPhoneBatteryWidget.ringAccentColor
                        fillColor: "transparent"
                        strokeWidth: 3.2
                        capStyle: ShapePath.RoundCap
                        PathAngleArc {
                            centerX: 23; centerY: 23
                            radiusX: 19.5; radiusY: 19.5
                            startAngle: -90
                            sweepAngle: 360 * (Math.max(0, Math.min(100, root.battery)) / 100.0)
                        }
                    }
                }

                Column {
                    anchors.centerIn: parent
                    spacing: 0

                    Icon {
                        visible: root.charging
                        anchors.horizontalCenter: parent.horizontalCenter
                        size: Theme.icon2xs
                        name: Icons.bolt
                        stroke: 1.9
                        filled: true
                        color: phoneArt.screenAccent
                    }

                    Txt {
                        anchors.horizontalCenter: parent.horizontalCenter
                        size: 11
                        weight: Font.Bold
                        color: phoneArt.screenInk
                        text: root.battery + "%"
                    }
                }
            }

            // A pill below the battery ring when charging or low.
            Rectangle {
                visible: statusMiniLabel.text.length > 0 && inPhoneBatteryWidget.labelFits
                anchors.horizontalCenter: parent.horizontalCenter
                height: 13
                width: Math.min(phoneArt.innerW - 6, Math.max(34, statusMiniLabel.implicitWidth + 10))
                radius: 6.5
                color: Qt.rgba(0, 0, 0, Theme.graphite && !Theme.dark ? 0.10 : 0.26)
                border.width: 0.6
                border.color: Qt.rgba(1, 1, 1, 0.14)

                Txt {
                    id: statusMiniLabel
                    anchors.centerIn: parent
                    width: parent.width - 6
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideRight
                    size: 6.5
                    weight: Font.DemiBold
                    color: phoneArt.screenInk
                    opacity: 0.90
                    text: root.statusText
                }
            }
        }

        // Subtle gesture pill at the bottom of the screen.
        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: phoneArt.bezel + 4
            width: Math.round(phoneArt.innerW * 0.36)
            height: 2.5
            radius: 1.25
            color: Qt.rgba(phoneArt.screenInk.r, phoneArt.screenInk.g, phoneArt.screenInk.b, 0.38)
        }
    }
}
