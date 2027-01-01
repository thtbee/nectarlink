// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Effects
import QtQuick.Shapes
import app.nectarlink

// Home's picture of the paired phone or tablet: its front as measured on
// the device (screen shape, corners, camera cutout), with a live status bar
// and battery ring on its screen. The screen shows the theme's colors, or a
// picture (the phone's wallpaper, or one picked in Settings › Appearance)
// under a soft dark scrim.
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
    // A picture for the screen instead of the theme's look, as a URL (the
    // phone's wallpaper, or the one picked in Settings); "" for none. A new
    // one fades in over the one before.
    property string picture: ""

    // A portrait tablet's width to height: the widest the picture gets for its height.
    readonly property real maxAspect: 0.70
    // The drawn device, inside the slot (for tests).
    readonly property alias art: phoneArt
    readonly property alias batteryWidget: inPhoneBatteryWidget
    readonly property alias statusBar: miniStatusBar
    // The picture on the screen and its scrim (for tests).
    readonly property alias wallpaper: wallpaperLayer
    readonly property alias scrim: wallpaperScrim
    // Whether a picture covers the screen, so what's drawn on it is light.
    readonly property bool showsPicture: wallpaperLayer.covered
    // The picture asked for isn't there yet.
    readonly property bool pictureLoading: wallpaperLayer.wanted
        && (picA.status === Image.Loading || picB.status === Image.Loading)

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

    // The middle, top to bottom, of the topmost shape in a measured cutout
    // path (0..1 of the screen's height), or -1 if none sits at the top. The
    // phone's box for a camera hole often runs up to the screen's edge, so
    // its middle is above the camera that's drawn from the path (#1273).
    function cutoutPathCenterY(d) {
        if (!d || d.length === 0) return -1
        const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)/g)
        if (!tokens) return -1
        let best = -1
        let bestTop = 2
        let top = 2
        let bottom = -1
        let cmd = ""
        let nums = []
        const takeY = (y) => {
            if (!isFinite(y)) return
            top = Math.min(top, y)
            bottom = Math.max(bottom, y)
        }
        const endShape = () => {
            if (bottom >= 0 && top < 0.08 && top < bestTop) {
                bestTop = top
                best = (top + bottom) / 2
            }
            top = 2
            bottom = -1
        }
        // The y of each point a command reaches (its control points too):
        // the path is a sampled outline, so its points mark the shape's extent.
        const flush = () => {
            if (cmd === "V") {
                nums.forEach(takeY)
            } else if (cmd === "A") {
                for (let k = 6; k < nums.length; k += 7) takeY(nums[k])
            } else if (cmd !== "H" && cmd !== "Z") {
                for (let k = 1; k < nums.length; k += 2) takeY(nums[k])
            }
            nums = []
        }
        for (let i = 0; i < tokens.length; i++) {
            const t = tokens[i]
            if (/^[a-zA-Z]$/.test(t)) {
                flush()
                cmd = t.toUpperCase()
                if (cmd === "M") endShape()
            } else {
                nums.push(parseFloat(t))
            }
        }
        flush()
        endShape()
        return best
    }

    // The boxes of a measured cutout path when every shape in it is a plain
    // axis-aligned box (only M, L, H, V and Z, two x and two y values), as
    // some phones report a round camera hole (#1273); else null. Each box is
    // {x, y, w, h}, 0..1 of the screen like the phone's cutout rects.
    function cutoutPathBoxes(d) {
        if (!d || d.length === 0) return null
        const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)/g)
        if (!tokens) return null
        const near = (list, v) => list.some(u => Math.abs(u - v) < 0.002)
        let boxes = []
        let xs = []
        let ys = []
        let x = 0
        let y = 0
        let cmd = ""
        let nums = []
        let plain = true
        const point = (px, py) => {
            if (!isFinite(px) || !isFinite(py)) { plain = false; return }
            x = px
            y = py
            if (!near(xs, px)) xs.push(px)
            if (!near(ys, py)) ys.push(py)
        }
        const endShape = () => {
            if (xs.length === 0) return
            if (xs.length !== 2 || ys.length !== 2) { plain = false; return }
            const left = Math.min(xs[0], xs[1])
            const top = Math.min(ys[0], ys[1])
            boxes.push({ x: left, y: top, w: Math.abs(xs[0] - xs[1]), h: Math.abs(ys[0] - ys[1]) })
            xs = []
            ys = []
        }
        const flush = () => {
            if (cmd === "M" || cmd === "L") {
                if (nums.length % 2 !== 0) plain = false
                for (let k = 0; k + 1 < nums.length; k += 2) point(nums[k], nums[k + 1])
            } else if (cmd === "H") {
                nums.forEach(v => point(v, y))
            } else if (cmd === "V") {
                nums.forEach(v => point(x, v))
            } else if (cmd !== "Z" && cmd !== "") {
                plain = false
            }
            nums = []
        }
        for (let i = 0; i < tokens.length && plain; i++) {
            const t = tokens[i]
            if (/^[a-zA-Z]$/.test(t)) {
                flush()
                if (t !== t.toUpperCase() && t !== "z") { plain = false; break }
                cmd = t.toUpperCase()
                if (cmd === "M") endShape()
            } else {
                nums.push(parseFloat(t))
            }
        }
        flush()
        endShape()
        return plain && boxes.length > 0 ? boxes : null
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
            if (!topFlush && rw < rh * 1.6) {
                // A camera hole reported as a box around it, not touching the
                // edge: draw the round camera, not a tall box (#1273). A wide
                // box stays a pill (a dual camera).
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
        // with it (#618): the camera as it's drawn, from the measured path
        // when there is one (#1273), else the first cutout at the top, else
        // the dot.
        readonly property real cameraCenterY: {
            const s = root.screenData
            const pathY = s && s.cutout_path ? root.cutoutPathCenterY(s.cutout_path) : -1
            if (pathY >= 0)
                return bezel + pathY * innerH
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
        readonly property bool monochrome: !Theme.hive && !Theme.graphite && Preferences.seed === "black"
        // Match the PC's chosen theme: Hive keeps its honey, Graphite and Monochrome stay neutral,
        // and other Bloom/Glass/Fluent presets follow Theme.primary (which tracks the phone when
        // "My phone's colors" is selected).
        readonly property color seedColor: Theme.isPhoneSeed
            ? (phonePalette ? Qt.color(phonePalette.primary)
                : (root.accent && root.accent.length > 0 ? Qt.color(root.accent) : Theme.primary))
            : Theme.primary
        readonly property color frameFill: Theme.hive
            ? (Theme.dark ? "#0E0E10" : "#2A2420")
            : (Theme.graphite || monochrome)
            ? (Theme.dark ? "#1B1D21" : "#282B30")
            : Qt.darker(seedColor, Theme.dark ? 2.8 : 2.3)
        // Hive on pure black: a honey edge instead of the glow behind it.
        readonly property color frameStroke: Theme.hiveAmoled
            ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.30)
            : (Theme.graphite || monochrome)
            ? Theme.outline
            : Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.42)
        readonly property color screenTop: Theme.hive
            ? (Theme.hiveAmoled ? "#2A1C06" : (Theme.dark ? "#3A2709" : "#FFE2BC"))
            : (Theme.graphite || monochrome)
            ? (Theme.dark ? "#262930" : "#E4E7EC")
            : (Theme.dark ? Qt.darker(seedColor, 1.85) : Qt.lighter(seedColor, 1.35))
        readonly property color screenBottom: Theme.hive
            ? (Theme.hiveAmoled ? "#000000" : (Theme.dark ? "#141210" : "#F1C27F"))
            : (Theme.graphite || monochrome)
            ? (Theme.dark ? "#17191D" : "#CFD4DC")
            : (Theme.dark ? Qt.darker(seedColor, 2.55) : Qt.darker(seedColor, 1.25))
        // Over a picture the screen is dark (its scrim), whatever the theme.
        readonly property color screenInk: root.showsPicture
            ? "#FFFFFF"
            : Theme.hive
            ? (Theme.dark ? "#FFDDB3" : "#2C1600")
            : ((Theme.graphite || monochrome) && !Theme.dark ? "#1E2025" : "#FFFFFF")
        // The theme's own accent for "charging" (no green), light on a dark
        // screen and dark on a light one, as the ink is.
        readonly property color screenAccent: (Theme.hive || Theme.graphite || monochrome) && !Theme.dark && !root.showsPicture
            ? Theme.primary : Theme.primaryOnDark
        // Graphite and Monochrome light screens use a light grey well instead of dark glass.
        readonly property bool lightScreen: (Theme.graphite || monochrome) && !Theme.dark && !root.showsPicture
        readonly property real screenCornerTl: Math.max(2, rTl - bezel)
        readonly property real screenCornerTr: Math.max(2, rTr - bezel)
        readonly property real screenCornerBr: Math.max(2, rBr - bezel)
        readonly property real screenCornerBl: Math.max(2, rBl - bezel)
        readonly property string cutoutSvg: {
            const s = root.screenData
            if (!s) return ""
            if (s.cutout_path && s.cutout_path.length > 0) {
                // A path of plain boxes is a camera hole drawn as its bounds:
                // draw it like the boxes the phone reports (#1273).
                const boxes = root.cutoutPathBoxes(s.cutout_path)
                if (boxes)
                    return root.cutoutsToSvgPath(boxes, innerW, innerH, bezel, bezel)
                return root.scaleSvgPath(s.cutout_path, innerW, innerH, bezel, bezel)
            }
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
            opacity: root.online && !Theme.hiveAmoled ? (Theme.dark ? 0.24 : 0.18) : 0.0
            visible: opacity > 0
            Behavior on opacity {
                enabled: root.animate
                NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
            }
        }

        Shape {
            id: phoneShape
            anchors.fill: parent
            layer.enabled: Theme.shapeLayers
            layer.smooth: true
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
                        phoneArt.screenCornerTl, phoneArt.screenCornerTr,
                        phoneArt.screenCornerBr, phoneArt.screenCornerBl
                    )
                }
            }

        }

        // Hive: the comb on the phone's screen, in step with the app's
        // (resting while a picture covers it).
        HiveBackdrop {
            visible: Theme.hive && wallpaperLayer.coverage < 1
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

        // The picture on the screen, in the screen's own corners. Two images
        // take turns: the next one loads behind and fades in once it's
        // ready, while the one before fades out (opacity only).
        Item {
            id: wallpaperLayer
            x: phoneArt.bezel
            y: phoneArt.bezel
            width: phoneArt.innerW
            height: phoneArt.innerH

            // Without shaders nothing cuts it to the screen's shape.
            readonly property bool wanted: Theme.shaders && root.picture.length > 0
            // Which image is in front; the other one loads the next picture.
            property bool frontIsA: true
            readonly property Image front: frontIsA ? picA : picB
            readonly property Image back: frontIsA ? picB : picA
            // A picture is showing, or fading in (or not yet halfway out):
            // the screen is dark under it.
            readonly property bool covered: wanted ? front.status === Image.Ready : coverage > 0.5
            // How much of the screen the pictures cover right now.
            readonly property real coverage: Math.max(picA.opacity, picB.opacity)
            readonly property bool fades: root.animate && !Theme.reduceMotion && !Theme.opening
            // Read this large, not whole: a wallpaper has the phone's own
            // pixels, and this one is 160 high. It covers a square of this
            // side, so it's sharp on every shape of screen and up to 225 %.
            readonly property size readSize: Qt.size(360, 360)

            visible: coverage > 0
            // The pictures aren't cached, so a change of display scale
            // reloads them and they're Loading for a moment: the layer and
            // the mask's stay on through that (see LayerGate).
            LayerGate {
                id: wallpaperGate
                wanted: wallpaperLayer.visible && wallpaperLayer.width > 0 && wallpaperLayer.height > 0
            }
            layer.enabled: wallpaperGate.on
            layer.smooth: true
            layer.effect: MultiEffect {
                maskEnabled: true
                maskSource: screenMask
                maskThresholdMin: 0.5
                maskSpreadAtMin: 1.0
            }

            // Puts the picture asked for in front: at once when it's the
            // one there, else once it has loaded behind.
            function show() {
                if (!wanted || front.url === root.picture)
                    return
                if (back.url === root.picture && back.status === Image.Ready) {
                    frontIsA = !frontIsA
                    return
                }
                back.url = root.picture
            }
            function backReady(image) {
                if (image === back && image.status === Image.Ready && image.url === root.picture)
                    frontIsA = !frontIsA
            }
            Connections {
                target: root
                function onPictureChanged() { wallpaperLayer.show() }
            }
            Component.onCompleted: show()

            Image {
                id: picA
                property string url: ""
                anchors.fill: parent
                source: url
                sourceSize: wallpaperLayer.readSize
                asynchronous: true
                cache: false
                fillMode: Image.PreserveAspectCrop
                smooth: true
                mipmap: true
                opacity: wallpaperLayer.wanted && wallpaperLayer.frontIsA && status === Image.Ready ? 1 : 0
                Behavior on opacity {
                    enabled: wallpaperLayer.fades
                    NumberAnimation { duration: Theme.fadeNormal * 2; easing.type: Easing.InOutQuad }
                }
                onStatusChanged: wallpaperLayer.backReady(picA)
            }
            Image {
                id: picB
                property string url: ""
                anchors.fill: parent
                source: url
                sourceSize: wallpaperLayer.readSize
                asynchronous: true
                cache: false
                fillMode: Image.PreserveAspectCrop
                smooth: true
                mipmap: true
                opacity: wallpaperLayer.wanted && !wallpaperLayer.frontIsA && status === Image.Ready ? 1 : 0
                Behavior on opacity {
                    enabled: wallpaperLayer.fades
                    NumberAnimation { duration: Theme.fadeNormal * 2; easing.type: Easing.InOutQuad }
                }
                onStatusChanged: wallpaperLayer.backReady(picB)
            }

            // A soft dark scrim, darkest behind the status bar and the gesture
            // pill, so the ring, its percentage and the pill under it read in
            // light and dark themes alike.
            Rectangle {
                id: wallpaperScrim
                anchors.fill: parent
                opacity: wallpaperLayer.coverage
                gradient: Gradient {
                    GradientStop { position: 0.0; color: Qt.rgba(0, 0, 0, 0.46) }
                    GradientStop { position: 0.22; color: Qt.rgba(0, 0, 0, 0.30) }
                    GradientStop { position: 0.5; color: Qt.rgba(0, 0, 0, 0.34) }
                    GradientStop { position: 1.0; color: Qt.rgba(0, 0, 0, 0.50) }
                }
            }
        }

        // The screen's shape, for the picture's corners.
        Shape {
            id: screenMask
            x: wallpaperLayer.x
            y: wallpaperLayer.y
            width: wallpaperLayer.width
            height: wallpaperLayer.height
            visible: false
            layer.enabled: wallpaperGate.on
            layer.smooth: true
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: -1
                fillColor: "white"
                PathSvg {
                    path: root.roundedRectSvg(
                        0, 0, screenMask.width, screenMask.height,
                        phoneArt.screenCornerTl, phoneArt.screenCornerTr,
                        phoneArt.screenCornerBr, phoneArt.screenCornerBl
                    )
                }
            }
        }

        // 3. Measured front camera cutout (SVG path or bounding rects; empty when plain/unknown).
        Shape {
            anchors.fill: parent
            layer.enabled: Theme.shapeLayers
            layer.smooth: true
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
        // Its icons sit on the camera's centre line, as a phone's do (#618,
        // #1273). A camera close to the screen's top edge leaves less than
        // half the bar's height above that line: the icons shrink to fit
        // there (down to `minScale`) instead of the bar dropping below it.
        Item {
            id: miniStatusBar
            readonly property real topGap: 1
            readonly property real minScale: 0.6
            readonly property real iconScale: Math.max(minScale, Math.min(1,
                (phoneArt.cameraCenterY - phoneArt.bezel - topGap) / (height / 2)))
            // The line the icons are centred on.
            readonly property real centerY: Math.max(phoneArt.cameraCenterY,
                phoneArt.bezel + topGap + iconScale * height / 2)
            x: phoneArt.bezel + 5
            y: centerY - height / 2
            width: phoneArt.innerW - 10
            height: 9
            visible: root.online

            // Left of punch-hole: 4 crisp cellular signal bars + compact 5G/LTE tag
            Row {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                spacing: 1.5
                visible: root.cellBars >= 0
                transformOrigin: Item.Left
                scale: miniStatusBar.iconScale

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
                transformOrigin: Item.Right
                scale: miniStatusBar.iconScale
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
                ? (phoneArt.lightScreen ? Theme.error : Theme.errorOnDark)
                : (root.charging ? phoneArt.screenAccent : phoneArt.screenInk)

            Txt {
                visible: !inPhoneBatteryWidget.ringFits
                anchors.horizontalCenter: parent.horizontalCenter
                size: 8
                weight: Font.Bold
                color: inPhoneBatteryWidget.ringAccentColor
                text: Format.percent(root.battery)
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
                    color: Qt.rgba(0, 0, 0, phoneArt.lightScreen ? 0.10 : 0.28)
                    border.width: 0.75
                    border.color: Qt.rgba(1, 1, 1, 0.16)
                }

                Shape {
                    anchors.fill: parent
                    layer.enabled: Theme.shapeLayers
                    layer.smooth: true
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
                        text: Format.percent(root.battery)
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
                color: Qt.rgba(0, 0, 0, phoneArt.lightScreen ? 0.10 : 0.26)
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
