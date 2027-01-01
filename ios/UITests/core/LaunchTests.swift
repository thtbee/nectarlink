// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// The app opens and stays open: with the core in it, a missing symbol or a crash at
/// start shows here first.
@MainActor
final class LaunchTests: XCTestCase {
    func testOpensAndStaysOpen() throws {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 20))
        XCTAssertTrue(app.staticTexts.firstMatch.waitForExistence(timeout: 20))
        Thread.sleep(forTimeInterval: 3)
        XCTAssertEqual(app.state, .runningForeground)

        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "launch"
        picture.lifetime = .keepAlways
        add(picture)
    }
}
