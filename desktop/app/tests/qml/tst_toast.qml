// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Toasts: one with something to press isn't swept away by the next message,
// and stays while the keyboard is on its button.
Item {
    id: root
    width: 700
    height: 300

    Toast { id: toast; timeout: 150; actionTimeout: 200 }

    FontLoader { id: figtree; source: Qt.resolvedUrl("../../../../assets/fonts/Figtree.ttf") }

    // The page area of the smallest window.
    Item {
        id: small
        width: Theme.layout.minWindow[0]
        height: 300
        LayoutMirroring.childrenInherit: true
        Toast { id: longToast }
    }

    TestCase {
        name: "Toast"
        when: windowShown

        function text() { return toast.Accessible.name }

        function cleanup() {
            root.forceActiveFocus()
            toast.next = ""
            toast.shown = false
            longToast.next = ""
            longToast.shown = false
            Preferences.theme = "bloom"
            small.LayoutMirroring.enabled = false
        }

        function test_a_message_replaces_a_plain_one() {
            toast.show("one")
            toast.show("two")
            compare(text(), "two")
        }

        function test_a_message_waits_for_one_with_an_action() {
            toast.showWithAction("Not sent yet", "Undo")
            toast.show("Copied")
            compare(text(), "Not sent yet Undo")
            tryVerify(() => text() === "Copied" && toast.shown, 2000)
        }

        function test_a_newer_action_takes_over() {
            toast.showWithAction("one", "Undo")
            toast.showWithAction("two", "Undo")
            compare(text(), "two Undo", "its button does what the newest says")
        }

        function test_it_stays_while_its_button_has_the_focus() {
            toast.showWithAction("Not sent yet", "Undo")
            keyClick(Qt.Key_Tab)
            verify(toast.inUse)
            wait(400)
            verify(toast.shown)
            root.forceActiveFocus()
            tryVerify(() => !toast.shown, 2000)
        }

        // Every word of a long message shows, and the bar stays in the window.
        function test_a_long_message_wraps_data() {
            const rows = []
            for (const theme of ["bloom", "graphite"])
                for (const mirrored of [false, true])
                    for (const action of ["", "Location settings"])
                        rows.push({
                            tag: theme + (mirrored ? ", right to left" : "") + (action ? ", with a button" : ""),
                            theme: theme, mirrored: mirrored, action: action
                        })
            return rows
        }
        function test_a_long_message_wraps(data) {
            tryCompare(figtree, "status", FontLoader.Ready)
            Preferences.theme = data.theme
            small.LayoutMirroring.enabled = data.mirrored
            const label = findChild(longToast, "toastText")
            longToast.showWithAction("Copied", data.action)
            tryCompare(longToast, "height", 44, 1000, "a short one is as it was")
            compare(label.lineCount, 1)
            longToast.shown = false
            // As long as the longest translation of a message there is.
            longToast.showWithAction("Das Handy hat sie behalten: Die Kopien hätten den Ort verloren, an dem sie aufgenommen wurden. Aktualisiere NectarLink auf dem Handy und öffne es. Steht in den Einstellungen bei Fotos Erlauben, tippe darauf.", data.action)
            tryVerify(() => label.lineCount > 1)
            verify(!label.truncated, "nothing is cut off")
            verify(label.lineCount <= 3)
            verify(longToast.height >= label.linesHeight + 16, "the bar is as high as its lines")
            verify(longToast.radius <= 22)
            verify(longToast.x >= 0 && longToast.x + longToast.width <= small.width)
            // (Rows place what's in them a frame later.)
            for (const child of [label, label.parent]) {
                tryVerify(() => {
                    const at = child.mapToItem(longToast, 0, 0)
                    return at.x >= 8 && at.x + child.width <= longToast.width - 8
                        && at.y >= 8 && at.y + child.height <= longToast.height - 8
                }, 1000, "inside the bar")
            }
            longToast.shown = false
            // A word longer than a line (a file's name) breaks too.
            longToast.showWithAction("x".repeat(200), data.action)
            tryVerify(() => label.lineCount > 1)
            verify(label.contentWidth <= label.width + 1)
        }

        function test_a_long_message_stays_longer() {
            compare(toast.readingTime("Copied"), 0)
            compare(toast.readingTime("x".repeat(60)), 0)
            compare(toast.readingTime("x".repeat(160)), 5000)
            toast.show("x".repeat(80))
            wait(500)
            verify(toast.shown, "a short one would be gone")
            tryVerify(() => !toast.shown, 3000)
        }
    }
}
