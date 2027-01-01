// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Where the system gives a window its size (a tile, a maximized window), the windows
// with a picture keep it (#1867): one that takes the picture's shape there leaves
// the rest of its place empty. Floating, they take the shape.
Item {
    id: root
    width: 200
    height: 200

    Component {
        id: mirrorComponent
        MirrorWindow { mirrorKey: "test" }
    }
    Component {
        id: cameraComponent
        CameraWindow {}
    }
    Component {
        id: pcComponent
        PcScreenWindow { mirrorKey: "test" }
    }

    TestCase {
        name: "TiledWindows"
        when: windowShown

        property string windowsBefore: ""
        readonly property size tile: Qt.size(908, 1038)
        property var win: null

        function initTestCase() { windowsBefore = Mirror.windows }
        function init() {
            Webcam.reset()
            Webcam.place = "{}"
            Webcam.lastPlace = null
            Mirror.savedGeometry = null
            AppController.hyprlandSizes = []
            AppController.hyprlandSizesFrom = []
        }
        function cleanup() {
            AppController.onHyprland = false
            AppController.onNiri = false
            AppController.niriFloatingForTest = null
            Mirror.windows = windowsBefore
        }

        function view(item) {
            if (item.windowTiled !== undefined)
                return item
            for (const child of item.children) {
                const found = view(child)
                if (found)
                    return found
            }
            return null
        }
        // What the compositor gives the window, without asking it.
        function give(size) {
            win.width = size.width
            win.height = size.height
        }
        function has(size) { return win.width === size.width && win.height === size.height }
        // The picture fills the window, but for the strip a bar has to itself.
        function fits(shape) {
            const strip = win.strip || 0
            return Math.abs(win.width / (win.height - strip) / shape - 1) < 0.03
        }
        function open(kind) {
            if (kind === "app") {
                const app = JSON.parse(windowsBefore)[0]
                Mirror.windows = JSON.stringify([Object.assign(app, { app: true, pkg: "com.maps", title: "Maps",
                                                                      savedWidth: 420, savedHeight: 800 })])
            } else if (kind === "pc") {
                Mirror.windows = JSON.stringify([{ key: "test", device: "pc", session: 0, name: "Studio", phase: "showing",
                                                   online: true, app: false, savedX: null, savedY: null, savedWidth: 0,
                                                   savedHeight: 0, pc: { screens: [] } }])
            }
            win = createTemporaryObject(kind === "camera" ? cameraComponent : kind === "pc" ? pcComponent
                                                                                             : mirrorComponent, root)
            verify(win)
        }
        function windows_data() {
            return [{ tag: "mirror", upright: Qt.size(1080, 2340), turned: Qt.size(2340, 1080) },
                    { tag: "app", upright: Qt.size(1080, 2340), turned: Qt.size(2340, 1080) },
                    { tag: "camera", upright: Qt.size(720, 1280), turned: Qt.size(1280, 720) },
                    { tag: "pc", upright: Qt.size(1600, 1200), turned: Qt.size(1920, 1080) }]
        }
        // Past the timers that give a window its picture's shape (300 ms at most).
        function settle() { wait(450) }

        function test_a_tile_keeps_its_size_data() { return windows_data() }
        function test_a_tile_keeps_its_size(data) {
            open(data.tag)
            view(win.contentItem).tiled = true
            give(tile)
            view(win.contentItem).frameSize = data.upright
            settle()
            verify(has(tile), "the first picture: " + win.width + "x" + win.height)
            view(win.contentItem).frameSize = data.turned
            settle()
            verify(has(tile), "turned: " + win.width + "x" + win.height)
            const wide = Qt.size(1896, 1038)
            give(wide)
            settle()
            verify(has(wide), "another tile: " + win.width + "x" + win.height)
            compare(Mirror.savedGeometry, null, "a tile isn't a size to open at again")
            compare(Webcam.lastPlace, null)
            if (data.tag === "app") {
                verify(Math.abs(Mirror.lastResize.width - wide.width) < 60, "the app takes the tile's size")
                return
            }
            // Floating again, it takes the picture's shape.
            view(win.contentItem).tiled = false
            give(Qt.size(900, 700))
            tryVerify(() => fits(data.turned.width / data.turned.height), 2000)
        }

        // How the camera's picture is turned and kept on top is the user's, in a tile too. Its
        // place and size there aren't: the last ones it had by itself stay.
        function test_a_tile_keeps_the_cameras_turn_and_on_top_data() {
            return [{ tag: "tiled", place: { x: 40, y: 30, width: 400, height: 225, onTop: true, turn: 0 } },
                    { tag: "niri", place: { x: 40, y: 30, width: 400, height: 225, onTop: true, turn: 0 } },
                    { tag: "hyprland", place: { x: 40, y: 30, width: 400, height: 225, onTop: true, turn: 0 } },
                    { tag: "never by itself", place: {} }]
        }
        function test_a_tile_keeps_the_cameras_turn_and_on_top(data) {
            AppController.onNiri = data.tag === "niri"
            AppController.onHyprland = data.tag === "hyprland"
            Webcam.place = JSON.stringify(data.place)
            open("camera")
            view(win.contentItem).tiled = data.tag === "tiled" || data.tag === "never by itself"
            give(tile)
            tryVerify(() => win.placed)
            settle()
            win.turnPicture()
            win.onTop = false
            settle()
            verify(has(tile))
            const saved = Webcam.lastPlace
            compare(saved.turn, 90)
            compare(saved.onTop, false)
            compare(saved.width, data.place.width || 0, "not the tile's size")
            compare(saved.height, data.place.height || 0)
            compare(saved.x, data.place.x || 0)
            compare(saved.y, data.place.y || 0)
        }

        // Niri says of no window that it's tiled: the size it has isn't the one it asked for.
        function test_niri_data() { return windows_data() }
        function test_niri(data) {
            AppController.onNiri = true
            open(data.tag)
            give(tile)
            view(win.contentItem).frameSize = data.upright
            settle()
            view(win.contentItem).frameSize = data.turned
            settle()
            verify(has(tile), win.width + "x" + win.height)
        }

        // Niri says which windows float. One that does is the user's to resize: the picture's
        // shape follows, and the size is kept. In a tile again, it's niri's.
        function test_niri_floating_data() { return windows_data().filter(w => w.tag !== "app") }
        function test_niri_floating(data) {
            AppController.onNiri = true
            AppController.niriFloatingForTest = true
            open(data.tag)
            view(win.contentItem).frameSize = data.upright
            tryVerify(() => fits(data.upright.width / data.upright.height), 2000)
            settle()
            Mirror.savedGeometry = null
            Webcam.lastPlace = null
            // By hand, wider than the picture.
            give(Qt.size(900, 700))
            tryVerify(() => fits(data.upright.width / data.upright.height), 2000, win.width + "x" + win.height)
            settle()
            const saved = data.tag === "camera" ? Webcam.lastPlace : Mirror.savedGeometry
            verify(saved !== null, "the size is kept")
            compare(saved.width, win.width)
            compare(saved.height, win.height)
            // The phone turns: the window with it.
            view(win.contentItem).frameSize = data.turned
            tryVerify(() => fits(data.turned.width / data.turned.height), 2000)
            settle()
            AppController.niriFloatingForTest = false
            give(tile)
            settle()
            verify(has(tile), "tiled: " + win.width + "x" + win.height)
            view(win.contentItem).frameSize = data.upright
            settle()
            verify(has(tile), "tiled, turned: " + win.width + "x" + win.height)
        }

        // On Hyprland the window never resizes itself, not even a floating one: Hyprland is
        // asked, and does it while the window floats.
        function test_hyprland_data() { return windows_data().filter(w => w.tag !== "app") }
        function test_hyprland(data) {
            AppController.onHyprland = true
            open(data.tag)
            give(tile)
            view(win.contentItem).frameSize = data.upright
            settle()
            verify(has(tile), "tiled: " + win.width + "x" + win.height)
            view(win.contentItem).frameSize = data.turned
            settle()
            verify(has(tile), "turned: " + win.width + "x" + win.height)
            verify(AppController.hyprlandSizes.length > 0)
            const from = AppController.hyprlandSizesFrom[AppController.hyprlandSizesFrom.length - 1]
            verify(from.width === tile.width && from.height === tile.height, "which window asks")
            // It floats now, so Hyprland does what's asked.
            give(AppController.hyprlandSizes[AppController.hyprlandSizes.length - 1])
            verify(fits(data.turned.width / data.turned.height), win.width + "x" + win.height)
            settle()
            const asked = AppController.hyprlandSizes.length
            settle()
            compare(AppController.hyprlandSizes.length, asked, "it has its size, and asks no more")
        }

        // Everywhere else a floating window takes the shape by itself.
        function test_floating_takes_the_pictures_shape_data() { return windows_data().filter(w => w.tag !== "app") }
        function test_floating_takes_the_pictures_shape(data) {
            open(data.tag)
            view(win.contentItem).frameSize = data.upright
            tryVerify(() => fits(data.upright.width / data.upright.height), 2000)
            view(win.contentItem).frameSize = data.turned
            tryVerify(() => fits(data.turned.width / data.turned.height), 2000)
            compare(AppController.hyprlandSizes.length, 0)
        }
    }
}
