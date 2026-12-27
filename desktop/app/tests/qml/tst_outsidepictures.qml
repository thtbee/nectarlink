// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Pictures from somewhere else stay a sane size once they're read, in each
// component that shows one: the longest shape the app lets in (40 to 1, see
// icons.rs) as much as a long screenshot, which is read at its full width.
Item {
    id: root
    width: 900
    height: 700

    // 50 x 2000, 2000 x 50 and 108 x 2000, a long screenshot's shape.
    readonly property string tall: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADIAAAfQAQAAAACobzEbAAAAMklEQVR42u3FMQEAAAwCIPtHMaXHYgwe0hPbtm3btm3btm3btm3btm3btm3btm3b9usHGX5S/Qj9CBEAAAAASUVORK5CYII="
    readonly property string wide: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAB9AAAAAyAQAAAAAsaH3TAAAAS0lEQVR42u3PAQ0AAAwCIPtHMaU5vkMD0reirq6urq6urq6urq6urq6urq6urq6urq6urq6urq6urq6urq6urq6urq6urn6pPi/1bqnE3Of1AAAAAElFTkSuQmCC"
    readonly property string screenshot: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAGwAAAfQAQAAAAAPsofgAAAAVUlEQVR42u3HoQEAAAwCIP8/xSvNq8vQSI+oqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqfjtqYaX5pqO4OAAAAABJRU5ErkJggg=="
    // 4 x 4.
    readonly property string small: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAAEAQAAAACBiqPTAAAADElEQVR42mNYxQCGAAqoAqmpFdbDAAAAAElFTkSuQmCC"

    Component { id: attachmentComponent; ChatAttachment { width: 600; canOpen: true; kind: "photo"; title: "a.png" } }
    Component { id: avatarComponent; Avatar { name: "Ana" } }
    Component { id: fittedComponent; FittedImage { width: 200; height: 100; readSize: Qt.size(400, 200) } }
    NotificationImageSheet { id: sheet }

    TestCase {
        name: "OutsidePictures"
        when: windowShown

        function cleanup() {
            sheet.close()
            NotificationList.pictures = ({})
        }

        // The RoundedImage in `item`.
        function rounded(item) {
            if (item.implicitImageWidth !== undefined && item.radius !== undefined)
                return item
            for (const child of item.children) {
                const found = rounded(child)
                if (found)
                    return found
            }
            return null
        }

        // Megabytes the picture takes, at four bytes a pixel.
        function megabytes(picture) {
            return picture.implicitImageWidth * picture.implicitImageHeight * 4 / 1048576
        }

        function test_the_longest_shapes_stay_small_data() {
            return [{ tag: "tall", url: root.tall }, { tag: "wide", url: root.wide }]
        }
        function test_the_longest_shapes_stay_small(data) {
            const chat = createTemporaryObject(attachmentComponent, root, { media: "image", mediaUrl: data.url })
            const large = findChild(chat, "picture")
            tryCompare(large, "status", Image.Ready, 5000)
            verify(megabytes(large) < 80, megabytes(large))

            const file = createTemporaryObject(attachmentComponent, root, { thumbUrl: data.url })
            const thumb = findChild(file, "thumb")
            tryCompare(thumb, "status", Image.Ready, 5000)
            verify(megabytes(thumb) < 5, megabytes(thumb))

            const face = rounded(createTemporaryObject(avatarComponent, root, { photo: data.url }))
            tryCompare(face, "status", Image.Ready, 5000)
            verify(megabytes(face) < 5, megabytes(face))
        }

        function test_a_long_screenshot_in_the_chat_is_read_at_its_full_width() {
            const chat = createTemporaryObject(attachmentComponent, root, { media: "image", mediaUrl: root.screenshot })
            const picture = findChild(chat, "picture")
            tryCompare(picture, "status", Image.Ready, 5000)
            compare(picture.implicitImageWidth, 600)
        }

        function test_a_fitted_picture_is_read_to_fit_and_never_blown_up_data() {
            return [
                { tag: "tall", url: root.tall, read: Qt.size(5, 200) },
                { tag: "wide", url: root.wide, read: Qt.size(400, 10) },
                { tag: "small", url: root.small, read: Qt.size(4, 4) }
            ]
        }
        function test_a_fitted_picture_is_read_to_fit_and_never_blown_up(data) {
            const view = createTemporaryObject(fittedComponent, root, { source: data.url })
            tryCompare(view, "status", Image.Ready, 5000)
            compare(view.implicitImageWidth, data.read.width)
            compare(view.implicitImageHeight, data.read.height)
            // Drawn as large as its space allows, whole.
            const drawn = view.children[0]
            fuzzyCompare(Math.max(drawn.width / view.width, drawn.height / view.height), 1, 0.01)
            verify(drawn.width <= view.width + 0.01 && drawn.height <= view.height + 0.01)
        }

        function test_a_notifications_picture_opens_no_larger_than_the_sheet_needs() {
            NotificationList.pictures = { "1.pic": root.tall }
            sheet.openFor("1.pic", "Ana")
            const picture = findChild(sheet, "previewPicture")
            verify(picture)
            tryCompare(picture, "status", Image.Ready, 5000)
            compare(picture.implicitImageHeight, 960)
            verify(megabytes(picture) < 1)
        }
    }
}
