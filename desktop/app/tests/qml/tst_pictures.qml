// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Pictures: a very large one opens at the size a screen needs and is read
// whole only up close, and a face is never an empty circle.
Item {
    id: root
    width: 600
    height: 400

    // Wider than any screen this runs on.
    readonly property string huge: "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='20000' height='100'><rect width='20000' height='100' fill='red'/></svg>"

    Component { id: zoomComponent; ZoomImage { anchors.fill: parent } }
    Component { id: avatarComponent; Avatar {} }

    TestCase {
        name: "Pictures"
        when: windowShown

        function initial(avatar) {
            for (const child of avatar.children) {
                if (child.role === "label")
                    return child
            }
            return null
        }

        function test_a_huge_picture_is_read_whole_only_up_close() {
            const view = createTemporaryObject(zoomComponent, root)
            const whole = findChild(view, "zoomImageWhole")
            view.source = root.huge
            tryCompare(view, "status", Image.Ready, 5000)
            verify(view.reduced)
            compare(String(whole.source), "")
            view.zoomBy(1.5)
            compare(String(whole.source), "", "not yet")
            view.zoomBy(2)
            verify(String(whole.source).length > 0)
            view.resetKey = "next"
            compare(String(whole.source), "", "another picture starts reduced again")
        }

        function test_a_small_picture_is_never_read_twice() {
            const view = createTemporaryObject(zoomComponent, root)
            view.source = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
            tryCompare(view, "status", Image.Ready, 5000)
            verify(!view.reduced)
            view.zoomBy(4)
            compare(String(findChild(view, "zoomImageWhole").source), "")
        }

        function test_an_avatar_starts_with_a_whole_character() {
            const avatar = createTemporaryObject(avatarComponent, root, { name: "🎉 Party" })
            compare(initial(avatar).text, "🎉")
            avatar.name = "émile"
            compare(initial(avatar).text, "É")
            avatar.name = ""
            compare(initial(avatar).text, "")
        }

        function test_an_avatar_keeps_its_letter_until_the_photo_is_there() {
            const avatar = createTemporaryObject(avatarComponent, root, { name: "Ana", photo: "file:///no/such/photo.jpg" })
            verify(initial(avatar).visible)
        }
    }
}
