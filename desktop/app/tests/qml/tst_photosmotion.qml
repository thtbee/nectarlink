// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How Photos moves: a photo opens out of its tile with the tile's own picture
// and goes back to the tile of the one shown last, the grid closes a gap, and
// scrolling moves nothing by itself.
Item {
    id: root
    width: 1000
    height: 700

    readonly property string wide: "data:image/png;base64,"
        + "iVBORw0KGgoAAAANSUhEUgAAAAQAAAABCAYAAAD5PA/NAAAAD0lEQVR4nGP4z8DwHxkDAEPNB/lfEPxcAAAAAElFTkSuQmCC"

    PhotosPage {
        id: page
        anchors.fill: parent
        active: true
        deviceId: "phone"
        deviceName: "Pixel"
    }

    TestCase {
        name: "PhotosMotion"
        when: windowShown

        property Item viewer: null
        property Item grid: null
        property Item stage: null

        function initTestCase() {
            viewer = findChild(page, "photosViewer")
            grid = findChild(page, "photosGrid")
            stage = findChild(page, "stageImage")
            verify(viewer && grid && stage)
        }
        function init() {
            Appearance.reduceMotion = true
            page.viewerIndex = -1
            viewer.closeNow()
            page.clearSelection()
            Photos.albums = "[]"
            Photos.album = ""
            Photos.fill(60)
            for (let i = 0; i < 60; i++)
                Photos.setProperty(i, "thumb", root.wide)
            Photos.revision++
            grid.positionViewAtBeginning()
            waitForPolish(grid)
            tryVerify(() => grid.itemAtIndex(3) !== null)
            wait(130)
            Appearance.reduceMotion = false
        }
        function cleanup() { Appearance.reduceMotion = true }

        function place(item) { return item.mapToItem(root, 0, 0) }

        function test_it_starts_with_the_tiles_own_picture() {
            Photos.setProperty(3, "fullUrl", root.wide + "#large")
            Photos.revision++
            page.openViewer(3)
            verify(viewer.opened, "open in the click")
            compare(viewer.from, grid.itemAtIndex(3).card)
            verify(viewer.part < 0.5, "it starts in the tile")
            const small = findChild(stage, "zoomImagePreview")
            compare(small.status, Image.Ready, "nothing to wait for")
            verify(small.visible && stage.paper.width > 0)
            compare(String(stage.source), "", "the large one waits for the way")
            tryCompare(viewer, "moving", false, 2000)
            compare(String(stage.source), root.wide + "#large")
        }

        function test_it_goes_back_to_the_photo_shown_last() {
            page.openViewer(3)
            tryCompare(viewer, "moving", false, 2000)
            page.stepViewer(1)
            compare(page.viewerId, "p4")
            page.viewerIndex = -1
            verify(!viewer.opened)
            compare(viewer.from, grid.itemAtIndex(4).card)
            compare(page.shownItem.id, "p4", "it's still drawn on the way")
            tryCompare(viewer, "shown", false, 2000)
            compare(page.shownItem, null)
        }

        function test_a_tile_scrolled_away_is_not_gone_back_to() {
            page.openViewer(3)
            tryCompare(viewer, "moving", false, 2000)
            grid.positionViewAtEnd()
            waitForPolish(grid)
            page.viewerIndex = -1
            compare(viewer.from, null)
            tryCompare(viewer, "shown", false, 2000)
        }

        function test_a_photo_on_its_way_out_isnt_opened_and_its_tile_works_again() {
            const tile = grid.itemAtIndex(2), at = place(tile)
            Photos.remove(2)
            waitForPolish(grid)
            tryVerify(() => tile.goes && tile.opacity < 1, 1000)
            mouseClick(root, at.x + 30, at.y + 30)
            verify(page.viewerId !== "p2")
            page.viewerIndex = -1
            tryCompare(viewer, "shown", false, 2000)
            wait(Theme.leaveTime * 2)
            for (let step = 0; step < 6; step++) {
                grid.contentY += 200
                waitForPolish(grid)
            }
            for (let i = 0; i < grid.count; i++) {
                const cell = grid.itemAtIndex(i)
                verify(!cell || (!cell.goes && cell.enabled && cell.opacity === 1 && !cell.layer.enabled), "tile " + i)
            }
        }

        function test_closed_half_way_it_turns_round() {
            page.openViewer(3)
            tryVerify(() => viewer.part > 0.3, 1000)
            page.viewerIndex = -1
            verify(viewer.part > 0.2, "from where it is")
            tryCompare(viewer, "shown", false, 2000)
            verify(grid.enabled)
        }

        function test_reduced_motion_opens_it_in_place() {
            Appearance.reduceMotion = true
            page.openViewer(3)
            compare(viewer.part, 1)
            tryCompare(viewer, "moving", false, 1000)
        }

        function test_leafing_never_hides_the_photo_again() {
            page.openViewer(3)
            tryCompare(viewer, "moving", false, 2000)
            const turn = findChild(page, "stageTurn")
            page.stepViewer(1)
            verify(turn.moving)
            tryVerify(() => stage.opacity > 0.4, 1000)
            const seen = stage.opacity
            page.stepViewer(1)
            verify(stage.opacity >= seen, "held down, it doesn't start over")
            compare(page.viewerId, "p5")
            tryCompare(turn, "moving", false, 2000)
            compare(stage.opacity, 1)
        }

        function test_a_photo_that_goes_leaves_no_jump() {
            const columns = grid.columns
            // One that stays in its row, and the first of a row.
            const next = grid.itemAtIndex(columns + 1), first = grid.itemAtIndex(columns)
            const from = place(next)
            Photos.removeId("p3")
            waitForPolish(grid)
            wait(20)
            verify(Math.abs(place(next).x - from.x) < grid.cellWidth * 0.9, "on its way, not there")
            compare(first.y, 0)
            verify(first.x > (columns - 1) * grid.cellWidth, "it comes in at the end of the row before, not across the others")
            tryVerify(() => next.x === 0 && first.x === (columns - 1) * grid.cellWidth, 2000)
            compare(next.y, grid.cellHeight)
        }

        // Every tile is in its own cell in each step of a scroll, also those
        // used again for another photo, and after photos have gone.
        function test_scrolling_moves_no_tile_by_itself() {
            Photos.removeId("p2")
            Photos.removeId("p7")
            wait(500)
            const top = grid.contentY
            for (const step of [40, 90, 400, 800, 1200, 500, 60, 0]) {
                grid.contentY = top + step
                waitForPolish(grid)
                for (let i = 0; i < Photos.count; i++) {
                    const tile = grid.itemAtIndex(i)
                    if (!tile)
                        continue
                    compare(tile.x, i % grid.columns * grid.cellWidth, "column of " + i)
                    compare(tile.y, Math.floor(i / grid.columns) * grid.cellHeight, "row of " + i)
                    compare(tile.opacity, 1)
                    verify(!tile.layer.enabled, "a layer on " + i + " (" + tile.itemId + ") at " + step)
                }
            }
        }

        // Photos and Files have one switch between them: its highlight slides
        // over, and both views leave it free to click.
        function test_the_photos_files_switch_slides_both_ways() {
            AppController.featureStates = ({ "files.browse_phone": { state: "available" } })
            const sections = findChild(page, "photosSections")
            const mark = findChild(sections, "segmentedHighlight")
            tryVerify(() => sections.visible && mark.width > 0)
            waitForPolish(sections)
            tryCompare(mark, "moving", false, 2000)
            const start = mark.x
            mouseClick(sections, sections.width * 0.8, sections.height / 2)
            verify(page.showingFiles)
            verify(mark.moving, "it slides to Files")
            tryCompare(mark, "moving", false, 2000)
            verify(sections.visible && mark.x > start + 20, "under Files")
            mouseClick(sections, sections.width * 0.2, sections.height / 2)
            verify(!page.showingFiles)
            verify(mark.moving, "it slides back to Photos")
            tryCompare(mark, "moving", false, 2000)
            compare(mark.x, start)
            AppController.featureStates = ({})
        }

        function test_another_album_moves_the_mark_and_keeps_the_rows() {
            Photos.albums = JSON.stringify([{ id: "a", name: "A", count: 1 }, { id: "b", name: "B", count: 2 }])
            const mark = findChild(page, "albumMarker")
            waitForPolish(page)
            wait(20)
            const start = mark.y
            Photos.album = "b"
            Photos.revision++
            verify(mark.moving)
            tryCompare(mark, "moving", false, 2000)
            verify(mark.y > start + 100, "under the second album")
            tryCompare(grid, "opacity", 1, 2000)
        }
    }
}
