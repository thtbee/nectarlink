// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Gate A (docs: tools/icons-gate/README.md): renders every cell of the icon
// sharpness matrix at the display scale this run has (QT_SCALE_FACTOR) and
// saves each one as a PNG for gate_a.py to measure. Not one of the app's
// tests: gate_a.py writes the GateConfig singleton it reads and runs it.
Item {
    id: root
    width: 640
    height: 480

    // Today's Lucide paths for the gate's icons (candidate a), as the app
    // drew them before Material Symbols.
    readonly property var lucide: ({
        "home": "M3 10a2 2 0 0 1 .71-1.53l7-6a2 2 0 0 1 2.58 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 21v-6a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v6",
        "messages": "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2zM8 8.5h8M8 12.5h5",
        "apps": "M4.5 3h4A1.5 1.5 0 0 1 10 4.5v4A1.5 1.5 0 0 1 8.5 10h-4A1.5 1.5 0 0 1 3 8.5v-4A1.5 1.5 0 0 1 4.5 3zM15.5 3h4A1.5 1.5 0 0 1 21 4.5v4a1.5 1.5 0 0 1-1.5 1.5h-4A1.5 1.5 0 0 1 14 8.5v-4A1.5 1.5 0 0 1 15.5 3zM4.5 14h4a1.5 1.5 0 0 1 1.5 1.5v4A1.5 1.5 0 0 1 8.5 21h-4A1.5 1.5 0 0 1 3 19.5v-4A1.5 1.5 0 0 1 4.5 14zM15.5 14h4a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1-1.5 1.5h-4a1.5 1.5 0 0 1-1.5-1.5v-4a1.5 1.5 0 0 1 1.5-1.5z",
        "settings": "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM9.67 4.14a2.34 2.34 0 0 1 4.66 0 2.34 2.34 0 0 0 3.32 1.91 2.34 2.34 0 0 1 2.33 4.03 2.34 2.34 0 0 0 0 3.84 2.34 2.34 0 0 1-2.33 4.03 2.34 2.34 0 0 0-3.32 1.91 2.34 2.34 0 0 1-4.66 0 2.34 2.34 0 0 0-3.32-1.91 2.34 2.34 0 0 1-2.33-4.03 2.34 2.34 0 0 0 0-3.84 2.34 2.34 0 0 1 2.33-4.03 2.34 2.34 0 0 0 3.32-1.91z",
        "clipboard": "M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2",
        "folder": "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2z",
        "bell": "M10.27 21a2 2 0 0 0 3.46 0M3.26 15.33A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.67C19.41 13.96 18 12.5 18 8A6 6 0 0 0 6 8c0 4.5-1.41 5.96-2.74 7.33z",
        "phone": "M7.5 2h9A2.5 2.5 0 0 1 19 4.5v15a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 5 19.5v-15A2.5 2.5 0 0 1 7.5 2zM10 18.5h4",
        "chevronRight": "M9 18l6-6-6-6",
        "plus": "M12 5v14M5 12h14",
        "skipNext": "M6.03 4.29A2 2 0 0 0 3 6v12a2 2 0 0 0 3.03 1.72l10-6a2 2 0 0 0 0-3.44zM20 5v14",
        "close": "M18 6L6 18M6 6l12 12"
    })
    readonly property var icons: ["home", "messages", "apps", "settings", "clipboard", "folder", "bell",
        "phone", "chevronRight", "plus", "skipNext", "close"]
    readonly property var sizes: [16, 20, 24]
    readonly property var themes: [
        { name: "light", surface: "#FEF7FF", ink: "#1D1B20", grade: 0 },
        { name: "dark", surface: "#141218", ink: "#E6E0E9", grade: -25 }
    ]

    FontLoader { id: subsetFont; source: GateConfig.subset }
    Repeater {
        model: GateConfig.statics
        delegate: Item { FontLoader { source: modelData.url } }
    }

    // One cell: the icon on its surface, with 4 px around it.
    Component {
        id: cellComponent
        Rectangle {
            id: cell
            property string candidate
            property string icon
            property int size
            property var theme
            property bool filled: false
            property bool mirrored: false
            property real grade: theme.grade
            width: size + 8
            height: size + 8
            color: theme.surface
            LayoutMirroring.enabled: mirrored
            LayoutMirroring.childrenInherit: true

            // a: today's renderer, a scaled Shape stroking the Lucide path.
            StrokeIcon {
                visible: cell.candidate === "a"
                x: 4; y: 4
                width: cell.size; height: cell.size
                path: root.lucide[cell.icon] || ""
                color: cell.theme.ink
            }
            // b: the new Icon, the variable font drawn natively.
            Icon {
                visible: cell.candidate === "b"
                x: 4; y: 4
                size: cell.size
                name: Icons[cell.icon]
                // The glyph, not the stroke drawing these names now draw.
                strokePath: ""
                filled: cell.filled
                grade: cell.grade
                color: cell.theme.ink
            }
            // c: a hinted static instance of the font (opsz 20 or 24).
            Text {
                visible: cell.candidate === "c"
                x: 4
                width: cell.size
                horizontalAlignment: Text.AlignHCenter
                anchors.baseline: cell.top
                anchors.baselineOffset: 4 + cell.size
                text: Icons[cell.icon]
                color: cell.theme.ink
                font.family: root.staticFamily(cell.size, cell.filled)
                font.pixelSize: cell.size
                font.hintingPreference: Font.PreferFullHinting
                renderType: Text.NativeRendering
            }
        }
    }

    function staticFamily(size, filled) {
        const opsz = size >= 24 ? 24 : 20
        for (let i = 0; i < GateConfig.statics.length; i++) {
            const s = GateConfig.statics[i]
            if (s.opsz === opsz && s.fill === (filled ? 1 : 0))
                return s.family
        }
        return ""
    }

    TestCase {
        name: "GateA"
        when: windowShown

        function shoot(props, file) {
            const cell = cellComponent.createObject(root, props)
            verify(cell !== null)
            waitForRendering(cell)
            const image = grabImage(cell)
            verify(image.save(GateConfig.outDir + "/" + file), "saved " + file)
            cell.destroy()
        }

        function test_render_the_matrix() {
            tryVerify(() => subsetFont.status === FontLoader.Ready, 5000, "the icon font loads")
            const candidates = GateConfig.statics.length > 0 ? ["a", "b", "c"] : ["a", "b"]
            for (const theme of root.themes) {
                for (const icon of root.icons) {
                    for (const size of root.sizes) {
                        for (const candidate of candidates) {
                            shoot({ candidate: candidate, icon: icon, size: size, theme: theme },
                                  `${theme.name}-${candidate}-${icon}-${size}.png`)
                        }
                        // FILL and GRAD must visibly apply (b only).
                        shoot({ candidate: "b", icon: icon, size: size, theme: theme, filled: true },
                              `${theme.name}-bfill-${icon}-${size}.png`)
                        if (theme.name === "dark")
                            shoot({ candidate: "b", icon: icon, size: size, theme: theme, grade: 0 },
                                  `${theme.name}-bgrade0-${icon}-${size}.png`)
                    }
                }
                // A one-way glyph flipped for right-to-left layouts stays sharp.
                for (const size of root.sizes)
                    shoot({ candidate: "b", icon: "chevronRight", size: size, theme: theme, mirrored: true },
                          `${theme.name}-brtl-chevronRight-${size}.png`)
            }
        }
    }
}
