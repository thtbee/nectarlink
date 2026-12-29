// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A picture with rounded corners is cut by a shader. Where the processor
// draws there are none, and the picture shows as it is instead of not at all
// (#1838).
Item {
    id: root
    width: 100
    height: 100

    Component {
        id: pictureComponent
        RoundedImage {
            width: 40
            height: 40
            radius: 8
            source: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
        }
    }

    TestCase {
        name: "RoundedImage"
        when: windowShown

        function cleanup() { Appearance.withoutCard = false }

        function test_the_shader_cuts_the_corners() {
            const picture = createTemporaryObject(pictureComponent, root)
            tryCompare(picture, "status", Image.Ready)
            tryVerify(() => picture.children[0].layer.enabled)
        }

        function test_without_the_graphics_card_the_picture_shows_whole() {
            Appearance.withoutCard = true
            const picture = createTemporaryObject(pictureComponent, root)
            tryCompare(picture, "status", Image.Ready)
            tryCompare(picture.children[0], "opacity", 1)
            verify(!picture.children[0].layer.enabled)
        }
    }
}
