// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// Pictures of the widgets in both looks, light and dark, and at a large text.
@MainActor
final class WidgetPicturesTests: XCTestCase {
    private func look(_ name: String, _ more: [String]) {
        let app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-ui-open", "widgets"] + more
        app.launch()
        XCTAssertTrue(app.staticTexts["Studio PC didn't answer."].firstMatch.waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["Lock PC"].exists && app.buttons["Screenshot"].firstMatch.exists)
        for name in ["widget.deck.wide", "widget.deck.narrow", "widget.deck.note"] { nothingIsCut(app, name) }
        for part in ["top", "middle", "bottom"] {
            let picture = XCTAttachment(screenshot: app.screenshot())
            picture.name = "shell-widgets-\(name)-\(part)"
            picture.lifetime = .keepAlways
            add(picture)
            app.swipeUp()
        }
    }

    /// Every tile of a Deck widget lies inside it, and the rows don't lie on each other.
    private func nothingIsCut(_ app: XCUIApplication, _ name: String) {
        let widget = app.descendants(matching: .any)[name].firstMatch
        XCTAssertTrue(widget.waitForExistence(timeout: 5), "\(name) isn't there")
        let all = widget.frame.insetBy(dx: -1, dy: -1)
        let tiles = ["Play", "Desktop", "Next", "Screenshot"].map { widget.buttons[$0].firstMatch }
        for tile in tiles {
            XCTAssertTrue(tile.exists, "\(name) lacks a tile")
            XCTAssertTrue(all.contains(tile.frame), "\(tile.label) sticks out of \(name): \(tile.frame) in \(all)")
        }
        XCTAssertLessThanOrEqual(tiles[0].frame.maxY, tiles[2].frame.minY + 1, "the rows of \(name) overlap")
    }

    func testBloom() { look("bloom-light", ["-nl-ui-look", "bloom-light"]) }
    func testGraphiteDark() { look("graphite-dark", ["-nl-ui-look", "graphite-dark"]) }
    func testLargeText() {
        look("large-text", ["-nl-ui-look", "bloom-dark", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"])
    }
    func testLargestText() {
        look("largest-text", ["-nl-ui-look", "graphite-light", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"])
    }
    /// The largest of the usual sizes, where the widget has to do without the line above the tiles.
    func testExtraLarge() {
        look("extra-large", ["-nl-ui-look", "bloom-light", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryXXXL"])
    }
}
