// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The mirror window's toolbar layouts (#729): every button in a row, a side
// bar down the window's edge, or a compact row with the rest behind More.
// Back, Home and Recent apps stay in their own pill in each.
Item {
    id: root
    width: 200
    height: 200

    MirrorWindow {
        id: mirror
        mirrorKey: "test"
    }

    TestCase {
        name: "MirrorWindow"
        when: windowShown

        function find(item, pred) {
            if (!item)
                return null
            if (pred(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; ++i) {
                const found = find(kids[i], pred)
                if (found)
                    return found
            }
            return null
        }
        function button(label) {
            return find(mirror.contentItem, (i) => i.label === label && i.clicked !== undefined)
        }
        function menuRow(text) {
            return find(mirror.contentItem, (i) => i.isMenuRow === true && i.text === text)
        }
        function menu() {
            return find(mirror.contentItem, (i) => i.withActions !== undefined && i.opened !== undefined)
        }
        function video() {
            return find(mirror.contentItem, (i) => i.stream === "test" && i.frosted === false)
        }
        // The toolbar: the rectangle that holds the copy button.
        function toolbar() {
            let p = button("Copy screenshot (Ctrl+Shift+C)")
            while (p && p.radius !== 20)
                p = p.parent
            return p
        }
        function navPill() {
            let p = button("Recent apps")
            while (p && p.radius !== 20)
                p = p.parent
            return p
        }

        function initTestCase() {
            // A picture of a new size: the window takes the phone's shape.
            video().frameSize = Qt.size(1080, 2399)
            tryVerify(() => mirror.sized)
            wait(50)
        }

        function init() {
            Preferences.mirrorToolbarOutside = false
            Preferences.mirrorToolbarLeft = false
            Preferences.mirrorToolbarBottom = false
            Preferences.mirrorToolbarLayout = "top"
            Mirror.presses = []
            mirror.height = 860
            // The phone's screen takes its shape again a moment after a resize.
            wait(400)
        }

        // Key mapping (#739) is offered only where the phone holds several fingers.
        function withKeyMapping(state, test) {
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            info.keyMapping = true
            Mirror.windows = JSON.stringify([info])
            Keymap.reset()
            if (state)
                Keymap.stateJson = JSON.stringify(state)
            Keymap.revision += 1
            try {
                test()
            } finally {
                const m = menu()
                if (m.opened)
                    m.close(false)
                mirror.keymapWarningOpen = false
                Mirror.windows = windows
                Keymap.reset()
            }
        }
        function gameState(orientation, warned) {
            return { file: "game.json", name: "Game", app: "", orientation: orientation, on: false,
                     switchKey: "Backquote", switchLabel: "`", items: [], warned: warned,
                     profiles: [{ file: "game.json", name: "Game", app: "" }] }
        }

        // Keep on top only adds the hint (#1613). Windows takes the title bar,
        // its buttons and the place to drag from off a window whose flags are
        // anything but a bare Qt.Window unless they are named, so they are.
        // Pinned to the taskbar, a window opens itself again, not NectarLink:
        // the phone's screen (#1829) as an app's window does (#465).
        function test_the_taskbar_knows_how_to_open_this_window_again() {
            const windows = Mirror.windows
            const screen = { command: "nl --task open-screen:phone", icon: "a.ico,0", appId: "Nectarlink.Screen.phone",
                             name: "Pixel's screen", picture: "file:///a.png" }
            compare(video().windowRelaunch, "", "where there are no pins")
            compare(video().windowAppId, "")
            try {
                const info = JSON.parse(windows)[0]
                info.device = "phoneid-long"
                Mirror.relaunches = { "phoneid-long/#screen": JSON.stringify(screen),
                                      "phoneid-long/com.maps": JSON.stringify({ command: "nl --task open-app", icon: "" }) }
                Mirror.windows = JSON.stringify([info])
                compare(JSON.parse(video().windowRelaunch), screen)
                compare(video().windowAppId, "Nectarlink.Screen.phone")
                compare(video().windowIcon, "file:///a.png")

                Mirror.windows = JSON.stringify([Object.assign({}, info, { app: true, pkg: "com.maps", appKey: "com.maps",
                                                                           title: "@Maps", icon: "file:///maps.png" })])
                compare(JSON.parse(video().windowRelaunch).name, "Maps")
                compare(video().windowAppId, "Nectarlink.App.phoneid-.com.maps")
                compare(video().windowIcon, "file:///maps.png")
            } finally {
                Mirror.windows = windows
                Mirror.relaunches = ({})
            }
        }

        function test_keep_on_top_keeps_the_title_bar() {
            const framed = Qt.Window | Qt.WindowTitleHint | Qt.WindowSystemMenuHint
                | Qt.WindowMinMaxButtonsHint | Qt.WindowCloseButtonHint
            compare(mirror.flags, framed)
            verify(!mirror.staysOnTop)
            try {
                button("Keep on top").clicked()
                verify(mirror.staysOnTop)
                compare(mirror.flags, framed | Qt.WindowStaysOnTopHint)
                verify(!(mirror.flags & Qt.FramelessWindowHint))
                verify(!(mirror.flags & Qt.CustomizeWindowHint))
                verify(button("Don't keep on top") !== null)
                button("Don't keep on top").clicked()
                verify(!mirror.staysOnTop)
                compare(mirror.flags, framed)
            } finally {
                if (mirror.staysOnTop)
                    mirror.toggleStayOnTop()
            }
        }

        function test_keys_button_needs_a_phone_that_holds_several_fingers() {
            verify(!button("Key mapping").visible)
            withKeyMapping(null, () => {
                verify(button("Key mapping").visible)
                button("Key mapping").clicked()
                verify(menu().opened)
                verify(menu().keysMenu)
                verify(menuRow("Use key mapping (`)").visible)
                verify(menuRow("New profile").visible)
                // No profile yet: nothing to edit, export or delete.
                verify(!menuRow("Edit").visible)
                verify(!menuRow("Export…").visible)
                // The layouts aren't in this menu.
                compare(menuRow("Top bar"), null)
            })
            verify(!button("Key mapping").visible)
        }

        function test_a_profile_shows_in_the_menu_and_can_be_picked() {
            withKeyMapping(gameState("portrait", true), () => {
                button("Key mapping").clicked()
                const row = menuRow("Game")
                verify(row.visible)
                verify(row.checked)
                verify(menuRow("Edit").visible)
                row.triggered()
                verify(Keymap.calls.indexOf("select game.json") >= 0)
            })
        }

        function test_first_use_warns_once() {
            withKeyMapping(gameState("portrait", false), () => {
                mirror.toggleMapping()
                verify(mirror.keymapWarningOpen)
                compare(Keymap.calls.indexOf("on"), -1)
                const ok = find(mirror.contentItem, (i) => i.text === "OK" && i.clicked !== undefined && i.visible)
                ok.clicked()
                verify(!mirror.keymapWarningOpen)
                verify(Keymap.calls.indexOf("warned") >= 0)
                verify(mirror.mappingOn)
                compare(mirror.localNotice, "Key mapping on: Game")
                mirror.toggleMapping()
                verify(!mirror.mappingOn)
                compare(mirror.localNotice, "Key mapping off")
            })
        }

        function enterQuestion() {
            return find(mirror.contentItem, (i) => i.objectName === "mirrorEnterQuestion")
        }
        // Enter in the window, and the phone's word that the text stands by a Send button.
        function enterBySend(modifiers) {
            pressEnter(modifiers)
            Mirror.enterBySend("test")
        }
        // Keys go to the window in front; the Enter itself does what it always does.
        function pressEnter(modifiers) {
            mirror.requestActivate()
            tryVerify(() => mirror.active)
            video().forceActiveFocus()
            tryVerify(() => video().activeFocus)
            Mirror.presses = []
            keyClick(Qt.Key_Return, modifiers || Qt.NoModifier)
            compare(Mirror.presses, [Preferences.enterSends ? "send" : "enter"])
        }
        function askAgain() {
            enterQuestion().open = false
            enterQuestion().enterAt = 0
            Preferences.enterSends = false
            Preferences.enterSendsAsked = false
        }

        function test_enter_beside_a_send_button_asks_once() {
            askAgain()
            const card = enterQuestion()
            enterBySend()
            verify(card.visible)
            verify(video().activeFocus, "typing goes on")
            verify(Preferences.enterSendsAsked)
            verify(!Preferences.enterSends)
            find(card, (i) => i.objectName === "mirrorEnterNewLine").clicked()
            verify(!card.visible)
            verify(!Preferences.enterSends)
            verify(video().activeFocus)
            enterBySend()
            verify(!card.visible)
        }

        function test_yes_makes_enter_send() {
            askAgain()
            enterBySend()
            verify(enterQuestion().visible)
            find(enterQuestion(), (i) => i.objectName === "mirrorEnterSends").clicked()
            verify(!enterQuestion().visible)
            verify(Preferences.enterSends)
            pressEnter()
            askAgain()
        }

        function test_enter_isnt_asked_about_for_nothing() {
            const card = enterQuestion()
            // Another window's, one nobody pressed here, and one with Shift.
            askAgain()
            pressEnter()
            Mirror.enterBySend("other")
            verify(!card.visible)
            askAgain()
            Mirror.enterBySend("test")
            verify(!card.visible)
            enterBySend(Qt.ShiftModifier)
            verify(!card.visible)
            verify(!Preferences.enterSendsAsked)
            // Changed by hand before.
            Preferences.enterSendsAsked = true
            enterBySend()
            verify(!card.visible)
            askAgain()
        }

        function test_a_landscape_mapping_waits_for_landscape() {
            withKeyMapping(gameState("landscape", true), () => {
                mirror.toggleMapping()
                verify(!mirror.mappingOn)
                compare(mirror.localNotice, "This mapping is for landscape")
            })
        }

        function test_editing_hides_the_toolbar_and_cancel_comes_back() {
            withKeyMapping(gameState("portrait", true), () => {
                mirror.startEditingKeys()
                verify(mirror.editingKeys)
                verify(!toolbar().visible)
                const editor = find(mirror.contentItem, (i) => typeof i.profileJson === "function")
                verify(editor.visible)
                editor.cancelled()
                verify(!mirror.editingKeys)
                verify(toolbar().visible)
            })
        }

        function test_file_drop_requires_an_online_and_showing_mirror() {
            const target = find(mirror.contentItem, i => typeof i.localUrls === "function")
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            try {
                verify(target.enabled)
                info.online = false
                Mirror.windows = JSON.stringify([info])
                verify(!target.enabled)
                info.online = true
                info.phase = "ended"
                Mirror.windows = JSON.stringify([info])
                verify(!target.enabled)
            } finally {
                Mirror.windows = windows
            }
        }

        // An iPhone's screen is only watched: no HarmonyOS, no Assist, no HDC,
        // and nothing that needs control or keeps its screen on.
        function test_an_iphones_screen_is_only_watched() {
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            const hint = find(mirror.contentItem, i => i.objectName === "mirrorHintText")
            const notify = find(mirror.contentItem, i => i.objectName === "mirrorNotifyPhone")
            const says = part => find(mirror.contentItem, i => typeof i.text === "string" && i.text.indexOf(part) >= 0)
            try {
                info.canControl = false
                info.inputBlocked = true
                info.iphone = true
                info.canStayAwake = false
                Mirror.windows = JSON.stringify([info])
                Mirror.controlRequests = []
                wait(20)
                verify(hint.parent.visible)
                compare(hint.text, "You can watch an iPhone's screen here, but not control it.")
                verify(!notify.visible)
                verify(!button("Lock phone").shown)
                verify(!button("Keep phone awake while mirroring").shown)
                mouseClick(video(), video().width / 2, video().height / 3)
                compare(Mirror.presses, [])
                compare(Mirror.controlRequests, [])

                info.phase = "asking"
                Mirror.windows = JSON.stringify([info])
                wait(20)
                verify(says("choose to share the screen."), "where to allow it")
                verify(!says("Tap the notification"))
            } finally {
                Mirror.windows = windows
            }
        }

        // A HarmonyOS 5+ phone can't take the PC's taps (#541): the banner
        // says why, and nothing asks the phone to turn control on.
        function test_a_phone_that_cant_take_input_says_so() {
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            const hint = find(mirror.contentItem, i => i.objectName === "mirrorHintText")
            const notify = find(mirror.contentItem, i => i.objectName === "mirrorNotifyPhone")
            const v = video()
            try {
                info.canControl = false
                Mirror.windows = JSON.stringify([info])
                Mirror.controlRequests = []
                wait(20)
                verify(hint.parent.visible, "the banner shows without control")
                verify(hint.text.indexOf("turn on Assist") >= 0)
                verify(notify.visible)
                verify(!button("Lock phone").shown, "no buttons that need control")
                mouseClick(v, v.width / 2, v.height / 3)
                compare(Mirror.controlRequests, ["test"], "a click asks the phone")

                info.inputBlocked = true
                Mirror.windows = JSON.stringify([info])
                Mirror.controlRequests = []
                wait(20)
                compare(hint.text, "HarmonyOS only lets you view it here."
                        + " To control it, set up HDC in Settings › Control.")
                verify(!notify.visible, "nothing to notify")
                verify(hint.parent.visible)
                verify(!button("Lock phone").shown)
                // The rotate button is labelled for the other orientation, so only one of these exists.
                const turn = button("Turn the phone to landscape") || button("Turn the phone to portrait")
                verify(turn === null || !turn.shown, "no turning the phone without control")
                mouseClick(v, v.width / 2, v.height / 3)
                v.forceActiveFocus()
                keyClick(Qt.Key_A)
                compare(Mirror.controlRequests, [], "a click doesn't ask the phone")
                verify(hint.parent.visible, "the banner stays")
                const timer = findChild(hint.parent, "mirrorHintTimer")
                compare(timer.interval, 8000)
                timer.triggered()
                verify(!hint.parent.visible, "it doesn't stay over the picture")
                mouseClick(v, v.width / 2, v.height / 3)
                verify(hint.parent.visible, "a click brings it back")

                // Control that works anyway (Elevated) wins over the flag.
                info.canControl = true
                Mirror.windows = JSON.stringify([info])
                wait(20)
                verify(!hint.parent.visible)
                verify(button("Lock phone").shown)
                verify(button("Recent apps").visible)

                // Through HDC (#541): controlled, but HDC has no Recents key.
                info.hdc = true
                Mirror.windows = JSON.stringify([info])
                wait(20)
                verify(!hint.parent.visible)
                verify(button("Lock phone").shown)
                verify(!button("Recent apps").visible)
            } finally {
                Mirror.windows = windows
                Mirror.controlRequests = []
            }
        }

        function test_file_drop_accepts_only_copyable_file_urls() {
            const target = find(mirror.contentItem, i => typeof i.localUrls === "function")
            const urls = ["file:///a%20file.txt", "https://example.com/photo.jpg", "file:///another.txt"]
            compare(target.localUrls({ hasUrls: true, supportedActions: Qt.CopyAction | Qt.MoveAction, urls: urls }),
                    [urls[0], urls[2]])
            compare(target.localUrls({ hasUrls: true, supportedActions: Qt.MoveAction, urls: urls }), [])
            compare(target.localUrls({ hasUrls: false, supportedActions: Qt.CopyAction }), [])
        }

        function test_an_app_that_keeps_turning_back_stops_turning_the_window() {
            // #1040: the phone flipped an app's picture between portrait and
            // landscape several times a second, and each flip turned the
            // window and sent the phone another resize.
            mirror.lastTurn = 0
            mirror.quickTurns = 0
            const t = 1000000
            verify(mirror.followTurn(t))
            verify(mirror.followTurn(t + 500))
            verify(!mirror.followTurn(t + 800))
            verify(!mirror.followTurn(t + 1100))
            verify(!mirror.followTurn(t + 3000))
            // Settled for a while: an app that turns (#126) is followed again.
            verify(mirror.followTurn(t + 3000 + mirror.quickTurnMs))
            verify(mirror.followTurn(t + 3000 + 3 * mirror.quickTurnMs))
            mirror.lastTurn = 0
            mirror.quickTurns = 0
        }

        // D845: the toolbar opens the tray of the phone's files to drag out,
        // and the window takes no drop while one of them is dragged.
        function test_drag_out_button_opens_the_tray() {
            MirrorDrag.reset()
            const drag = button("Drag files to your PC")
            verify(drag && drag.visible)
            const tray = find(mirror.contentItem, i => i.mirrorKey === "test" && typeof i.dragOut === "function")
            verify(tray)
            drag.clicked()
            verify(tray.opened)
            verify(MirrorDrag.calls.indexOf("open:test") >= 0)
            drag.clicked()
            verify(!tray.opened)
            verify(MirrorDrag.calls.indexOf("close:test") >= 0)

            const target = find(mirror.contentItem, i => typeof i.localUrls === "function")
            verify(target.enabled)
            tray.dragging = true
            verify(!target.enabled, "a file dragged out isn't sent back to the phone")
            tray.dragging = false
            verify(target.enabled)
        }

        function test_compact_keeps_drag_out_behind_more() {
            Preferences.mirrorToolbarLayout = "compact"
            wait(20)
            verify(!button("Drag files to your PC").visible)
            button("More").clicked()
            const row = menuRow("Drag files to your PC")
            verify(row && row.visible)
            row.triggered()
            verify(!menu().opened)
            const tray = find(mirror.contentItem, i => i.mirrorKey === "test" && typeof i.dragOut === "function")
            verify(tray.opened)
            tray.close()
        }

        function test_top_bar_has_five_buttons_and_more_has_the_rest() {
            for (const name of ["Copy screenshot (Ctrl+Shift+C)", "Record video (Ctrl+R)", "Drag files to your PC",
                                "Enter fullscreen (F11)", "More"])
                verify(button(name).visible, name)
            verify(!button("Lock phone").visible)
            verify(!button("Save screenshot (Ctrl+S)").visible)
            verify(button("Recent apps").visible)
            const bar = toolbar()
            verify(bar.width > bar.height, "a row")
            verify(bar.height < 60, "one row")

            button("More").clicked()
            verify(menuRow("Lock phone").visible)
            verify(menuRow("Save screenshot (Ctrl+S)").visible)
            verify(menuRow("Keep on top").visible)
            verify(!menuRow("Drag files to your PC"), "not twice")
            menu().close(false)
        }

        function test_side_bar_shows_every_button() {
            Preferences.mirrorToolbarLayout = "side"
            wait(20)
            verify(button("Lock phone").visible)
            verify(button("Save screenshot (Ctrl+S)").visible)
            verify(!button("More").visible)
        }

        function test_compact_keeps_the_rest_behind_more() {
            Preferences.mirrorToolbarLayout = "compact"
            wait(20)
            verify(!button("Lock phone").visible)
            verify(!button("Save screenshot (Ctrl+S)").visible)
            verify(button("Copy screenshot (Ctrl+Shift+C)").visible)
            verify(button("Record video (Ctrl+R)").visible)
            verify(button("More").visible)
            verify(button("Recent apps").visible, "the navigation keys stay")

            button("More").clicked()
            const lock = menuRow("Lock phone")
            verify(lock && lock.visible, "More lists what the row left out")
            verify(menuRow("Save screenshot (Ctrl+S)").visible)
            verify(!menuRow("Flex mode").visible, "only what the window has")
            lock.triggered()
            compare(Mirror.presses, ["lock"])
            verify(!menu().opened, "it closes after a pick")
        }

        function test_hidden_mirror_releases_dark_layer() {
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            try {
                info.dark = true
                Mirror.windows = JSON.stringify([info])
                tryVerify(() => video().layer.enabled)
                mirror.hide()
                verify(!video().layer.enabled)
                mirror.show()
                tryVerify(() => video().layer.enabled)
            } finally {
                Mirror.windows = windows
                mirror.show()
            }
        }

        function test_without_the_graphics_card_the_picture_has_no_layer() {
            // Its effect would draw nothing, and the picture with it (#1838).
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            const dark = () => button("Dark picture: swap light and dark") || button("Show the picture as it is")
            try {
                info.dark = true
                Mirror.windows = JSON.stringify([info])
                tryVerify(() => video().layer.enabled)
                verify(dark().shown)
                Appearance.withoutCard = true
                verify(!video().layer.enabled)
                verify(!dark().shown, "nothing swaps them")
            } finally {
                Appearance.withoutCard = false
                Mirror.windows = windows
            }
        }

        function test_side_bar_runs_down_the_edge() {
            Preferences.mirrorToolbarLayout = "side"
            wait(20)
            const bar = toolbar()
            verify(bar.height > bar.width, "a column")
            fuzzyCompare(bar.x + bar.width, mirror.width - 12, 1)
            verify(button("Lock phone").visible)
            const nav = navPill()
            verify(nav.width > nav.height, "the navigation keys stay a row")
            compare(nav.y, bar.y)
            fuzzyCompare(nav.x + nav.width, bar.x - 6, 1)

            Preferences.mirrorToolbarLeft = true
            wait(20)
            fuzzyCompare(toolbar().x, 12, 1)
        }

        function test_a_short_window_scrolls_the_side_bar() {
            Preferences.mirrorToolbarLayout = "side"
            mirror.height = 300
            wait(20)
            const bar = toolbar()
            verify(bar.y + bar.height <= mirror.height - 12 + 1, "it fits in the window")
            const scroll = find(bar, (i) => i.contentHeight !== undefined && i.flickableDirection !== undefined)
            verify(scroll.interactive, "and scrolls")
        }

        function test_an_outside_side_bar_makes_the_window_wider() {
            Preferences.mirrorToolbarLayout = "side"
            wait(20)
            const before = mirror.width
            const tall = mirror.height
            Preferences.mirrorToolbarOutside = true
            wait(20)
            compare(mirror.sideStrip, 52)
            compare(mirror.strip, 0)
            compare(mirror.width, before + 52)
            compare(mirror.height, tall)
            compare(mirror.picWidth, before)
            compare(video().anchors.rightMargin, 52)
            const nav = navPill()
            verify(nav.height > nav.width, "the navigation keys go down the strip")
            verify(nav.x >= mirror.width - 52, "in the strip")

            Preferences.mirrorToolbarOutside = false
            wait(20)
            compare(mirror.width, before)
        }

        function test_rtl_keeps_the_picture_out_of_the_side_strip() {
            mirror.LayoutMirroring.enabled = true
            try {
                Preferences.mirrorToolbarLayout = "side"
                Preferences.mirrorToolbarOutside = true
                tryCompare(mirror, "sideStrip", 52)
                for (const left of [false, true]) {
                    Preferences.mirrorToolbarLeft = left
                    tryCompare(video(), "x", left ? 52 : 0)
                    // The window grows by the strip a moment before its content does.
                    tryCompare(video(), "width", mirror.width - 52)
                    verify(video().width > 0)
                }
            } finally {
                mirror.LayoutMirroring.enabled = Qt.application.layoutDirection === Qt.RightToLeft
            }
        }

        function test_right_click_on_the_toolbar_picks_a_layout() {
            Preferences.mirrorToolbarOutside = true
            wait(300)
            const bar = toolbar()
            mouseClick(bar, bar.width - 4, bar.height / 2, Qt.RightButton)
            verify(menu().opened)
            const side = menuRow("Side bar")
            verify(side && side.visible)
            verify(menuRow("Top bar").checked)
            verify(!menuRow("Lock phone"), "no buttons in the layout menu")
            side.triggered()
            compare(Preferences.mirrorToolbarLayout, "side")
            compare(Mirror.presses, [], "not Back for the phone")
        }

        function test_long_notice_wraps_instead_of_truncating_on_one_line() {
            const prevHeight = mirror.height
            const pill = find(mirror.contentItem, (i) => i.objectName === "mirrorNoticePill")
            const txt = find(mirror.contentItem, (i) => i.objectName === "mirrorNoticeText")
            verify(pill && txt)
            try {
                mirror.height = 700
                wait(400)
                mirror.localNotice = "On your phone, turn on Assist in NectarLink's settings"
                wait(20)
                verify(txt.lineCount > 1, "long guidance notice wraps onto multiple lines")
                verify(!txt.truncated, "wrapped guidance notice stays readable without ellipsis")
                verify(pill.width <= mirror.picWidth - 24 + 1, "notice fits within the picture width")
                compare(pill.radius, Theme.radiusMd)

                mirror.localNotice = "75%"
                wait(20)
                compare(txt.lineCount, 1)
                fuzzyCompare(pill.radius, pill.height / 2, 0.5)
            } finally {
                mirror.localNotice = ""
                mirror.height = prevHeight
                wait(20)
            }
        }

        function test_a_maximized_size_is_not_remembered() {
            Mirror.savedGeometry = null
            mirror.rememberGeometry()
            verify(Mirror.savedGeometry !== null)
            try {
                mirror.showMaximized()
                tryCompare(mirror, "visibility", Window.Maximized)
                Mirror.savedGeometry = null
                mirror.rememberGeometry()
                compare(Mirror.savedGeometry, null)
            } finally {
                mirror.showNormal()
                tryCompare(mirror, "visibility", Window.Windowed)
            }
        }

        // A press Windows takes away (the lock screen) never gets its release.
        function test_a_press_that_ends_early_lifts_the_finger() {
            const pointer = find(mirror.contentItem, (i) => i.letGo !== undefined)
            verify(pointer)
            Mirror.touches = []
            pointer.letGo()
            compare(Mirror.touches, [], "no finger was down")
            pointer.down = true
            pointer.lastPoint = { x: 0.5, y: 0.5 }
            pointer.canceled()
            compare(Mirror.touches, ["up"])
            verify(!pointer.down)
        }

        // A phone that takes a mouse (#1856), with the setting on.
        function withMouse(change, test) {
            const windows = Mirror.windows
            Mirror.windows = JSON.stringify([Object.assign(JSON.parse(windows)[0], { mouse: true }, change)])
            Preferences.mirrorMouse = true
            Mirror.mice = []
            Mirror.touches = []
            Mirror.presses = []
            Mirror.scrolls = 0
            try {
                test(video())
            } finally {
                Preferences.mirrorMouse = false
                Mirror.windows = windows
                Mirror.mice = []
                Mirror.touches = []
                Mirror.presses = []
            }
        }

        function test_the_mouse_is_a_finger_unless_asked_and_taken() {
            const v = video()
            verify(!mirror.realMouse)
            withMouse({ mouse: false }, () => {
                verify(!mirror.realMouse, "the phone takes no mouse")
                mouseClick(v, 60, 200, Qt.RightButton)
                mouseClick(v, 60, 200)
                compare(Mirror.presses, ["back"])
                compare(Mirror.touches, ["down", "up"])
                compare(Mirror.mice, [])
            })
            withMouse({}, () => {
                Preferences.mirrorMouse = false
                verify(!mirror.realMouse, "a finger is the default")
            })
        }

        // The phone's desktop takes the mouse as one with the setting off, and always has its window's size.
        function test_a_desktop_has_a_mouse_and_its_windows_size() {
            const size = Qt.size(mirror.width, mirror.height)
            withMouse({ app: true, desktop: true, title: "Desktop", pkg: "app.nectarlink.desktop" }, () => {
                Preferences.mirrorMouse = false
                verify(mirror.phoneDesktop)
                verify(mirror.realMouse)
                verify(mirror.flexible)
                compare(mirror.minimumWidth, 640)
                verify(!find(mirror.contentItem, (i) => i.label === "Flex mode").shown)
            })
            compare(mirror.minimumWidth, 240)
            verify(!mirror.realMouse)
            // It grew to a desktop's least size: the next test has it as it was.
            mirror.width = size.width
            mirror.height = size.height
            mirror.sizeSettled()
            mirror.resizing = false
            tryVerify(() => video().width === size.width, 1000)
        }

        function test_a_real_mouse_hovers_clicks_and_turns() {
            withMouse({}, (v) => {
                verify(mirror.realMouse)
                const x = v.width / 2, y = v.height / 2
                mouseMove(v, x, y)
                tryVerify(() => Mirror.mice.length > 0, 1000, "it hovers")
                tryCompare(Mirror.mice.slice(-1), "0", "0.50 0.50 0 0 0")
                Mirror.mice = []
                mousePress(v, x, y, Qt.RightButton)
                mouseRelease(v, x, y, Qt.RightButton)
                verify(Mirror.mice.indexOf("0.50 0.50 2 0 0") >= 0, "right-click is right-click")
                compare(Mirror.mice[Mirror.mice.length - 1], "0.50 0.50 0 0 0")
                mousePress(v, x, y, Qt.MiddleButton)
                verify(Mirror.mice.indexOf("0.50 0.50 4 0 0") >= 0)
                mouseRelease(v, x, y, Qt.MiddleButton)
                mouseWheel(v, x, y, 0, -120)
                compare(Mirror.mice[Mirror.mice.length - 1], "0.50 0.50 0 0 1")
                compare(Mirror.presses, [], "no Back, no Home")
                compare(Mirror.touches, [], "no finger")
                compare(Mirror.scrolls, 0)
                mouseClick(v, x, y, Qt.BackButton)
                compare(Mirror.presses, ["back"], "the side button is Back")
            })
        }

        function test_a_real_mouse_lets_go_when_the_window_loses_it() {
            withMouse({}, (v) => {
                mousePress(v, 60, 200)
                const pointer = find(mirror.contentItem, (i) => i.letGo !== undefined)
                compare(pointer.mouseButtons, 1)
                pointer.canceled()
                compare(pointer.mouseButtons, 0)
                compare(Mirror.mice[Mirror.mice.length - 1], "away")
                mouseRelease(v, 60, 200)
                compare(Mirror.mice[Mirror.mice.length - 1], "away", "once")
            })
        }

        // The user's own keys for the phone's buttons (#1857).
        function test_own_shortcuts_press_the_phones_buttons() {
            const v = video()
            const windows = Mirror.windows
            const alt = Qt.AltModifier
            try {
                mirror.requestActivate()
                v.forceActiveFocus()
                Mirror.presses = []
                Mirror.texts = []
                keyClick(Qt.Key_R, alt)
                compare(Mirror.presses, [], "off until they're set")
                Preferences.mirrorBackHotkey = "Alt+B"
                Preferences.mirrorHomeHotkey = "Ctrl+Alt+H"
                Preferences.mirrorRecentsHotkey = "alt + r"
                Preferences.mirrorNotificationsHotkey = "Alt+/"
                keyClick(Qt.Key_B, alt)
                keyClick(Qt.Key_H, Qt.ControlModifier | alt)
                keyClick(Qt.Key_R, alt)
                keyClick(Qt.Key_Slash, alt)
                compare(Mirror.presses, ["back", "home", "recents", "notifications"])
                // The same letters alone still type.
                keyClick("b")
                compare(Mirror.texts, ["b"])

                // An app's window has no recent apps or notifications of its own.
                Mirror.presses = []
                Mirror.windows = JSON.stringify([Object.assign(JSON.parse(windows)[0], { app: true, title: "Maps", flexible: false })])
                keyClick(Qt.Key_R, alt)
                compare(Mirror.presses, [])
                verify(mirror.localNotice.length > 0)
                keyClick(Qt.Key_B, alt)
                compare(Mirror.presses, ["back"])

                // Without control nothing is pressed.
                Mirror.presses = []
                Mirror.windows = JSON.stringify([Object.assign(JSON.parse(windows)[0], { canControl: false })])
                keyClick(Qt.Key_B, alt)
                compare(Mirror.presses, [])
            } finally {
                Mirror.windows = windows
                mirror.localNotice = ""
                Mirror.presses = []
                Mirror.texts = []
                for (const key of ["Back", "Home", "Recents", "Notifications"])
                    Preferences["mirror" + key + "Hotkey"] = ""
            }
        }

        function test_app_window_resize_passes_device_pixel_ratio() {
            const windows = Mirror.windows
            const info = JSON.parse(windows)[0]
            try {
                info.app = true
                info.flexible = true
                Mirror.windows = JSON.stringify([info])
                Mirror.lastResize = null
                wait(20)
                mirror.sizeSettled()
                verify(Mirror.lastResize !== null, "flexible app window sends resize")
                compare(Mirror.lastResize.width, Math.round(mirror.picWidth))
                compare(Mirror.lastResize.height, Math.round(mirror.picHeight))
                compare(Mirror.lastResize.scale, mirror.dpr)
                verify(mirror.dpr > 0)

                info.flexible = false
                Mirror.windows = JSON.stringify([info])
                Mirror.lastResize = null
                wait(20)
                mirror.sizeSettled()
                compare(Mirror.lastResize, null, "flex mode off skips resize")
            } finally {
                Mirror.windows = windows
                Mirror.lastResize = null
                mirror.resizing = false
            }
        }
    }
}
