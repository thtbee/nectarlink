// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// "Show my screen" in each state, with a made-up screen: Apple's own window needs a real iPhone.
@MainActor
final class ShowScreenTests: XCTestCase {
    override func setUp() async throws {
        continueAfterFailure = false
    }

    private func open(_ state: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-mirror", state]
        app.launch()
        return app
    }

    private func picture(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "mirror-\(name)"
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    func testFromTheWarningToSharingAndBack() {
        let app = open("ready")
        XCTAssertTrue(element(app, "mirror.choose").waitForExistence(timeout: 20))
        picture(app, "ready")
        element(app, "mirror.choose").tap()
        XCTAssertTrue(element(app, "mirror.showing").waitForExistence(timeout: 10))
        picture(app, "showing")
        element(app, "mirror.stop").tap()
        XCTAssertTrue(element(app, "mirror.showing").waitForNonExistence(timeout: 10))
    }

    func testAPCThatAsks() {
        let app = open("asked")
        XCTAssertTrue(app.staticTexts["Studio PC would like to see your iPhone's screen."].waitForExistence(timeout: 20))
        picture(app, "asked")
        app.buttons["Not now"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Studio PC would like to see your iPhone's screen."].waitForNonExistence(timeout: 10))
    }

    func testAnIPhoneThatCant() {
        let app = open("unavailable")
        XCTAssertTrue(app.staticTexts["Showing the screen on a PC needs iOS 27 or later."].waitForExistence(timeout: 20))
        picture(app, "unavailable")
    }
}
