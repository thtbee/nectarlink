// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A Segmented follows its value and its options as they change, as the
// webcam's resolution choice does when the phone's camera can't do 4K.
// Built in the background with its Settings section, it still lays its
// options out in a line when they fit, and wraps inside its row when they
// don't (Nightly 5 stacked them in a tall column that ran over the rows below).
Item {
    id: root
    width: 760
    height: 900

    property bool uhd: true
    property bool loggedLate: false
    property int size: 125

    Segmented {
        id: choice
        options: [
            { value: "720", label: "720p" },
            { value: "1080", label: "1080p" }
        ].concat(root.uhd ? [{ value: "2160", label: "4K" }] : [])
        value: "2160"
    }

    Segmented {
        id: numbers
        y: 50
        options: [
            { value: 100, label: "100%" },
            { value: 125, label: "125%" }
        ]
        value: root.size
    }

    Segmented {
        id: wrapped
        y: 100
        maxWidth: 260
        options: [
            { value: "sim1", label: "SIM 1 · JIO 4G | Jio" },
            { value: "sim2", label: "SIM 2 · Airtel" },
            { value: "whatsapp", label: "WhatsApp" }
        ]
        value: "sim1"
    }

    // A section shaped like Appearance and Notifications, its words from the
    // Spanish, German and Russian catalogues.
    Component {
        id: lazySectionComponent
        SettingsSection {
            id: section
            property var words: ({})
            // Choices whose options weren't built yet when the choice was:
            // the background build, where itemAt() was still empty.
            property int builtLate: 0
            y: 300
            width: 720
            SettingsBody {
                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.palette
                            lightIcon: true
                            title: section.words.theme
                            Segmented {
                                Component.onCompleted: if (builtCount < options.length) section.builtLate += 1
                                onPicked: (v) => value = v
                                options: [
                                    { value: "hive", label: "Hive" },
                                    { value: "bloom", label: "Bloom" },
                                    { value: "glass", label: "Glass" },
                                    { value: "graphite", label: "Graphite" },
                                    { value: "fluent", label: "Fluent" }
                                ]
                                value: "bloom"
                            }
                        }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.moon
                            lightIcon: true
                            title: section.words.mode
                            Segmented {
                                Component.onCompleted: if (builtCount < options.length) section.builtLate += 1
                                onPicked: (v) => value = v
                                options: [
                                    { value: "system", label: section.words.system },
                                    { value: "light", label: section.words.light },
                                    { value: "dark", label: section.words.dark }
                                ]
                                value: "dark"
                            }
                        }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.palette
                            lightIcon: true
                            title: section.words.appSize
                            Segmented {
                                Component.onCompleted: if (builtCount < options.length) section.builtLate += 1
                                onPicked: (v) => value = v
                                options: [
                                    { value: 100, label: "100%" },
                                    { value: 110, label: "110%" },
                                    { value: 125, label: "125%" },
                                    { value: 150, label: "150%" }
                                ]
                                value: "100"
                            }
                        }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.resize
                            lightIcon: true
                            title: section.words.textSize
                            description: section.words.textSizeHint
                            Segmented {
                                Component.onCompleted: if (builtCount < options.length) section.builtLate += 1
                                onPicked: (v) => value = v
                                options: [
                                    { value: 100, label: section.words.normal },
                                    { value: 112, label: section.words.large },
                                    { value: 125, label: section.words.larger }
                                ]
                                value: "100"
                            }
                        }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.bell
                            title: "WhatsApp"
                            Segmented {
                                Component.onCompleted: if (builtCount < options.length) section.builtLate += 1
                                onPicked: (v) => value = v
                                options: [
                                    { value: "show", label: section.words.show },
                                    { value: "quiet", label: section.words.quiet },
                                    { value: "hidden", label: section.words.hide }
                                ]
                                value: "show"
                            }
                        }
                        NotificationAppRow {
                            width: parent.width
                            app: "org.mozilla.fenix"
                            name: "Firefox Nightly"
                            rule: "quiet"
                            onRuleChosen: (r) => rule = r
                        }
                    }
                }
            }
        }
    }

    readonly property var spanish: ({
        theme: "Tema", mode: "Modo", appSize: "Tamaño de la app", textSize: "Tamaño del texto",
        textSizeHint: "Agranda el texto sin cambiar el resto.",
        system: "Sistema", light: "Claro", dark: "Oscuro",
        normal: "Predeterminado", large: "Grande", larger: "Más grande",
        show: "Mostrar", quiet: "Sin ventanas emergentes", hide: "Ocultar"
    })
    readonly property var german: ({
        theme: "Design", mode: "Modus", appSize: "App-Größe", textSize: "Textgröße",
        textSizeHint: "Vergrößert den Text, ohne den Rest zu ändern.",
        system: "System", light: "Hell", dark: "Dunkel",
        normal: "Standard", large: "Groß", larger: "Größer",
        show: "Anzeigen", quiet: "Keine Pop-ups", hide: "Ausblenden"
    })
    readonly property var russian: ({
        theme: "Тема", mode: "Режим", appSize: "Размер приложения", textSize: "Размер текста",
        textSizeHint: "Увеличивает текст, не меняя остальное.",
        system: "Система", light: "Светлый", dark: "Тёмный",
        normal: "По умолчанию", large: "Большая", larger: "Ещё крупнее",
        show: "Показывать", quiet: "Без всплывающих", hide: "Скрыть"
    })

    SignalSpy {
        id: picked
        target: choice
        signalName: "picked"
    }

    SignalSpy {
        id: wrappedPicked
        target: wrapped
        signalName: "picked"
    }

    TestCase {
        name: "Segmented"
        when: windowShown

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.textSize = 100
        }

        function segmentedsIn(item, into) {
            if (!item)
                return into
            if (item.unwrappedWidth !== undefined && item.builtCount !== undefined)
                into.push(item)
            for (let i = 0; i < item.children.length; i++)
                segmentedsIn(item.children[i], into)
            return into
        }

        function optionsOf(s) {
            verify(s.selectedItem !== null, "the selected option is known once built")
            const flow = s.selectedItem.parent
            const opts = []
            for (let i = 0; i < flow.children.length; i++) {
                if (flow.children[i].naturalWidth !== undefined)
                    opts.push(flow.children[i])
            }
            return opts
        }

        // The ListRow or app row a choice sits in.
        function hostOf(s) {
            for (let p = s.parent; p; p = p.parent) {
                if (p.fullRoom !== undefined || (p.app !== undefined && p.rule !== undefined))
                    return p
            }
            return null
        }

        // In a line when it fits its room; otherwise wrapped inside it. Either
        // way inside its row, which is tall enough to hold it.
        function checkLaidOut(s, what) {
            const opts = optionsOf(s)
            compare(opts.length, s.options.length, what + ": every option built")
            let natural = 6 + 2 * Math.max(0, opts.length - 1)
            for (let i = 0; i < opts.length; i++)
                natural += opts[i].naturalWidth
            fuzzyCompare(s.unwrappedWidth, natural, 0.5, what + ": measured with every option there")
            const lines = []
            for (let i = 0; i < opts.length; i++) {
                const y = Math.round(opts[i].y)
                if (lines.indexOf(y) < 0)
                    lines.push(y)
            }
            if (s.widthLimit <= 0 || natural <= s.widthLimit) {
                compare(lines.length, 1, what + ": one line when it fits")
                compare(s.height, s.singleHeight, what + ": one line tall")
            } else {
                verify(s.width <= s.widthLimit + 0.5, what + ": wraps inside its room")
                verify(lines.length > 1, what + ": wraps when it doesn't fit")
                checkWrapsOnlyWhenFull(s, opts, what)
            }
            const host = hostOf(s)
            verify(host !== null, what + ": sits in a row")
            const p = s.mapToItem(host, 0, 0)
            verify(p.x >= -0.5 && p.x + s.width <= host.width + 0.5,
                   what + ": inside its row's width (" + p.x + " + " + s.width + " in " + host.width + ")")
            verify(p.y >= -0.5 && p.y + s.height <= host.height + 0.5,
                   what + ": inside its row's height (" + p.y + " + " + s.height + " in " + host.height + ")")
        }

        // Wrapped, not stacked: the options use all the room they have, and
        // an option starts a new line only when it wouldn't fit on the last.
        function checkWrapsOnlyWhenFull(s, opts, what) {
            const flow = opts[0].parent
            fuzzyCompare(flow.width, Math.min(s.unwrappedWidth - 6, s.maxInnerWidth), 0.5,
                         what + ": the options use all their room (" + flow.width + " of " + s.maxInnerWidth + ")")
            for (let i = 1; i < opts.length; i++) {
                if (Math.round(opts[i].y) === Math.round(opts[i - 1].y))
                    continue
                const right = opts[i - 1].x + opts[i - 1].width
                verify(right + flow.spacing + opts[i].width > flow.width + 0.5,
                       what + ": " + opts[i].modelData.label + " (" + opts[i].width + ") went to a new line with "
                       + (flow.width - right - flow.spacing) + " px left on the last")
            }
        }

        function test_a_section_built_while_hidden_lays_its_choices_out_data() {
            const rows = []
            const langs = [["es", root.spanish], ["de", root.german], ["ru", root.russian]]
            const looks = ["hive", "bloom", "glass", "graphite", "fluent"]
            const add = (lang, look, size, width) => rows.push({
                tag: lang[0] + " " + look + " " + size + "% " + width + "px",
                words: lang[1], look: look, textSize: size, width: width,
                showEarly: rows.length % 2 === 1
            })
            // Each look at each text size, wide and narrow in turn, and each
            // language along the way; then the tightest fit in the other two.
            for (let k = 0; k < looks.length; k++) {
                add(langs[k % 3], looks[k], 100, k % 2 === 0 ? 720 : 360)
                add(langs[(k + 1) % 3], looks[k], 200, k % 2 === 0 ? 360 : 720)
            }
            add(langs[1], "bloom", 200, 360)
            add(langs[2], "bloom", 200, 360)
            return rows
        }

        function test_a_section_built_while_hidden_lays_its_choices_out(data) {
            Preferences.theme = data.look
            Preferences.textSize = data.textSize
            const section = createTemporaryObject(lazySectionComponent, root,
                                                  { words: data.words, width: data.width })
            verify(section !== null)
            verify(!section.loaded)
            // In the background while hidden, as Settings builds the sections
            // off screen; some are shown part way through that build.
            section.prefetch = true
            if (data.showEarly)
                section.shown = true
            tryVerify(() => section.loaded, 5000, "the section builds")
            const all = segmentedsIn(section.bodyItem, [])
            compare(all.length, 6)
            if (!root.loggedLate) {
                root.loggedLate = true
                console.info("background build: " + section.builtLate + " of 5 choices had none of their options yet when built")
            }
            for (let i = 0; i < all.length; i++)
                tryVerify(() => all[i].builtCount === all[i].options.length, 5000, "every option is built")
            section.shown = true
            waitForRendering(section, 500)
            waitForPolish(root.Window.window)
            for (let i = 0; i < all.length; i++)
                checkLaidOut(all[i], data.tag + " #" + i)
        }

        // What the selection pill and the selected label are drawn in, per look.
        function highlightColor() {
            if (Theme.graphite)
                return Theme.surfaceContent
            if (Theme.fluent)
                return Theme.dark ? Qt.rgba(1, 1, 1, 0.084) : "#FFFFFF"
            if (Theme.glass)
                return Qt.tint(Qt.rgba(1, 1, 1, Theme.dark ? 0.18 : 0.88),
                               Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.22 : 0.10))
            return Theme.hive ? Theme.primaryContainer : Theme.surface
        }

        function selectedLabelColor() {
            return Theme.graphite ? Theme.surface : (Theme.hive ? Theme.primaryContainerContent : Theme.surfaceContent)
        }

        // The pill sits under the option that holds the value, in the look's
        // color, and only that option reads as selected.
        function checkHighlight(s, what) {
            verify(s.selectedItem !== null, what + ": the saved value's option is known")
            compare(String(s.selectedItem.modelData.value), s.value, what + ": the pill's option is the saved value")
            const pill = findChild(s, "segmentedHighlight")
            verify(pill !== null && pill.visible, what + ": the pill shows")
            const flow = s.selectedItem.parent
            tryVerify(() => Math.abs(pill.x - (flow.x + s.selectedItem.x)) < 0.5
                      && Math.abs(pill.y - (flow.y + s.selectedItem.y)) < 0.5
                      && Math.abs(pill.width - s.selectedItem.width) < 0.5,
                      2000, what + ": the pill sits under the selected option")
            verify(Qt.colorEqual(pill.color, highlightColor()), what + ": the pill is " + highlightColor() + ", not " + pill.color)
            const opts = optionsOf(s)
            for (let i = 0; i < opts.length; i++) {
                compare(opts[i].selected, opts[i] === s.selectedItem, what + ": only the value's option is selected")
                const label = findChild(opts[i], "segmentedLabel")
                if (opts[i].selected)
                    tryVerify(() => Qt.colorEqual(label.color, selectedLabelColor()), 2000,
                              what + ": the selected label is " + selectedLabelColor() + ", not " + label.color)
            }
        }

        function test_a_section_built_while_hidden_highlights_and_picks_in_one_click_data() {
            const rows = []
            const looks = ["hive", "bloom", "glass", "graphite", "fluent"]
            for (let k = 0; k < looks.length; k++) {
                for (const mode of ["light", "dark"]) {
                    rows.push({ tag: looks[k] + " " + mode, look: looks[k], mode: mode,
                                showEarly: (k % 2 === 1) === (mode === "dark") })
                }
            }
            return rows
        }

        function test_a_section_built_while_hidden_highlights_and_picks_in_one_click(data) {
            Preferences.theme = data.look
            Preferences.colorMode = data.mode
            const section = createTemporaryObject(lazySectionComponent, root,
                                                  { words: root.spanish, width: 720 })
            section.prefetch = true
            if (data.showEarly)
                section.shown = true
            tryVerify(() => section.loaded, 5000, "the section builds")
            const all = segmentedsIn(section.bodyItem, [])
            compare(all.length, 6)
            for (let i = 0; i < all.length; i++)
                tryVerify(() => all[i].builtCount === all[i].options.length, 5000, "every option is built")
            section.shown = true
            waitForRendering(section, 500)
            waitForPolish(root.Window.window)
            for (let i = 0; i < all.length; i++) {
                const s = all[i]
                const what = data.tag + " #" + i
                checkHighlight(s, what + " as built")
                const picks = []
                const onPick = (v) => picks.push(v)
                s.picked.connect(onPick)
                // One click on each other option picks it, on this choice and
                // no other, and the pill follows; then back to the first.
                const first = s.value
                const opts = optionsOf(s)
                const order = []
                for (let o = 0; o < opts.length; o++) {
                    if (String(opts[o].modelData.value) !== first)
                        order.push(o)
                }
                order.push(opts.findIndex((o) => String(o.modelData.value) === first))
                for (let j = 0; j < order.length; j++) {
                    const opt = opts[order[j]]
                    const before = picks.length
                    mouseClick(opt)
                    compare(picks.length, before + 1, what + ": one click on " + opt.modelData.label + " picks it")
                    compare(picks[picks.length - 1], String(opt.modelData.value), what + ": the clicked option is the one picked")
                    compare(s.value, String(opt.modelData.value), what + ": the value follows")
                    checkHighlight(s, what + " after picking " + opt.modelData.label)
                }
                s.picked.disconnect(onPick)
            }
        }

        function test_a_choice_built_hidden_relays_out_when_its_row_narrows() {
            Preferences.textSize = 100
            const section = createTemporaryObject(lazySectionComponent, root,
                                                  { words: root.spanish, width: 720 })
            section.prefetch = true
            tryVerify(() => section.loaded, 5000)
            const all = segmentedsIn(section.bodyItem, [])
            for (let i = 0; i < all.length; i++)
                tryVerify(() => all[i].builtCount === all[i].options.length, 5000)
            section.shown = true
            waitForRendering(section, 500)
            const theme = all[0]
            compare(theme.height, theme.singleHeight, "in a line at full width")
            // Narrower than the five options: two lines or so, never one each.
            section.width = 240
            waitForPolish(root.Window.window)
            checkLaidOut(theme, "narrowed")
            verify(theme.height > theme.singleHeight, "wrapped onto more lines")
            section.width = 720
            waitForPolish(root.Window.window)
            compare(theme.height, theme.singleHeight, "back in a line when there's room again")
        }

        function init() {
            root.uhd = true
            choice.value = "2160"
            picked.clear()
            wrapped.maxWidth = 260
            wrapped.options = [
                { value: "sim1", label: "SIM 1 · JIO 4G | Jio" },
                { value: "sim2", label: "SIM 2 · Airtel" },
                { value: "whatsapp", label: "WhatsApp" }
            ]
            wrapped.value = "sim1"
            wrappedPicked.clear()
        }

        function test_a_number_is_selected_too() {
            compare(numbers.selectedIndex, 1)
            verify(numbers.selectedItem !== null)
            root.size = 100
            compare(numbers.selectedIndex, 0)
        }

        function test_the_value_is_selected() {
            compare(choice.selectedIndex, 2)
            verify(choice.selectedItem !== null)
        }

        function test_options_that_go_take_their_choice_with_them() {
            root.uhd = false
            compare(choice.options.length, 2)
            compare(choice.selectedIndex, -1, "nothing selected while the value isn't offered")
            choice.value = "1080"
            compare(choice.selectedIndex, 1)
            root.uhd = true
            compare(choice.options.length, 3)
            compare(choice.selectedIndex, 1, "the choice stays when an option comes back")
        }

        function test_a_click_picks_its_option() {
            const first = choice.selectedItem.parent.children[0]
            mouseClick(first)
            compare(picked.count, 1)
            compare(picked.signalArguments[0][0], "720")
            compare(choice.value, "2160", "the value is the owner's to change")
        }

        function test_long_options_wrap_inside_max_width() {
            waitForRendering(wrapped, 500)
            verify(wrapped.unwrappedWidth > wrapped.maxWidth, "options are wider than the container before wrapping")
            verify(wrapped.width <= wrapped.maxWidth, "wrapped width fits inside maxWidth")
            verify(wrapped.height > wrapped.singleHeight, "options wrapped onto more than one line")

            const flow = wrapped.selectedItem.parent
            let maxY = 0
            for (let i = 0; i < wrapped.options.length; i++) {
                const item = flow.children[i]
                verify(flow.x + item.x >= 0, "option stays past left edge")
                verify(flow.x + item.x + item.width <= wrapped.width, "option stays inside Segmented")
                verify(flow.x + item.x + item.width <= wrapped.maxWidth, "option stays inside maxWidth")
                if (item.y > maxY) maxY = item.y
            }
            verify(maxY > 0, "at least one option wrapped to a lower line")

            // Clicking a wrapped option still picks it.
            const last = flow.children[2]
            mouseClick(last)
            compare(wrappedPicked.count, 1)
            compare(wrappedPicked.signalArguments[0][0], "whatsapp")
        }

        function test_oversized_label_elides_and_recovers_when_widened() {
            wrapped.options = [
                { value: "sim1", label: "SIM 1 · Very Long International Carrier Name 5G" },
                { value: "sim2", label: "SIM 2 · Airtel" }
            ]
            wrapped.maxWidth = 160
            waitForRendering(wrapped, 500)

            verify(wrapped.width <= wrapped.maxWidth, "oversized option stays inside maxWidth")
            const flow = wrapped.selectedItem.parent
            const first = flow.children[0]
            verify(flow.x + first.x + first.width <= wrapped.maxWidth, "clamped option stays inside maxWidth")

            // Find the Txt label inside the first option and confirm it elided.
            let label = null
            for (let i = 0; i < first.children.length; i++) {
                if (first.children[i].truncated !== undefined) {
                    label = first.children[i]
                    break
                }
            }
            verify(label !== null)
            verify(label.truncated, "long label elides instead of overflowing")

            // Widening restores the full single-line layout.
            wrapped.maxWidth = wrapped.unwrappedWidth + 20
            waitForRendering(wrapped, 500)
            compare(wrapped.height, wrapped.singleHeight, "returns to one line when space allows")
            verify(!label.truncated, "label is no longer elided once there is room")
        }
    }
}
