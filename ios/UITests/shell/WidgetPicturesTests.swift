// SPDX-License-Identifier: GPL-3.0-or-later
import XCTest

/// Pictures of the widgets in both looks, light and dark, and at a large text.
@MainActor
final class WidgetPicturesTests: XCTestCase {
    private func look(_ name: String, _ more: [String]) {
        let app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-ui-open", "widgets"] + more
        app.launch()
        XCTAssertTrue(app.staticTexts["Studio PC didn't answer."].waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["Lock PC"].exists && app.buttons["Screenshot"].exists)
        for part in ["top", "bottom"] {
            let picture = XCTAttachment(screenshot: app.screenshot())
            picture.name = "shell-widgets-\(name)-\(part)"
            picture.lifetime = .keepAlways
            add(picture)
            app.swipeUp()
        }
    }

    func testBloom() { look("bloom-light", ["-nl-ui-look", "bloom-light"]) }
    func testGraphiteDark() { look("graphite-dark", ["-nl-ui-look", "graphite-dark"]) }
    func testLargeText() {
        look("large-text", ["-nl-ui-look", "bloom-dark", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"])
    }
}
